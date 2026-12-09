#[cfg(all(target_arch = "x86_64", unix))]
use std::io::Read;

#[cfg(all(target_arch = "x86_64", unix))]
use hr_codegen_cl::SymbolTable;
#[cfg(all(target_arch = "x86_64", unix))]
use target_lexicon::Triple;

#[cfg(all(target_arch = "x86_64", unix))]
unsafe fn run_jit(source: &str) -> Result<i64, String> {
    extern "C" {
        fn mmap(addr: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut u8;
        fn munmap(addr: *mut u8, len: usize) -> i32;
        fn mprotect(addr: *mut u8, len: usize, prot: i32) -> i32;
    }
    const PROT_READ: i32 = 1;
    const PROT_WRITE: i32 = 2;
    const PROT_EXEC: i32 = 4;
    const MAP_PRIVATE: i32 = 2;
    const MAP_ANONYMOUS: i32 = if cfg!(any(target_os = "linux", target_os = "android")) {
        0x20
    } else {
        0x1000
    };

    let len = 65536;
    let ptr = mmap(
        core::ptr::null_mut(),
        len,
        PROT_READ | PROT_WRITE,
        MAP_PRIVATE | MAP_ANONYMOUS,
        -1,
        0,
    );
    if ptr.is_null() || ptr as isize == -1 {
        return Err("mmap failed".to_string());
    }

    let triple = Triple::host();
    let syms = SymbolTable::new();
    let code = match hr_codegen_cl::compile_jit_at(source, triple, &syms, ptr as u64) {
        Ok(c) => c,
        Err(e) => {
            munmap(ptr, len);
            return Err(format!("Compilation failed: {e:?}"));
        }
    };

    core::ptr::copy_nonoverlapping(code.as_ptr(), ptr, code.len());
    mprotect(ptr, len, PROT_READ | PROT_EXEC);
    let func: extern "C" fn() -> i64 = core::mem::transmute(ptr);
    let res = func();
    munmap(ptr, len);
    Ok(res)
}

fn main() {
    #[cfg(all(target_arch = "x86_64", unix))]
    {
        let args: Vec<String> = std::env::args().collect();
        let source = if args.len() > 1 {
            args[1].clone()
        } else {
            let mut buffer = String::new();
            std::io::stdin()
                .read_to_string(&mut buffer)
                .expect("Failed to read stdin");
            buffer
        };
        unsafe {
            match run_jit(&source) {
                Ok(res) => println!("{res}"),
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
    }

    #[cfg(not(all(target_arch = "x86_64", unix)))]
    {
        eprintln!("cl_jit_runner requires an x86_64 unix host");
        std::process::exit(1);
    }
}
