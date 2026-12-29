//! Windows gives a program's main thread 1 MB of stack, where macOS and Linux give 8 MB. The window
//! is built on that thread, so the app asks for the same 8 MB there.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let target = |key| std::env::var(key).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") == "windows" {
        let arg = match target("CARGO_CFG_TARGET_ENV").as_str() {
            "msvc" => "/STACK:8388608",
            _ => "-Wl,--stack,8388608",
        };
        println!("cargo::rustc-link-arg-bins={arg}");
    }
}
