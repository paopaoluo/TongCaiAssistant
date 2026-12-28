use crate::files;
use std::path::{Path, PathBuf};

fn link(key: &str) -> Result<&'static str, String> {
    match key {
        "community" => Ok("https://github.com/paopaoluo/TongCaiAssistant/discussions"),
        "feedback" => {
            Ok("https://github.com/paopaoluo/TongCaiAssistant/issues/new?template=bug_report.md")
        }
        "source" => Ok("https://github.com/paopaoluo/TongCaiAssistant"),
        "releases" => Ok("https://github.com/paopaoluo/TongCaiAssistant/releases"),
        _ => Err("不支持此链接。".into()),
    }
}

/// Only opens one of the four built-in public addresses. No project data is sent.
pub fn open_link(key: &str) -> Result<(), String> {
    platform::browse(link(key)?)
}

/// Current process working set, in MiB. A failed OS query returns zero.
pub fn memory_mib() -> f64 {
    platform::working_set() as f64 / 1_048_576.0
}

fn matching_uninstaller(app: &Path, location: &str, command: &str) -> Option<PathBuf> {
    let registered = Path::new(location.trim_matches('"'));
    let path = PathBuf::from(command.trim().trim_matches('"'));
    if !path.is_absolute()
        || !registered.is_absolute()
        || !files::directory(app)
        || !files::directory(registered)
    {
        return None;
    }
    let dir = app.join("卸载");
    let same = |a: &Path, b: &Path| -> bool {
        match (a.canonicalize(), b.canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
    };
    if !same(app, registered) || !files::directory(&dir) || !same(path.parent()?, &dir) {
        return None;
    }
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    let suffix = name.strip_prefix("unins")?.strip_suffix(".exe")?;
    if suffix.len() != 3 || !suffix.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    (files::file(&path) && files::file(&path.with_extension("dat"))).then_some(path)
}

/// A copied application folder must never control another installation.
pub fn uninstaller_for(acceptance: bool) -> Option<PathBuf> {
    let (folder, uninstall) = platform::registered(acceptance)?;
    let here = std::env::current_exe().ok()?;
    if here.file_name()?.to_str()? != "统材助手.exe" {
        return None;
    }
    matching_uninstaller(here.parent()?, &folder, &uninstall)
}
pub fn uninstaller() -> Option<PathBuf> {
    uninstaller_for(false)
}

pub(crate) use platform::{read_run, write_run};

#[cfg(windows)]
mod platform {
    use std::ptr::{null, null_mut};
    use windows_sys::{
        Win32::{
            Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
            System::{ProcessStatus::*, Registry::*, Threading::GetCurrentProcess},
            UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        },
        core::{PCWSTR, w},
    };

    const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const NAME: PCWSTR = w!("TongCaiAssistant");

    pub(super) fn browse(url: &'static str) -> Result<(), String> {
        let wide: Vec<_> = url.encode_utf16().chain([0]).collect();
        // SAFETY: the URL is fixed by link(), NUL terminated and live throughout this call.
        let result = unsafe {
            ShellExecuteW(
                null_mut(),
                w!("open"),
                wide.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if result as isize <= 32 {
            return Err("无法打开默认浏览器。".into());
        }
        Ok(())
    }

    pub(super) fn working_set() -> usize {
        let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb: size,
            ..Default::default()
        };
        // SAFETY: GetCurrentProcess returns a borrowed pseudo handle and the buffer has cb bytes.
        if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) } == 0 {
            return 0;
        }
        counters.WorkingSetSize
    }

    pub(super) fn registered(acceptance: bool) -> Option<(String, String)> {
        let key = if acceptance {
            w!(
                "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\TongCai.Classic.Workbench.Acceptance_is1"
            )
        } else {
            w!(
                "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\TongCai.Classic.Workbench_is1"
            )
        };
        let read = |name: PCWSTR| {
            let mut buf = [0u16; 4096];
            let mut size = size_of_val(&buf) as u32;
            // SAFETY: fixed subkeys, names and bounded wide buffer with byte size in/out.
            let status = unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    key,
                    name,
                    RRF_RT_REG_SZ | RRF_NOEXPAND | RRF_SUBKEY_WOW6464KEY,
                    null_mut(),
                    buf.as_mut_ptr().cast(),
                    &mut size,
                )
            };
            if status != ERROR_SUCCESS
                || size < 2
                || size as usize > size_of_val(&buf)
                || !size.is_multiple_of(2)
            {
                return None;
            }
            String::from_utf16(&buf[..size as usize / 2 - 1]).ok()
        };
        Some((read(w!("InstallLocation"))?, read(w!("UninstallString"))?))
    }
    pub(crate) fn read_run() -> Result<Option<String>, String> {
        let mut buf = [0u16; 1024];
        let mut bytes = size_of_val(&buf) as u32;
        // SAFETY: RegGetValueW bounds writes by bytes and only REG_SZ is accepted.
        let result = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                KEY,
                NAME,
                RRF_RT_REG_SZ | RRF_NOEXPAND,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match result {
            ERROR_FILE_NOT_FOUND => Ok(None),
            ERROR_SUCCESS if bytes >= 2 && bytes.is_multiple_of(2) => {
                let units = &buf[..bytes as usize / 2 - 1];
                String::from_utf16(units)
                    .map(Some)
                    .map_err(|_| "登录启动项格式无效。".into())
            }
            _ => Err("无法核实登录启动项，请检查系统权限。".into()),
        }
    }

    pub(crate) fn write_run(value: Option<&str>) -> Result<(), String> {
        let result = if let Some(command) = value {
            let data: Vec<_> = command.encode_utf16().chain([0]).collect();
            // SAFETY: the value includes its UTF-16 terminator and its byte size.
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    KEY,
                    NAME,
                    REG_SZ,
                    data.as_ptr().cast(),
                    size_of_val(&data[..]) as u32,
                )
            }
        } else {
            // SAFETY: only the fixed per-user value already matched by the caller is removed.
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME) }
        };
        if result == ERROR_SUCCESS || (value.is_none() && result == ERROR_FILE_NOT_FOUND) {
            Ok(())
        } else {
            Err("写入登录启动项失败，请检查系统权限。".into())
        }
    }
}

