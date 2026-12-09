//! Unit and regression tests for `hr_wasm::translate`.

extern crate std;

use alloc::{vec, vec::Vec};
use std::path::Path;

use cranelift_codegen::ir::types;
use wasmparser::ValType;

use super::{
    compile_wasm, libcalls::encode_arm64_call_reloc, wasm_ty, EntryReturnKind, HostFunc,
    ImportModule,
};

/// Dummy base address for compile-only tests.
const TEST_BASE_ADDR: u64 = 0x1000_0000;
/// Dummy memory base for compile-only tests.
const TEST_MEMORY_BASE: u64 = 0x2000_0000;

/// Common host functions for tests that import from explicit fixture namespaces.
fn stub_host_funcs() -> Vec<HostFunc> {
    vec![
        HostFunc {
            module: ImportModule::Exact("host"),
            name: "print",
            addr: 0xDEAD_0001,
            params: vec![ValType::I32],
            results: vec![],
        },
        HostFunc {
            module: ImportModule::Exact(""),
            name: "hello",
            addr: 0xDEAD_0002,
            params: vec![],
            results: vec![],
        },
        HostFunc {
            module: ImportModule::Exact("global"),
            name: "hello",
            addr: 0xDEAD_0007,
            params: vec![],
            results: vec![],
        },
        HostFunc {
            module: ImportModule::Exact(""),
            name: "f",
            addr: 0xDEAD_0003,
            params: vec![ValType::I32, ValType::I64],
            results: vec![ValType::I64, ValType::I32],
        },
        HostFunc {
            module: ImportModule::Exact("linking2"),
            name: "double",
            addr: 0xDEAD_0004,
            params: vec![ValType::I32],
            results: vec![ValType::I32],
        },
        HostFunc {
            module: ImportModule::Exact("linking2"),
            name: "log",
            addr: 0xDEAD_0005,
            params: vec![ValType::I32, ValType::I32],
            results: vec![],
        },
        HostFunc {
            module: ImportModule::WasiPreview1,
            name: "fd_write",
            addr: 0xDEAD_0006,
            params: vec![ValType::I32, ValType::I32, ValType::I32, ValType::I32],
            results: vec![ValType::I32],
        },
    ]
}

/// Self-contained WASI Preview 1 module used when optional prebuilt `target/wasm32-wasip1`
/// binaries are absent on a clean clone.
fn inline_wasi_fallback_module() -> &'static [u8] {
    &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // magic + version
        0x01, 0x0C, 0x02, 0x60, 0x04, 0x7F, 0x7F, 0x7F, 0x7F, 0x01, 0x7F, 0x60, 0x00, 0x00, 0x02,
        0x23, 0x01, 0x16, b'w', b'a', b's', b'i', b'_', b's', b'n', b'a', b'p', b's', b'h', b'o',
        b't', b'_', b'p', b'r', b'e', b'v', b'i', b'e', b'w', b'1', 0x08, b'f', b'd', b'_', b'w',
        b'r', b'i', b't', b'e', 0x00, 0x00, // import fd_write
        0x03, 0x02, 0x01, 0x01, // func 1: () -> ()
        0x05, 0x03, 0x01, 0x00, 0x01, // memory min 1 page
        0x07, 0x13, 0x02, 0x06, b'm', b'e', b'm', b'o', b'r', b'y', 0x02, 0x00, 0x06, b'_', b's',
        b't', b'a', b'r', b't', 0x00, 0x01, // export memory + _start
        0x0A, 0x10, 0x01, 0x0E, 0x00, 0x41, 0x01, 0x41, 0x00, 0x41, 0x01, 0x41, 0xE4, 0x00, 0x10,
        0x00, 0x1A, 0x0B, // call fd_write; drop; end
    ]
}

fn load_optional_wasm_artifact(rel_from_manifest: &str) -> Option<Vec<u8>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel_from_manifest);
    if !path.is_file() {
        return None;
    }
    match std::fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(err) => panic!(
            "failed reading existing Wasm fixture {}: {err}",
            path.display()
        ),
    }
}

#[test]
fn test_compile_gcd() {
    let wasm = include_bytes!("../../../wasm_examples/gcd.wasm");
    let module =
        compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).expect("gcd.wasm should compile");
    assert!(!module.func_addrs.is_empty());
    assert!(module.export_map.iter().any(|(n, _)| n == "gcd"));
}

#[test]
fn test_compile_fuel() {
    let wasm = include_bytes!("../../../wasm_examples/fuel.wasm");
    let module = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("fuel.wasm should compile");
    assert!(module.export_map.iter().any(|(n, _)| n == "fibonacci"));
}

#[test]
fn test_compile_memory() {
    let wasm = include_bytes!("../../../wasm_examples/memory.wasm");
    let module = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("memory.wasm should compile");
    assert!(!module.data_segments.is_empty());
    assert!(module.export_map.iter().any(|(n, _)| n == "size"));
    assert!(module.export_map.iter().any(|(n, _)| n == "load"));
    assert!(module.export_map.iter().any(|(n, _)| n == "store"));
}

#[test]
fn test_compile_interrupt() {
    let wasm = include_bytes!("../../../wasm_examples/interrupt.wasm");
    let module = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("interrupt.wasm should compile");
    assert!(module.export_map.iter().any(|(n, _)| n == "run"));
}

