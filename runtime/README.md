# hr-runtime

Native C-ABI runtime library (`libhr_runtime.a` and `rlib`) linked into compiled [HR-Lang](https://github.com/domenukk/hr-lang) binaries produced by the LLVM JIT, LLVM AOT, and GCC `libgccjit` backends.

## Modules

| File | Description |
|------|-------------|
| `src/lib.rs`, `src/str_ops.rs`, `src/fmt_ops.rs`, `src/math.rs` | C-string allocation (`hr_str_dup`, `hr_str_free`), UTF-8 slicing, positional formatting, and scalar/math helpers. |
| `src/fast_slab.rs`, `src/fast_map.rs`, `src/hashmap_ops.rs` | Zero-lock thread-local generational slabs for `[d-_-b]` arrays (`0x5A` tag) and `SplitHashMap` instances (`0x5B` tag), flushing automatically to the concurrent global registry before thread spawns (`hr_thread_will_spawn`). |
| `src/handles.rs`, `src/handles_ext.rs` | 64-shard `FxHashMap` concurrent registry for shared arrays, tuples, hashmaps, structs (inline `<= 15`-byte field keys), and sockets. |
| `src/rizz_ops.rs`, `src/regex_ops.rs`, `src/regex_engine.rs`, `src/script_ops.rs` | Typed Markdown templates (`md-tmpl`, optional), regular expressions (`regex` with zero-dependency `regex_engine` fallback), and self-hosted `hr::*` evaluation hooks. |
| `src/io_ops.rs`, `src/net_ops.rs`, `src/tcp_alloc.rs`, `src/http_ops.rs` | Filesystem, environment/CLI args, TCP listener/stream sockets, and HTTP/1.1 request/response helpers. |
| `src/sync_ops.rs`, `src/thread_ops.rs`, `src/process_ops.rs`, `src/time_ops.rs`, `src/log_ops.rs`, `src/slob.rs` | Mutexes, advisory file locks, FIFO channels, threads, child processes, timestamps, structured logging, and `slob(N)` step-budget accounting. |

## Cargo Features

- `default = ["md-tmpl", "regex"]`: Enables `md-tmpl` Markdown template rendering and the `regex` crate. Disabling default features keeps the standalone runtime dependency-minimal and falls back to `src/regex_engine.rs`.

## Usage

```bash
cargo test -p hr-runtime -- --test-threads=2
cargo build --release -p hr-runtime
```

## License

Dual-licensed under [`LICENSE-MIT`](LICENSE-MIT) or [`LICENSE-APACHE`](LICENSE-APACHE).
