//! Check the Windows version resource without executing the file.
use std::{fs::File, path::Path};

#[cfg(any(windows, test))]
fn check_identity(
    file: [u32; 2],
    product: [u32; 2],
    name: &str,
    expected: &str,
    product_name: &str,
) -> Result<(), String> {
    // Inno Setup pads its fixed-width ProductName field with trailing ASCII spaces.
    if name.trim_end_matches(' ') != product_name {
        return Err(format!("产品名称不符，实际为 {name:?}"));
    }
    for (label, [ms, ls]) in [("文件", file), ("产品", product)] {
        let actual = format!("{}.{}.{}.{}", ms >> 16, ms & 0xffff, ls >> 16, ls & 0xffff);
        if actual != format!("{expected}.0") {
            return Err(format!("{label}版本应为 {expected}.0，实际为 {actual}"));
        }
    }
    Ok(())
}

pub fn open_verified(path: &Path) -> Result<File, String> {
    open_verified_as(path, "统材助手")
}
#[cfg(windows)]
pub fn open_verified_as(path: &Path, product_name: &str) -> Result<File, String> {
    use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt};
    use std::ptr::null_mut;
    use tongcai_assistant::model::VERSION;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_SHARE_READ, GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FFI_SIGNATURE,
        VS_FIXEDFILEINFO, VerQueryValueW,
    };

    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    // Keep the same file read-locked through version lookup and the caller's digest.
    let file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&path)
        .map_err(|e| format!("无法打开 {}：{e}", path.display()))?;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the absolute path is NUL-terminated and the output has exactly size bytes.
    let size = unsafe { GetFileVersionInfoSizeW(wide.as_ptr(), null_mut()) };
    if !(1..=1_048_576).contains(&size) {
        return Err(format!("{} 没有有效的版本资源", path.display()));
    }
    let mut block = vec![0u8; size as usize];
    // SAFETY: the path and output buffer remain valid for this synchronous call.
    if unsafe { GetFileVersionInfoW(wide.as_ptr(), 0, size, block.as_mut_ptr().cast()) } == 0 {
        return Err(format!("无法读取 {} 的版本资源", path.display()));
    }
    let query = |key: &str, unit: usize| -> Result<&[u8], String> {
        let sub: Vec<u16> = key.encode_utf16().chain([0]).collect();
        let mut value = null_mut();
        let mut len = 0;
        // SAFETY: the API borrows the version block. Validate the returned range before use.
        let ok =
            unsafe { VerQueryValueW(block.as_ptr().cast(), sub.as_ptr(), &mut value, &mut len) };
        if ok == 0 || len == 0 {
            return Err(format!("缺少版本字段 {key}"));
        }
        // String lengths are in UTF-16 units. Other lengths are in bytes.
        (value as usize)
            .checked_sub(block.as_ptr() as usize)
            .and_then(|offset| block.get(offset..))
            .and_then(|tail| tail.get(..(len as usize).checked_mul(unit)?))
            .ok_or_else(|| format!("版本字段 {key} 长度异常"))
    };
    let fixed = query(r"\", 1)?;
    if fixed.len() < size_of::<VS_FIXEDFILEINFO>() {
        return Err("版本资源不完整".into());
    }
    // SAFETY: the slice holds a complete fixed record of integer fields, possibly unaligned.
    let info = unsafe { fixed.as_ptr().cast::<VS_FIXEDFILEINFO>().read_unaligned() };
    if info.dwSignature != VS_FFI_SIGNATURE as u32 {
        return Err("版本资源标识无效".into());
    }
    let (languages, trailing) = query(r"\VarFileInfo\Translation", 1)?.as_chunks::<4>();
    if !trailing.is_empty() {
        return Err("版本资源语言表无效".into());
    }
    for pair in languages {
        let lang = u16::from_le_bytes([pair[0], pair[1]]);
        let code = u16::from_le_bytes([pair[2], pair[3]]);
        let key = format!(r"\StringFileInfo\{lang:04x}{code:04x}\ProductName");
        let (raw, _) = query(&key, 2)?.as_chunks::<2>();
        let units: Vec<_> = raw.iter().copied().map(u16::from_le_bytes).collect();
        let name = String::from_utf16(&units).map_err(|_| "产品名称编码无效")?;
        check_identity(
            [info.dwFileVersionMS, info.dwFileVersionLS],
            [info.dwProductVersionMS, info.dwProductVersionLS],
            name.trim_end_matches('\0'),
            VERSION,
            product_name,
        )
        .map_err(|e| format!("{}：{e}", path.display()))?;
    }
    Ok(file)
}

#[cfg(not(windows))]
pub fn open_verified_as(_: &Path, _: &str) -> Result<File, String> {
    Err("发布程序的版本核对需要 Windows。".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inno_right_padded_product_names_match_only_the_whole_name() {
        let current = [0x0003_0000, 0];
        check_identity(
            current,
            current,
            "统材助手             ",
            "3.0.0",
            "统材助手",
        )
        .unwrap();
        for other in [
            " 统材助手",
            "统材助手  示例",
            "统材助手X",
            "统材助手\0X",
            "统材助手（自有材料库版）",
        ] {
            assert!(check_identity(current, current, other, "3.0.0", "统材助手").is_err());
        }
    }

    #[test]
    fn both_numeric_versions_and_the_product_name_must_match() {
        let wanted = [0x0003_000b, 0x0007_0000];
        let stale = [0x0003_000b, 0x0006_0000];
        check_identity(wanted, wanted, "统材助手", "3.11.7", "统材助手").unwrap();
        for (file, product, name) in [
            (stale, wanted, "统材助手"),
            (wanted, stale, "统材助手"),
            (wanted, [0x0003_000b, 0x0007_0001], "统材助手"),
            (wanted, wanted, "其他程序"),
            (wanted, wanted, ""),
        ] {
            assert!(check_identity(file, product, name, "3.11.7", "统材助手").is_err());
        }
    }
}