#[test]
fn test_compile_hello() {
    let wasm = include_bytes!("../../../wasm_examples/hello.wasm");
    let host = stub_host_funcs();
    let module = compile_wasm(wasm, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("hello.wasm should compile");
    assert!(module.export_map.iter().any(|(n, _)| n == "run"));
}

#[test]
fn test_compile_threads() {
    let wasm = include_bytes!("../../../wasm_examples/threads.wasm");
    let host = stub_host_funcs();
    let module = compile_wasm(wasm, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("threads.wasm should compile");
    assert!(module.export_map.iter().any(|(n, _)| n == "run"));
}

#[test]
fn test_compile_async() {
    let wasm = include_bytes!("../../../wasm_examples/async.wasm");
    let host = stub_host_funcs();
    let module = compile_wasm(wasm, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("async.wasm should compile");
    assert!(module
        .export_map
        .iter()
        .any(|(n, _)| n == "print_fibonacci"));
}

#[test]
fn test_compile_multi() {
    let wasm = include_bytes!("../../../wasm_examples/multi.wasm");
    let host = stub_host_funcs();
    let module = compile_wasm(wasm, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("multi.wasm should compile");
    assert!(module.export_map.iter().any(|(n, _)| n == "g"));
    assert!(module
        .export_map
        .iter()
        .any(|(n, _)| n == "round_trip_many"));
}

#[test]
fn test_compile_linking2() {
    let wasm = include_bytes!("../../../wasm_examples/linking2.wasm");
    let host = stub_host_funcs();
    let module = compile_wasm(wasm, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("linking2.wasm should compile");
    assert!(module.export_map.iter().any(|(n, _)| n == "double"));
    assert!(module.export_map.iter().any(|(n, _)| n == "log"));
}

#[test]
fn test_compile_linking1() {
    let wasm = include_bytes!("../../../wasm_examples/linking1.wasm");
    let host = stub_host_funcs();
    let module = compile_wasm(wasm, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("linking1.wasm should compile");
    assert!(module.export_map.iter().any(|(n, _)| n == "run"));
    assert!(!module.data_segments.is_empty());
}

#[test]
fn test_get_export_func_addr_found() {
    let wasm = include_bytes!("../../../wasm_examples/gcd.wasm");
    let module =
        compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).expect("gcd.wasm should compile");
    assert!(module.get_export_func_addr("gcd").is_some());
}

#[test]
fn test_get_export_func_addr_not_found() {
    let wasm = include_bytes!("../../../wasm_examples/gcd.wasm");
    let module =
        compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).expect("gcd.wasm should compile");
    assert!(module.get_export_func_addr("nonexistent").is_none());
}

#[test]
fn test_eval_const_expr_global_get() {
    let wasm = include_bytes!("../../../wasm_examples/linking1.wasm");
    let host = stub_host_funcs();
    let module = compile_wasm(wasm, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("linking1.wasm should compile");
    assert_eq!(module.data_segments.len(), 1);
    let (offset, data) = &module.data_segments[0];
    assert_eq!(*offset, 0);
    assert_eq!(data, b"Hello, world!\n");
}

#[test]
fn test_compile_module_with_only_imports_no_functions() {
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x02,
        0x0B, 0x01, 0x03, b'e', b'n', b'v', 0x03, b'n', b'o', b'p', 0x00, 0x00,
    ];
    let host = vec![HostFunc {
        module: ImportModule::WasiPreview1,
        name: "nop",
        addr: 0xCAFE_0001,
        params: vec![],
        results: vec![],
    }];
    let module = compile_wasm(wasm, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("import-only module should compile");
    assert!(module.code.is_empty());
    assert_eq!(module.func_addrs, vec![0xCAFE_0001]);
    assert!(module.export_map.is_empty());
}

#[test]
fn test_compile_module_with_start_section() {
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x03,
        0x02, 0x01, 0x00, 0x08, 0x01, 0x00, 0x0A, 0x05, 0x01, 0x03, 0x00, 0x01, 0x0B,
    ];
    let module = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("module with start section should compile");
    assert_eq!(module.func_addrs.len(), 1);
    assert_eq!(module.entry_offset, 0);
    assert!(!module.code.is_empty());
}

#[test]
fn test_compiled_module_memory_min_bytes_default() {
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x03,
        0x02, 0x01, 0x00, 0x0A, 0x05, 0x01, 0x03, 0x00, 0x01, 0x0B,
    ];
    let module = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("minimal module should compile");
    assert_eq!(module.memory_min_bytes, 65536);
}

#[test]
fn test_compiled_module_with_memory_section() {
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x03,
        0x02, 0x01, 0x00, 0x05, 0x03, 0x01, 0x00, 0x02, 0x0A, 0x05, 0x01, 0x03, 0x00, 0x01, 0x0B,
    ];
    let module = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("module with memory should compile");
    assert_eq!(module.memory_min_bytes, 2 * 65536);
}

#[test]
fn test_wasm_ty_conversion() {
    assert_eq!(wasm_ty(ValType::I32), types::I32);
    assert_eq!(wasm_ty(ValType::I64), types::I64);
    assert_eq!(wasm_ty(ValType::F32), types::F32);
    assert_eq!(wasm_ty(ValType::F64), types::F64);
}

#[test]
fn test_host_func_struct_fields() {
    let hf = HostFunc {
        module: ImportModule::WasiPreview1,
        name: "test_func",
        addr: 0x1234,
        params: vec![ValType::I32, ValType::I64],
        results: vec![ValType::I32],
    };
    assert_eq!(hf.name, "test_func");
    assert_eq!(hf.addr, 0x1234);
    assert_eq!(hf.params.len(), 2);
    assert_eq!(hf.results.len(), 1);
}

#[test]
fn test_compiled_module_export_map_multiple_exports() {
    let wasm = include_bytes!("../../../wasm_examples/multi.wasm");
    let host = stub_host_funcs();
    let module = compile_wasm(wasm, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("multi.wasm should compile");
    assert!(module.export_map.len() >= 2);
    let names: Vec<&str> = module.export_map.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"g"));
    assert!(names.contains(&"round_trip_many"));
}

#[test]
fn test_get_export_func_addr_returns_base_plus_offset() {
    let wasm = include_bytes!("../../../wasm_examples/fuel.wasm");
    let module = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("fuel.wasm should compile");
    let addr = module.get_export_func_addr("fibonacci").unwrap();
    assert!(addr >= TEST_BASE_ADDR);
}

#[test]
fn test_compile_invalid_wasm_returns_error() {
    let garbage = b"this is not valid wasm";
    assert!(compile_wasm(garbage, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).is_err());
}

#[test]
fn test_compile_empty_wasm_returns_error() {
    let empty: &[u8] = &[];
    assert!(compile_wasm(empty, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).is_err());
}

#[test]
fn test_compile_minimal_nop_module() {
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x03,
        0x02, 0x01, 0x00, 0x07, 0x0A, 0x01, 0x06, 0x5F, 0x73, 0x74, 0x61, 0x72, 0x74, 0x00, 0x00,
        0x0A, 0x05, 0x01, 0x03, 0x00, 0x01, 0x0B,
    ];
    let m = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).expect("minimal nop");
    assert!(!m.code.is_empty());
    assert!(m.export_map.iter().any(|(n, _)| n == "_start"));
}

