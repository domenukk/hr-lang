#!/usr/bin/env python3
"""HRMS profiling pipeline: benchmarks, perf recording, and flamegraph generation."""

from __future__ import annotations

import os
import pathlib
import shutil
import signal
import subprocess
import sys
import time

sys.dont_write_bytecode = True

RED = "\033[0;31m"
GREEN = "\033[0;32m"
YELLOW = "\033[1;33m"
CYAN = "\033[0;36m"
NC = "\033[0m"


def info(msg: str) -> None:
    print(f"{CYAN}[INFO]{NC}  {msg}")


def ok(msg: str) -> None:
    print(f"{GREEN}[OK]{NC}    {msg}")


def warn(msg: str) -> None:
    print(f"{YELLOW}[WARN]{NC}  {msg}")


def err(msg: str) -> None:
    print(f"{RED}[ERR]{NC}   {msg}", file=sys.stderr)


def stop_process(proc: subprocess.Popen[bytes] | None) -> None:
    if proc is None or proc.poll() is not None:
        return
    info(f"Stopping server (PID {proc.pid})...")
    try:
        proc.send_signal(signal.SIGTERM)
        proc.wait(timeout=5)
    except (OSError, subprocess.TimeoutExpired):
        proc.kill()
        proc.wait()


def detect_perf_events() -> list[str]:
    res = subprocess.run(
        ["perf", "stat", "--", "true"],
        capture_output=True,
        text=True,
        check=False,
    )
    combined = (res.stdout or "") + (res.stderr or "")
    if "not supported" in combined:
        warn("Hardware perf counters not available, using software counters")
        return ["-e", "cpu-clock"]
    return []


def generate_flamegraph(profile_dir: pathlib.Path, threads: str, requests: str) -> None:
    info("Generating flamegraph SVG...")
    if not shutil.which("flamegraph"):
        warn("flamegraph not found. Install: cargo install flamegraph")
        return

    perf_data = profile_dir / "perf.data"
    svg_out = profile_dir / "flamegraph.svg"
    if shutil.which("inferno-collapse-perf") and shutil.which("inferno-flamegraph"):
        p_script = subprocess.run(
            ["perf", "script", "-i", str(perf_data)],
            capture_output=True,
            check=False,
        )
        p_collapse = subprocess.run(
            ["inferno-collapse-perf"],
            input=p_script.stdout,
            capture_output=True,
            check=False,
        )
        p_fg = subprocess.run(
            [
                "inferno-flamegraph",
                "--title",
                "HRMS Web Server Profile",
                "--subtitle",
                f"{threads}T x {requests}R",
                "--width",
                "1800",
            ],
            input=p_collapse.stdout,
            capture_output=True,
            check=False,
        )
        if p_fg.returncode == 0 and p_fg.stdout:
            svg_out.write_bytes(p_fg.stdout)

    if not svg_out.is_file() or svg_out.stat().st_size == 0:
        warn("inferno pipeline unavailable or empty, trying flamegraph directly...")
        subprocess.run(
            ["flamegraph", "-o", str(svg_out), "--perfdata", str(perf_data)],
            stderr=subprocess.DEVNULL,
            check=False,
        )

    if svg_out.is_file() and svg_out.stat().st_size > 0:
        ok(f"Flamegraph -> {svg_out}")
    else:
        warn("Flamegraph generation produced empty file")


def main(argv: list[str]) -> int:
    port = argv[0] if len(argv) > 0 else "3000"
    _duration = argv[1] if len(argv) > 1 else "10"
    requests = argv[2] if len(argv) > 2 else "5000"
    threads = argv[3] if len(argv) > 3 else "4"

    repo_root = pathlib.Path(__file__).resolve().parent.parent.parent
    profile_dir = repo_root / "projects/hrms/profile-results"
    hrms_bin = repo_root / "target/profiling/hrms"
    loadtest_bin = repo_root / "target/profiling/hrms-loadtest"

    info("Building HRMS with profiling profile (opt + debuginfo)...")
    build_res = subprocess.run(
        ["cargo", "build", "-p", "hrms", "--profile", "profiling", "-j", "4"],
        cwd=repo_root,
        capture_output=True,
        text=True,
        check=False,
    )
    tail_lines = ((build_res.stdout or "") + (build_res.stderr or "")).splitlines()[-5:]
    for line in tail_lines:
        print(line)
    if build_res.returncode != 0:
        return build_res.returncode

    if not hrms_bin.is_file():
        err(f"Binary not found at {hrms_bin}")
        return 1
    if not loadtest_bin.is_file():
        err(f"Load test binary not found at {loadtest_bin}")
        return 1

    ok("Binaries built")
    profile_dir.mkdir(parents=True, exist_ok=True)
    info(f"Results will be written to {profile_dir}/")

    info("Running in-process benchmarks...")
    bench_res = subprocess.run(
        ["cargo", "bench", "-p", "hrms"],
        cwd=repo_root,
        capture_output=True,
        text=True,
        check=False,
    )
    bench_text = (bench_res.stdout or "") + (bench_res.stderr or "")
    print(bench_text, end="")
    (profile_dir / "bench-results.txt").write_text(bench_text, encoding="utf-8")

    info(f"Starting server on port {port} with perf record...")
    perf_events = detect_perf_events()
    perf_data = profile_dir / "perf.data"
    perf_cmd = [
        "perf",
        "record",
        *perf_events,
        "-g",
        "--call-graph",
        "dwarf",
        "-F",
        "997",
        "-o",
        str(perf_data),
        "--",
        str(hrms_bin),
        "serve",
        "--port",
        port,
    ]
    server_proc: subprocess.Popen[bytes] | None = None
    try:
        server_proc = subprocess.Popen(perf_cmd, cwd=repo_root)
        info(f"Server PID: {server_proc.pid}")
        time.sleep(2)
        if server_proc.poll() is not None:
            err("Server failed to start!")
            return 1
        ok("Server is running")

        info(f"Driving load: {threads} threads x {requests} requests...")
        lt_res = subprocess.run(
            [
                str(loadtest_bin),
                "--port",
                port,
                "--threads",
                threads,
                "--requests",
                requests,
                "--seed-employees",
                "200",
            ],
            cwd=repo_root,
            capture_output=True,
            text=True,
            check=False,
        )
        lt_text = (lt_res.stdout or "") + (lt_res.stderr or "")
        print(lt_text, end="")
        (profile_dir / "loadtest-results.txt").write_text(lt_text, encoding="utf-8")
    finally:
        stop_process(server_proc)
    ok("Server stopped")

    info("Generating perf report...")
    rep_res = subprocess.run(
        ["perf", "report", "-i", str(perf_data), "--stdio", "--no-children"],
        capture_output=True,
        text=True,
        check=False,
    )
    rep_lines = "\n".join((rep_res.stdout or "").splitlines()[:100]) + "\n"
    (profile_dir / "perf-report.txt").write_text(rep_lines, encoding="utf-8")
    ok(f"perf report -> {profile_dir / 'perf-report.txt'}")

    generate_flamegraph(profile_dir, threads, requests)

    print("\n═══════════════════════════════════════════════════")
    print("📊 Profiling Complete")
    print("═══════════════════════════════════════════════════")
    print(f"  Results directory: {profile_dir}/")
    for entry in sorted(profile_dir.iterdir()):
        if entry.is_file():
            print(f"    {entry.name:<24} {entry.stat().st_size} bytes")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
