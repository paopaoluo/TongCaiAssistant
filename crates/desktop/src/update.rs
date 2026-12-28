mod cache;
pub mod feed;
#[cfg(all(test, windows))]
mod fixture;
mod http;
mod metadata;
mod signature;
#[cfg(test)]
mod tests;

const PUBLIC_KEY: &str = include_str!("../../../assets/release-public.xml");
const SIGNATURE_SIZE: usize = 384;
const INSTALLER: &str = "TongCaiAssistant-Setup-x64.exe";
const LIMIT: u64 = 64 * 1024 * 1024 - 1;
const REPO: &str = "https://github.com/paopaoluo/TongCaiAssistant/releases";
const LATEST: &str = "https://api.github.com/repos/paopaoluo/TongCaiAssistant/releases/latest";

use http::{Budget, Native};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
struct Candidate {
    version: String,
    size: Option<u64>,
    digest: Option<String>,
}

/// UI data contains no actionable URLs. Download eligibility stays private and version-bound.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub published: String,
    pub available: bool,
    pub can_install: bool,
    #[serde(skip)]
    candidate: Option<Candidate>,
}

fn asset_url(version: &str, name: &str) -> String {
    format!("{REPO}/download/v{version}/{name}")
}

/// Blocking metadata check. Does not download an installer, register startup or change settings.
pub fn check_update(current_version: &str) -> Result<Release, String> {
    check_update_cancellable(current_version, &AtomicBool::new(false))
}

pub fn check_update_cancellable(
    current_version: &str,
    cancel: &AtomicBool,
) -> Result<Release, String> {
    let budget = Budget {
        cancel,
        deadline: Instant::now() + Duration::from_secs(25),
    };
    metadata::check(&Native, &budget, current_version)
}

impl Release {
    fn eligible(&self) -> Result<&Candidate, String> {
        self.candidate
            .as_ref()
            .filter(|asset| self.available && self.can_install && self.version == asset.version)
            .ok_or_else(|| "此版本没有可用的官方轻量安装包和签名。".into())
    }
}

/// Blocking download into root/Updates/vX.Y.Z. Returns a verified absolute path, never executes it.
pub fn download_update(
    root: &Path,
    release: &Release,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    let budget = Budget {
        cancel,
        deadline: Instant::now() + Duration::from_secs(180),
    };
    cache::download(&Native, PUBLIC_KEY, root, release, &budget)
}

/// Re-check the exact cache location, size, digest, version and signature offline.
pub fn verify_ready(root: &Path, release: &Release, path: &Path) -> bool {
    cache::ready(PUBLIC_KEY, root, release, path)
}

/// Check an installer digest and detached signature without contacting GitHub.
pub fn verify_digest(version_text: &str, digest: &str, signature: &[u8]) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
        && signature::verify(PUBLIC_KEY, version_text, digest, signature)
}