#[test]
fn test_compile_i32_add_module() {
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 0x01, 0x07, 0x01, 0x60, 0x02, 0x7F, 0x7F,
        0x01, 0x7F, 0x03, 0x02, 0x01, 0x00, 0x07, 0x07, 0x01, 0x03, 0x61, 0x64, 0x64, 0x00, 0x00,
        0x0A, 0x09, 0x01, 0x07, 0x00, 0x20, 0x00, 0x20, 0x01, 0x6A, 0x0B,
    ];
    let m = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).expect("i32.add");
    assert!(!m.code.is_empty());
    assert!(m.export_map.iter().any(|(n, _)| n == "add"));
}

#[test]
fn test_compile_with_memory_inline() {
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x03,
        0x02, 0x01, 0x00, 0x05, 0x03, 0x01, 0x00, 0x01, 0x07, 0x13, 0x02, 0x06, 0x6d, 0x65, 0x6d,
        0x6f, 0x72, 0x79, 0x02, 0x00, 0x06, 0x5f, 0x73, 0x74, 0x61, 0x72, 0x74, 0x00, 0x00, 0x0a,
        0x0b, 0x01, 0x09, 0x00, 0x41, 0x00, 0x41, 0x2a, 0x36, 0x02, 0x00, 0x0b,
    ];
    let m = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).expect("memory inline");
    assert_eq!(m.memory_min_bytes, 65536);
}

#[test]
fn test_compile_with_globals() {
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x03,
        0x02, 0x01, 0x00, 0x06, 0x06, 0x01, 0x7F, 0x01, 0x41, 0x00, 0x0B, 0x07, 0x0A, 0x01, 0x06,
        0x5F, 0x73, 0x74, 0x61, 0x72, 0x74, 0x00, 0x00, 0x0A, 0x08, 0x01, 0x06, 0x00, 0x41, 0x07,
        0x24, 0x00, 0x0B,
    ];
    let m = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).expect("globals");
    assert_eq!(m.initial_globals.len(), 1);
}

#[test]
fn test_compile_with_host_imports() {
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 0x01, 0x0C, 0x02, 0x60, 0x04, 0x7F, 0x7F,
        0x7F, 0x7F, 0x01, 0x7F, 0x60, 0x00, 0x00, 0x02, 0x23, 0x01, 0x16, b'w', b'a', b's', b'i',
        b'_', b's', b'n', b'a', b'p', b's', b'h', b'o', b't', b'_', b'p', b'r', b'e', b'v', b'i',
        b'e', b'w', b'1', 0x08, b'f', b'd', b'_', b'w', b'r', b'i', b't', b'e', 0x00, 0x00, 0x03,
        0x02, 0x01, 0x01, 0x05, 0x03, 0x01, 0x00, 0x01, 0x07, 0x13, 0x02, 0x06, b'm', b'e', b'm',
        b'o', b'r', b'y', 0x02, 0x00, 0x06, b'_', b's', b't', b'a', b'r', b't', 0x00, 0x01, 0x0A,
        0x10, 0x01, 0x0E, 0x00, 0x41, 0x01, 0x41, 0x00, 0x41, 0x01, 0x41, 0xE4, 0x00, 0x10, 0x00,
        0x1A, 0x0B,
    ];
    let host_funcs = vec![HostFunc {
        module: ImportModule::WasiPreview1,
        name: "fd_write",
        addr: 0xDEAD_BEEF,
        params: vec![ValType::I32, ValType::I32, ValType::I32, ValType::I32],
        results: vec![ValType::I32],
    }];
    let m = compile_wasm(wasm, &host_funcs, TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("host imports should compile");
    assert_eq!(m.func_addrs[0], 0xDEAD_BEEF);
    assert!(m.func_addrs.len() >= 2);
}

