fn main() {
    let target_os = match std::env::var("CARGO_CFG_TARGET_OS") {
        Ok(os) => os,
        Err(std::env::VarError::NotPresent) => String::new(),
        Err(std::env::VarError::NotUnicode(raw)) => {
            println!("cargo:warning=CARGO_CFG_TARGET_OS is not valid UTF-8: {raw:?}");
            String::new()
        }
    };
    match target_os.as_str() {
        "linux" | "android" | "freebsd" | "netbsd" | "openbsd" | "dragonfly" => {
            println!("cargo:rustc-link-arg=-Wl,--export-dynamic");
        }
        "macos" | "ios" => {
            println!("cargo:rustc-link-arg=-Wl,-export_dynamic");
        }
        _ => {}
    }
}
