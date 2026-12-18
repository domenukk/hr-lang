#!/usr/bin/env python3
"""Release automation helper for HR-Lang (called by `justfile`)."""

from __future__ import annotations

import argparse
import functools
import http.server
import json
import os
import pathlib
import re
import shutil
import socket
import subprocess
import sys
import tarfile
import time
import tomllib
import urllib.error
import urllib.request
from dataclasses import dataclass

sys.dont_write_bytecode = True

ROOT = pathlib.Path(__file__).resolve().parent.parent
MIN_MSRV_CORE: tuple[int, int, int] = (1, 87, 0)
MIN_MSRV_JIT: tuple[int, int, int] = (1, 97, 0)
CRATES_IO_SPARSE_INDEX = "https://index.crates.io"
HTTP_USER_AGENT = "hr-lang-release-helper/0.1 (+https://github.com/domenukk/hr-lang)"
INDEX_POLL_INTERVAL_S = 5.0
INDEX_POLL_TIMEOUT_S = 180.0
SEMVER_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$")
RUSTC_VER_RE = re.compile(r"(\d+)\.(\d+)\.(\d+)")
LICENSE_FILES: tuple[str, ...] = ("LICENSE-MIT", "LICENSE-APACHE")
INTERNAL_DEP_NAMES: frozenset[str] = frozenset({
    "hr-lang",
    "hr-runtime",
    "libhr_common",
    "hr-embed",
    "hr-macros",
    "hr-frontend",
    "hr-codegen-cl",
    "hr_wasm",
})
CIT_CRATE_NAME = "cit"


@dataclass(frozen=True)
class PublishCrate:
    """Publishable crate descriptor in topological publish order."""

    name: str
    rel_dir: str
    is_leaf: bool
    requires_lockfile: bool = False
    standalone_manifest: str | None = None
    internal_deps: tuple[str, ...] = ()


WORKSPACE_PUBLISH_ORDER: tuple[PublishCrate, ...] = (
    PublishCrate(name="hr-runtime", rel_dir="runtime", is_leaf=True),
    PublishCrate(name="libhr_common", rel_dir="crates/libhr_common", is_leaf=True),
    PublishCrate(name="hr-lang", rel_dir=".", is_leaf=False, requires_lockfile=True, internal_deps=("hr-runtime", "libhr_common")),
    PublishCrate(name="hr-embed", rel_dir="crates/hr-embed", is_leaf=False, internal_deps=("hr-lang",)),
    PublishCrate(name="hr-macros", rel_dir="crates/hr-macros", is_leaf=False, internal_deps=("hr-lang", "hr-embed")),
)

STANDALONE_PUBLISH_ORDER: tuple[PublishCrate, ...] = (
    PublishCrate(name="hr-frontend", rel_dir="hr-frontend", is_leaf=True, standalone_manifest="hr-frontend/Cargo.toml"),
    PublishCrate(name="hr-codegen-cl", rel_dir="hr-codegen-cl", is_leaf=False, standalone_manifest="hr-codegen-cl/Cargo.toml", internal_deps=("hr-frontend",)),
    PublishCrate(name="hr_wasm", rel_dir="hr_wasm", is_leaf=False, standalone_manifest="hr_wasm/Cargo.toml", internal_deps=("libhr_common", "hr-codegen-cl")),
)

PUBLISH_ORDER: tuple[PublishCrate, ...] = (*WORKSPACE_PUBLISH_ORDER, *STANDALONE_PUBLISH_ORDER)

RELEASE_MANIFESTS: tuple[str, ...] = (
    "Cargo.toml",
    "runtime/Cargo.toml",
    "crates/libhr_common/Cargo.toml",
    "crates/hr-embed/Cargo.toml",
    "crates/hr-macros/Cargo.toml",
    "hr-frontend/Cargo.toml",
    "hr-codegen-cl/Cargo.toml",
    "hr_wasm/Cargo.toml",
)

