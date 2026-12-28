#![cfg_attr(windows, windows_subsystem = "windows")]
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tongcai_assistant::{app::App, model::*, preferences, theme, verify};
#[cfg(windows)]
mod windows {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE},
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN},
    };
    pub struct Instance(HANDLE);
    impl Drop for Instance {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    pub fn single(test: bool) -> Result<Instance, String> {
        let name: Vec<u16> = if test {
            r"Local\TongCaiClassicQA"
        } else {
            r"Local\TongCaiClassic"
        }
        .encode_utf16()
        .chain([0])
        .collect();
        // SAFETY: name is NUL-terminated. Owned kernel handle is closed in Drop.
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if h.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            let lock = Instance(h);
            if exists {
                Err("统材助手已打开，请切换到现有窗口。".into())
            } else {
                Ok(lock)
            }
        }
    }
    pub fn small() -> bool {
        // Evaluate available size in logical points, not only monitor pixels.
        let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() }.max(96);
        unsafe {
            (GetSystemMetrics(SM_CXSCREEN) as u32) * 96 < 1420 * dpi
                || (GetSystemMetrics(SM_CYSCREEN) as u32) * 96 < 955 * dpi
        }
    }
    pub fn warn(s: &str) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        let title = wide("统材助手");
        let message = wide(s);
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                message.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}
#[cfg(not(windows))]
mod windows {
    pub fn single(_: bool) -> Result<(), String> {
        Ok(())
    }
    pub fn small() -> bool {
        false
    }
    pub fn warn(s: &str) {
        eprintln!("{s}")
    }
}

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    let test = args.iter().any(|x| x == "--verify");
    let startup = !test && args.iter().any(|x| x == "--startup");
    let root = if test {
        std::env::temp_dir().join("TongCaiRustQA")
    } else {
        let Some(path) = std::env::var_os("LOCALAPPDATA") else {
            windows::warn("当前 Windows 用户的本地应用目录不可用。");
            return;
        };
        PathBuf::from(path).join("TongCaiClassic")
    };
    std::panic::set_hook({
        let p = root.clone();
        Box::new(move |panic| {
            let _ = std::fs::create_dir_all(&p);
            let _ = std::fs::write(p.join("rust-error.log"), format!("{}  {panic}", now()));
        })
    });
    if let Err(error) = launch(&root, test, startup) {
        let _ = std::fs::create_dir_all(&root);
        let _ = std::fs::write(root.join("startup-error.log"), &error);
        if !test && !startup {
            windows::warn(&error)
        }
        std::process::exit(1)
    }
}
fn launch(root: &std::path::Path, test: bool, startup: bool) -> Result<()> {
    let instance = windows::single(test)?;
    let dir = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or("无法定位应用目录")?
        .to_path_buf();
    let library = dir.join("data").join("materials.json");
    let plan = Arc::new(Mutex::new(None));
    let mut app = App::new(root, Some(&library), test, plan.clone())?;
    if test {
        app.verify = Some(verify::Capture::new(root.to_owned()));
    }
    let size = verify::viewport_size(test);
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size(size)
        .with_min_inner_size([730., 438.])
        .with_icon(theme::app_icon(128))
        .with_active(!test && !startup)
        .with_taskbar(!test)
        .with_maximized(!test && !startup && windows::small());
    let viewport = if test {
        viewport.with_position([-29000., -26000.])
    } else {
        viewport
    };
    let options = eframe::NativeOptions {
        viewport,
        centered: !test,
        persist_window: false,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "统材助手",
        options,
        Box::new(move |cc| {
            theme::configure(&cc.egui_ctx);
            if startup {
                cc.egui_ctx
                    .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| format!("无法启动图形工作台，请确认显示驱动支持 OpenGL。{e}"))?;
    drop(instance);
    let action = plan.lock().map_err(|_| "读取退出状态失败")?.take();
    if let Some(action) = action {
        preferences::launch_after_exit(root, action)?;
    }
    Ok(())
}
