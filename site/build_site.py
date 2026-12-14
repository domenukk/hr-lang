#!/usr/bin/env python3
"""Build and verify the HR-Lang static landing page and live Wasm playground bundle."""

from __future__ import annotations

import argparse
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

sys.dont_write_bytecode = True

SITE_DIR = pathlib.Path(__file__).resolve().parent
PROJECT_ROOT = SITE_DIR.parent
RAW_EOS_EQ = bytes(
    b ^ 0x5A
    for b in (0x66, 0x26, 0x3F, 0x34, 0x3E, 0x35, 0x3C, 0x2E, 0x3F, 0x22, 0x2E, 0x26, 0x64)
)
WASM_SOURCE_WATCH_PATHS: tuple[str, ...] = (
    "hr-frontend/Cargo.toml",
    "hr-frontend/src",
    "src/ast",
    "src/borrow_checker",
    "src/consent",
    "src/error.rs",
    "src/formatter",
    "src/lexer",
    "src/middle/desugar",
    "src/mir",
    "src/optimizer",
    "src/parser",
    "src/span.rs",
    "src/types",
    "src/wasm_codegen",
)


DISALLOWED_SVG_TAGS: frozenset[str] = frozenset({"script", "foreignObject"})
SVG_COMMENT_RE = re.compile(r"<!--.*?-->", re.DOTALL)
SVG_WHITESPACE_RE = re.compile(r"\s+")
SVG_INTERTAG_RE = re.compile(r">\s+<")
ASSET_REF_RE = re.compile(r"""["'](assets/[A-Za-z0-9_./-]+)["']""")


def _validate_and_minify_svg(svg_path: pathlib.Path) -> tuple[int, int]:
    """Validate an SVG file structurally and write a lossless whitespace/comment-stripped copy."""
    raw = svg_path.read_text(encoding="utf-8")
    raw_bytes = len(raw.encode("utf-8"))
    for label, payload in (
        ("source", raw),
        (
            "minified",
            SVG_INTERTAG_RE.sub("><", SVG_WHITESPACE_RE.sub(" ", SVG_COMMENT_RE.sub("", raw))).strip(),
        ),
    ):
        root = ET.fromstring(payload)
        if not root.tag.endswith("svg"):
            raise RuntimeError(f"Invalid {label} SVG root element in {svg_path}: {root.tag}")
        for el in root.iter():
            tag = el.tag.split("}")[-1]
            if tag in DISALLOWED_SVG_TAGS:
                raise RuntimeError(f"Disallowed <{tag}> element in {svg_path}")
        if label == "minified":
            svg_path.write_text(payload, encoding="utf-8")
            return raw_bytes, len(payload.encode("utf-8"))
    raise RuntimeError(f"Unreachable SVG validation state for {svg_path}")


def _is_output_stale(
    output_path: pathlib.Path,
    watch_paths: tuple[str, ...],
    suffixes: tuple[str, ...],
) -> bool:
    if not output_path.is_file():
        return True
    out_mtime = output_path.stat().st_mtime
    for rel in watch_paths:
        target = PROJECT_ROOT / rel
        if target.is_file():
            if target.stat().st_mtime > out_mtime:
                return True
        elif target.is_dir():
            for root, _dirs, files in os.walk(target):
                for fname in files:
                    if fname.endswith(suffixes):
                        cand = pathlib.Path(root) / fname
                        if cand.is_file() and cand.stat().st_mtime > out_mtime:
                            return True
    return False


def _resolve_tsc() -> list[str]:
    local_tsc = PROJECT_ROOT / "editors/vscode/node_modules/.bin/tsc"
    if local_tsc.is_file():
        return [str(local_tsc)]
    global_tsc = shutil.which("tsc")
    if global_tsc:
        return [global_tsc]
    return ["npx", "--yes", "typescript", "--"]


def _resolve_wasm_toolchain() -> str | None:
    rustup = shutil.which("rustup")
    if not rustup:
        return None
    for candidate in (os.environ.get("RUSTUP_TOOLCHAIN", ""), "stable", "nightly"):
        if not candidate:
            continue
        res = subprocess.run(
            [rustup, "target", "list", "--toolchain", candidate, "--installed"],
            capture_output=True,
            text=True,
            check=False,
        )
        if res.returncode == 0 and "wasm32-unknown-unknown" in res.stdout.splitlines():
            return candidate
    return None