ALL_BUMP_MANIFESTS: tuple[str, ...] = (
    *RELEASE_MANIFESTS,
    "crates/hr-gcc/Cargo.toml",
    "crates/hr-gcc/runtime/Cargo.toml",
    "fuzz/Cargo.toml",
    "projects/hr-chat/Cargo.toml",
    "projects/hrms/Cargo.toml",
    "examples/after-hours/Cargo.toml",
    "examples/embed-demo/Cargo.toml",
    "examples/hr-crate/Cargo.toml",
    "test_wasm/Cargo.toml",
    "wasm_test_bin/Cargo.toml",
    "wasm_webserver/Cargo.toml",
)

VSCODE_PACKAGE_JSON = "editors/vscode/package.json"
SITE_VERSION_FILES: tuple[str, ...] = ("site/index.html", "site/src/catalog.ts")


def _root_version() -> str:
    data = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    return str(data["package"]["version"])


def _run(cmd: list[str], cwd: pathlib.Path = ROOT, capture: bool = False) -> subprocess.CompletedProcess[str]:
    print(f"$ {' '.join(cmd)}", flush=True)
    return subprocess.run(cmd, cwd=cwd, text=True, capture_output=capture, check=True)


def _sparse_index_url(crate_name: str) -> str:
    low = crate_name.lower()
    if len(low) == 1:
        prefix = f"1/{low}"
    elif len(low) == 2:
        prefix = f"2/{low}"
    elif len(low) == 3:
        prefix = f"3/{low[0]}/{low}"
    else:
        prefix = f"{low[:2]}/{low[2:4]}/{low}"
    return f"{CRATES_IO_SPARSE_INDEX}/{prefix}"


def _crates_io_has_version(crate_name: str, version: str) -> bool:
    url = _sparse_index_url(crate_name)
    req = urllib.request.Request(
        url,
        headers={"User-Agent": HTTP_USER_AGENT, "Cache-Control": "no-cache"},
    )
    try:
        with urllib.request.urlopen(req, timeout=10) as resp:
            body = resp.read().decode("utf-8")
    except urllib.error.HTTPError as err:
        if err.code in (403, 404):
            return False
        raise RuntimeError(f"crates.io index query failed for {crate_name} ({url}): HTTP {err.code}") from err
    for line in body.splitlines():
        if not line.strip():
            continue
        entry = json.loads(line)
        if entry.get("vers") == version and not entry.get("yanked", False):
            return True
    return False


def _ensure_clean_git_tree() -> None:
    res = subprocess.run(
        ["git", "status", "--porcelain"],
        cwd=ROOT,
        text=True,
        capture_output=True,
        check=True,
    )
    if res.stdout.strip():
        raise SystemExit(
            "error: working tree has uncommitted changes; commit or stash them first (or pass --allow-dirty):\n"
            + res.stdout.rstrip()
        )


def _cit_dep_spec(manifest_path: pathlib.Path) -> dict[str, object]:
    data = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    deps = data.get("dependencies", {})
    spec = deps.get(CIT_CRATE_NAME)
    if isinstance(spec, str):
        return {"version": spec}
    if isinstance(spec, dict):
        return dict(spec)
    raise SystemExit(f"error: missing `{CIT_CRATE_NAME}` dependency in {manifest_path}")


def cmd_check_msrv(with_jit: bool) -> int:
    required = MIN_MSRV_JIT if with_jit else MIN_MSRV_CORE
    out = subprocess.check_output(["rustc", "+stable", "--version"], text=True).strip()
    match = RUSTC_VER_RE.search(out)
    if not match:
        raise SystemExit(f"error: could not parse rustc version from {out!r}")
    actual = (int(match.group(1)), int(match.group(2)), int(match.group(3)))
    if actual < required:
        req_str = ".".join(str(x) for x in required)
        reason = "cranelift-codegen 0.138 / cit-jit" if with_jit else "hr-lang core"
        raise SystemExit(
            f"error: {out} is below required Rust {req_str} ({reason}); run `rustup update stable`"
        )
    print(f"[OK] MSRV satisfied: {out} (>= {'.'.join(str(x) for x in required)})")
    return 0


