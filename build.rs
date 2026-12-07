use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=swift/TempoMacBridge.swift");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let has_desktop = env::var_os("CARGO_FEATURE_DESKTOP").is_some();

    if target_os != "macos" || !has_desktop {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR must be set"));
    let lib_path = out_dir.join("libTempoMacBridge.a");

    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let swift_arch = match target_arch.as_str() {
        "x86_64" => "x86_64",
        _ => "arm64",
    };
    let swift_target = format!("{swift_arch}-apple-macosx12.0");

    let status = Command::new("swiftc")
        .args([
            "-emit-library",
            "-static",
            "-parse-as-library",
            "-O",
            "-target",
            &swift_target,
            "-o",
        ])
        .arg(&lib_path)
        .arg("swift/TempoMacBridge.swift")
        .status()
        .expect("failed to invoke swiftc");

    if !status.success() {
        panic!("swiftc failed to compile swift/TempoMacBridge.swift (exit: {status})");
    }

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    if let Ok(output) = Command::new("xcode-select").arg("-p").output() {
        if output.status.success() {
            let dev_dir = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let swift_lib = PathBuf::from(&dev_dir)
                .join("Toolchains/XcodeDefault.xctoolchain/usr/lib/swift/macosx");
            if swift_lib.is_dir() {
                println!("cargo:rustc-link-search=native={}", swift_lib.display());
            }
            let clt_swift_lib = PathBuf::from(&dev_dir).join("usr/lib/swift/macosx");
            if clt_swift_lib.is_dir() {
                println!("cargo:rustc-link-search=native={}", clt_swift_lib.display());
            }
        }
    }
    println!("cargo:rustc-link-lib=static=TempoMacBridge");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=SwiftUI");
    println!("cargo:rustc-link-lib=framework=Cocoa");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
}
