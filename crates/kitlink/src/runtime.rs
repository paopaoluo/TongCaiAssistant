//! Private WorkbenchKit distribution for the native host. These are release
//! artifacts, not a copy of a user's framework installation or preferences.
use crate::host::{directories, open_local, regular};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File},
    io::{self, Read, Seek},
    path::{Path, PathBuf},
};

pub const VERSION: &str = "1.3.0";
pub const SUBDIR: &str = "mcp/runtime";
pub const REPAIR: &str =
    "内置 AI 工作台文件缺失或损坏。请退出后重新运行统材助手安装包。离线复核和原生 MCP 仍可使用。";

/// Runtime allowlist, including the provider policy and redistribution notices.
/// Upgrade these pins together when changing the WorkbenchKit release.
pub const FILES: &[(&str, u64, &str)] = &[
    (
        "node.exe",
        103747400,
        "5cba0ea928508c65ddadefc0681d2fb6d95f1f3beea4428f04397631140ee8e5",
    ),
    (
        "wk.cjs",
        756916,
        "da3587c13b91755f1c5b0ccea46e4e3abb303c50543550dfac13a7205858e2c8",
    ),
    (
        "providers/dsh-readonly.yml",
        775,
        "dd3ffadc4e80aede2027511d75ad12aa9f54bb136e4e01f7ed8dedb863541484",
    ),
    (
        "NODE-LICENSE.txt",
        160555,
        "ed34dd8e3f0a78dbaf00d0444ce8e285b015b765379c2e17880455f70370f8e9",
    ),
    (
        "THIRD-PARTY.txt",
        15923,
        "cd92cf7708139fc794e72e011e635dd69eed319e6c5f909e31952a33d76c910a",
    ),
];

fn plain(root: &Path, name: &str, len: u64) -> bool {
    let file = root.join(name);
    file.parent().is_some_and(|dir| directories(dir, false))
        && regular(&file)
        && file.symlink_metadata().is_ok_and(|meta| meta.len() == len)
}

fn locate(app: &Path) -> Option<PathBuf> {
    let root = app.join(SUBDIR);
    FILES
        .iter()
        .all(|&(name, len, _)| plain(&root, name, len))
        .then_some(root)
}

/// Resolve exclusively relative to this executable. A machine-wide installation,
/// PATH or WORKBENCHKIT_HOME must not mask a broken/partial application install.
pub(crate) fn home() -> Option<PathBuf> {
    locate(env::current_exe().ok()?.parent()?)
}

fn read_verified(root: &Path, name: &str, len: u64, expected: &str) -> Result<File, String> {
    let failure = || format!("{REPAIR}（{name}）");
    if !plain(root, name, len) {
        return Err(failure());
    }
    let mut file = open_local(&root.join(name)).map_err(|_| failure())?;
    let mut hasher = Sha256::new();
    let read = io::copy(&mut (&mut file).take(len + 1), &mut hasher).map_err(|_| failure())?;
    if read != len || format!("{:x}", hasher.finalize()) != expected {
        return Err(failure());
    }
    file.rewind().map_err(|_| failure())?;
    Ok(file)
}

/// Hash on the worker thread before launch. Keep read handles open until
/// the child exits, including its CLI script and the read-only provider policy.
pub(crate) fn lock(root: &Path) -> Result<Vec<File>, String> {
    FILES
        .iter()
        .map(|&(name, len, sha)| read_verified(root, name, len, sha))
        .collect()
}

/// Used by the installer builder and the isolated smoke test. Only a new
/// destination is accepted, and no source subdirectory is copied recursively.
pub fn stage(source: &Path, destination: &Path) -> Result<(), String> {
    let source = std::path::absolute(source).map_err(|e| e.to_string())?;
    if !destination
        .parent()
        .is_some_and(|dir| directories(dir, false))
    {
        return Err("请先创建独立的本地打包目录。".into());
    }
    let mut inputs = lock(&source).map_err(|e|format!(
        "缺少匹配的 WorkbenchKit {VERSION} 发行文件，无法生成完整安装包。请核对 TC_WORKBENCHKIT_DIR。{e}"
    ))?;
    fs::create_dir(destination).map_err(|e| e.to_string())?;
    for (&(name, len, _), source) in FILES.iter().zip(inputs.iter_mut()) {
        let path = destination.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut file = File::create_new(&path).map_err(|e| e.to_string())?;
        if io::copy(source, &mut file).map_err(|e| e.to_string())? != len {
            return Err(format!("复制工作台文件失败 {name}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_files_are_fixed_relative_names() {
        let mut seen = std::collections::HashSet::new();
        for &(name, len, hash) in FILES {
            assert!(name.split('/').all(|s| {
                !s.is_empty()
                    && s != "."
                    && s != ".."
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
            }));
            assert!(seen.insert(name));
            assert!(len > 0 && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
        }
        for required in [
            "node.exe",
            "wk.cjs",
            "providers/dsh-readonly.yml",
            "NODE-LICENSE.txt",
            "THIRD-PARTY.txt",
        ] {
            assert!(seen.contains(required));
        }
    }

    #[cfg(windows)]
    #[test]
    fn an_external_install_cannot_mask_a_broken_bundle() {
        let tmp = tempfile::tempdir().unwrap();
        let host = tmp.path().join("统材助手 测试");
        let runtime = host.join(SUBDIR);
        assert!(locate(&host).is_none());
        for &(name, len, _) in FILES {
            let f = runtime.join(name);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            File::create(f).unwrap().set_len(len).unwrap();
        }
        assert_eq!(locate(&host).unwrap(), runtime);
        // Equal length alone is not evidence that the provider policy is intact.
        let (name, len, hash) = FILES[2];
        assert!(read_verified(&runtime, name, len, hash).is_err());
        fs::remove_file(runtime.join(name)).unwrap();
        assert!(locate(&host).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn verified_copy_is_rewound_and_failure_leaves_no_installable_directory() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("wk.cjs"), b"abc").unwrap();
        let mut file = read_verified(
            tmp.path(),
            "wk.cjs",
            3,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        )
        .unwrap();
        let mut result = Vec::new();
        file.read_to_end(&mut result).unwrap();
        assert_eq!(result, b"abc");
        let dest = tmp.path().join("new");
        assert!(stage(tmp.path(), &dest).is_err());
        assert!(!dest.exists());
    }
}
