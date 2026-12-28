use super::{
    Budget, Candidate, INSTALLER, LIMIT, Release, SIGNATURE_SIZE, asset_url, http::Transport,
    signature,
};
use crate::files;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};

static PUBLISH: Mutex<()> = Mutex::new(());

struct Cache {
    root: PathBuf,
    updates: PathBuf,
    folder: PathBuf,
}

impl Cache {
    fn new(root: &Path, asset: &Candidate) -> Result<Self, String> {
        let root = std::path::absolute(root).map_err(|_| "数据目录路径无效。")?;
        let updates = root.join("Updates");
        let folder = updates.join(format!("v{}", asset.version));
        Ok(Self {
            root,
            updates,
            folder,
        })
    }

    fn safe(&self) -> bool {
        files::directory(&self.root) && files::directory(&self.updates)
    }
}

fn open_checked(path: &Path) -> Result<File, String> {
    if !files::file(path) {
        return Err("更新文件不存在，或使用了链接。".into());
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ only; do not dereference a last-moment replacement link.
        opts.share_mode(1).custom_flags(0x0020_0000);
    }
    opts.open(path).map_err(|_| "无法读取更新文件。".into())
}

fn verify_pair(
    folder: &Path,
    key: &str,
    asset: &Candidate,
    budget: Option<&Budget<'_>>,
) -> Result<(), String> {
    if !files::directory(folder) {
        return Err("更新缓存目录不存在或使用了链接。".into());
    }
    let mut setup = open_checked(&folder.join(INSTALLER))?;
    let sig = open_checked(&folder.join(format!("{INSTALLER}.sig")))?;
    let size = setup.metadata().map_err(|_| "无法读取安装包大小。")?.len();
    if !(1..=LIMIT).contains(&size) || asset.size.is_some_and(|n| n != size) {
        return Err("缓存安装包大小不符。".into());
    }
    let mut bytes = Vec::new();
    sig.take(SIGNATURE_SIZE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "无法读取更新签名。")?;
    if bytes.len() != SIGNATURE_SIZE {
        return Err("更新签名长度无效。".into());
    }
    let mut hash = Sha256::new();
    let mut buf = vec![0; 64 * 1024];
    let mut total = 0;
    loop {
        if let Some(time) = budget {
            time.remaining()?;
        }
        let n = setup.read(&mut buf).map_err(|_| "读取安装包失败。")?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > size {
            return Err("安装包大小已改变。".into());
        }
        hash.update(&buf[..n]);
    }
    let digest = format!("{:x}", hash.finalize());
    if total != size
        || asset
            .digest
            .as_ref()
            .is_some_and(|expected| expected != &digest)
    {
        return Err("安装包与发布摘要不符。".into());
    }
    if !signature::verify(key, &asset.version, &digest, &bytes) {
        return Err("更新包签名校验失败，已拒绝此安装包。".into());
    }
    Ok(())
}

pub(super) fn ready(key: &str, root: &Path, release: &Release, path: &Path) -> bool {
    let Ok(asset) = release.eligible() else {
        return false;
    };
    let Ok(cache) = Cache::new(root, asset) else {
        return false;
    };
    path.as_os_str() == cache.folder.join(INSTALLER).as_os_str()
        && cache.safe()
        && verify_pair(&cache.folder, key, asset, None).is_ok()
}

// An old, invalid pair may be replaced. Never recursively erase a user's directory.
fn remove_invalid_pair(folder: &Path) -> Result<(), String> {
    let fail = "更新缓存中有其他文件或正在使用，请检查后再试。";
    if !files::directory(folder) {
        return Err("更新缓存不能使用链接或重解析点。".into());
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(folder).map_err(|_| fail)? {
        let path = entry.map_err(|_| fail)?.path();
        if (path != folder.join(INSTALLER) && path != folder.join(format!("{INSTALLER}.sig")))
            || !files::file(&path)
        {
            return Err(fail.into());
        }
        paths.push(path);
    }
    for path in paths {
        fs::remove_file(path).map_err(|_| fail)?;
    }
    fs::remove_dir(folder).map_err(|_| fail.into())
}

pub(super) fn download(
    http: &impl Transport,
    key: &str,
    root: &Path,
    release: &Release,
    budget: &Budget<'_>,
) -> Result<PathBuf, String> {
    let asset = release.eligible()?;
    download_from(key, root, release, budget, |name| {
        budget.asset(http, asset_url(&asset.version, name))
    })
}

pub(super) fn download_from(
    key: &str,
    root: &Path,
    release: &Release,
    budget: &Budget<'_>,
    mut read: impl FnMut(&str) -> Result<super::http::Response, String>,
) -> Result<PathBuf, String> {
    budget.remaining()?;
    let asset = release.eligible()?;
    let cache = Cache::new(root, asset)?;
    let target = cache.folder.join(INSTALLER);
    if cache.safe() && verify_pair(&cache.folder, key, asset, Some(budget)).is_ok() {
        budget.remaining()?;
        return Ok(target);
    }
    budget.remaining()?;
    files::ensure_directory(&cache.root)?;
    files::ensure_directory(&cache.updates)?;
    let stage = tempfile::Builder::new()
        .prefix("download-")
        .suffix(".part")
        .tempdir_in(&cache.updates)
        .map_err(|_| "无法创建更新临时目录。")?;
    for (name, limit, expected) in [
        (
            format!("{INSTALLER}.sig"),
            SIGNATURE_SIZE as u64,
            Some(SIGNATURE_SIZE as u64),
        ),
        (INSTALLER.to_owned(), LIMIT, asset.size),
    ] {
        budget.remaining()?;
        let response = read(&name)?;
        let mut file =
            File::create_new(stage.path().join(&name)).map_err(|_| "无法创建更新文件。")?;
        budget.copy(response, &mut file, limit, expected)?;
        file.sync_all()
            .map_err(|_| "无法保存更新文件，请检查磁盘空间。")?;
    }
    verify_pair(stage.path(), key, asset, Some(budget))?;

    // Publish both verified files together with a same-volume rename. On cancellation or
    // failure the unique temporary directory is dropped with its unfinished contents.
    let _guard = PUBLISH.lock().unwrap_or_else(|err| err.into_inner());
    budget.remaining()?;
    if !cache.safe() || !files::directory(stage.path()) {
        return Err("更新缓存目录已改变。".into());
    }
    if cache.folder.symlink_metadata().is_ok() {
        if verify_pair(&cache.folder, key, asset, Some(budget)).is_ok() {
            budget.remaining()?;
            return Ok(target);
        }
        budget.remaining()?;
        remove_invalid_pair(&cache.folder)?;
    }
    fs::rename(stage.path(), &cache.folder).map_err(|_| "无法保存已验证的更新包。")?;
    let _ = stage.keep();
    Ok(target)
}