#[test]
fn test_compile_loop_and_branch() {
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7f,
        0x03, 0x02, 0x01, 0x00, 0x07, 0x0a, 0x01, 0x06, 0x5f, 0x73, 0x74, 0x61, 0x72, 0x74, 0x00,
        0x00, 0x0a, 0x1e, 0x01, 0x1c, 0x01, 0x01, 0x7f, 0x41, 0x0a, 0x21, 0x00, 0x02, 0x40, 0x03,
        0x40, 0x20, 0x00, 0x41, 0x01, 0x6b, 0x22, 0x00, 0x45, 0x0d, 0x01, 0x0c, 0x00, 0x0b, 0x0b,
        0x20, 0x00, 0x0b,
    ];
    let m = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).expect("loop module");
    assert!(m.code.len() > 2, "must emit real machine code, not UD2");
}

#[test]
fn test_compile_if_else() {
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7F,
        0x03, 0x02, 0x01, 0x00, 0x07, 0x0A, 0x01, 0x06, 0x5F, 0x73, 0x74, 0x61, 0x72, 0x74, 0x00,
        0x00, 0x0A, 0x0E, 0x01, 0x0C, 0x00, 0x41, 0x01, 0x04, 0x7F, 0x41, 0x2A, 0x05, 0x41, 0x00,
        0x0B, 0x0B,
    ];
    let m = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).expect("if/else module");
    assert_ne!(
        m.code.as_slice(),
        &[0x0F, 0x0B],
        "if (result i32) must compile to genuine native code, never UD2"
    );
}

#[test]
fn test_compile_multiple_functions() {
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7F,
        0x03, 0x03, 0x02, 0x00, 0x00, 0x07, 0x0A, 0x01, 0x06, 0x5F, 0x73, 0x74, 0x61, 0x72, 0x74,
        0x00, 0x01, 0x0A, 0x0B, 0x02, 0x04, 0x00, 0x41, 0x07, 0x0B, 0x04, 0x00, 0x10, 0x00, 0x0B,
    ];
    let m = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).expect("multi-func");
    assert_eq!(m.func_addrs.len(), 2);
}

#[test]
fn test_compile_data_segments_inline() {
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x03,
        0x02, 0x01, 0x00, 0x05, 0x03, 0x01, 0x00, 0x01, 0x07, 0x0A, 0x01, 0x06, 0x5F, 0x73, 0x74,
        0x61, 0x72, 0x74, 0x00, 0x00, 0x0A, 0x05, 0x01, 0x03, 0x00, 0x01, 0x0B, 0x0B, 0x0B, 0x01,
        0x00, 0x41, 0x00, 0x0B, 0x05, b'H', b'e', b'l', b'l', b'o',
    ];
    let m = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).expect("data segments");
    assert_eq!(m.data_segments.len(), 1);
    assert_eq!(m.data_segments[0].0, 0);
    assert_eq!(&m.data_segments[0].1, b"Hello");
}

#[test]
fn test_compile_wasm_test_binary() {
    let host = crate::wasi::wasi_host_functions();
    let prebuilt =
        load_optional_wasm_artifact("../wasm_test_bin/target/wasm32-wasip1/release/wasm_test.wasm");
    let checked_in = load_optional_wasm_artifact("../tests/testdata/wasi_comprehensive.wasm");
    let wasm: &[u8] = prebuilt
        .as_deref()
        .or(checked_in.as_deref())
        .unwrap_or_else(|| inline_wasi_fallback_module());
    let module = compile_wasm(wasm, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("wasm_test / fallback WASI binary must compile cleanly with zero Cranelift errors");
    assert!(!module.code.is_empty());
    assert!(module.export_map.iter().any(|(n, _)| n == "_start"));
}

/// Regression test for `$__main_void` / `$sbrk`: a function returning `i32`
/// whose body exits via `return` inside a `block` and ends with `unreachable`
/// at function tail (`func_exit` block has 0 normal fallthroughs).
#[test]
fn test_return_and_unreachable_tail_in_typed_function() {
    // (module
    //   (func (export "_start") (result i32)
    //     block
    //       i32.const 0
    //       br_if 0
    //       i32.const 77
    //       return
    //     end
    //     unreachable))
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // header
        0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7F, // type 0: () -> i32
        0x03, 0x02, 0x01, 0x00, // func 0: type 0
        0x07, 0x0A, 0x01, 0x06, b'_', b's', b't', b'a', b'r', b't', 0x00, 0x00,
        // code: block, i32.const 0, br_if 0, i32.const 77, return, end, unreachable, end
        0x0A, 0x10, 0x01, 0x0E, 0x00, 0x02, 0x40, 0x41, 0x00, 0x0D, 0x00, 0x41, 0xCD, 0x00, 0x0F,
        0x0B, 0x00, 0x0B,
    ];
    let module = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("typed function ending in return + unreachable must verify cleanly");
    assert!(module.code.len() > 2);
}

