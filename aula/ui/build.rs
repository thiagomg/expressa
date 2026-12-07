use std::path::PathBuf;
use std::process::Command;

fn main() {
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => {
            println!("cargo:rerun-if-changed=src/confirmacao.m");
            println!("cargo:rustc-link-lib=framework=AppKit");
            cc::Build::new()
                .file("src/confirmacao.m")
                .flag("-fobjc-arc")
                .compile("expressa_confirmacao");
            link_apple_iconv();
        }
        Ok("windows") => embed_windows_icon(),
        _ => {}
    }
}

fn link_apple_iconv() {
    // SDL2 uses the SDK's iconv symbols. GTK can add a search path containing
    // GNU libiconv, which exports those functions with different symbol names.
    println!("cargo:rerun-if-env-changed=SDKROOT");
    let sdk = std::env::var_os("SDKROOT")
        .map(PathBuf::from)
        .filter(|path| path.join("usr/lib/libiconv.tbd").is_file())
        .unwrap_or_else(|| {
            let output = Command::new("xcrun")
                .args(["--sdk", "macosx", "--show-sdk-path"])
                .output()
                .expect("xcrun is required to find the macOS SDK");
            assert!(
                output.status.success(),
                "xcrun could not find the macOS SDK"
            );
            PathBuf::from(
                std::str::from_utf8(&output.stdout)
                    .expect("macOS SDK path is not UTF-8")
                    .trim(),
            )
        });
    let iconv = sdk.join("usr/lib/libiconv.tbd");
    assert!(iconv.is_file(), "cannot find {}", iconv.display());
    println!("cargo:rustc-link-arg={}", iconv.display());
}

fn embed_windows_icon() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest.join("../../res/expressa-2.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let path = icon.to_str().expect("caminho do icone");
    let mut res = winresource::WindowsResource::new();
    res.set_icon(path);
    if let Err(err) = res.compile() {
        panic!("icone do executavel: {err}");
    }
}
