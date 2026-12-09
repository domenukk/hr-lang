#!/usr/bin/env python3
"""Build an HR-Lang Mega Drive ROM (GCC & LLVM toolchains).

Usage: ./megadrive/build-hr-rom.sh <input.hr | hr_object.o> <output.bin>
"""

from __future__ import annotations

import os
import pathlib
import shutil
import subprocess
import sys
sys.dont_write_bytecode = True
import tempfile


def resolve_librom(rust6800_root: pathlib.Path) -> pathlib.Path:
    env_override = os.environ.get("LIBROM")
    if env_override:
        override_path = pathlib.Path(env_override)
        if override_path.is_file():
            return override_path
    candidates = [
        rust6800_root / "rom-engine/target.docker/m68k-unknown-linux-gnu/release/librom.a",
        rust6800_root / "rom-engine/target_ll/m68k-mega-drive/release/librom.a",
        rust6800_root / "rom-engine/target/m68k-mega-drive/release/librom.a",
        rust6800_root / "librom.a",
    ]
    for cand in candidates:
        if cand.is_file():
            return cand
    return candidates[-1]


def compile_hr_to_m68k_obj(
    hr_lang_root: pathlib.Path,
    input_file: pathlib.Path,
    hr_obj: pathlib.Path,
    env: dict[str, str],
) -> None:
    rel_bin = hr_lang_root / "target/release/hr-gcc"
    dbg_bin = hr_lang_root / "target/debug/hr-gcc"
    if rel_bin.is_file() and os.access(rel_bin, os.X_OK):
        cmd = [str(rel_bin), "--target", "m68k", str(input_file), "-o", str(hr_obj)]
        subprocess.run(cmd, env=env, check=True)
    elif dbg_bin.is_file() and os.access(dbg_bin, os.X_OK):
        cmd = [str(dbg_bin), "--target", "m68k", str(input_file), "-o", str(hr_obj)]
        subprocess.run(cmd, env=env, check=True)
    else:
        cmd = [
            "cargo",
            "run",
            "--manifest-path",
            str(hr_lang_root / "crates/hr-gcc/Cargo.toml"),
            "-j",
            "2",
            "-q",
            "--bin",
            "hr-gcc",
            "--",
            "--target",
            "m68k",
            str(input_file),
            "-o",
            str(hr_obj),
        ]
        subprocess.run(cmd, cwd=hr_lang_root, env=env, check=True)