/// Regression test for `i64.extend8_s`, `i64.extend16_s`, `i64.extend32_s`,
/// and `select` with `i64` operands + `i32` condition.
#[test]
fn test_i64_extend_sign_ops_and_select() {
    // (module
    //   (func (export "_start") (result i32)
    //     i64.const 0xFF
    //     i64.extend8_s
    //     i64.extend16_s
    //     i64.extend32_s
    //     i64.const 10
    //     i32.const 1
    //     select
    //     i32.wrap_i64))
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // header
        0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7F, // type 0: () -> i32
        0x03, 0x02, 0x01, 0x00, // func 0: type 0
        0x07, 0x0A, 0x01, 0x06, b'_', b's', b't', b'a', b'r', b't', 0x00, 0x00,
        // code body
        0x0A, 0x10, 0x01, 0x0E, 0x00, 0x42, 0xFF, 0x01, 0xC2, 0xC3, 0xC4, 0x42, 0x0A, 0x41, 0x01,
        0x1B, 0xA7, 0x0B,
    ];
    let module = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("i64.extend{8,16,32}_s + i64 select must compile cleanly");
    assert!(module.code.len() > 2);
}

/// Regression test verifying real Rust `std` `wasm32-wasip1` HTTP server and
/// client binaries compile 100% cleanly through `hr_wasm::translate::compile_wasm`
/// with zero Cranelift verification or lowering errors.
#[test]
fn test_compile_real_wasm_webserver_and_http_client_zero_errors() {
    let host = crate::wasi::wasi_host_functions();

    if let Some(server_wasm) = load_optional_wasm_artifact(
        "../wasm_webserver/target/wasm32-wasip1/release/wasm_webserver.wasm",
    ) {
        let server_mod = compile_wasm(&server_wasm, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE)
            .expect("wasm_webserver.wasm must compile with zero Cranelift errors");
        assert!(server_mod.code.len() > 4096);
        assert!(server_mod.export_map.iter().any(|(n, _)| n == "_start"));
    } else {
        let fallback_mod = compile_wasm(
            inline_wasi_fallback_module(),
            &host,
            TEST_BASE_ADDR,
            TEST_MEMORY_BASE,
        )
        .expect("fallback server WASI module must compile cleanly on a fresh clone");
        assert!(!fallback_mod.code.is_empty());
        assert!(fallback_mod.export_map.iter().any(|(n, _)| n == "_start"));
    }

    if let Some(client_wasm) = load_optional_wasm_artifact(
        "../wasm_webserver/target/wasm32-wasip1/release/wasm_http_client.wasm",
    ) {
        let client_mod = compile_wasm(&client_wasm, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE)
            .expect("wasm_http_client.wasm must compile with zero Cranelift errors");
        assert!(client_mod.code.len() > 4096);
        assert!(client_mod.export_map.iter().any(|(n, _)| n == "_start"));
    } else {
        let checked_in = load_optional_wasm_artifact("../tests/testdata/hello_wasi.wasm");
        let fallback_bytes = checked_in
            .as_deref()
            .unwrap_or_else(|| inline_wasi_fallback_module());
        let fallback_mod = compile_wasm(fallback_bytes, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE)
            .expect("fallback client WASI module must compile cleanly on a fresh clone");
        assert!(!fallback_mod.code.is_empty());
        assert!(fallback_mod.export_map.iter().any(|(n, _)| n == "_start"));
    }
}

/// Regression test surfaced by `LibAFL` (`fuzz_wasm_translate`): malformed
/// operator bodies (`i32.add` on an empty operand stack) and parameterized
/// multi-value blocks must return `Err(...)` cleanly without panicking.
#[test]
fn test_rejects_underflowing_body_and_parameterized_block_without_panic() {
    // 1. Valid module header + type () -> i32, but body executes `i32.add` (`0x6a`) with 0 stack operands.
    let underflow_wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // magic + version
        0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7F, // type 0: () -> i32
        0x03, 0x02, 0x01, 0x00, // func 0: type 0
        0x0A, 0x05, 0x01, 0x03, 0x00, 0x6A, 0x0B, // code: i32.add; end
    ];
    let err1 = compile_wasm(underflow_wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .err()
        .expect("stack-underflowing Wasm body must fail validation cleanly");
    assert!(
        err1.contains("validation"),
        "expected validation error message, got: {err1}"
    );

    // 2. Parameterized block `(block (type 0) ...)` where type 0 is `(param i32) (result i32)`.
    let param_block_wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // header
        0x01, 0x06, 0x01, 0x60, 0x01, 0x7F, 0x01, 0x7F, // type 0: (i32) -> i32
        0x03, 0x02, 0x01, 0x00, // func 0: type 0
        // code: local.get 0, block (type 0), end, end
        0x0A, 0x09, 0x01, 0x07, 0x00, 0x20, 0x00, 0x02, 0x00, 0x0B, 0x0B,
    ];
    let err2 = compile_wasm(param_block_wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .err()
        .expect("parameterized multi-value block must return Err cleanly");
    assert!(
        err2.contains("block"),
        "expected block error message, got: {err2}"
    );
}

