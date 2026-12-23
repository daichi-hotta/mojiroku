fn main() {
    // Link libclang_rt.osx.a explicitly for the __isPlatformVersionAtLeast checks used by
    // ggml-metal. Rust's -nodefaultlibs omits this runtime. Ask clang for its location.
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

        // ScreenCaptureKit's Swift bridge needs libswift_Concurrency.dylib (ADR-0017). Dependencies
        // cannot propagate rustc-link-arg to the final binary, so set the Swift runtime rpath here
        // to avoid a dyld startup failure.
        //
        // Users may lack the Xcode path below. Verify the shipped app bundles the library in
        // Frameworks or resolves it from /usr/lib/swift.
        println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
        if let Ok(out) = std::process::Command::new("xcode-select")
            .arg("-p")
            .output()
        {
            if out.status.success() {
                let xcode = String::from_utf8_lossy(&out.stdout).trim().to_string();
                println!(
                    "cargo:rustc-link-arg=-Wl,-rpath,{xcode}/Toolchains/XcodeDefault.xctoolchain/usr/lib/swift-5.5/macosx"
                );
                println!(
                    "cargo:rustc-link-arg=-Wl,-rpath,{xcode}/Toolchains/XcodeDefault.xctoolchain/usr/lib/swift/macosx"
                );
            }
        }
    }

    tauri_build::build()
}
