// Minimal WASI hello world using raw fd_write syscall
// Avoids Rust std println! complexity (no formatting, no memory.grow)

#[link(wasm_import_module = "wasi_snapshot_preview1")]
extern "C" {
    #[link_name = "fd_write"]
    fn wasi_fd_write(fd: i32, iovs: *const WasiIovec, iovs_len: i32, nwritten: *mut i32) -> i32;
}

#[repr(C)]
struct WasiIovec {
    buf: i32, // pointer as i32 (wasm32)
    buf_len: i32,
}

fn main() {
    let msg = b"Hello from WASM on HR-OS!\n";

    let iov = WasiIovec {
        buf: msg.as_ptr() as i32,
        buf_len: msg.len() as i32,
    };
    let mut nwritten: i32 = 0;

    unsafe {
        wasi_fd_write(1, &iov, 1, &mut nwritten);
    }
}
