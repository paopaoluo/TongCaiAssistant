//! UTF-8 单行进程适配器。传入 --mcp 时切换为独立的只读 MCP stdio。
mod mcp;

use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};
use tc_workbench::dispatch;

#[cfg(windows)]
fn user_root() -> Option<PathBuf> {
    use std::{
        ffi::{OsString, c_void},
        os::windows::ffi::OsStringExt,
    };
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetFolderPathW(
            hwnd: *mut c_void,
            folder: i32,
            token: *mut c_void,
            flags: u32,
            path: *mut u16,
        ) -> i32;
    }
    // Query the current user's local application data, independent of client-supplied env and cwd.
    const CSIDL_LOCAL_APPDATA: i32 = 0x001c;
    let mut buf = [0u16; 260];
    // SAFETY: API writes at most MAX_PATH UTF-16 units, no directory creation flag.
    let hr = unsafe {
        SHGetFolderPathW(
            std::ptr::null_mut(),
            CSIDL_LOCAL_APPDATA,
            std::ptr::null_mut(),
            0,
            buf.as_mut_ptr(),
        )
    };
    if hr != 0 {
        return None;
    }
    let n = buf.iter().position(|u| *u == 0)?;
    let base = PathBuf::from(OsString::from_wide(&buf[..n]));
    base.is_absolute().then(|| base.join("TongCaiClassic"))
}
#[cfg(not(windows))]
fn user_root() -> Option<PathBuf> {
    None
}

fn options() -> Option<(bool, PathBuf)> {
    let mut args = std::env::args_os().skip(1).peekable();
    let mcp = args.next_if(|s| s == "--mcp").is_some();
    #[cfg(debug_assertions)]
    if args.next_if(|s| s == "--qa-id").is_some() {
        // Tests supply a random identifier, never a path. This branch is absent in release binaries.
        let id = args.next()?.into_string().ok()?;
        if args.next().is_some() || id.len() != 24 || !id.bytes().all(|c| c.is_ascii_alphanumeric())
        {
            return None;
        }
        return Some((
            mcp,
            std::env::temp_dir().join(format!("tc-workbench-qa-{id}")),
        ));
    }
    if args.next().is_some() {
        return None;
    }
    Some((mcp, user_root()?))
}

fn process(root: &Path, message: &Value) -> Value {
    let Some(id) = message["id"].as_u64() else {
        return json!({"id":null,"error":"BAD_REQUEST"});
    };
    if !message.as_object().is_some_and(|m| m.len() == 2) || !message["request"].is_object() {
        return json!({"id":id,"error":"BAD_REQUEST"});
    }
    match dispatch(root, &message["request"]) {
        Ok(result) => json!({"id":id,"result":result}),
        Err(error) => json!({"id":id,"error":error}),
    }
}

fn run(root: &Path, mcp: bool) -> io::Result<()> {
    const MAX_LINE: usize = 64 * 1024;
    let mut server = mcp::Server::default();
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        if Read::by_ref(&mut input)
            .take((MAX_LINE + 1) as u64)
            .read_until(b'\n', &mut line)?
            == 0
        {
            return Ok(());
        }
        let oversized = line.len() > MAX_LINE;
        let parsed = if oversized {
            None
        } else {
            serde_json::from_slice::<Value>(&line).ok()
        };
        let response = match parsed {
            Some(v) if mcp => server.respond(root, &v),
            Some(v) => Some(process(root, &v)),
            None if mcp => Some(mcp::error(&Value::Null, -32700, "无法读取 JSON 请求")),
            None => Some(json!({"id":null,"error":"BAD_REQUEST"})),
        };
        if let Some(reply) = response {
            serde_json::to_writer(&mut output, &reply)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
        if oversized {
            return Ok(());
        }
    }
}

// Keep the installer from replacing the executable while an independent MCP client is connected.
#[cfg(windows)]
struct WorkerGuard(*mut std::ffi::c_void);
#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(
        sa: *const std::ffi::c_void,
        owned: i32,
        name: *const u16,
    ) -> *mut std::ffi::c_void;
    fn CloseHandle(h: *mut std::ffi::c_void) -> i32;
}
#[cfg(windows)]
impl WorkerGuard {
    fn acquire() -> Option<Self> {
        let name: Vec<u16> = r"Local\TongCaiWorkbenchWorker"
            .encode_utf16()
            .chain([0])
            .collect();
        // SAFETY: the NUL-terminated name lives through the call. Concurrent workers may share it.
        let h = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        (!h.is_null()).then_some(Self(h))
    }
}
#[cfg(windows)]
impl Drop for WorkerGuard {
    fn drop(&mut self) {
        // SAFETY: only an owned handle returned by CreateMutexW is released.
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}
fn main() -> ExitCode {
    #[cfg(windows)]
    let Some(_guard) = WorkerGuard::acquire() else {
        return ExitCode::from(3);
    };
    let Some((mcp, root)) = options() else {
        return ExitCode::from(2);
    };
    if run(&root, mcp).is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
