//! Trusted discovery and user-private caching for `libhr_runtime.a` across LLVM and GCC backends.

use std::path::{Component, Path, PathBuf};

const RUNTIME_CACHE_APP_DIR: &str = "hr-lang";
const RUNTIME_CACHE_SUBDIR: &str = "gcc-runtime";
const PKG_HR_GCC_STANDALONE: &str = "hr-gcc-standalone";
const PKG_HR_RUNTIME: &str = "hr-runtime";
const PKG_HR_GCC_RUNTIME: &str = "hr-gcc-runtime";
const RUNTIME_STATICLIB_NAME: &str = "libhr_runtime.a";
const RUNTIME_HASHED_PREFIX: &str = "libhr_runtime-";
const ENV_HR_RUNTIME_LIB: &str = "HR_RUNTIME_LIB";
const ENV_HR_RUNTIME_MANIFEST: &str = "HR_RUNTIME_MANIFEST";
const ENV_CARGO_MANIFEST_DIR: &str = "CARGO_MANIFEST_DIR";
const ENV_CARGO_TARGET_DIR: &str = "CARGO_TARGET_DIR";
const ENV_CARGO_HOME: &str = "CARGO_HOME";
const ENV_XDG_CACHE_HOME: &str = "XDG_CACHE_HOME";
const ENV_HOME: &str = "HOME";
const ENV_CARGO_BIN: &str = "CARGO";
const ENV_CARGO_NET_OFFLINE: &str = "CARGO_NET_OFFLINE";

#[cfg(unix)]
const PRIVATE_CACHE_DIR_MODE: u32 = 0o700;
#[cfg(unix)]
const GROUP_OR_WORLD_WRITE_MASK: u32 = 0o022;
#[cfg(unix)]
const ROOT_UID: u32 = 0;

#[cfg(unix)]
fn current_euid() -> u32 {
    extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: `geteuid` is a pure POSIX syscall with no pointer arguments or failure modes.
    unsafe { geteuid() }
}

fn expected_runtime_package_name() -> &'static str {
    if env!("CARGO_PKG_NAME") == PKG_HR_GCC_STANDALONE {
        PKG_HR_GCC_RUNTIME
    } else {
        PKG_HR_RUNTIME
    }
}

#[cfg(unix)]
fn is_trusted_owner(uid: u32, euid: u32) -> bool {
    uid == euid || uid == ROOT_UID
}

/// Normalizes lexical `.` and `..` components without following symlinks so `exe_dir/../lib`
/// inspects the real parent directory rather than the literal `..` entry.
fn normalize_parent_lexically(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(
                    out.components().next_back(),
                    Some(Component::RootDir) | None
                ) {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Verifies that `path` is a non-symlink regular file that is neither group- nor world-writable,
/// resides in a non-symlink directory that is neither group- nor world-writable, and on Unix is
/// owned (along with its parent directory) by `geteuid()` or `root` (`uid == 0`).
pub fn is_trusted_runtime_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return false;
    }
    let Some(raw_parent) = path.parent() else {
        return false;
    };
    if raw_parent.as_os_str().is_empty() {
        return false;
    }
    let parent = normalize_parent_lexically(raw_parent);
    let Ok(parent_meta) = std::fs::symlink_metadata(&parent) else {
        return false;
    };
    if parent_meta.file_type().is_symlink() || !parent_meta.is_dir() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let euid = current_euid();
        if !is_trusted_owner(meta.uid(), euid) || (meta.mode() & GROUP_OR_WORLD_WRITE_MASK) != 0 {
            return false;
        }
        if !is_trusted_owner(parent_meta.uid(), euid)
            || (parent_meta.mode() & GROUP_OR_WORLD_WRITE_MASK) != 0
        {
            return false;
        }
    }
    true
}

/// Verifies that a cached `libhr_runtime.a` is a regular file owned strictly by the current user
/// and neither group- nor world-writable on Unix, inside a user-owned non-writable directory.
pub(crate) fn is_trusted_cached_runtime_archive(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let euid = current_euid();
        if meta.uid() != euid || (meta.mode() & GROUP_OR_WORLD_WRITE_MASK) != 0 {
            return false;
        }
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            let norm = normalize_parent_lexically(parent);
            let Ok(pmeta) = std::fs::symlink_metadata(&norm) else {
                return false;
            };
            if pmeta.file_type().is_symlink()
                || !pmeta.is_dir()
                || pmeta.uid() != euid
                || (pmeta.mode() & GROUP_OR_WORLD_WRITE_MASK) != 0
            {
                return false;
            }
        }
    }
    true
}