def cmd_sync_licenses() -> int:
    updated = 0
    for crate in PUBLISH_ORDER:
        if crate.rel_dir == ".":
            continue
        for lic in LICENSE_FILES:
            src = ROOT / lic
            dst = ROOT / crate.rel_dir / lic
            src_bytes = src.read_bytes()
            if not dst.is_file() or dst.read_bytes() != src_bytes:
                dst.write_bytes(src_bytes)
                updated += 1
                print(f"[SYNC] {dst.relative_to(ROOT)}")
    print(f"[OK] License mirrors synchronized ({updated} updated)")
    return 0


def cmd_check_versions(expected: str | None) -> int:
    want = expected or _root_version()
    if not SEMVER_RE.match(want):
        raise SystemExit(f"error: invalid semver version {want!r}")
    errors: list[str] = []

    root_data = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    if "patch" in root_data:
        errors.append("Cargo.toml contains a `[patch]` section (not allowed for release)")

    for rel in RELEASE_MANIFESTS:
        manifest = ROOT / rel
        data = tomllib.loads(manifest.read_text(encoding="utf-8"))
        actual = data["package"]["version"]
        if actual != want:
            errors.append(f"{rel}: package.version={actual} != {want}")
        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            for dep_name, dep_spec in data.get(section, {}).items():
                if not isinstance(dep_spec, dict):
                    continue
                if dep_name in INTERNAL_DEP_NAMES and "version" in dep_spec:
                    if dep_spec["version"] != want:
                        errors.append(f"{rel} [{section}] {dep_name}={dep_spec['version']} != {want}")
                if "git" in dep_spec:
                    errors.append(
                        f"{rel} [{section}] {dep_name}: git dependency {dep_spec['git']!r} not allowed for release"
                    )
                raw_path = dep_spec.get("path")
                if isinstance(raw_path, str):
                    resolved = (manifest.parent / raw_path).resolve()
                    if not resolved.is_relative_to(ROOT.resolve()):
                        errors.append(
                            f"{rel} [{section}] {dep_name}: external path dep {raw_path!r} escapes repo root"
                        )

    vscode_pkg = json.loads((ROOT / VSCODE_PACKAGE_JSON).read_text(encoding="utf-8"))
    if vscode_pkg.get("version") != want:
        errors.append(f"{VSCODE_PACKAGE_JSON}: version={vscode_pkg.get('version')} != {want}")

    for crate in PUBLISH_ORDER:
        if crate.rel_dir == ".":
            continue
        for lic in LICENSE_FILES:
            src = ROOT / lic
            dst = ROOT / crate.rel_dir / lic
            if not dst.is_file() or dst.read_bytes() != src.read_bytes():
                errors.append(f"license mirror drift: {crate.rel_dir}/{lic} (run `just sync-licenses`)")

    if errors:
        raise SystemExit("Release manifest check failed:\n  - " + "\n  - ".join(errors))
    print(f"[OK] Verified version {want}, license mirrors, zero [patch], and zero external path deps")
    return 0


def cmd_check_cit() -> int:
    spec = _cit_dep_spec(ROOT / "Cargo.toml")
    ver = str(spec.get("version", ""))
    if not ver:
        raise SystemExit("error: `cit` in Cargo.toml is missing `version`")
    live = _crates_io_has_version(CIT_CRATE_NAME, ver)
    has_git = "git" in spec
    source_desc = f"git={spec['git']} rev={spec.get('rev', 'HEAD')}" if has_git else "crates.io registry"
    if not live:
        raise SystemExit(
            f"error: `cit` {ver} is NOT published on crates.io yet (Cargo.toml currently uses {source_desc}).\n"
            f"Publish it first from your cit checkout: `cargo +stable publish -p cit`\n"
            f"Then run `just use-crates-io-cit` (optional, removes git pin) and `just publish`."
        )
    if has_git:
        print(
            f"[OK] `cit` {ver} is live on crates.io (Cargo.toml still carries {source_desc}; "
            "run `just use-crates-io-cit` to switch to pure registry resolution)"
        )
    else:
        print(f"[OK] `cit` {ver} is live on crates.io and Cargo.toml resolves purely from crates.io")
    return 0


