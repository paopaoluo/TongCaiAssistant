//! Produce a self-contained Windows installer, including the private WorkbenchKit
//! runtime. Never depend on a separately installed Node or copy user settings.
#[path = "support/version.rs"]
mod version;

use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf, process::Command};
use tongcai_assistant::{
    model::{Result, VERSION},
    store::{atomic_write, read_small},
};

const PUBLIC: &str = "TongCaiAssistant-Setup-x64";
const LANG_HASH: &str = "e0b0b350e2245f3c5e65586dfe43d574f6e7f06f2261149aba284954b3fc9a8d";
const DOCS: [&str; 5] = [
    "使用说明.md",
    "菜单与推定对照.md",
    "升级说明.md",
    "LICENSE",
    "THIRD-PARTY-NOTICES.txt",
];
fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn options() -> Result<(Option<PathBuf>, PathBuf)> {
    let mut args = env::args_os().skip(1);
    let mut custom = None;
    let mut folder = PathBuf::from("dist");
    while let Some(opt) = args.next() {
        let val = args.next().ok_or("缺少参数值")?;
        if opt == "--catalog" {
            custom = Some(PathBuf::from(val))
        } else if opt == "--out" {
            folder = PathBuf::from(val)
        } else {
            return Err("用法：package [--catalog 私有库文件] [--out 输出目录]".into());
        }
    }
    Ok((custom, folder))
}
fn run() -> Result<()> {
    let (local, folder) = options()?;
    let project = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let target = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| project.join("target"));
    let exe = target.join("release/tongcai-assistant.exe");
    let mut public_files = vec![];
    for (file, expected) in [
        (
            "data/installed.json",
            "2b385bfdd81a76225c46a5cf451a8bf0e6f3c72c65c486c8a8ad0d2bc13e90c7",
        ),
        (
            "data/library.json",
            "7dc42d46f932fe21c8933a8027ae13abdd3de3afe9ba0f553d0e7b7cdef70632",
        ),
    ] {
        let data = fs::read(project.join(file)).map_err(|e| e.to_string())?;
        let j: serde_json::Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
        if j["publicDemo"] != true || digest(&data) != expected {
            return Err(format!("{file} 与已核验的公开教学库不符"));
        }
        public_files.push(data);
    }
    let binary = read_small(&exe, 63 * 1024 * 1024)?;
    if !binary.starts_with(b"MZ")
        || public_files
            .iter()
            .any(|data| !binary.windows(data.len()).any(|v| v == data))
    {
        return Err("必须先从同一组公开示例数据编译 Windows 发布程序。".into());
    }
    let compiler = env::var_os("TC_ISCC")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("E:/RJ/Inno Setup 6/ISCC.exe"));
    let lang_path = env::var_os("TC_LANGUAGE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("E:/RJ/Downloads/TongCai-ChineseSimplified.isl"));
    let language = read_small(&lang_path, 1_000_000)?;
    if digest(&language) != LANG_HASH {
        return Err("请检查简体中文语言文件与构建说明是否一致".into());
    }
    let dedicated = local.is_some();
    let folder = if dedicated && folder == std::path::Path::new("dist") {
        PathBuf::from("private/setup")
    } else {
        folder
    };
    let basename = if !dedicated {
        PUBLIC.to_owned()
    } else {
        format!("统材助手-{VERSION}-本机离线安装-x64")
    };
    let stage = tempfile::Builder::new()
        .prefix("tongcai-setup-")
        .tempdir_in(&target)
        .map_err(|e| e.to_string())?;
    let dir = stage.path();
    let put = |name: &str, data: &[u8]| atomic_write(&dir.join(name), data);
    let mut files = vec![("统材助手.exe", binary)];
    for name in DOCS {
        files.push((name, read_small(&project.join(name), 16_000_000)?));
    }
    let mut lines = String::from("\u{feff}");
    for (name, bytes) in files {
        put(name, &bytes)?;
        let installed = if name == "LICENSE" {
            "项目许可.txt"
        } else {
            name
        };
        lines.push_str(&format!("Source: \"{name}\"; DestDir: \"{{app}}\"; DestName: \"{installed}\"; Flags: ignoreversion\r\n"));
    }
    // Check the exact copy that ISCC will package, including when reusing a target directory.
    let _app = version::open_verified(&dir.join("统材助手.exe"))?;
    // The Rust adapter and its versioned manifest are the only application-specific files.
    let adapter = read_small(&target.join("release/tc-workbench.exe"), 28_000_000)?;
    let workbench = read_small(&project.join("crates/workbench/workbench.json"), 262_144)?;
    let definition: serde_json::Value =
        serde_json::from_slice(&workbench).map_err(|e| e.to_string())?;
    if definition["id"] != "tongcai_assistant"
        || definition["adapter"]["entry"] != "tc-workbench.exe"
        || definition["version"] != VERSION
        || definition["adapter"]["kind"] != "process"
        || definition["sample"] != false
        || !adapter.starts_with(b"MZ")
        || !adapter.windows(workbench.len()).any(|x| x == workbench)
    {
        return Err("WorkbenchKit 适配器与本版清单不一致，请重建工作区".into());
    }
    put("tc-workbench.exe", &adapter)?;
    put("workbench.json", &workbench)?;
    for name in ["tc-workbench.exe", "workbench.json"] {
        lines.push_str(&format!(
            "Source: \"{name}\"; DestDir: \"{{app}}\\mcp\"; Flags: ignoreversion\r\n"
        ));
    }
    // Apply the same non-optional, pinned runtime to both public and local builds.
    // Do not glob a live installation: it can contain credentials or local models.
    let source = env::var_os("TC_WORKBENCHKIT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| project.join("../WorkbenchKit/out/runtime"));
    let kit = dir.join("runtime");
    tc_kitlink::runtime::stage(&source, &kit)?;
    for &(relative, _, _) in tc_kitlink::runtime::FILES {
        let name = relative.replace('/', "\\");
        let parent = name.rsplit_once('\\').map_or("", |(path, _)| path);
        let sub = if parent.is_empty() {
            String::new()
        } else {
            format!("\\{parent}")
        };
        lines.push_str(&format!(
            "Source: \"runtime\\{name}\"; DestDir: \"{{app}}\\mcp\\runtime{sub}\"; Flags: ignoreversion\r\n"
        ));
    }
    put("setup-files.iss", lines.as_bytes())?;
    let parts = VERSION
        .split('.')
        .map(|v| v.parse::<u32>().map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>>>()?;
    if parts.len() != 3 || parts.iter().any(|&x| x > 65535) {
        return Err("无效的版本号".into());
    }
    let mut info = format!(
        "\u{feff}#define TCVersion \"{VERSION}\"\r\n#define TCVersionHi {}\r\n#define TCVersionLo {}\r\n#define OutputName \"{basename}\"\r\n",
        parts[0] * 65536 + parts[1],
        parts[2] * 65536
    );
    if let Some(path) = local {
        let bytes = read_small(&path, 6_000_000)?;
        let catalog = tc_catalog::Catalog::from_bytes(&bytes)?;
        if catalog.is_public() {
            return Err("专用包需要一份经过核对的自有库。".into());
        }
        put("materials.json", &bytes)?;
        info.push_str("#define TCCatalog\r\n");
    }
    put("setup-info.iss", info.as_bytes())?;
    put(
        "tc.ico",
        &read_small(&project.join("assets/tongcai.ico"), 2_000_000)?,
    )?;
    put("TongCai-ChineseSimplified.isl", &language)?;
    let script =
        fs::read_to_string(project.join("installer/TongCai.iss")).map_err(|e| e.to_string())?;
    put(
        "TongCai.iss",
        format!("\u{feff}{}", script.trim_start_matches('\u{feff}')).as_bytes(),
    )?;
    let result = Command::new(compiler)
        .current_dir(dir)
        .args(["/Q", "TongCai.iss"])
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(format!(
            "ISCC 失败\n{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    let file = format!("{basename}.exe");
    let _setup = version::open_verified_as(
        &dir.join(&file),
        if dedicated {
            "统材助手（自有材料库版）"
        } else {
            "统材助手"
        },
    )?;
    let data = read_small(&dir.join(&file), 64 * 1024 * 1024 - 1)?;
    if data.len() < 150_000 {
        return Err("安装程序文件不完整".into());
    }
    let dest = folder.join(file);
    atomic_write(&dest, &data)?;
    println!(
        "{}  {} bytes  {}",
        dest.display(),
        data.len(),
        digest(&data)
    );
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