fn parse_toml_package_name_and_version(contents: &str) -> (Option<&str>, Option<&str>) {
    let mut in_package = false;
    let mut pkg_name = None;
    let mut pkg_version = None;

    for raw_line in contents.lines() {
        let line = raw_line
            .split_once('#')
            .map_or(raw_line, |(head, _)| head)
            .trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_package = line == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let k = key.trim();
        let v = val.trim();
        let unquoted = v
            .strip_prefix('"')
            .and_then(|rest| rest.strip_suffix('"'))
            .filter(|inner| !inner.contains('"'));
        match k {
            "name" => pkg_name = unquoted,
            "version" => pkg_version = unquoted,
            _ => {}
        }
    }
    (pkg_name, pkg_version)
}

/// Validates file/parent ownership & permissions AND confirms `[package] name` and `version`
/// match the expected runtime crate for this binary before invoking `cargo build --manifest-path`.
pub fn is_trusted_runtime_manifest(manifest_path: &Path) -> bool {
    is_trusted_manifest_for_package(
        manifest_path,
        expected_runtime_package_name(),
        env!("CARGO_PKG_VERSION"),
    )
}

fn is_trusted_manifest_for_package(
    manifest_path: &Path,
    expected_name: &str,
    expected_version: &str,
) -> bool {
    if !is_trusted_runtime_file(manifest_path) {
        return false;
    }
    let Ok(contents) = std::fs::read_to_string(manifest_path) else {
        return false;
    };
    let (name, version) = parse_toml_package_name_and_version(&contents);
    name == Some(expected_name) && version == Some(expected_version)
}

#[cfg(unix)]
fn ensure_private_unix_dir(path: &Path, expected_uid: u32) -> bool {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

    if !path.exists() {
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(PRIVATE_CACHE_DIR_MODE);
        if let Err(err) = builder.create(path) {
            if err.kind() != std::io::ErrorKind::AlreadyExists {
                eprintln!(
                    "[hr-gcc] warning: failed to create private cache dir {}: {err}",
                    path.display()
                );
                return false;
            }
        }
    }

    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(err) => {
            eprintln!(
                "[hr-gcc] warning: failed to stat cache dir {}: {err}",
                path.display()
            );
            return false;
        }
    };
    if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != expected_uid {
        eprintln!(
            "[hr-gcc] warning: refusing untrusted runtime cache dir {}",
            path.display()
        );
        return false;
    }
    if (meta.mode() & 0o077) != 0 {
        let perms = std::fs::Permissions::from_mode(PRIVATE_CACHE_DIR_MODE);
        if let Err(err) = std::fs::set_permissions(path, perms) {
            eprintln!(
                "[hr-gcc] warning: failed to tighten permissions on {}: {err}",
                path.display()
            );
            return false;
        }
        let refreshed = match std::fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(err) => {
                eprintln!(
                    "[hr-gcc] warning: failed to re-stat cache dir {}: {err}",
                    path.display()
                );
                return false;
            }
        };
        if refreshed.uid() != expected_uid || (refreshed.mode() & 0o077) != 0 {
            return false;
        }
    }
    true
}

/// Returns a verified user-private subdirectory under `$XDG_CACHE_HOME/hr-lang/<subdir>` or
/// `$HOME/.cache/hr-lang/<subdir>`, created with mode `0o700` and owned by `geteuid()` on Unix.
pub(crate) fn user_private_cache_subdir(subdir: &str) -> Option<PathBuf> {
    let base_cache = std::env::var_os(ENV_XDG_CACHE_HOME)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os(ENV_HOME)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|home| home.join(".cache"))
        })?;

    if let Err(err) = std::fs::create_dir_all(&base_cache) {
        eprintln!(
            "[hr-gcc] warning: failed to prepare base cache dir {}: {err}",
            base_cache.display()
        );
        return None;
    }

    let app_dir = base_cache.join(RUNTIME_CACHE_APP_DIR);
    let cache_dir = app_dir.join(subdir);

    #[cfg(unix)]
    {
        let euid = current_euid();
        if !ensure_private_unix_dir(&app_dir, euid) || !ensure_private_unix_dir(&cache_dir, euid) {
            return None;
        }
    }
    #[cfg(not(unix))]
    {
        if let Err(err) = std::fs::create_dir_all(&cache_dir) {
            eprintln!(
                "[hr-gcc] warning: failed to create cache dir {}: {err}",
                cache_dir.display()
            );
            return None;
        }
    }

    Some(cache_dir)
}