def _strip_git_from_cit_manifest(manifest_path: pathlib.Path, version: str) -> bool:
    orig = manifest_path.read_text(encoding="utf-8")
    pattern = re.compile(r'(?m)^(cit\s*=\s*\{[^}\n]*?)(?:,\s*git\s*=\s*"[^"]*"|,\s*rev\s*=\s*"[^"]*"|,\s*branch\s*=\s*"[^"]*"|,\s*tag\s*=\s*"[^"]*")+([^}\n]*\})$')
    updated = pattern.sub(r"\1\2", orig)
    if updated == orig:
        # Also handle `git = ...` appearing before `version`
        spec = _cit_dep_spec(manifest_path)
        if "git" not in spec:
            return False
        parts = [f'version = "{version}"']
        if spec.get("default-features") is False:
            parts.append("default-features = false")
        if spec.get("optional") is True:
            parts.append("optional = true")
        replacement = f"cit = {{ {', '.join(parts)} }}"
        updated = re.sub(r"(?m)^cit\s*=\s*\{[^}\n]*\}$", replacement, orig)
    if updated != orig:
        manifest_path.write_text(updated, encoding="utf-8")
        return True
    return False


def cmd_use_crates_io_cit(with_hros: bool) -> int:
    spec = _cit_dep_spec(ROOT / "Cargo.toml")
    ver = str(spec.get("version", ""))
    if not ver:
        raise SystemExit("error: `cit` in Cargo.toml has no `version` field")
    if not _crates_io_has_version(CIT_CRATE_NAME, ver):
        raise SystemExit(
            f"error: refusing to drop git pin because `cit` {ver} is not yet live on crates.io.\n"
            f"Run `cargo +stable publish -p cit` in your cit checkout first."
        )
    if _strip_git_from_cit_manifest(ROOT / "Cargo.toml", ver):
        print("[UPDATE] hr-lang/Cargo.toml -> pure crates.io `cit`")
    _run(["cargo", "+stable", "metadata", "--format-version", "1"], capture=True)
    if with_hros:
        hros_root = ROOT.parent / "hr-os"
        nostd_manifest = hros_root / "runtime_nostd/Cargo.toml"
        if not nostd_manifest.is_file():
            raise SystemExit(f"error: sibling HR-OS manifest not found at {nostd_manifest}")
        if _strip_git_from_cit_manifest(nostd_manifest, ver):
            print("[UPDATE] hr-os/runtime_nostd/Cargo.toml -> pure crates.io `cit`")
        _run(["cargo", "+stable", "metadata", "--format-version", "1"], cwd=hros_root, capture=True)
        _run(
            ["cargo", "+nightly", "metadata", "--manifest-path", "runtime_nostd/Cargo.toml", "--format-version", "1"],
            cwd=hros_root,
            capture=True,
        )
    print(f"[OK] Resolved `cit` {ver} cleanly from crates.io with zero git/path overrides")
    return 0


