use std::{fs, io, path::Path};

fn plain(path: &Path) -> io::Result<fs::Metadata> {
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Includes junctions and mount points, not only symbolic links.
        const REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & REPARSE_POINT != 0 {
            return Err(io::Error::other("不允许重解析点"));
        }
    }
    if meta.is_symlink() {
        return Err(io::Error::other("不允许链接"));
    }
    Ok(meta)
}

pub(crate) fn directory(path: &Path) -> bool {
    plain(path).is_ok_and(|m| m.is_dir())
}

pub(crate) fn file(path: &Path) -> bool {
    plain(path).is_ok_and(|m| m.is_file())
}

pub(crate) fn ensure_directory(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|_| "无法创建数据目录，请检查权限和磁盘空间。")?;
    if !directory(path) {
        return Err("数据目录不能使用链接或重解析点。".into());
    }
    Ok(())
}
