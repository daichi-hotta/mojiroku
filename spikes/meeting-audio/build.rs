// The screencapturekit crate uses Swift internally.
//
// Distribution (ADR-0017). Users may lack Xcode. Bundle this dylib under
// @executable_path/../Frameworks or verify that the system Swift cache resolves it.
fn main() {
    // System Swift runtime in the dyld shared cache.
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");

    // Swift Concurrency runtime from Xcode for development.
    if let Ok(out) = std::process::Command::new("xcode-select").arg("-p").output() {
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
