//! Workspace-wide lint and static verification gate for HR-Lang.

use std::{path::PathBuf, process::Command};

#[test]
fn test_workspace_cargo_clippy_zero_warnings() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let output = Command::new("cargo")
        .args([
            "clippy",
            "-j",
            "2",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ])
        .current_dir(&root)
        .env_remove("RUSTFLAGS")
        .output()
        .expect("failed to execute cargo clippy");
    assert!(
        output.status.success(),
        "cargo clippy --workspace --all-targets -- -D warnings failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
