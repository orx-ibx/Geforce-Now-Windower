//! Generates the icon and embeds icon + manifest + version info into the EXE.
#[path = "src/icon_gen.rs"]
mod icon_gen;

use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon_gen.rs");
    println!("cargo:rerun-if-changed=assets/app.manifest");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let ico_path = out_dir.join("icon.ico");
    fs::write(&ico_path, icon_gen::ico_bytes(&[16, 24, 32, 48, 64])).expect("write icon.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(ico_path.to_str().expect("utf-8 path"));
        res.set_manifest_file("assets/app.manifest");
        // FILEVERSION / PRODUCTVERSION are taken from CARGO_PKG_VERSION automatically.
        res.set("FileDescription", "GFN Windower - windowed mode for GeForce NOW");
        res.set("ProductName", "GFN Windower");
        res.set("InternalName", "gfn-windower");
        res.set("OriginalFilename", "gfn-windower.exe");
        res.set("LegalCopyright", "MIT License");
        if let Err(e) = res.compile() {
            panic!("failed to embed Windows resources: {e}");
        }
    }
}
