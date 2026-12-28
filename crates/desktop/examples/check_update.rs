//! Explicit online check. No browser or installation is started.
fn main() -> Result<(), String> {
    let current = std::env::args().nth(1).ok_or("请指定比较版本，如 2.2.0")?;
    let info = tc_desktop::check_update(&current)?;
    println!(
        "正式版 {}，发布时间 {}，有更新 {}，支持安装 {}",
        info.version, info.published, info.available, info.can_install
    );
    Ok(())
}