def cmd_bump(new_version: str) -> int:
    if not SEMVER_RE.match(new_version):
        raise SystemExit(f"error: invalid semver version {new_version!r}")
    old_version = _root_version()
    if old_version == new_version:
        print(f"[OK] Already at version {new_version}")
        return 0

    for rel in ALL_BUMP_MANIFESTS:
        path = ROOT / rel
        if not path.is_file():
            continue
        txt = path.read_text(encoding="utf-8")
        new_txt = re.sub(
            rf'(?m)^version = "{re.escape(old_version)}"$',
            f'version = "{new_version}"',
            txt,
            count=1,
        )
        for dep in INTERNAL_DEP_NAMES:
            new_txt = re.sub(
                rf'(?m)^({re.escape(dep)}\s*=\s*\{{[^\n]*version\s*=\s*"){re.escape(old_version)}(")',
                rf"\g<1>{new_version}\g<2>",
                new_txt,
            )
        if new_txt != txt:
            path.write_text(new_txt, encoding="utf-8")
            print(f"[BUMP] {rel}: {old_version} -> {new_version}")

    vs_path = ROOT / VSCODE_PACKAGE_JSON
    vs_txt = vs_path.read_text(encoding="utf-8")
    vs_new = re.sub(
        rf'("version"\s*:\s*"){re.escape(old_version)}(")',
        rf"\g<1>{new_version}\g<2>",
        vs_txt,
        count=1,
    )
    if vs_new != vs_txt:
        vs_path.write_text(vs_new, encoding="utf-8")
        print(f"[BUMP] {VSCODE_PACKAGE_JSON}: {old_version} -> {new_version}")

    for rel in SITE_VERSION_FILES:
        path = ROOT / rel
        if not path.is_file():
            continue
        txt = path.read_text(encoding="utf-8")
        new_txt = txt.replace(f"v{old_version}", f"v{new_version}")
        new_txt = new_txt.replace(f'"{old_version}"', f'"{new_version}"')
        new_txt = new_txt.replace(f"<code>{old_version}</code>", f"<code>{new_version}</code>")
        if new_txt != txt:
            path.write_text(new_txt, encoding="utf-8")
            print(f"[BUMP] {rel}: {old_version} -> {new_version}")

    cmd_sync_licenses()
    _run(["cargo", "+stable", "update", "--workspace"])
    for rel in ALL_BUMP_MANIFESTS:
        if rel == "Cargo.toml":
            continue
        manifest = ROOT / rel
        if manifest.is_file() and (manifest.parent / "Cargo.lock").is_file():
            _run(["cargo", "+stable", "update", "--workspace", "--manifest-path", rel])
    cmd_check_versions(new_version)
    return 0


def _verify_packaged_toml_text(toml_text: str, crate_name: str) -> None:
    parsed = tomllib.loads(toml_text)
    for section in ("dependencies", "dev-dependencies", "build-dependencies"):
        for dep_name, dep_spec in parsed.get(section, {}).items():
            if not isinstance(dep_spec, dict):
                continue
            for forbidden in ("path", "git", "rev", "branch", "tag"):
                if forbidden in dep_spec:
                    raise RuntimeError(
                        f"Published {crate_name} [{section}] {dep_name} still contains `{forbidden}`"
                    )


def _verify_packaged_manifest(pkg_dir: pathlib.Path, crate_name: str, version: str) -> None:
    unpacked = pkg_dir / f"{crate_name}-{version}/Cargo.toml"
    if unpacked.is_file():
        _verify_packaged_toml_text(unpacked.read_text(encoding="utf-8"), crate_name)
        return
    archive = pkg_dir / f"{crate_name}-{version}.crate"
    if not archive.is_file():
        raise SystemExit(f"error: expected packaged manifest/archive not generated in {pkg_dir} for {crate_name}")
    member = f"{crate_name}-{version}/Cargo.toml"
    with tarfile.open(archive, "r:gz") as tf:
        extracted = tf.extractfile(member)
        if extracted is None:
            raise RuntimeError(f"Missing {member} inside {archive}")
        _verify_packaged_toml_text(extracted.read().decode("utf-8"), crate_name)


