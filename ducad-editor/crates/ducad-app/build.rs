//! iOS: tautkan `libclang_rt.ios.a` dari Xcode yang aktif.
//!
//! rustc menautkan dengan `-nodefaultlibs`, sehingga runtime clang (mis.
//! `__isPlatformVersionAtLeast` untuk `@available`) tidak ikut otomatis.
//! Jalurnya memuat versi clang, jadi ditanyakan ke `xcrun`, bukan dipaku.

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("ios") {
        return;
    }
    let simulator = std::env::var("TARGET")
        .is_ok_and(|t| t.ends_with("-sim") || t.starts_with("x86_64"));
    let (sdk, lib) = if simulator {
        ("iphonesimulator", "libclang_rt.iossim.a")
    } else {
        ("iphoneos", "libclang_rt.ios.a")
    };
    let resource_dir = Command::new("xcrun")
        .args(["--sdk", sdk, "clang", "--print-resource-dir"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok());
    let runtime = resource_dir.map(|dir| Path::new(dir.trim()).join("lib/darwin").join(lib));
    match runtime {
        Some(path) if path.is_file() => {
            println!("cargo:rustc-link-arg-bins={}", path.display());
        }
        _ => println!("cargo:warning={lib} tidak ditemukan lewat xcrun; penautan iOS bisa gagal"),
    }
}
