//! Shared test utilities.
//!
//! Rust does not compile files under `tests/<subdir>/` as their own test
//! binaries, so `tests/common/mod.rs` is the canonical location for helpers
//! shared across integration test files (`mod common;`).

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

/// Memoizes the one-time check/repair so it runs at most once per test process.
static HR_BINARY: OnceLock<PathBuf> = OnceLock::new();

/// Nonexistent filename passed to `hr-lang jit` for a ~2ms codegen capability probe.
const CODEGEN_PROBE_SENTINEL: &str = "__hr_codegen_probe_nonexistent__.hr";

/// Substring printed by `cmd_jit` when `hr-lang` was compiled without `--features codegen`.
const MISSING_CODEGEN_MARKER: &str = "--features codegen";

fn binary_has_codegen(bin: &Path) -> bool {
    if !bin.exists() {
        return false;
    }
    match Command::new(bin)
        .args(["jit", CODEGEN_PROBE_SENTINEL])
        .output()
    {
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            !stderr.contains(MISSING_CODEGEN_MARKER)
        }
        Err(err) => {
            eprintln!("hr_binary probe failed for {}: {err}", bin.display());
            false
        }
    }
}

/// Returns the path to the `hr-lang` binary built **with the `codegen`
/// feature**, guaranteeing the shared `target/<profile>/hr-lang` hardlink
/// points at the codegen variant.
///
/// # Why this exists
///
/// `env!("CARGO_BIN_EXE_hr-lang")` resolves to the shared path
/// `target/<profile>/hr-lang`. Cargo only guarantees the *artifact* for the
/// current feature set is built, not that this shared hardlink points at it.
/// A prior non-codegen `cargo build` or `cargo run` can repoint the link at
/// the interpreter-only binary, causing codegen CLI tests to fail spuriously.
///
/// On the hot path where the binary already has `codegen` enabled, a ~2ms
/// capability probe returns immediately without invoking `cargo` or acquiring
/// target locks. Only when the binary is missing `codegen` does this repair it
/// via a memoized `cargo build --features codegen --bin hr-lang`.
#[must_use]
pub fn hr_binary() -> PathBuf {
    HR_BINARY
        .get_or_init(|| {
            let bin = PathBuf::from(env!("CARGO_BIN_EXE_hr-lang"));
            if binary_has_codegen(&bin) {
                return bin;
            }

            let cargo = env!("CARGO");
            let manifest_dir = env!("CARGO_MANIFEST_DIR");
            let use_offline = std::env::var("CARGO_NET_OFFLINE").as_deref() == Ok("true")
                || Path::new(manifest_dir)
                    .join("target/.cargo_home_mirror")
                    .exists();
            let is_release = bin
                .parent()
                .and_then(Path::file_name)
                .and_then(|n| n.to_str())
                == Some("release");

            let mut cmd = Command::new(cargo);
            cmd.arg("build");
            if use_offline {
                cmd.arg("--offline");
            }
            if is_release {
                cmd.arg("--release");
            }
            let output = cmd
                .args(["-j", "2", "--features", "codegen", "--bin", "hr-lang"])
                .current_dir(manifest_dir)
                .output()
                .expect("failed to spawn `cargo build --features codegen --bin hr-lang`");

            assert!(
                output.status.success(),
                "`cargo build --features codegen --bin hr-lang` failed with {}\nstderr:\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr),
            );
            assert!(
                binary_has_codegen(&bin),
                "rebuilt hr-lang at {} still lacks `--features codegen`",
                bin.display()
            );

            bin
        })
        .clone()
}
