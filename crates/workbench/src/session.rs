//! 会话由宿主独占的文件锁授权。Windows 在最后一个句柄关闭时删除临时文件，
//! 即使宿主异常退出，也不能仅凭旧文件或旧版本恢复授权。
use crate::summary;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata, OpenOptions, TryLockError},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

const LIMIT: u64 = 32 * 1024;
const DENIED: &str = "ACCESS_DENIED";
const NAME: &str = "selection-v1.json";

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{
        ffi::c_void,
        os::windows::{
            fs::{MetadataExt, OpenOptionsExt},
            io::AsRawHandle,
        },
        path::Prefix,
    };
    const OPEN_REPARSE: u32 = 0x00200000;
    const BACKUP_SEMANTICS: u32 = 0x02000000;
    const DELETE_ON_CLOSE: u32 = 0x04000000;
    const TEMPORARY: u32 = 0x100;
    const READ_ATTRIBUTES: u32 = 0x80;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LockFile(file: *mut c_void, lo: u32, hi: u32, len_lo: u32, len_hi: u32) -> i32;
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    pub(super) fn local_path(p: &Path) -> bool {
        let Some(Component::Prefix(prefix)) = p.components().next() else {
            return false;
        };
        let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix.kind() else {
            return false;
        };
        let root = [drive as u16, 58, 92, 0];
        // SAFETY: NUL-terminated drive root lives through this synchronous call.
        matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6)
    }
    pub(super) fn linked(m: &Metadata) -> bool {
        m.file_attributes() & 0x400 != 0
    }
    pub(super) fn pin(p: &Path) -> io::Result<File> {
        // Pin every ancestor against rename while the session or a read is active.
        let dir = OpenOptions::new()
            .read(true)
            .access_mode(READ_ATTRIBUTES)
            .share_mode(3)
            .custom_flags(OPEN_REPARSE | BACKUP_SEMANTICS)
            .open(p)?;
        let m = dir.metadata()?;
        if !m.is_dir() || linked(&m) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(dir)
    }
    pub(super) fn open(p: &Path, create: bool) -> io::Result<File> {
        let mut opts = OpenOptions::new();
        opts.read(true);
        if create {
            opts.create_new(true)
                .write(true)
                .share_mode(1)
                .attributes(TEMPORARY)
                .custom_flags(OPEN_REPARSE | DELETE_ON_CLOSE);
        } else {
            opts.share_mode(7).custom_flags(OPEN_REPARSE);
        }
        opts.open(p)
    }
    pub(super) fn publish(f: &File) -> io::Result<()> {
        // Lock one byte *outside* the bounded JSON. Windows enforces range locks on reads.
        // A reader probes the entire range with a shared lock and may read only on WouldBlock.
        // SAFETY: f owns the valid handle for the entire call. Closing f releases the byte lock.
        if unsafe { LockFile(f.as_raw_handle(), LIMIT as u32 + 1, 0, 1, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(windows)]
use windows::{linked, local_path, open, pin, publish};

#[cfg(not(windows))]
fn local_path(p: &Path) -> bool {
    p.is_absolute()
}
#[cfg(not(windows))]
fn linked(m: &Metadata) -> bool {
    m.is_symlink()
}
#[cfg(not(windows))]
fn pin(p: &Path) -> io::Result<File> {
    let meta = fs::symlink_metadata(p)?;
    if !meta.is_dir() || linked(&meta) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    File::open(p)
}
#[cfg(not(windows))]
fn open(p: &Path, create: bool) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .create_new(create)
        .write(create)
        .mode(0o600)
        .open(p)
}
#[cfg(not(windows))]
fn publish(f: &File) -> io::Result<()> {
    f.try_lock().map_err(io::Error::from)
}

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}
fn directory(root: &Path, create: bool) -> io::Result<(PathBuf, Vec<File>)> {
    if !root.is_absolute() || !local_path(root) || root.file_name().is_none() {
        return Err(denied());
    }
    let mut pins = Vec::new();
    let mut path = PathBuf::new();
    for part in root.components() {
        path.push(part);
        match part {
            Component::Normal(name) => {
                let name = name.to_string_lossy();
                if name.contains(':') || name.ends_with(['.', ' ']) {
                    return Err(denied());
                }
                pins.push(pin(&path)?);
            }
            Component::Prefix(_) | Component::RootDir => {}
            _ => return Err(denied()),
        }
    }
    path.push("Workbench");
    if create {
        match fs::create_dir(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    pins.push(pin(&path)?);
    Ok((path.join(NAME), pins))
}

/// 持有即授权。先释放旧实例再分享新选区，不会覆盖并行窗口的有效授权。
#[must_use = "请在共享期间保留 Share，释放后会撤销授权"]
pub struct Share {
    revision: String,
    _lease: File,
    _directories: Vec<File>,
    #[cfg(not(windows))]
    path: PathBuf,
}

impl std::fmt::Debug for Share {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Share").finish_non_exhaustive()
    }
}

impl Share {
    pub fn start(root: &Path, revision: &str, summary: &Value) -> Result<Self, String> {
        if revision.trim().is_empty() || revision.len() > 8192 {
            return Err("请刷新管段版本".into());
        }
        summary::validate(summary)?;
        let mut digest = Sha256::new();
        digest.update(tc_mto::uid());
        digest.update(revision.as_bytes());
        digest.update([0]);
        digest.update(summary.to_string().as_bytes());
        let revision = format!("{:x}", digest.finalize());
        let packet = json!({"revision":revision,"summary":summary}).to_string();
        if packet.len() > LIMIT as usize {
            return Err("管段摘要过大".into());
        }
        let (path, directories) = directory(root, true).map_err(|_| "无法安全打开本机共享目录")?;
        let file = open(&path, true).map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                "已有共享会话，请先关闭原共享"
            } else {
                "无法创建本机共享会话"
            }
        })?;
        let mut share = Self {
            revision,
            _lease: file,
            _directories: directories,
            #[cfg(not(windows))]
            path,
        };
        share
            ._lease
            .write_all(packet.as_bytes())
            .and_then(|()| share._lease.flush())
            .and_then(|()| publish(&share._lease))
            .map_err(|_| "无法建立共享会话")?;
        Ok(share)
    }
    /// 以这个不含工程标识的版本与工作台通信。重新共享相同管段也会生成新版本。
    pub fn revision(&self) -> &str {
        &self.revision
    }
}

