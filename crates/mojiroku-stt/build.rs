// Resolve __isPlatformVersionAtLeast for transcribe.cpp's copy of ggml-metal with compiler-rt, as
// in crates/mojiroku-core/build.rs and src-tauri/build.rs.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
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
    // transcribe-cpp-sys names the Vulkan library, but not the folder of the SDK it is in.
    if target.contains("windows") && std::env::var_os("CARGO_FEATURE_VULKAN").is_some() {
        println!("cargo:rerun-if-env-changed=VULKAN_SDK");
        if let Ok(sdk) = std::env::var("VULKAN_SDK") {
            println!("cargo:rustc-link-search=native={sdk}/Lib");
        }
    }
}