def cmd_publish_dry_run(allow_dirty: bool) -> int:
    cmd_check_versions(None)
    version = _root_version()
    dirty_flag = ["--allow-dirty"] if allow_dirty else []
    cleanup_dirs: list[pathlib.Path] = [ROOT / "target/package"]

    try:
        for crate in PUBLISH_ORDER:
            manifest_args = ["--manifest-path", crate.standalone_manifest] if crate.standalone_manifest else ["-p", crate.name]
            listed = _run(
                ["cargo", "+stable", "package", "--list", *manifest_args, *dirty_flag],
                capture=True,
            ).stdout.splitlines()
            file_set = set(listed)
            required = [*LICENSE_FILES, "README.md"]
            if crate.requires_lockfile:
                required.append("Cargo.lock")
            missing = [req for req in required if req not in file_set]
            if missing:
                raise SystemExit(f"error: {crate.name} package missing required files: {missing}")

        _run([
            "cargo", "+stable", "publish", "--dry-run", "--locked",
            *[arg for crate in WORKSPACE_PUBLISH_ORDER for arg in ("-p", crate.name)],
            *dirty_flag,
        ])
        for crate in WORKSPACE_PUBLISH_ORDER:
            _verify_packaged_manifest(ROOT / "target/package", crate.name, version)
            print(f"[OK] Verified packaged {crate.name} v{version} (zero path/git/patch keys)")

        for crate in STANDALONE_PUBLISH_ORDER:
            assert crate.standalone_manifest is not None
            sub_pkg_dir = ROOT / crate.rel_dir / "target/package"
            cleanup_dirs.append(sub_pkg_dir)
            deps_live = all(_crates_io_has_version(dep, version) for dep in crate.internal_deps)
            if deps_live:
                _run([
                    "cargo", "+stable", "publish", "--dry-run",
                    "--manifest-path", crate.standalone_manifest, *dirty_flag,
                ])
            else:
                _run([
                    "cargo", "+stable", "package", "--no-verify", "--exclude-lockfile",
                    "--manifest-path", crate.standalone_manifest, *dirty_flag,
                ])
            _verify_packaged_manifest(sub_pkg_dir, crate.name, version)
            mode = "full publish --dry-run" if deps_live else "package --no-verify (awaiting upstream publish)"
            print(f"[OK] Verified standalone {crate.name} v{version} [{mode}] (zero path/git/patch keys)")
    finally:
        for pkg_dir in cleanup_dirs:
            if pkg_dir.exists():
                shutil.rmtree(pkg_dir)

    cit_ver = str(_cit_dep_spec(ROOT / "Cargo.toml").get("version", ""))
    if cit_ver and not _crates_io_has_version(CIT_CRATE_NAME, cit_ver):
        print(
            f"[NOTE] Packaging succeeded, but `cit` {cit_ver} is not yet live on crates.io — "
            "publish `cit` before running `just publish`."
        )
    return 0


def _wait_for_crates_io(crate_name: str, version: str) -> None:
    deadline = time.monotonic() + INDEX_POLL_TIMEOUT_S
    while time.monotonic() < deadline:
        if _crates_io_has_version(crate_name, version):
            print(f"[OK] {crate_name} {version} visible on crates.io sparse index")
            return
        print(f"  waiting for {crate_name} {version} on crates.io index...", flush=True)
        time.sleep(INDEX_POLL_INTERVAL_S)
    raise SystemExit(
        f"error: timed out after {int(INDEX_POLL_TIMEOUT_S)}s waiting for {crate_name} {version} "
        "to appear on crates.io"
    )


def cmd_publish(allow_dirty: bool) -> int:
    if not allow_dirty:
        _ensure_clean_git_tree()
    cmd_check_msrv(with_jit=True)
    cmd_check_versions(None)
    cmd_check_cit()

    version = _root_version()
    dirty_flag = ["--allow-dirty"] if allow_dirty else []
    for idx, crate in enumerate(PUBLISH_ORDER):
        if _crates_io_has_version(crate.name, version):
            print(f"[SKIP] {crate.name} {version} is already published on crates.io")
            continue
        manifest_args = ["--manifest-path", crate.standalone_manifest] if crate.standalone_manifest else ["-p", crate.name]
        _run(["cargo", "+stable", "publish", *manifest_args, *dirty_flag])
        if idx + 1 < len(PUBLISH_ORDER):
            _wait_for_crates_io(crate.name, version)
    print(f"[OK] All {len(PUBLISH_ORDER)} HR-Lang v{version} crates published to crates.io")
    return 0