/// Returns a verified user-private cache directory scoped to BOTH crate package name and version
/// (`$XDG_CACHE_HOME/hr-lang/gcc-runtime-<pkg>-<ver>`) so full `hr-lang` and minimal
/// `hr-gcc-standalone` runtime archives never collide.
pub fn user_private_runtime_cache_dir() -> Option<PathBuf> {
    let scoped = format!(
        "{RUNTIME_CACHE_SUBDIR}-{}-{}",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION")
    );
    user_private_cache_subdir(&scoped)
}

fn find_hashed_runtime_staticlib(dir: &Path) -> Option<String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            if err.kind() != std::io::ErrorKind::NotFound {
                eprintln!(
                    "[hr-gcc] warning: failed to read runtime deps dir '{}': {err}",
                    dir.display()
                );
            }
            return None;
        }
    };
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry_res in entries {
        let entry = match entry_res {
            Ok(e) => e,
            Err(err) => {
                eprintln!(
                    "[hr-gcc] warning: failed reading entry in '{}': {err}",
                    dir.display()
                );
                continue;
            }
        };
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        if !s.starts_with(RUNTIME_HASHED_PREFIX) || !s.ends_with(".a") {
            continue;
        }
        let path = entry.path();
        if !is_trusted_runtime_file(&path) {
            continue;
        }
        let mtime = match std::fs::symlink_metadata(&path).and_then(|m| m.modified()) {
            Ok(t) => t,
            Err(err) => {
                eprintln!(
                    "[hr-gcc] warning: failed reading mtime for '{}': {err}",
                    path.display()
                );
                std::time::UNIX_EPOCH
            }
        };
        if best.as_ref().is_none_or(|(prev, _)| mtime >= *prev) {
            best = Some((mtime, path));
        }
    }
    best.map(|(_, p)| p.to_string_lossy().into_owned())
}

fn search_trusted_target_root(target_root: &Path) -> Option<String> {
    for profile in ["release", "debug"] {
        let prof_dir = target_root.join(profile);
        let cand = prof_dir.join(RUNTIME_STATICLIB_NAME);
        if is_trusted_runtime_file(&cand) {
            return Some(cand.to_string_lossy().into_owned());
        }
        if let Some(hashed) = find_hashed_runtime_staticlib(&prof_dir.join("deps")) {
            return Some(hashed);
        }
    }
    None
}

fn collect_trusted_runtime_manifests(
    explicit_manifest_dir: Option<&Path>,
    exe_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let ver = env!("CARGO_PKG_VERSION");
    let versioned_dir = format!("{PKG_HR_RUNTIME}-{ver}");
    let mut raw_candidates: Vec<PathBuf> = Vec::new();

    if let Some(md) = explicit_manifest_dir {
        raw_candidates.push(md.join("runtime").join("Cargo.toml"));
        if env!("CARGO_PKG_NAME") != PKG_HR_GCC_STANDALONE {
            let sibling = normalize_parent_lexically(&md.join("..")).join(&versioned_dir);
            raw_candidates.push(sibling.join("Cargo.toml"));
            let ws_up = normalize_parent_lexically(&md.join("..").join(".."));
            if is_trusted_manifest_for_package(&ws_up.join("Cargo.toml"), "hr-lang", ver) {
                raw_candidates.push(ws_up.join("runtime").join("Cargo.toml"));
            }
        }
    }

    if let Some(ed) = exe_dir {
        raw_candidates.push(ed.join("hr-gcc-src").join("runtime").join("Cargo.toml"));
    }

    if env!("CARGO_PKG_NAME") != PKG_HR_GCC_STANDALONE {
        let cargo_home = std::env::var_os(ENV_CARGO_HOME)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                std::env::var_os(ENV_HOME)
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .map(|h| h.join(".cargo"))
            });
        if let Some(ch) = cargo_home {
            let reg_src = ch.join("registry").join("src");
            match std::fs::read_dir(&reg_src) {
                Ok(indices) => {
                    for idx_res in indices {
                        match idx_res {
                            Ok(idx) => {
                                raw_candidates
                                    .push(idx.path().join(&versioned_dir).join("Cargo.toml"));
                            }
                            Err(err) => {
                                eprintln!(
                                    "[hr-gcc] warning: failed to read cargo registry entry: {err}"
                                );
                            }
                        }
                    }
                }
                Err(err) => {
                    if err.kind() != std::io::ErrorKind::NotFound {
                        eprintln!(
                            "[hr-gcc] warning: failed to read cargo registry '{}': {err}",
                            reg_src.display()
                        );
                    }
                }
            }
        }
    }

    raw_candidates
        .into_iter()
        .filter(|p| is_trusted_runtime_manifest(p))
        .collect()
}