#[cfg(not(windows))]
impl Drop for Share {
    fn drop(&mut self) {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(lease), Ok(meta)) = (self._lease.metadata(), fs::symlink_metadata(&self.path))
            && lease.dev() == meta.dev()
            && lease.ino() == meta.ino()
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn live(file: &File) -> io::Result<bool> {
    match file.try_lock_shared() {
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(e)) => Err(e),
        Ok(()) => {
            file.unlock()?;
            Ok(false)
        }
    }
}

fn snapshot(root: &Path) -> io::Result<Option<(String, Value)>> {
    let (path, _pins) = directory(root, false)?;
    let meta = fs::symlink_metadata(&path)?;
    if linked(&meta) || !meta.is_file() || meta.len() > LIMIT {
        return Err(denied());
    }
    let mut file = open(&path, false)?;
    let meta = file.metadata()?;
    if linked(&meta) || !meta.is_file() || meta.len() > LIMIT {
        return Err(denied());
    }
    if !live(&file)? {
        return Ok(None);
    }
    let mut data = Vec::with_capacity(meta.len() as usize);
    Read::by_ref(&mut file)
        .take(LIMIT + 1)
        .read_to_end(&mut data)?;
    if data.len() > LIMIT as usize {
        return Err(denied());
    }
    let mut packet: Value = serde_json::from_slice(&data).map_err(|_| denied())?;
    if !summary::exact(&packet, &["revision", "summary"]) {
        return Err(denied());
    }
    let revision = packet["revision"]
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or_else(denied)?
        .to_owned();
    summary::validate(&packet["summary"]).map_err(|_| denied())?;
    if !live(&file)? {
        return Ok(None);
    }
    Ok(Some((revision, packet["summary"].take())))
}

pub(crate) fn read(root: &Path) -> Result<Option<(String, Value)>, String> {
    match snapshot(root) {
        Ok(v) => Ok(v),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(DENIED.into()),
    }
}
