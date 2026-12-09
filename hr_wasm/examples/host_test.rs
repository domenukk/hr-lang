//! Host-side test that compiles a wasm binary using hr_wasm's translate module.
//! Runs on the host (x86_64-unknown-linux-gnu) to verify the translator works.

use hr_wasm::translate::{compile_wasm, HostFunc, ImportModule};
use wasmparser::ValType;

fn p1(name: &'static str, addr: u64, params: &[ValType], results: &[ValType]) -> HostFunc {
    HostFunc {
        module: ImportModule::WasiPreview1,
        name,
        addr,
        params: params.to_vec(),
        results: results.to_vec(),
    }
}

// Stubs for platform symbols normally provided by the kernel.
#[no_mangle]
extern "C" fn hr_platform_debug(_ptr: *const u8, _len: usize) {}
#[no_mangle]
extern "C" fn hr_platform_debug_num(_val: u64) {}
#[no_mangle]
extern "C" fn hr_platform_heap_used() -> usize {
    0
}
#[no_mangle]
extern "C" fn hr_platform_serial_write(_ptr: *const u8, _len: usize) {}
fn main() {
    // Read the test wasm file
    let wasm_bytes = std::fs::read("../test_wasm/target/wasm32-wasip1/release/hello.wasm")
        .expect("Failed to read wasm file - build test_wasm first");

    println!("Loaded wasm binary: {} bytes", wasm_bytes.len());
    println!(
        "Magic: {:02x} {:02x} {:02x} {:02x}",
        wasm_bytes[0], wasm_bytes[1], wasm_bytes[2], wasm_bytes[3]
    );

    // Create dummy host functions (we won't actually execute, just compile)
    use ValType::{I32, I64};
    let host_funcs = vec![
        p1("args_get", 0x1000, &[I32, I32], &[I32]),
        p1("args_sizes_get", 0x1100, &[I32, I32], &[I32]),
        p1("environ_get", 0x1200, &[I32, I32], &[I32]),
        p1("environ_sizes_get", 0x1300, &[I32, I32], &[I32]),
        p1("clock_time_get", 0x1400, &[I32, I64, I32], &[I32]),
        p1("fd_close", 0x1500, &[I32], &[I32]),
        p1("fd_fdstat_get", 0x1600, &[I32, I32], &[I32]),
        p1("fd_prestat_get", 0x1700, &[I32, I32], &[I32]),
        p1("fd_prestat_dir_name", 0x1800, &[I32, I32, I32], &[I32]),
        p1("fd_read", 0x1900, &[I32, I32, I32, I32], &[I32]),
        p1("fd_seek", 0x1A00, &[I32, I64, I32, I32], &[I32]),
        p1("fd_write", 0x1B00, &[I32, I32, I32, I32], &[I32]),
        p1(
            "path_open",
            0x1C00,
            &[I32, I32, I32, I32, I32, I64, I64, I32, I32],
            &[I32],
        ),
        p1("proc_exit", 0x1D00, &[I32], &[]),
        p1("random_get", 0x1E00, &[I32, I32], &[I32]),
    ];

    let base_addr = 0x10_0000;
    let memory_base = 0x20_0000;

    println!("Compiling wasm to native x86_64...");
    match compile_wasm(&wasm_bytes, &host_funcs, base_addr, memory_base) {
        Ok(module) => {
            println!("✓ Compilation successful!");
            println!("  Code size: {} bytes", module.code.len());
            println!("  Entry offset: 0x{:x}", module.entry_offset);
            println!(
                "  Memory min: {} bytes ({} pages)",
                module.memory_min_bytes,
                module.memory_min_bytes / 65536
            );
        }
        Err(e) => {
            println!("✗ Compilation failed: {}", e);
            std::process::exit(1);
        }
    }
}