def _github_https_remote(remote_url: str) -> str | None:
    """Converts a GitHub SSH remote URL into a read-only HTTPS URL."""
    prefix = "git@github.com:"
    if not remote_url.startswith(prefix):
        return None
    slug = remote_url.removeprefix(prefix).removesuffix(".git").strip("/")
    return f"https://github.com/{slug}.git" if slug else None


def _remote_tag_commit(tag_name: str, remote: str = "origin") -> str | None:
    """Returns the commit SHA that `remote` maps `refs/tags/<tag_name>` to, or None."""
    env = dict(os.environ, GIT_TERMINAL_PROMPT="0", GIT_SSH_COMMAND="ssh -o BatchMode=yes")
    targets: list[str] = [remote]
    url_proc = subprocess.run(
        ["git", "remote", "get-url", remote],
        cwd=ROOT,
        text=True,
        capture_output=True,
        check=False,
        timeout=5,
    )
    if url_proc.returncode == 0:
        https_url = _github_https_remote(url_proc.stdout.strip())
        if https_url is not None:
            targets.append(https_url)
    ref_direct = f"refs/tags/{tag_name}"
    ref_peeled = f"refs/tags/{tag_name}^{{}}"
    last_err = ""
    for target in targets:
        try:
            proc = subprocess.run(
                ["git", "ls-remote", "--tags", target, ref_direct, ref_peeled],
                cwd=ROOT,
                text=True,
                capture_output=True,
                check=False,
                timeout=10,
                env=env,
            )
        except subprocess.TimeoutExpired:
            last_err = f"{target}: timed out"
            continue
        if proc.returncode != 0:
            last_err = f"{target}: {proc.stderr.strip() or f'rc={proc.returncode}'}"
            continue
        refs: dict[str, str] = {}
        for line in proc.stdout.splitlines():
            parts = line.split("\t", 1)
            if len(parts) == 2:
                refs[parts[1].strip()] = parts[0].strip()
        return refs.get(ref_peeled) or refs.get(ref_direct)
    if last_err:
        sys.stderr.write(f"[WARN] Could not verify remote tag {tag_name} on {remote} ({last_err})\n")
    return None


def cmd_tag(push: bool) -> int:
    _ensure_clean_git_tree()
    cmd_check_versions(None)
    version = _root_version()
    tag_name = f"v{version}"
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    remote_sha = _remote_tag_commit(tag_name)
    if remote_sha is not None and remote_sha != head:
        raise SystemExit(
            f"error: remote origin already has tag {tag_name} at {remote_sha[:12]} "
            f"(HEAD is {head[:12]}). Because crates.io versions are immutable, bump with "
            "`just bump <next-version>` instead of force-moving a public tag."
        )
    existing = subprocess.run(
        ["git", "rev-parse", "-q", "--verify", f"refs/tags/{tag_name}^{{commit}}"],
        cwd=ROOT,
        text=True,
        capture_output=True,
        check=False,
    )
    if existing.returncode == 0:
        if existing.stdout.strip() != head:
            raise SystemExit(
                f"error: tag {tag_name} already exists at {existing.stdout.strip()[:12]} (HEAD is {head[:12]})"
            )
        print(f"[OK] Tag {tag_name} already points to HEAD ({head[:12]})")
    else:
        _run(["git", "tag", "-a", tag_name, "-m", f"HR-Lang {tag_name}"])
    if push:
        _run(["git", "push", "origin", "main"])
        _run(["git", "push", "origin", tag_name])
        print(f"[OK] Pushed main and {tag_name} (GitHub Actions Release + Pages workflows triggered)")
    else:
        print(f"[NEXT] Run `git push origin main && git push origin {tag_name}` (or `just release-push`)")
    return 0


def cmd_package_vsix() -> int:
    version = _root_version()
    dist_dir = ROOT / "dist"
    dist_dir.mkdir(parents=True, exist_ok=True)
    out_vsix = dist_dir / f"hr-lang-vscode-v{version}.vsix"
    vs_dir = ROOT / "editors/vscode"
    if not (vs_dir / "node_modules").is_dir():
        _run(["npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund"], cwd=vs_dir)
    _run(["npm", "run", "compile"], cwd=vs_dir)
    _run(
        ["./node_modules/.bin/vsce", "package", "--no-dependencies", "--skip-license", "-o", str(out_vsix)],
        cwd=vs_dir,
    )
    print(f"[OK] Packaged {out_vsix.relative_to(ROOT)} ({out_vsix.stat().st_size:,} bytes)")
    return 0