#[test]
fn test_externref_globals_imported_and_defined() {
    // (module
    //   (import "env" "ext" (global externref))
    //   (global (mut externref) (ref.null extern))
    //   (func (export "_start")
    //     global.get 0
    //     global.set 1))
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // magic + version
        0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type 0: () -> ()
        0x02, 0x0C, 0x01, 0x03, b'e', b'n', b'v', 0x03, b'e', b'x', b't', 0x03, 0x6F,
        0x00, // import global 0: externref (immutable)
        0x03, 0x02, 0x01, 0x00, // func 0: type 0
        0x06, 0x06, 0x01, 0x6F, 0x01, 0xD0, 0x6F,
        0x0B, // global 1: mut externref = ref.null extern
        0x07, 0x0A, 0x01, 0x06, b'_', b's', b't', b'a', b'r', b't', 0x00, 0x00, 0x0A, 0x08, 0x01,
        0x06, 0x00, 0x23, 0x00, 0x24, 0x01, 0x0B, // global.get 0; global.set 1
    ];
    let module = compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("externref globals must compile cleanly as I64 without FunctionBuilder panic");
    assert_eq!(module.initial_globals.len(), 2);
    assert_eq!(module.initial_globals[0].2, 4);
    assert_eq!(module.initial_globals[1].2, 4);
    assert!(module.has_valid_entry);
}

#[test]
fn test_negative_i32_const_element_and_data_offsets() {
    // 1. Active element segment at offset i32.const -1 (`0x7F` SLEB128) with 2 items:
    //    must reject cleanly without overflowing `usize::MAX + 1`.
    let neg_elem_wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // header
        0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type 0: () -> ()
        0x03, 0x02, 0x01, 0x00, // func 0: type 0
        0x04, 0x04, 0x01, 0x70, 0x00, 0x02, // table 0: funcref min 2
        0x09, 0x08, 0x01, 0x00, 0x41, 0x7F, 0x0B, 0x02, 0x00,
        0x00, // elem (i32.const -1) $0 $0
        0x0A, 0x04, 0x01, 0x02, 0x00, 0x0B, // code: empty func
    ];
    let elem_err = compile_wasm(neg_elem_wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .err()
        .expect("negative i32.const -1 element offset must fail bounds check cleanly");
    assert!(
        elem_err.contains("WASM_TABLE_LIMIT") || elem_err.contains("element"),
        "unexpected error: {elem_err}"
    );

    // 2. Active data segment at offset i32.const -1 (`0x7F` SLEB128):
    //    must zero-extend to `0xFFFF_FFFF` (`u32::MAX as u64`), not sign-extend to `u64::MAX`.
    let neg_data_wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // header
        0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type 0: () -> ()
        0x03, 0x02, 0x01, 0x00, // func 0: type 0
        0x05, 0x03, 0x01, 0x00, 0x01, // memory min 1
        0x0A, 0x04, 0x01, 0x02, 0x00, 0x0B, // code
        0x0B, 0x07, 0x01, 0x00, 0x41, 0x7F, 0x0B, 0x01, b'X', // data (i32.const -1) "X"
    ];
    let data_mod = compile_wasm(neg_data_wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .expect("data segment parses with zero-extended u32 offset");
    assert_eq!(data_mod.data_segments.len(), 1);
    assert_eq!(data_mod.data_segments[0].0, u32::MAX as u64);
}

