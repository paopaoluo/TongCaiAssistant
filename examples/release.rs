//! Maintainer signing and read-only release verification. No signing key is included in this tree.
#[path = "support/version.rs"]
mod version;

use sha2::{Digest, Sha256};
use std::{env, ffi::OsStr, path::Path};
use tongcai_assistant::{
    model::VERSION,
    store::{atomic_write, read_small},
};
const FILE: &str = "TongCaiAssistant-Setup-x64.exe";
const SUMS: &str = "SHA256SUMS.txt";

fn bundle_digest(bundle: &Path) -> Result<String, String> {
    let mut file = version::open_verified(bundle)?;
    if file.metadata().map_err(|e| e.to_string())?.len() >= 64 * 1024 * 1024 {
        return Err("公开更新包必须小于 64 MiB".into());
    }
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", hash.finalize()))
}
fn check_target(info: &tc_desktop::Release) -> Result<(), String> {
    if info.version != VERSION {
        return Err(format!(
            "本次目标版本为 {VERSION}，仓库最新正式版为 {}",
            info.version
        ));
    }
    if !info.available || !info.can_install {
        return Err("请提供早于现有正式版的版本号以测试下载，不安装".into());
    }
    Ok(())
}
fn expected_digest(raw: &OsStr) -> Result<&str, String> {
    raw.to_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| "期待的 SHA-256 必须为 64 位十六进制字符串".into())
}
fn check_download(actual: &str, expected: Option<&str>) -> Result<(), String> {
    if let Some(sum) = expected
        && !sum.eq_ignore_ascii_case(actual)
    {
        return Err(format!("下载包 SHA-256 不符，期待 {sum}，实际 {actual}"));
    }
    Ok(())
}
fn manifest(sum: &str, signature: &[u8]) -> String {
    let sig_sum = Sha256::digest(signature);
    format!("{sum}  {FILE}\n{sig_sum:x}  {FILE}.sig\n")
}
fn read_signature(dir: &Path, sum: &str) -> Result<Vec<u8>, String> {
    let sig = read_small(&dir.join(format!("{FILE}.sig")), 384)
        .map_err(|e| format!("无法读取发布签名：{e}"))?;
    if sig.len() != 384 {
        return Err("发布签名长度无效".into());
    }
    let recorded =
        read_small(&dir.join(SUMS), 4096).map_err(|e| format!("无法读取 {SUMS}：{e}"))?;
    if recorded != manifest(sum, &sig).as_bytes() {
        return Err(format!(
            "{SUMS} 与安装程序及签名的文件名、摘要或清单格式不符"
        ));
    }
    Ok(sig)
}
#[cfg(windows)]
fn sign(msg: &[u8]) -> Result<Vec<u8>, String> {
    use std::ptr::null;
    use windows_sys::Win32::Security::Cryptography::*;
    let key: Vec<u16> = "TongCaiAssistant.Release.v1"
        .encode_utf16()
        .chain([0])
        .collect();
    let mut provider = 0usize;
    let mut hash = 0usize;
    // SAFETY: the CSP owns the existing current-user key. We request a signature only;
    // all buffers outlive their corresponding CryptoAPI calls and releases.
    unsafe {
        if CryptAcquireContextW(
            &mut provider,
            key.as_ptr(),
            null(),
            PROV_RSA_AES,
            CRYPT_SILENT,
        ) == 0
        {
            return Err("当前 Windows 用户下没有此项目的签名密钥。普通构建不需要签名。".into());
        }
        let mut sig = vec![0; 384];
        let mut size = sig.len() as u32;
        let ok = CryptCreateHash(provider, CALG_SHA_256, 0, 0, &mut hash) != 0
            && CryptHashData(hash, msg.as_ptr(), msg.len() as u32, 0) != 0
            && CryptSignHashW(hash, AT_KEYEXCHANGE, null(), 0, sig.as_mut_ptr(), &mut size) != 0;
        if hash != 0 {
            CryptDestroyHash(hash);
        }
        CryptReleaseContext(provider, 0);
        if !ok || size != 384 {
            return Err("签名未完成".into());
        }
        sig.reverse();
        Ok(sig)
    }
}
#[cfg(not(windows))]
fn sign(_: &[u8]) -> Result<Vec<u8>, String> {
    Err("使用 Windows 发布环境".into())
}
fn main() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let usage = "用法：release --verify 目录、--sign 目录 或 --online 旧版本号 [期待的SHA-256]";
    let mode = args.next().ok_or(usage)?;
    let arg = args.next().ok_or("缺少目录或版本")?;
    let third = args.next();
    if args.next().is_some() || (third.is_some() && mode != "--online") {
        return Err(usage.into());
    }
    if mode == "--online" {
        let expected = third.as_deref().map(expected_digest).transpose()?;
        let info = tc_desktop::check_update(&arg.to_string_lossy())?;
        println!(
            "正式版 {}，有更新 {}，支持验签安装 {}",
            info.version, info.available, info.can_install
        );
        check_target(&info)?;
        let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let file = tc_desktop::download_update(
            temp.path(),
            &info,
            &std::sync::atomic::AtomicBool::new(false),
        )?;
        if !tc_desktop::verify_ready(temp.path(), &info, &file) {
            return Err("发布包签名未通过".into());
        }
        let sum = bundle_digest(&file)?;
        check_download(&sum, expected)?;
        println!("Verified {VERSION} {sum}");
        return Ok(());
    }
    if mode != "--verify" && mode != "--sign" {
        return Err(usage.into());
    }
    let dir = Path::new(&arg);
    let bundle = dir.join(FILE);
    let detached = dir.join(format!("{FILE}.sig"));
    let sum = bundle_digest(&bundle)?;
    let bytes = if mode == "--sign" {
        sign(format!("TongCaiAssistant\n{VERSION}\n{sum}\n").as_bytes())?
    } else {
        read_signature(dir, &sum)?
    };
    if !tc_desktop::verify_digest(VERSION, &sum, &bytes) {
        return Err("发布签名与现有公钥不符，停止".into());
    }
    if mode == "--sign" {
        atomic_write(&detached, &bytes)?;
        atomic_write(&dir.join(SUMS), manifest(&sum, &bytes).as_bytes())?;
        if read_signature(dir, &sum)? != bytes {
            return Err("写入的签名与核验结果不符".into());
        }
    }
    let index = dir.join("update.json");
    let expected = serde_json::json!({"product":"TongCaiAssistant","version":VERSION,"size":std::fs::metadata(&bundle).map_err(|e|e.to_string())?.len(),"sha256":sum});
    if mode == "--sign" {
        let bytes = serde_json::to_vec_pretty(&expected).map_err(|e| e.to_string())?;
        atomic_write(&index, &bytes)?;
    }
    let contents = std::fs::read(&index).map_err(|_| "缺少 update.json，请完整复制发布目录")?;
    if serde_json::from_slice::<serde_json::Value>(&contents)
        .ok()
        .as_ref()
        != Some(&expected)
    {
        return Err("本地更新摘要和安装包不一致".into());
    }
    let source =
        tc_desktop::UpdateSource::Folder(std::path::absolute(dir).map_err(|e| e.to_string())?);
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let info = source.check("0.0.0", &cancel)?;
    check_target(&info)?;
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = source.download(temp.path(), &info, &cancel)?;
    if !tc_desktop::verify_ready(temp.path(), &info, &path)
        || bundle_digest(&path)? != sum
        || source.check(VERSION, &cancel)?.available
    {
        return Err("共享目录更新自检失败".into());
    }
    println!("Verified {VERSION} {sum} (public signature, local update, current version)");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn supplied_sha256_is_required_to_match_even_with_uppercase_input() {
        let actual = "abcdef01".repeat(8);
        check_download(&actual, None).unwrap();
        let uppercase = actual.to_uppercase();
        let expected = expected_digest(OsStr::new(&uppercase)).unwrap();
        check_download(&actual, Some(expected)).unwrap();
        assert!(check_download(&"0".repeat(64), Some(expected)).is_err());
        for bad in ["", "abc", &"f".repeat(63), &"f".repeat(65), &"z".repeat(64)] {
            assert!(expected_digest(OsStr::new(bad)).is_err());
        }
    }

    #[test]
    fn the_manifest_must_match_both_files_exactly() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let signature = dir.join(format!("{FILE}.sig"));
        let list = dir.join("SHA256SUMS.txt");
        let sum = "a".repeat(64);
        let sig = [42; 384];
        fs::write(&signature, sig).unwrap();
        assert!(read_signature(dir, &sum).is_err(), "missing manifest");
        let sig_sum = format!("{:x}", Sha256::digest(sig));
        let correct = format!(
            "{sum}  TongCaiAssistant-Setup-x64.exe\n{sig_sum}  TongCaiAssistant-Setup-x64.exe.sig\n"
        );
        for bad in [
            String::new(),
            correct.replace(&sum, &"b".repeat(64)),
            correct.replace(&sig_sum, &"b".repeat(64)),
            correct.replace(".exe.sig", ".other.sig"),
            correct.replacen("  ", " ", 1),
            correct.lines().next().unwrap().to_owned(),
            correct.repeat(2),
            format!("{correct}{sum}  extra.exe\n"),
        ] {
            fs::write(&list, &bad).unwrap();
            assert!(read_signature(dir, &sum).is_err(), "{bad}");
        }
        fs::write(&list, correct).unwrap();
        assert_eq!(read_signature(dir, &sum).unwrap(), sig);
        fs::write(&signature, [43; 384]).unwrap();
        assert!(read_signature(dir, &sum).is_err());
    }

    #[test]
    fn an_exe_without_product_version_cannot_be_released() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join(FILE);
        fs::write(&file, b"MZ no version resource").unwrap();
        assert!(bundle_digest(&file).is_err());
    }

    #[test]
    fn an_installable_different_release_is_not_this_build() {
        let mut info = tc_desktop::Release::default();
        info.available = true;
        info.can_install = true;
        for version in ["2.2.0", "9999.0.0", "3.0.0-rc1"] {
            info.version = version.into();
            assert!(check_target(&info).is_err(), "{version}");
        }
        info.version = VERSION.into();
        check_target(&info).unwrap();
        info.can_install = false;
        assert!(check_target(&info).is_err());
    }
}