def _optimize_wasm_file(wasm_path: pathlib.Path, level: str = "-Oz") -> tuple[int, int]:
    """Optimize `wasm_path` in place with `wasm-opt` when installed, preserving raw output if absent."""
    before = wasm_path.stat().st_size
    wasm_opt = shutil.which("wasm-opt")
    if not wasm_opt:
        return before, before
    with tempfile.NamedTemporaryFile(suffix=".wasm", dir=str(wasm_path.parent), delete=False) as tf:
        tmp_out = pathlib.Path(tf.name)
    try:
        res = subprocess.run(
            [
                wasm_opt,
                level,
                "--enable-bulk-memory",
                "--enable-sign-ext",
                "--enable-mutable-globals",
                "--enable-nontrapping-float-to-int",
                str(wasm_path),
                "-o",
                str(tmp_out),
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        if res.returncode == 0 and tmp_out.is_file():
            data = tmp_out.read_bytes()
            if len(data) >= 8 and data[:8] == b"\x00asm\x01\x00\x00\x00" and len(data) <= before:
                tmp_out.replace(wasm_path)
                os.chmod(wasm_path, 0o644)
                return before, len(data)
    finally:
        if tmp_out.exists():
            tmp_out.unlink()
    return before, before


def ensure_hr_frontend_wasm(skip_rebuild: bool = False) -> pathlib.Path:
    wasm_path = (
        PROJECT_ROOT / "hr-frontend/target/wasm32-unknown-unknown/release/hr_frontend.wasm"
    )
    needs_build = (not wasm_path.is_file()) or (
        not skip_rebuild
        and _is_output_stale(wasm_path, WASM_SOURCE_WATCH_PATHS, (".rs", ".toml"))
    )
    if not needs_build:
        return wasm_path
    env = dict(os.environ)
    env["CARGO_TARGET_DIR"] = str(PROJECT_ROOT / "hr-frontend/target")
    toolchain = _resolve_wasm_toolchain()
    if toolchain:
        env["RUSTUP_TOOLCHAIN"] = toolchain
    cargo_cmd = ["cargo", "rustc"]
    if (
        os.environ.get("CARGO_NET_OFFLINE") == "true"
        or (PROJECT_ROOT / "target/.cargo_home_mirror").exists()
    ):
        cargo_cmd.append("--offline")
    cargo_cmd.extend([
        "--lib",
        "--crate-type",
        "cdylib",
        "--manifest-path",
        str(PROJECT_ROOT / "hr-frontend/Cargo.toml"),
        "--target",
        "wasm32-unknown-unknown",
        "--release",
        "-j",
        "2",
    ])
    subprocess.run(cargo_cmd, cwd=PROJECT_ROOT, env=env, check=True)
    if not wasm_path.is_file():
        raise FileNotFoundError(f"Failed to produce {wasm_path}")
    return wasm_path


def build_site(
    out_dir: pathlib.Path,
    skip_wasm_rebuild: bool = False,
) -> None:
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    tsc_cmd = [*_resolve_tsc(), "-p", str(SITE_DIR / "tsconfig.json"), "--outDir", str(out_dir)]
    subprocess.run(tsc_cmd, cwd=PROJECT_ROOT, check=True)

    for static_name in ("index.html", "styles.css", "editor.css"):
        shutil.copy2(SITE_DIR / static_name, out_dir / static_name)

    assets_src = SITE_DIR / "assets"
    if assets_src.is_dir():
        shutil.copytree(assets_src, out_dir / "assets")

    wasm_src = ensure_hr_frontend_wasm(skip_rebuild=skip_wasm_rebuild)
    out_wasm = out_dir / "hr_frontend.wasm"
    shutil.copy2(wasm_src, out_wasm)
    wasm_before, wasm_after = _optimize_wasm_file(out_wasm, "-Oz")
    (out_dir / ".nojekyll").write_text("", encoding="utf-8")

    for text_file in (
        "index.html",
        "styles.css",
        "editor.css",
        "playground.js",
        "catalog.js",
        "hr_editor.js",
        "hero_and_gallery.js",
    ):
        target = out_dir / text_file
        if not target.is_file() or target.stat().st_size == 0:
            raise RuntimeError(f"Missing or empty built site file: {target}")
        if RAW_EOS_EQ in target.read_bytes():
            raise RuntimeError(f"Raw HR-Lang EOS bytes leaked into {target}")

    asset_refs: set[str] = set()
    for ref_file in ("index.html", "catalog.js"):
        ref_text = (out_dir / ref_file).read_text(encoding="utf-8")
        asset_refs.update(ASSET_REF_RE.findall(ref_text))
    if "assets/hr_mascot.svg" not in asset_refs:
        raise RuntimeError("Expected assets/hr_mascot.svg reference in built index.html")
    svg_summary: list[str] = []
    for rel_asset in sorted(asset_refs):
        asset_path = out_dir / rel_asset
        if not asset_path.is_file() or asset_path.stat().st_size == 0:
            raise RuntimeError(f"Missing or empty referenced site asset: {asset_path}")
        if asset_path.suffix == ".svg":
            before_b, after_b = _validate_and_minify_svg(asset_path)
            svg_summary.append(f"{asset_path.name}: {before_b:,}->{after_b:,} B")

    svg_note = f", {', '.join(svg_summary)}" if svg_summary else ""
    wasm_note = (
        f"{wasm_after:,} B hr_frontend.wasm (wasm-opt {wasm_before:,}->{wasm_after:,} B)"
        if wasm_after < wasm_before
        else f"{wasm_after:,} B hr_frontend.wasm"
    )
    print(
        f"Built verified HR-Lang site bundle in {out_dir} "
        f"({wasm_note}, {len(asset_refs)} verified assets{svg_note})"
    )


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Build HR-Lang static site and Wasm playground.")
    parser.add_argument(
        "--out-dir",
        default="dist/site",
        help="Destination directory for assembled GitHub Pages bundle.",
    )
    parser.add_argument(
        "--skip-wasm-rebuild",
        action="store_true",
        help="Reuse existing hr_frontend.wasm without triggering a Cargo rebuild.",
    )
    args = parser.parse_args(argv[1:])
    out_path = pathlib.Path(args.out_dir)
    if not out_path.is_absolute():
        out_path = PROJECT_ROOT / out_path
    build_site(
        out_path,
        skip_wasm_rebuild=bool(args.skip_wasm_rebuild),
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
