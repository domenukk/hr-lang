#!/usr/bin/env python3
"""Build and run HR-Lang Mega Drive ROMs in MAME for serial output validation.

Usage: ./megadrive/test-megadrive-roms.sh [--verbose] [--backend gcc|llvm] [test_name...]
"""

from __future__ import annotations

import os
import pathlib
import subprocess
import sys
sys.dont_write_bytecode = True

RED = "\033[0;31m"
GREEN = "\033[0;32m"
YELLOW = "\033[0;33m"
NC = "\033[0m"


def parse_args(argv: list[str], default_backend: str) -> tuple[bool, str, list[str]]:
    verbose = False
    backend = default_backend
    selected: list[str] = []
    idx = 0
    while idx < len(argv):
        arg = argv[idx]
        if arg in ("--verbose", "-v"):
            verbose = True
            idx += 1
        elif arg == "--backend" and idx + 1 < len(argv):
            backend = argv[idx + 1]
            idx += 2
        else:
            selected.append(arg)
            idx += 1
    return verbose, backend, selected


def indent_block(text: str) -> str:
    return "\n".join(f"    {line}" for line in text.splitlines())


def run_single_test(
    test_file: pathlib.Path,
    hr_lang_root: pathlib.Path,
    rust6800_root: pathlib.Path,
    build_script: pathlib.Path,
    backend: str,
    mame_timeout: str,
    verbose: bool,
    env: dict[str, str],
) -> str:
    test_name = test_file.stem
    obj_file = pathlib.Path(f"/tmp/hr_test_{test_name}.o")
    bin_file = pathlib.Path(f"/tmp/hr_test_{test_name}.bin")
    elf_file = pathlib.Path(f"/tmp/hr_test_{test_name}.elf")

    sys.stdout.write(f"  {test_name:<30} ")
    sys.stdout.flush()

    try:
        comp = subprocess.run(
            [
                str(hr_lang_root / "target/debug/hr-megadrive"),
                "--backend",
                backend,
                str(test_file),
                "-o",
                str(obj_file),
            ],
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )
        if comp.returncode != 0:
            print(f"{RED}COMPILE FAIL{NC}")
            if verbose:
                print(indent_block((comp.stdout or "") + (comp.stderr or "")))
            return "fail"

        link_env = env.copy()
        link = subprocess.run(
            [sys.executable, "-B", str(build_script), str(obj_file), str(bin_file)],
            capture_output=True,
            text=True,
            env=link_env,
            check=False,
        )
        if link.returncode != 0:
            print(f"{RED}LINK FAIL{NC}")
            if verbose:
                print(indent_block((link.stdout or "") + (link.stderr or "")))
            return "fail"

        run_res = subprocess.run(
            ["bash", "tools/run-rom.sh", str(bin_file), mame_timeout],
            cwd=rust6800_root,
            capture_output=True,
            env=env,
            check=False,
        )
        raw_out = (run_res.stdout or b"") + (run_res.stderr or b"")
        filtered_lines = [
            line
            for line in raw_out.decode("utf-8", errors="replace").splitlines()
            if not line.startswith("[LUA") and not line.startswith("  0xff")
        ]
        serial_out = "\n".join(filtered_lines)

        if f"PASSED: {test_name}" in serial_out:
            print(f"{GREEN}PASS{NC}")
            return "pass"
        if "FAIL" in serial_out:
            print(f"{RED}FAIL{NC}")
            if verbose and serial_out:
                print(indent_block(serial_out))
            return "fail"
        if "EXCEPTION" in serial_out:
            print(f"{RED}CRASH{NC}")
            if verbose and serial_out:
                print(indent_block(serial_out))
            return "fail"

        print(f"{YELLOW}UNKNOWN (no PASSED marker){NC}")
        if verbose and serial_out:
            print(indent_block(serial_out))
        return "skip"
    finally:
        for artifact in (obj_file, bin_file, elf_file):
            artifact.unlink(missing_ok=True)


def main(argv: list[str]) -> int:
    script_dir = pathlib.Path(__file__).resolve().parent
    hr_lang_root = script_dir.parent
    rust6800_env = os.environ.get("RUST6800_ROOT")
    rust6800_root = (
        pathlib.Path(rust6800_env).resolve()
        if rust6800_env
        else (hr_lang_root.parent / "rust-6800").resolve()
    )
    tests_dir = script_dir / "tests"
    build_script = script_dir / "build_hr_rom.py"
    mame_timeout = os.environ.get("MAME_TIMEOUT", "30")
    default_backend = os.environ.get("HR_MEGADRIVE_BACKEND", "gcc")

    verbose, backend, selected_tests = parse_args(argv, default_backend)

    env = os.environ.copy()
    env["PATH"] = f"{rust6800_root / 'm68k-toolchain/bin'}:{env.get('PATH', '')}"
    env.setdefault("SDL_VIDEODRIVER", "dummy")
    env.setdefault("SDL_AUDIODRIVER", "dummy")

    if backend == "gcc":
        build_cmd = [
            "cargo",
            "build",
            "--offline",
            "-q",
            "-j",
            "2",
            "--bin",
            "hr-gcc",
            "--bin",
            "hr-megadrive",
        ]
    else:
        build_cmd = [
            "cargo",
            "build",
            "--offline",
            "-q",
            "-j",
            "2",
            "--bin",
            "hr-megadrive",
            "--features",
            "codegen",
        ]
    subprocess.run(build_cmd, cwd=hr_lang_root, env=env, check=True)

    print("═══════════════════════════════════════════════════")
    print(f"  HR-Lang Mega Drive ROM Test Suite (backend={backend})")
    print("═══════════════════════════════════════════════════")
    print()

    passed = 0
    failed = 0
    skipped = 0
    test_files: list[pathlib.Path] = []

    if selected_tests:
        for name in selected_tests:
            candidate = tests_dir / f"{name}.hr"
            if candidate.is_file():
                test_files.append(candidate)
            else:
                print(f"{RED}Error: Test '{name}' not found at {candidate}{NC}")
                failed += 1
    else:
        for candidate in sorted(tests_dir.glob("*.hr")):
            content = candidate.read_text(encoding="utf-8", errors="replace")
            if "PASSED:" in content:
                test_files.append(candidate)

    print(f"Running {len(test_files)} test(s)...")
    print()

    for test_file in test_files:
        outcome = run_single_test(
            test_file,
            hr_lang_root,
            rust6800_root,
            build_script,
            backend,
            mame_timeout,
            verbose,
            env,
        )
        if outcome == "pass":
            passed += 1
        elif outcome == "fail":
            failed += 1
        else:
            skipped += 1

    print()
    print("═══════════════════════════════════════════════════")
    print(
        f"  Results: {GREEN}{passed} passed{NC}, {RED}{failed} failed{NC}, "
        f"{YELLOW}{skipped} unknown{NC}"
    )
    print("═══════════════════════════════════════════════════")

    return 1 if (failed > 0 or skipped > 0) else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