def cmd_serve_site(directory: str, port: int) -> int:
    site_dir = (ROOT / directory).resolve()
    if not (site_dir / "index.html").is_file():
        raise SystemExit(f"error: {site_dir / 'index.html'} not found; run `just site-build` first")
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(site_dir))
    host = socket.getfqdn()
    with http.server.ThreadingHTTPServer(("0.0.0.0", port), handler) as server:
        print(f"Serving {site_dir} at http://{host}:{port}/ (Ctrl-C to stop)", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            print("\nStopped.")
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="HR-Lang release automation tool.")
    sub = parser.add_subparsers(dest="command", required=True)

    p_msrv = sub.add_parser("check-msrv", help="Verify stable rustc meets MSRV.")
    p_msrv.add_argument("--with-jit", action="store_true", help="Require 1.97+ for cit-jit / Cranelift 0.138.")

    p_ver = sub.add_parser("check-versions", help="Verify manifest versions, licenses, and dep hygiene.")
    p_ver.add_argument("--expected", default=None, help="Expected semver version (defaults to Cargo.toml).")

    sub.add_parser("sync-licenses", help="Mirror root LICENSE-MIT/APACHE into publishable sub-crates.")
    sub.add_parser("check-cit", help="Check whether the declared cit version is published on crates.io.")

    p_use_cit = sub.add_parser("use-crates-io-cit", help="Strip git pin from cit once live on crates.io.")
    p_use_cit.add_argument("--with-hros", action="store_true", help="Also update sibling ../hr-os/runtime_nostd.")

    p_bump = sub.add_parser("bump", help="Bump version across manifests, VS Code extension, and site.")
    p_bump.add_argument("new_version", help="New semver version (e.g. 0.1.1).")

    p_dry = sub.add_parser("publish-dry-run", help="Package all publishable crates and validate stripped manifests.")
    p_dry.add_argument("--allow-dirty", action="store_true")

    p_pub = sub.add_parser(
        "publish",
        help=f"Publish all {len(PUBLISH_ORDER)} HR-Lang crates to crates.io in dependency order.",
    )
    p_pub.add_argument("--allow-dirty", action="store_true")

    p_tag = sub.add_parser("tag", help="Create annotated v<version> git tag (and optionally push).")
    p_tag.add_argument("--push", action="store_true")

    sub.add_parser("package-vsix", help="Build and package the VS Code extension .vsix into dist/.")

    p_serve = sub.add_parser("serve-site", help="Serve the built static playground site over HTTP.")
    p_serve.add_argument("--dir", default="dist/site")
    p_serve.add_argument("--port", type=int, default=8080)

    args = parser.parse_args(argv)
    if args.command == "check-msrv":
        return cmd_check_msrv(bool(args.with_jit))
    if args.command == "check-versions":
        return cmd_check_versions(args.expected)
    if args.command == "sync-licenses":
        return cmd_sync_licenses()
    if args.command == "check-cit":
        return cmd_check_cit()
    if args.command == "use-crates-io-cit":
        return cmd_use_crates_io_cit(bool(args.with_hros))
    if args.command == "bump":
        return cmd_bump(str(args.new_version))
    if args.command == "publish-dry-run":
        return cmd_publish_dry_run(bool(args.allow_dirty))
    if args.command == "publish":
        return cmd_publish(bool(args.allow_dirty))
    if args.command == "tag":
        return cmd_tag(bool(args.push))
    if args.command == "package-vsix":
        return cmd_package_vsix()
    if args.command == "serve-site":
        return cmd_serve_site(str(args.dir), int(args.port))
    raise SystemExit(f"unknown command: {args.command}")


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
