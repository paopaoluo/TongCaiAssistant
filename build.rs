use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets/tongcai.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = env!("CARGO_PKG_VERSION");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::copy("assets/tongcai.ico", output.join("app.ico")).expect("app icon");
    let manifest = fs::read_to_string("assets/app.manifest").expect("application manifest");
    let mut res = tauri_winres::WindowsResource::new();
    res.set("ProductName", "统材助手")
        .set("FileDescription", "统材助手 · 管段材料统计与核对")
        .set("LegalCopyright", "Copyright (c) 2026 paopaoluo")
        .set("OriginalFilename", "统材助手.exe")
        .set("InternalName", "TongCaiAssistant")
        .set("FileVersion", &format!("{version}.0"))
        .set("ProductVersion", version)
        .set_language(0x804)
        .set_manifest(&manifest)
        .set_icon(output.join("app.ico").to_str().expect("Unicode icon path"));
    res.compile_for(&["tongcai-assistant"])
        .expect("Windows 资源编译失败");
}
