//! AutoCAD Core Console output adapter. Only renders DXF bytes produced by this application.
//! The command script contains no user-provided file name, directory, tag or other drawing content.
use crate::model::Result;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[cfg(windows)]
fn locations() -> Vec<PathBuf> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::ERROR_SUCCESS, System::Registry::*};
    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
    let units = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let open = |parent: HKEY, part: &str| {
        let mut out = null_mut();
        // SAFETY: all Win32 API inputs are sized or terminated buffers. Registry access is read-only.
        let status = unsafe {
            RegOpenKeyExW(
                parent,
                units(part).as_ptr(),
                0,
                KEY_READ | KEY_WOW64_64KEY,
                &mut out,
            )
        };
        if status == ERROR_SUCCESS {
            Some(Key(out))
        } else {
            None
        }
    };
    let children = |key: &Key| {
        let mut items = vec![];
        for i in 0..256 {
            let mut output = [0u16; 512];
            let mut len = output.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    key.0,
                    i,
                    output.as_mut_ptr(),
                    &mut len,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if status != ERROR_SUCCESS {
                break;
            }
            if let Ok(s) = String::from_utf16(&output[..len as usize]) {
                items.push(s)
            }
        }
        items
    };
    let mut found = vec![];
    if let Some(cad) = open(HKEY_LOCAL_MACHINE, r"SOFTWARE\Autodesk\AutoCAD") {
        let mut versions = children(&cad);
        versions.sort();
        versions.reverse();
        for version in versions {
            let major = version
                .trim_start_matches('R')
                .split('.')
                .next()
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0);
            if major < 22 {
                continue;
            }
            let Some(k) = open(cad.0, &version) else {
                continue;
            };
            for product in children(&k) {
                if !product.starts_with("ACAD-") {
                    continue;
                }
                let mut data = [0u16; 4096];
                let mut size = std::mem::size_of_val(&data) as u32;
                let ok = unsafe {
                    RegGetValueW(
                        k.0,
                        units(&product).as_ptr(),
                        units("AcadLocation").as_ptr(),
                        RRF_RT_REG_SZ | RRF_NOEXPAND,
                        null_mut(),
                        data.as_mut_ptr().cast(),
                        &mut size,
                    )
                };
                if ok != ERROR_SUCCESS
                    || size < 2
                    || size as usize > std::mem::size_of_val(&data)
                    || !size.is_multiple_of(2)
                {
                    continue;
                }
                if let Ok(path) = String::from_utf16(&data[..size as usize / 2 - 1]) {
                    let folder = PathBuf::from(path);
                    if folder.is_absolute()
                        && folder.join("acad.exe").is_file()
                        && folder.join("accoreconsole.exe").is_file()
                    {
                        found.push(folder)
                    }
                }
            }
        }
    }
    found
}
#[cfg(not(windows))]
fn locations() -> Vec<PathBuf> {
    Vec::new()
}

pub fn installed() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| !locations().is_empty())
}
const SAVE: &str = "_.SAVEAS\r\n_2018\r\nRESULT.dwg\r\n_.QUIT\r\n_Y\r\n";

pub fn dwg_from_dxf(bytes: &[u8]) -> Result<Vec<u8>> {
    if bytes.is_empty() || bytes.len() > 128_000_000 {
        return Err("DXF 没有内容或超过 128 MB，请分表输出".into());
    }
    let folder = locations()
        .into_iter()
        .next()
        .ok_or("未检测到兼容 AutoCAD 核心控制台。请选择 DXF 格式。")?;
    let engine = folder.join("accoreconsole.exe");
    let temp = tempfile::Builder::new()
        .prefix("TongCaiCAD-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let root = temp.path();
    let source = root.join("source.dxf");
    let script = root.join("save.scr");
    fs::write(&source, bytes)
        .and_then(|_| fs::write(&script, SAVE))
        .map_err(|e| e.to_string())?;
    let mut cmd = Command::new(engine);
    cmd.current_dir(root)
        .arg("/i")
        .arg(&source)
        .arg("/s")
        .arg(&script)
        .arg("/readonly")
        .arg("/isolate")
        .arg(format!("TongCai{}", tc_mto::uid()))
        .arg(root.join("profile"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut proc = cmd.spawn().map_err(|e| format!("AutoCAD 无法启动：{e}"))?;
    let start = Instant::now();
    loop {
        if let Some(result) = proc.try_wait().map_err(|e| e.to_string())? {
            if !result.success() {
                return Err(
                    "AutoCAD 转换未成功，请检查 AutoCAD 版本和登录状态，或选择 DXF。".into(),
                );
            }
            break;
        }
        if start.elapsed() > Duration::from_secs(90) {
            let _ = proc.kill();
            let _ = proc.wait();
            return Err(
                "AutoCAD 转换超时，已清理本次临时任务。请使用 DXF 或检查本机 AutoCAD。".into(),
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let path = root.join("RESULT.dwg");
    let data = crate::store::read_small(&path, 128_000_000)
        .map_err(|_| "AutoCAD 没有产生 DWG，请改用 DXF 并检查运行环境")?;
    if !data.starts_with(b"AC1032") || data.len() < 1024 {
        return Err("DWG 格式校验未通过，未写出".into());
    }
    Ok(data)
}

/// Open only after an explicit click. Never use shell command construction or external association text.
pub fn open_drawing(path: &Path) -> Result<()> {
    if !path.is_file() || !matches!(crate::files::extension(path).as_str(), "dxf" | "dwg") {
        return Err("选择有效的 DWG 或 DXF 图纸".into());
    }
    let app = locations()
        .into_iter()
        .next()
        .ok_or("未检测到 AutoCAD，请直接从文件夹打开图纸")?
        .join("acad.exe");
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    Command::new(app)
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn converter_only_uses_fixed_relative_paths_and_read_only_files() {
        assert_eq!(
            SAVE.lines().collect::<Vec<_>>(),
            ["_.SAVEAS", "_2018", "RESULT.dwg", "_.QUIT", "_Y"]
        );
        assert!(dwg_from_dxf(&[]).is_err());
        assert!(open_drawing(Path::new("anything.exe")).is_err());
    }
}
