use crate::{files, system};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::Mutex,
};

const LIMIT: usize = 4096;
const FILENAME: &str = "preferences.json";
static SETTINGS_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub auto_update: bool,
    pub startup: bool,
    pub appearance: String,
    pub density: String,
    pub last_check: String,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            auto_update: false,
            startup: false,
            appearance: "modern".into(),
            density: "comfortable".into(),
            last_check: String::new(),
        }
    }
}

fn read_file(root: &Path) -> Option<Preferences> {
    let path = root.join(FILENAME);
    if !files::directory(root) || !files::file(&path) {
        return None;
    }
    let mut json = String::new();
    File::open(path)
        .ok()?
        .take((LIMIT + 1) as u64)
        .read_to_string(&mut json)
        .ok()?;
    if json.len() > LIMIT {
        return None;
    }
    let mut prefs: Preferences = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    if prefs.appearance != "classic" {
        prefs.appearance = "modern".into();
    }
    if prefs.density != "compact" {
        prefs.density = "comfortable".into();
    }
    Some(prefs)
}

fn startup_command() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|_| "无法定位当前应用程序。")?;
    let path = exe.to_str().ok_or("应用程序路径编码无效。")?;
    Ok(format!("\"{path}\" --startup"))
}

/// Reads v2 preferences. Normal mode checks actual startup registration, never enabling it.
/// Verification mode uses only the specified directory, including for the startup flag.
pub fn load_preferences(root: &Path, verify: bool) -> Preferences {
    let _guard = SETTINGS_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let mut prefs = read_file(root).unwrap_or_default();
    if !verify {
        prefs.startup = match (system::read_run(), startup_command()) {
            (Ok(Some(value)), Ok(command)) => value.eq_ignore_ascii_case(&command),
            _ => false,
        };
    }
    prefs
}

// Keep registration and the file consistent. Only change a value owned by this executable.
fn commit_with_startup(
    enabled: bool,
    command: &str,
    read: impl Fn() -> Result<Option<String>, String>,
    write: impl Fn(Option<&str>) -> Result<(), String>,
    persist: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let previous = read()?;
    let owned = previous
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case(command));
    if enabled == owned {
        return persist();
    }
    if enabled && previous.as_deref().is_some_and(|s| !s.is_empty()) {
        return Err("存在其他目录的统材助手启动项，未修改。请在 Windows 启动应用中核对。".into());
    }
    if enabled && command.encode_utf16().count() > 260 {
        return Err("安装路径太长，无法写入登录启动项。".into());
    }
    let requested = enabled.then_some(command);
    write(requested)?;
    let result = read().and_then(|actual| {
        if actual.as_deref() == requested {
            persist()
        } else {
            Err("登录启动项未成功写入。".into())
        }
    });
    if let Err(error) = result {
        // Re-check ownership before rollback in case another installation changed the value.
        match read() {
            Ok(now) if now.as_deref() == requested => write(previous.as_deref())?,
            Ok(now) if now == previous => {}
            _ => return Err(format!("{error} 请核对 Windows 登录启动项。")),
        }
        return Err(error);
    }
    Ok(())
}

/// Change the login registration only in response to an explicit click on that switch.
pub fn set_startup(root: &Path, prefs: &Preferences, verify: bool) -> Result<(), String> {
    persist_settings(root, prefs, !verify)
}
/// Ordinary preference changes and check timestamps never read or rewrite the Windows Run value.
pub fn save_preferences(root: &Path, prefs: &Preferences, _verify: bool) -> Result<(), String> {
    persist_settings(root, prefs, false)
}
fn persist_settings(
    root: &Path,
    prefs: &Preferences,
    change_registration: bool,
) -> Result<(), String> {
    let _guard = SETTINGS_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    if !matches!(prefs.appearance.as_str(), "modern" | "classic") {
        return Err("未知外观。".into());
    }
    if !matches!(prefs.density.as_str(), "comfortable" | "compact") {
        return Err("未知表格行距。".into());
    }
    let json = serde_json::to_vec(prefs).map_err(|_| "无法编码偏好设置。")?;
    if json.len() > LIMIT {
        return Err("偏好设置超过 4096 字节。".into());
    }
    files::ensure_directory(root)?;
    let path = root.join(FILENAME);
    if path.symlink_metadata().is_ok() && !files::file(&path) {
        return Err("设置文件不能使用目录、链接或重解析点。".into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(root).map_err(|_| "无法创建临时设置文件。")?;
    tmp.write_all(&json)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|_| "无法写入偏好设置。")?;
    let persist = || {
        tmp.persist(&path)
            .map(|_| ())
            .map_err(|_| "无法替换偏好设置文件。".into())
    };
    if !change_registration {
        return persist();
    }
    commit_with_startup(
        prefs.startup,
        &startup_command()?,
        system::read_run,
        system::write_run,
        persist,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[test]
    fn explicit_opt_in_opt_out_and_rollback_use_only_mock_registry() {
        let run = RefCell::new(None::<String>);
        let writes = Cell::new(0);
        let read = || Ok(run.borrow().clone());
        let write = |value: Option<&str>| {
            writes.set(writes.get() + 1);
            run.replace(value.map(str::to_owned));
            Ok(())
        };
        let cmd = r#""C:\Demo App\统材助手.exe" --startup"#;
        let save = |enable| commit_with_startup(enable, cmd, read, write, || Ok(()));
        save(false).unwrap();
        assert_eq!(writes.get(), 0);
        save(true).unwrap();
        save(true).unwrap();
        assert_eq!(writes.get(), 1);
        assert_eq!(run.borrow().as_deref(), Some(cmd));
        assert!(
            commit_with_startup(false, cmd, read, write, || Err("磁盘空间不足".into())).is_err()
        );
        assert_eq!(run.borrow().as_deref(), Some(cmd));
        save(false).unwrap();
        assert_eq!(*run.borrow(), None);
        run.replace(Some("another installation".into()));
        assert!(save(true).is_err());
        save(false).unwrap();
        assert_eq!(run.borrow().as_deref(), Some("another installation"));
        assert_eq!(writes.get(), 4);
    }

    #[test]
    fn oversized_command_never_writes_anything() {
        let result = commit_with_startup(
            true,
            &"a".repeat(261),
            || Ok(None),
            |_| panic!(),
            || panic!(),
        );
        assert!(result.unwrap_err().contains("太长"));
    }
}