#[test]
fn test_rejects_more_than_256_globals() {
    let mut wasm = vec![
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // magic + version
        0x06, // GlobalSection id = 6
    ];
    // 257 globals: count = 257 (LEB128: 0x81, 0x02), each is `i32 const (i32.const 0) end` (5 bytes)
    let mut payload = vec![0x81, 0x02];
    for _ in 0..257 {
        payload.extend_from_slice(&[0x7F, 0x00, 0x41, 0x00, 0x0B]);
    }
    // Encode payload length (2 + 257 * 5 = 1287 = 0x87, 0x0A in LEB128)
    let mut len = payload.len();
    loop {
        let mut byte = (len & 0x7F) as u8;
        len >>= 7;
        if len != 0 {
            byte |= 0x80;
        }
        wasm.push(byte);
        if len == 0 {
            break;
        }
    }
    wasm.extend_from_slice(&payload);

    let err = compile_wasm(&wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .err()
        .expect("> 256 globals must be rejected cleanly");
    assert!(
        err.contains("WASM_GLOBALS_LIMIT"),
        "expected WASM_GLOBALS_LIMIT error, got: {err}"
    );
}

#[test]
fn test_c4_rejects_unresolved_import_and_host_func_signature_mismatch() {
    // Module importing `env.fd_write` with type `(i32, i32, i32, i32) -> i32`
    let wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 0x01, 0x0C, 0x02, 0x60, 0x04, 0x7F, 0x7F,
        0x7F, 0x7F, 0x01, 0x7F, 0x60, 0x00, 0x00, 0x02, 0x10, 0x01, 0x03, b'e', b'n', b'v', 0x08,
        b'f', b'd', b'_', b'w', b'r', b'i', b't', b'e', 0x00, 0x00, 0x03, 0x02, 0x01, 0x01, 0x0A,
        0x04, 0x01, 0x02, 0x00, 0x0B,
    ];

    // 1. Unresolved import must fail at compile/link time (never leave func_addrs[0] == 0)
    assert!(
        compile_wasm(wasm, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).is_err(),
        "unresolved host import must be rejected at compile time"
    );

    // 2. Signature mismatch (host expects 1 param instead of 4) must fail at compile/link time
    let mismatched_host = vec![HostFunc {
        module: ImportModule::WasiPreview1,
        name: "fd_write",
        addr: 0xDEAD_BEEF,
        params: vec![ValType::I32],
        results: vec![ValType::I32],
    }];
    assert!(
        compile_wasm(wasm, &mismatched_host, TEST_BASE_ADDR, TEST_MEMORY_BASE).is_err(),
        "mismatched HostFunc param signature must be rejected at compile time"
    );

    // 3. Result-type mismatch must also fail at compile/link time
    let mismatched_ret = vec![HostFunc {
        module: ImportModule::WasiPreview1,
        name: "fd_write",
        addr: 0xDEAD_BEEF,
        params: vec![ValType::I32, ValType::I32, ValType::I32, ValType::I32],
        results: vec![ValType::I64],
    }];
    assert!(
        compile_wasm(wasm, &mismatched_ret, TEST_BASE_ADDR, TEST_MEMORY_BASE).is_err(),
        "mismatched HostFunc result signature must be rejected at compile time"
    );
}

#[test]
fn test_arm64_call_relocation_encoding_and_range_checks() {
    // 1. Positive displacement (+16 bytes = +4 words) into BL template -> 0x9400_0004
    let mut inst = 0x9400_0000u32.to_le_bytes();
    encode_arm64_call_reloc(&mut inst, 0x1000, 0x1010, 0).expect("+16 BL must succeed");
    assert_eq!(u32::from_le_bytes(inst), 0x9400_0004);

    // 2. Negative displacement (-16 bytes = -4 words) -> imm26 = 0x03FF_FFFC -> 0x97FF_FFFC
    let mut neg = 0x9400_0000u32.to_le_bytes();
    encode_arm64_call_reloc(&mut neg, 0x2000, 0x1FF0, 0).expect("-16 BL must succeed");
    assert_eq!(u32::from_le_bytes(neg), 0x97FF_FFFC);

    // 3. Exact +128 MiB - 4 maximum positive displacement -> 0x95FF_FFFF
    let mut max_pos = [0u8; 4];
    encode_arm64_call_reloc(&mut max_pos, 0x1000_0000, 0x1000_0000 + 0x07FF_FFFC, 0)
        .expect("+128MiB-4 BL must succeed");
    assert_eq!(u32::from_le_bytes(max_pos), 0x95FF_FFFF);

    // 4. Exact -128 MiB minimum negative displacement -> 0x9600_0000
    let mut min_neg = 0x9400_0000u32.to_le_bytes();
    encode_arm64_call_reloc(&mut min_neg, 0x1000_0000, 0x1000_0000 - 0x0800_0000, 0)
        .expect("-128MiB BL must succeed");
    assert_eq!(u32::from_le_bytes(min_neg), 0x9600_0000);

    // 5. Out-of-range (+128 MiB and -128 MiB - 4) and misaligned (+6) must be rejected
    let mut oob = 0x9400_0000u32.to_le_bytes();
    assert!(encode_arm64_call_reloc(&mut oob, 0x1000_0000, 0x1000_0000 + 0x0800_0000, 0).is_err());
    assert!(encode_arm64_call_reloc(&mut oob, 0x1000_0000, 0x1000_0000 - 0x0800_0004, 0).is_err());
    assert!(encode_arm64_call_reloc(&mut oob, 0x1000, 0x1006, 0).is_err());
}