#[cfg(not(windows))]
mod platform {
    pub(super) fn registered(_: bool) -> Option<(String, String)> {
        None
    }
    pub(super) fn browse(_: &'static str) -> Result<(), String> {
        Err("此功能需要 Windows。".into())
    }
    pub(super) fn working_set() -> usize {
        0
    }
    pub(crate) fn read_run() -> Result<Option<String>, String> {
        Ok(None)
    }
    pub(crate) fn write_run(_: Option<&str>) -> Result<(), String> {
        Err("开机自启需要 Windows。".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_public_link_allowlist() {
        let repo = "https://github.com/paopaoluo/TongCaiAssistant";
        for (key, path) in [
            ("source", ""),
            ("community", "/discussions"),
            ("feedback", "/issues/new?template=bug_report.md"),
            ("releases", "/releases"),
        ] {
            assert_eq!(link(key).unwrap(), format!("{repo}{path}"));
        }
    }

    #[test]
    fn inno_requires_both_local_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("卸载");
        std::fs::create_dir(&dir).unwrap();
        let exe = dir.join("unins000.exe");
        std::fs::write(&exe, b"fake file").unwrap();
        let path = root.to_str().unwrap();
        let cmd = format!("\"{}\"", exe.display());
        assert_eq!(matching_uninstaller(root, path, &cmd), None);
        std::fs::write(exe.with_extension("dat"), b"fake data").unwrap();
        assert_eq!(matching_uninstaller(root, path, &cmd), Some(exe.clone()));
        let other = tempfile::tempdir().unwrap();
        assert!(matching_uninstaller(root, other.path().to_str().unwrap(), &cmd).is_none());
        assert!(matching_uninstaller(other.path(), path, &cmd).is_none());
        assert!(matching_uninstaller(root, path, &format!("{cmd} /flags")).is_none());
        let alt = dir.join("unins001.exe");
        std::fs::write(&alt, b"new").unwrap();
        std::fs::write(alt.with_extension("dat"), b"other").unwrap();
        assert_eq!(
            matching_uninstaller(root, path, alt.to_str().unwrap()),
            Some(alt)
        );
    }
}
