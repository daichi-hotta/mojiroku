// Build the C++ exception guard with exceptions enabled. Never pass -fno-exceptions.
fn main() {
    println!("cargo:rerun-if-changed=src/ffi_guard.cc");
    cc::Build::new()
        .cpp(true)
        .file("src/ffi_guard.cc")
        .flag_if_supported("-std=c++17")
        .compile("mojiroku_ffi_guard");

    // Resolve __isPlatformVersionAtLeast for ggml-metal with compiler-rt as in src-tauri/build.rs.
    // Emit rustc-link-lib here too so release builds of core examples such as transcribe_cli link
    // correctly.
    let target = std::env::var("TARGET").unwrap_or_default();
    if target.contains("apple") {
        if let Ok(out) = std::process::Command::new("clang")
            .arg("-print-runtime-dir")
            .output()
        {
            let dir = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !dir.is_empty() {
                println!("cargo:rustc-link-search=native={dir}");
                println!("cargo:rustc-link-lib=static=clang_rt.osx");
            }
        }
    }
}