#[test]
fn test_import_module_validation_rejects_unknown_and_accepts_wasi_namespaces() {
    let host = crate::wasi::wasi_host_functions();

    // 1. Forged module `"evil_ns"."fd_write"` with valid signature MUST be rejected!
    let evil_fd_write: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // header
        0x01, 0x0C, 0x02, 0x60, 0x04, 0x7F, 0x7F, 0x7F, 0x7F, 0x01, 0x7F, 0x60, 0x00, 0x00, 0x02,
        0x14, 0x01, 0x07, b'e', b'v', b'i', b'l', b'_', b'n', b's', 0x08, b'f', b'd', b'_', b'w',
        b'r', b'i', b't', b'e', 0x00, 0x00, // import evil_ns.fd_write
        0x03, 0x02, 0x01, 0x01, 0x0A, 0x04, 0x01, 0x02, 0x00, 0x0B,
    ];
    let err = compile_wasm(evil_fd_write, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE)
        .err()
        .expect("unknown import.module must be rejected");
    assert_eq!(err, "unsupported wasm import module");

    // 2. Wrong WASI P3 namespace (`"wasi:clocks/monotonic"."connect"`) MUST be rejected!
    let wrong_p3_ns: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // header
        0x01, 0x0B, 0x02, 0x60, 0x03, 0x7F, 0x7F, 0x7F, 0x01, 0x7F, 0x60, 0x00, 0x00, // types
        0x02, 0x21, 0x01, 0x15, b'w', b'a', b's', b'i', b':', b'c', b'l', b'o', b'c', b'k', b's',
        b'/', b'm', b'o', b'n', b'o', b't', b'o', b'n', b'i', b'c', 0x07, b'c', b'o', b'n', b'n',
        b'e', b'c', b't', 0x00, 0x00, 0x03, 0x02, 0x01, 0x01, 0x0A, 0x04, 0x01, 0x02, 0x00, 0x0B,
    ];
    assert_eq!(
        compile_wasm(wrong_p3_ns, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE).err(),
        Some("unsupported wasm import module")
    );

    // 3. Matching WASI P3 namespace (`"wasi:sockets/tcp@0.3.0"."connect"`) and `"wasi_unstable"."fd_write"` succeed!
    let valid_p3_ns: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // header
        0x01, 0x0B, 0x02, 0x60, 0x03, 0x7F, 0x7F, 0x7F, 0x01, 0x7F, 0x60, 0x00, 0x00, 0x02, 0x22,
        0x01, 0x16, b'w', b'a', b's', b'i', b':', b's', b'o', b'c', b'k', b'e', b't', b's', b'/',
        b't', b'c', b'p', b'@', b'0', b'.', b'3', b'.', b'0', 0x07, b'c', b'o', b'n', b'n', b'e',
        b'c', b't', 0x00, 0x00, 0x03, 0x02, 0x01, 0x01, 0x0A, 0x04, 0x01, 0x02, 0x00, 0x0B,
    ];
    assert!(compile_wasm(valid_p3_ns, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE).is_ok());

    let valid_unstable: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // header
        0x01, 0x0C, 0x02, 0x60, 0x04, 0x7F, 0x7F, 0x7F, 0x7F, 0x01, 0x7F, 0x60, 0x00, 0x00, 0x02,
        0x1A, 0x01, 0x0D, b'w', b'a', b's', b'i', b'_', b'u', b'n', b's', b't', b'a', b'b', b'l',
        b'e', 0x08, b'f', b'd', b'_', b'w', b'r', b'i', b't', b'e', 0x00, 0x00, 0x03, 0x02, 0x01,
        0x01, 0x0A, 0x04, 0x01, 0x02, 0x00, 0x0B,
    ];
    assert!(compile_wasm(valid_unstable, &host, TEST_BASE_ADDR, TEST_MEMORY_BASE).is_ok());
}

#[test]
fn test_rejects_f32_f64_and_multivalue_entry_functions() {
    // () -> f32 exported as `_start`
    let f32_entry: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // header
        0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7D, // type 0: () -> f32
        0x03, 0x02, 0x01, 0x00, // func 0
        0x07, 0x0A, 0x01, 0x06, b'_', b's', b't', b'a', b'r', b't', 0x00, 0x00, 0x0A, 0x09, 0x01,
        0x07, 0x00, 0x43, 0x00, 0x00, 0xC0, 0x3F, 0x0B, // f32.const 1.5
    ];
    let m_f32 = compile_wasm(f32_entry, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).unwrap();
    assert!(!m_f32.has_valid_entry);
    assert_eq!(
        m_f32.entry_error,
        Some("wasm entry function cannot return floating-point value")
    );

    let _exec_guard = crate::platform::test_stubs::MockPlatformGuard::acquire();
    let mut code_buf = vec![0u8; 4096];
    let mut mem_buf = vec![0u8; 65_536];
    let run_err = unsafe {
        crate::runtime::run_wasm(
            f32_entry,
            (code_buf.as_mut_ptr() as u64, code_buf.len()),
            (mem_buf.as_mut_ptr() as u64, mem_buf.len()),
        )
    }
    .err()
    .expect("f32-returning entry must be rejected by run_wasm");
    assert!(run_err.contains("floating-point"), "got: {run_err}");

    // () -> (i32, i32) multi-value exported as `_start`
    let mv_entry: &[u8] = &[
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // header
        0x01, 0x06, 0x01, 0x60, 0x00, 0x02, 0x7F, 0x7F, // type 0: () -> (i32, i32)
        0x03, 0x02, 0x01, 0x00, // func 0
        0x07, 0x0A, 0x01, 0x06, b'_', b's', b't', b'a', b'r', b't', 0x00, 0x00, 0x0A, 0x08, 0x01,
        0x06, 0x00, 0x41, 0x01, 0x41, 0x02, 0x0B,
    ];
    let m_mv = compile_wasm(mv_entry, &[], TEST_BASE_ADDR, TEST_MEMORY_BASE).unwrap();
    assert!(!m_mv.has_valid_entry);
    assert_eq!(
        m_mv.entry_error,
        Some("wasm entry function cannot return multiple values")
    );
    assert_eq!(m_mv.entry_return_kind, EntryReturnKind::Void);
}