fn build_runtime_into_private_cache(
    rt_manifest: &Path,
    cache_dir: &Path,
    prefer_offline: bool,
) -> Option<String> {
    let out_lib = cache_dir.join("release").join(RUNTIME_STATICLIB_NAME);
    let cargo_bin =
        std::env::var_os(ENV_CARGO_BIN).unwrap_or_else(|| std::ffi::OsString::from("cargo"));
    let modes: &[bool] = if prefer_offline {
        &[true]
    } else {
        &[true, false]
    };
    for &offline in modes {
        let mut cmd = std::process::Command::new(&cargo_bin);
        cmd.args(["build", "--release"]);
        if offline {
            cmd.arg("--offline");
        }
        match cmd
            .args(["-j", "2", "--manifest-path"])
            .arg(rt_manifest)
            .arg("--target-dir")
            .arg(cache_dir)
            .status()
        {
            Ok(status) if status.success() && is_trusted_cached_runtime_archive(&out_lib) => {
                return Some(out_lib.to_string_lossy().into_owned());
            }
            Ok(_) => {}
            Err(err) => {
                eprintln!(
                    "[hr-gcc] warning: failed to invoke cargo for {}: {err}",
                    rt_manifest.display()
                );
            }
        }
    }
    None
}

/// Discovers a trusted `libhr_runtime.a` without ever reading or building from untrusted CWD:
/// 1. Explicit `HR_RUNTIME_LIB` (regular file) or `HR_RUNTIME_MANIFEST` (built into private cache).
/// 2. Trusted archives anchored to `std::env::current_exe()` (supporting both Cargo build dirs and
///    root-owned `/usr/bin` + `/usr/lib` system installs while rejecting symlinks & writable paths).
/// 3. Explicitly set `CARGO_TARGET_DIR` and `CARGO_MANIFEST_DIR` target directories (trust-checked).
/// 4. Crate+version-scoped `$XDG_CACHE_HOME/hr-lang/gcc-runtime-<pkg>-<ver>/` cache, or a verified
///    build from an owner/mode/package/version-checked runtime `Cargo.toml`.
pub fn discover_or_build_runtime_archive() -> Option<String> {
    // 1a. Explicit prebuilt archive override.
    if let Some(lib_os) = std::env::var_os(ENV_HR_RUNTIME_LIB).filter(|v| !v.is_empty()) {
        let lib_path = PathBuf::from(lib_os);
        if std::fs::metadata(&lib_path).is_ok_and(|m| m.is_file()) {
            return Some(lib_path.to_string_lossy().into_owned());
        }
    }

    let prefer_offline_env = std::env::var(ENV_CARGO_NET_OFFLINE).as_deref() == Ok("true");

    // 1b. Explicit runtime manifest override (e.g. unpacked `.crate` verification or custom build).
    if let Some(man_os) = std::env::var_os(ENV_HR_RUNTIME_MANIFEST).filter(|v| !v.is_empty()) {
        let raw_man = PathBuf::from(man_os);
        let man_path = if raw_man.is_absolute() {
            raw_man
        } else {
            let cwd = match std::env::current_dir() {
                Ok(dir) => dir,
                Err(err) => {
                    eprintln!("[hr-gcc] warning: failed to resolve current_dir: {err}");
                    return None;
                }
            };
            cwd.join(raw_man)
        };
        if is_trusted_runtime_manifest(&man_path) {
            let cache_dir = user_private_runtime_cache_dir()?;
            return build_runtime_into_private_cache(&man_path, &cache_dir, prefer_offline_env);
        }
        return None;
    }

    // 2. Paths anchored to `current_exe()` (never relative to CWD).
    let exe_dir = match std::env::current_exe() {
        Ok(exe) => exe
            .parent()
            .map(Path::to_path_buf)
            .filter(|d| d.is_absolute()),
        Err(err) => {
            eprintln!("[hr-gcc] warning: failed to resolve current_exe: {err}");
            None
        }
    };

    if let Some(ref ed) = exe_dir {
        let parent_dir = normalize_parent_lexically(&ed.join(".."));
        let direct_candidates = [
            ed.join(RUNTIME_STATICLIB_NAME),
            parent_dir.join(RUNTIME_STATICLIB_NAME),
            parent_dir.join("lib").join(RUNTIME_STATICLIB_NAME),
        ];
        for cand in &direct_candidates {
            if is_trusted_runtime_file(cand) {
                return Some(cand.to_string_lossy().into_owned());
            }
        }
        for deps_dir in [ed.clone(), ed.join("deps")] {
            if let Some(found) = find_hashed_runtime_staticlib(&deps_dir) {
                return Some(found);
            }
        }
    }

    // 3. Explicit `CARGO_TARGET_DIR` and `CARGO_MANIFEST_DIR` (only when explicitly set & absolute).
    let explicit_target_dir = std::env::var_os(ENV_CARGO_TARGET_DIR)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute());
    if let Some(ref td) = explicit_target_dir {
        if let Some(found) = search_trusted_target_root(td) {
            return Some(found);
        }
    }

    let explicit_manifest_dir = std::env::var_os(ENV_CARGO_MANIFEST_DIR)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute());
    if let Some(ref md) = explicit_manifest_dir {
        if let Some(found) = search_trusted_target_root(&md.join("target")) {
            return Some(found);
        }
        if env!("CARGO_PKG_NAME") != PKG_HR_GCC_STANDALONE {
            let ws_up = normalize_parent_lexically(&md.join("..").join(".."));
            if is_trusted_manifest_for_package(
                &ws_up.join("Cargo.toml"),
                "hr-lang",
                env!("CARGO_PKG_VERSION"),
            ) {
                if let Some(found) = search_trusted_target_root(&ws_up.join("target")) {
                    return Some(found);
                }
            }
        }
    }

    // 4. User-private `(pkg_name, pkg_version)`-scoped runtime cache and verified manifest build.
    let cache_dir = user_private_runtime_cache_dir()?;
    for profile in ["release", "debug"] {
        let cached = cache_dir.join(profile).join(RUNTIME_STATICLIB_NAME);
        if is_trusted_cached_runtime_archive(&cached) {
            return Some(cached.to_string_lossy().into_owned());
        }
    }

    let prefer_offline = prefer_offline_env
        || explicit_manifest_dir
            .as_ref()
            .is_some_and(|md| md.join("target").join(".cargo_home_mirror").exists());
    for rt_manifest in
        collect_trusted_runtime_manifests(explicit_manifest_dir.as_deref(), exe_dir.as_deref())
    {
        if let Some(built) =
            build_runtime_into_private_cache(&rt_manifest, &cache_dir, prefer_offline)
        {
            return Some(built);
        }
    }
    None
}

/// Allocates a unique file path inside the `0700` user-private M68K container staging directory.
pub(crate) fn allocate_private_m68k_stage_path(prefix: &str, ext: &str) -> Option<PathBuf> {
    let stage_dir = user_private_cache_subdir("m68k-stage")?;
    let pid = std::process::id();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    Some(stage_dir.join(format!("{prefix}_{pid}_{nonce}.{ext}")))
}

/// Returns the cached container-built `hr-gcc` executable path if present and owner/mode trusted.
pub(crate) fn trusted_mega_cached_hr_gcc_bin() -> Option<String> {
    let bin = user_private_cache_subdir("mega-gcc")?
        .join("release")
        .join("hr-gcc");
    is_trusted_cached_runtime_archive(&bin).then(|| bin.to_string_lossy().into_owned())
}
