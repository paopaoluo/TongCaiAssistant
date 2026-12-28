//! Alternative distribution channels. Only the user chooses the root; metadata cannot redirect a download.
use super::{
    Budget, Candidate, INSTALLER, LIMIT, PUBLIC_KEY, Release, SIGNATURE_SIZE, cache, http,
    metadata, signature,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "base",
    rename_all = "lowercase",
    deny_unknown_fields
)]
pub enum UpdateSource {
    #[default]
    Github,
    Folder(PathBuf),
    Https(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    product: String,
    version: String,
    sha256: String,
    size: u64,
}
fn split_url(base: &str) -> Result<(&str, String), String> {
    let invalid =
        "请输入不含登录信息、参数或端口的 HTTPS 目录地址，如 https://updates.example.org/tongcai";
    let rest = base.strip_prefix("https://").ok_or(invalid)?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    if host.is_empty()
        || host.len() > 253
        || host.split('.').any(|x| {
            x.is_empty()
                || x.len() > 63
                || x.starts_with('-')
                || x.ends_with('-')
                || !x.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(invalid.into());
    }
    let path = path.trim_end_matches('/');
    if path.len() > 1024
        || path.starts_with('/')
        || path.split('/').any(|s| {
            matches!(s, "." | "..")
                || !s
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-_~".contains(&c))
        })
    {
        return Err(invalid.into());
    }
    Ok((
        host,
        if path.is_empty() {
            "/".into()
        } else {
            format!("/{path}/")
        },
    ))
}
impl UpdateSource {
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Github => Ok(()),
            Self::Https(s) => split_url(s).map(|_| ()),
            Self::Folder(p) => {
                let name = p.to_string_lossy();
                if !p.is_absolute()
                    || name.starts_with(r"\\.\")
                    || name.starts_with(r"\\?\")
                    || name.len() > 2048
                    || name.chars().any(|c| c.is_control())
                {
                    return Err("请选择本机目录或已获准访问的共享文件夹。".into());
                }
                Ok(())
            }
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Self::Github => "GitHub 正式版",
            Self::Folder(_) => "本地或共享目录",
            Self::Https(_) => "自有 HTTPS 站点",
        }
    }
    fn source(&self, name: &str, budget: &Budget<'_>) -> Result<http::Response, String> {
        let timeout = budget.remaining()?;
        if name != "update.json" && name != INSTALLER && name != format!("{INSTALLER}.sig") {
            return Err("未知的更新文件".into());
        }
        match self {
            Self::Folder(dir) => {
                let file = dir.join(name);
                if !crate::files::file(&file) {
                    return Err(format!(
                        "更新目录中未找到有效的 {name}。请检查连接或复制完整的更新文件。"
                    ));
                }
                let mut options = File::options();
                options.read(true);
                #[cfg(windows)]
                {
                    use std::os::windows::fs::OpenOptionsExt;
                    options.share_mode(1).custom_flags(0x0020_0000);
                }
                let f = options
                    .open(&file)
                    .map_err(|_| format!("无法读取 {name}，请检查共享目录权限"))?;
                let size = f.metadata().map_err(|_| "读取更新文件失败")?.len();
                Ok(http::Response {
                    status: 200,
                    location: None,
                    length: Some(size),
                    body: Box::new(f),
                })
            }
            Self::Https(base) => {
                let (host, prefix) = split_url(base)?;
                let response = http::private_feed(host, &format!("{prefix}{name}"), timeout)?;
                if response.status != 200 {
                    return Err(format!(
                        "更新站点未直接提供 {name}，HTTP {}。不接受重定向。",
                        response.status
                    ));
                }
                Ok(response)
            }
            Self::Github => Err("请使用正式发布接口。".into()),
        }
    }
    fn signed_index(
        &self,
        current: &str,
        budget: &Budget<'_>,
        key: &str,
    ) -> Result<Release, String> {
        self.validate()?;
        let mut raw = vec![];
        budget.copy(self.source("update.json", budget)?, &mut raw, 8192, None)?;
        let index: Index =
            serde_json::from_slice(raw.strip_prefix(&[239, 187, 191]).unwrap_or(&raw))
                .map_err(|_| "更新说明格式错误。请确认目录中为完整的统材助手更新包。")?;
        if index.product != "TongCaiAssistant"
            || !(1..=LIMIT).contains(&index.size)
            || index.sha256.len() != 64
            || !index
                .sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err("更新清单的软件标识、大小或摘要不正确。".into());
        }
        let available = metadata::version(&index.version)? > metadata::version(current)?;
        let mut sig = vec![];
        budget.copy(
            self.source(&format!("{INSTALLER}.sig"), budget)?,
            &mut sig,
            SIGNATURE_SIZE as u64,
            Some(SIGNATURE_SIZE as u64),
        )?;
        if !signature::verify(key, &index.version, &index.sha256, &sig) {
            return Err("更新清单的版本和摘要没有通过发布签名校验。".into());
        }
        let candidate = available.then(|| Candidate {
            version: index.version.clone(),
            size: Some(index.size),
            digest: Some(index.sha256),
        });
        Ok(Release {
            version: index.version,
            notes: "发布版本与文件摘要已验签。再次核对安装包后才会安装。".into(),
            published: String::new(),
            available,
            can_install: available,
            candidate,
        })
    }
    pub fn check(&self, current: &str, cancel: &AtomicBool) -> Result<Release, String> {
        if self == &Self::Github {
            return super::check_update_cancellable(current, cancel);
        }
        self.signed_index(
            current,
            &Budget {
                cancel,
                deadline: Instant::now() + Duration::from_secs(25),
            },
            PUBLIC_KEY,
        )
    }
    pub fn download(
        &self,
        root: &Path,
        release: &Release,
        cancel: &AtomicBool,
    ) -> Result<PathBuf, String> {
        if self == &Self::Github {
            return super::download_update(root, release, cancel);
        }
        self.validate()?;
        let budget = Budget {
            cancel,
            deadline: Instant::now() + Duration::from_secs(180),
        };
        cache::download_from(PUBLIC_KEY, root, release, &budget, |name| {
            self.source(name, &budget)
        })
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::super::fixture::{KEY, SIGNATURE};
    use super::*;
    use base64::prelude::*;
    use sha2::{Digest, Sha256};
    fn prepare(dir: &Path) {
        let sum = format!("{:x}", Sha256::digest(b"abc"));
        let info = serde_json::json!({"product":"TongCaiAssistant","size":3,"version":"2.10.0","sha256":sum});
        std::fs::write(dir.join("update.json"), info.to_string()).unwrap();
        std::fs::write(dir.join(INSTALLER), b"abc").unwrap();
        std::fs::write(
            dir.join(format!("{INSTALLER}.sig")),
            BASE64_STANDARD.decode(SIGNATURE).unwrap(),
        )
        .unwrap();
    }
    #[test]
    fn folder_only_checks_signed_offline_index_and_installer() {
        let source = tempfile::tempdir().unwrap();
        prepare(source.path());
        let root = tempfile::tempdir().unwrap();
        let feed = UpdateSource::Folder(source.path().into());
        let stop = AtomicBool::new(false);
        let b = Budget {
            cancel: &stop,
            deadline: Instant::now() + Duration::from_secs(5),
        };
        let new = feed.signed_index("2.9.0", &b, KEY).unwrap();
        assert!(new.can_install);
        assert!(!feed.signed_index("2.10.0", &b, KEY).unwrap().available);
        assert!(!feed.signed_index("3.0.0", &b, KEY).unwrap().available);
        assert!(feed.check("2.0.0", &stop).is_err());
        let path =
            cache::download_from(KEY, root.path(), &new, &b, |file| feed.source(file, &b)).unwrap();
        assert!(cache::ready(KEY, root.path(), &new, &path));
        assert_eq!(std::fs::read(path).unwrap(), b"abc");
        std::fs::write(source.path().join(INSTALLER), b"abd").unwrap();
        let next = tempfile::tempdir().unwrap();
        assert!(
            cache::download_from(KEY, next.path(), &new, &b, |file| feed.source(file, &b)).is_err()
        );
        let broken = std::fs::read_to_string(source.path().join("update.json"))
            .unwrap()
            .replace("2.10.0", "3.0.1");
        std::fs::write(source.path().join("update.json"), broken).unwrap();
        assert!(feed.signed_index("1.0.0", &b, KEY).is_err());
    }
    #[test]
    fn explicit_https_path_rejects_redirectors_and_user_info() {
        assert_eq!(
            split_url("https://updates.example.org/abc/").unwrap().1,
            "/abc/"
        );
        for bad in [
            "http://example.org/",
            "https://user:pass@example.org",
            "https://server/a?token=xx",
            "https://server/#test",
            "https://server/a/../p",
            "https://server/%20",
            "https://s\\x",
            "https://server:1234",
            "https:///incomplete",
        ] {
            assert!(UpdateSource::Https(bad.into()).validate().is_err(), "{bad}")
        }
    }
    #[test]
    fn cancelled_before_query_never_opens_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let source = UpdateSource::Folder(dir.path().into());
        assert!(
            source
                .check("3.0.0", &AtomicBool::new(true))
                .unwrap_err()
                .contains("取消")
        )
    }
}