def main(argv: list[str]) -> int:
    if len(argv) < 2:
        print(f"Usage: {sys.argv[0]} <input.hr | hr_object.o> <output.bin>", file=sys.stderr)
        return 1

    input_file = pathlib.Path(argv[0]).resolve()
    output_bin = pathlib.Path(argv[1]).resolve()
    script_dir = pathlib.Path(__file__).resolve().parent
    hr_lang_root = script_dir.parent

    rust6800_env = os.environ.get("RUST6800_ROOT")
    rust6800_root = (
        pathlib.Path(rust6800_env).resolve()
        if rust6800_env
        else (hr_lang_root.parent / "rust-6800").resolve()
    )

    librom = resolve_librom(rust6800_root)
    libgcc = rust6800_root / "m68k-toolchain/lib/libgcc.a"

    env = os.environ.copy()
    env["PATH"] = f"{rust6800_root / 'm68k-toolchain/bin'}:{env.get('PATH', '')}"

    m68k_as = env.get("M68K_AS", "m68k-elf-as")
    m68k_ld = env.get("M68K_LD", "m68k-elf-ld")
    m68k_objcopy = env.get("M68K_OBJCOPY", "m68k-elf-objcopy")

    with tempfile.TemporaryDirectory(prefix="hr_rom_build_") as tmp:
        build_dir = pathlib.Path(tmp)
        hr_obj = input_file
        if input_file.suffix == ".hr":
            hr_obj = build_dir / "hr_compiled.o"
            compile_hr_to_m68k_obj(hr_lang_root, input_file, hr_obj, env)

        print("=== HR-Lang Mega Drive ROM Builder (GCC Toolchain) ===")
        print(f"  HR object:  {hr_obj}")
        print(f"  Output:     {output_bin}")
        print(f"  Rust lib:   {librom}")
        print()

        if not librom.is_file():
            print(f"ERROR: librom.a not found at {librom}", file=sys.stderr)
            return 1

        entry_obj = build_dir / "entry.o"
        alloc_obj = build_dir / "alloc.o"
        mem_obj = build_dir / "mem_intrinsics.o"
        serial_obj = build_dir / "serial.o"
        rt_obj = build_dir / "hr_runtime_m68k.o"
        patch_relocs = script_dir / "patch-relocs.py"

        print(f"[1/3] Assembling entry.S & alloc.S with {m68k_as} and compiling M68K C runtime...")
        subprocess.run(
            [m68k_as, "-m68000", str(script_dir / "entry.S"), "-o", str(entry_obj)],
            env=env,
            check=True,
        )
        subprocess.run(
            [m68k_as, "-m68000", str(script_dir / "alloc.S"), "-o", str(alloc_obj)],
            env=env,
            check=True,
        )

        clang = shutil.which("clang", path=env.get("PATH")) or "clang"
        c_flags = [
            clang,
            "--target=m68k-unknown-elf",
            "-mcpu=M68000",
            "-ffreestanding",
            "-nostdlib",
            "-fno-builtin",
            "-O2",
            f"-I{script_dir}",
        ]
        for c_src, c_out in (
            (script_dir / "mem_intrinsics.c", mem_obj),
            (script_dir / "serial.c", serial_obj),
            (script_dir / "hr_runtime_m68k.c", rt_obj),
        ):
            subprocess.run([*c_flags, "-c", str(c_src), "-o", str(c_out)], env=env, check=True)
            subprocess.run([sys.executable, "-B", str(patch_relocs), str(c_out)], env=env, check=True)

        stripped_obj = build_dir / "hr_stripped.o"
        print("[2/3] Preparing HR-Lang object...")
        strip_res = subprocess.run(
            [m68k_objcopy, "--remove-section=.eh_frame", str(hr_obj), str(stripped_obj)],
            env=env,
            stderr=subprocess.DEVNULL,
            check=False,
        )
        if strip_res.returncode != 0:
            shutil.copyfile(hr_obj, stripped_obj)

        subprocess.run(
            [sys.executable, "-B", str(patch_relocs), str(stripped_obj)],
            env=env,
            check=True,
        )

        rom_elf = build_dir / "rom.elf"
        ld_cmd = [
            m68k_ld,
            "-T",
            str(script_dir / "megadrive.x"),
            "--gc-sections",
            "--allow-multiple-definition",
            str(entry_obj),
            str(stripped_obj),
            str(alloc_obj),
            str(mem_obj),
            str(serial_obj),
            str(rt_obj),
            str(librom),
        ]
        if libgcc.is_file():
            ld_cmd.append(str(libgcc))
        ld_cmd.extend(["-o", str(rom_elf)])

        print(f"[3/3] Linking with {m68k_ld}...")
        subprocess.run(ld_cmd, env=env, check=True)

        print("  Extracting flat binary...")
        output_bin.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            [m68k_objcopy, "-O", "binary", str(rom_elf), str(output_bin)],
            env=env,
            check=True,
        )

        elf_output = output_bin.with_suffix(".elf")
        shutil.copyfile(rom_elf, elf_output)

        patch_bral = script_dir / "patch-bral.py"
        if patch_bral.is_file():
            subprocess.run(
                [sys.executable, "-B", str(patch_bral), f"--elf={rom_elf}", str(output_bin)],
                env=env,
                check=True,
            )

        rom_size = output_bin.stat().st_size
        print()
        print("=== ROM built successfully ===")
        print(f"  Output: {output_bin}")
        print(f"  ELF:    {elf_output}")
        print(f"  Size:   {rom_size} bytes")

    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
