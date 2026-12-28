use super::{Result, Value, policy::Policy, runtime};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File},
    io::{self, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const MANIFEST: &str = "请使用统材助手安装目录中的 mcp/workbench.json 和配套的 Rust 适配器。";
const BUSY: &str = "该应用已有工作台会话，不能复用。请先关闭原面板。";
const OFFLINE: &str = "工作台服务已退出，请重新打开。";
const TIMED_OUT: &str = "WorkbenchKit 启动或自检超时，请稍后重试。";

fn local(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        path.is_absolute()
            && matches!(path.components().next(),
            Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

fn ordinary(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // This includes directory junctions as well as symbolic links.
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.is_symlink()
}

// Check named ancestors only. A fresh WorkbenchKit run directory may not exist yet.
pub(crate) fn directories(dir: &Path, allow_missing: bool) -> bool {
    local(dir)
        && dir.ancestors().all(|p| match p.symlink_metadata() {
            Ok(meta) => meta.is_dir() && ordinary(&meta),
            Err(e) => allow_missing && e.kind() == io::ErrorKind::NotFound,
        })
}
pub(crate) fn regular(file: &Path) -> bool {
    file.symlink_metadata()
        .is_ok_and(|m| m.is_file() && ordinary(&m))
}

pub(crate) fn open_local(path: &Path) -> Result<File> {
    if !regular(path) {
        return Err(MANIFEST.into());
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Open the final component itself. Keep it read-only throughout the host's use.
        options.share_mode(1).custom_flags(0x0020_0000);
    }
    let file = options.open(path).map_err(|_| MANIFEST)?;
    if !file.metadata().is_ok_and(|m| m.is_file() && ordinary(&m)) {
        return Err(MANIFEST.into());
    }
    Ok(file)
}

pub(crate) struct Manifest {
    path: PathBuf,
    _file: File,
    _adapter: File,
    pub(crate) policy: Policy,
}

impl Manifest {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let app = env::current_exe().map_err(|_| MANIFEST)?;
        let mcp = app.parent().ok_or(MANIFEST)?.join("mcp");
        let expected = mcp.join("workbench.json");
        // Never resolve or stat a caller-supplied path outside our application.
        if !local(path) || path != expected || !directories(&mcp, false) {
            return Err(MANIFEST.into());
        }
        let file = open_local(&expected)?;
        let mut bytes = Vec::new();
        (&file)
            .take(262145)
            .read_to_end(&mut bytes)
            .map_err(|_| MANIFEST)?;
        if bytes.len() > 262144 {
            return Err(MANIFEST.into());
        }
        let spec: Value =
            serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
                .map_err(|_| MANIFEST)?;
        let policy = Policy::from_spec(&spec)?;
        let adapter = open_local(&mcp.join("tc-workbench.exe"))?;
        Ok(Self {
            path: expected,
            _file: file,
            _adapter: adapter,
            policy,
        })
    }
    pub(crate) fn unused_session(&self) -> Result<PathBuf> {
        let dir = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or("无法定位当前用户的本地应用目录。")?
            .join("WorkbenchKit")
            .join("run");
        if !directories(&dir, true) {
            return Err("无法安全定位本机工作台的会话目录。".into());
        }
        // WorkbenchKit hashes Node's path.resolve(file).toLowerCase() on Windows.
        let name = Sha256::digest(
            self.path
                .to_str()
                .ok_or(MANIFEST)?
                .to_lowercase()
                .as_bytes(),
        );
        let target = dir.join(format!("{name:x}.json"));
        match target.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(target),
            // Only let WorkbenchKit itself reclaim a valid stale record. It
            // rechecks liveness when publishing. Never delete a foreign file.
            Ok(_) if abandoned_session(&target) => Ok(target),
            Ok(_) => Err(BUSY.into()),
            Err(_) => Err("无法核对本机工作台的会话状态。".into()),
        }
    }
}

#[cfg(windows)]
fn owner_gone(pid: u32) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError},
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    if pid <= 4 || pid > i32::MAX as u32 {
        return false;
    }
    // SAFETY: query-only process handle. Treat denied or ambiguous queries as
    // busy. A live or reused PID is never terminated, contacted or adopted.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return GetLastError() == ERROR_INVALID_PARAMETER;
        }
        CloseHandle(handle);
        false
    }
}
#[cfg(not(windows))]
fn owner_gone(_: u32) -> bool {
    false
}

fn abandoned_session(path: &Path) -> bool {
    let Ok(record) = read_record(path) else {
        return false;
    };
    let Some(pid) = record["pid"].as_u64().and_then(|n| u32::try_from(n).ok()) else {
        return false;
    };
    let Some(port) = record["port"].as_u64().and_then(|n| u16::try_from(n).ok()) else {
        return false;
    };
    port != 0 && validate_record(&record, pid, port).is_ok() && owner_gone(pid)
}

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(super::wire::CANCELLED.into())
    } else {
        Ok(())
    }
}
pub(crate) struct Process {
    child: Child,
    _runtime: Vec<File>,
}

impl Process {
    pub(crate) fn run(manifest: &Manifest, op: &str, cancel: &AtomicBool) -> Result<(Self, Value)> {
        check_cancel(cancel)?;
        let home = runtime::home().ok_or(runtime::REPAIR)?;
        let files = runtime::lock(&home)?;
        let mut cmd = Command::new(home.join("node.exe"));
        cmd.current_dir(&home)
            .arg(home.join("wk.cjs"))
            .arg(op)
            .arg(&manifest.path)
            .env("WORKBENCHKIT_NO_OPEN", "1")
            .env_remove("NODE_OPTIONS")
            .env_remove("NODE_PATH")
            .env_remove("NODE_DEBUG")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let limit = match op {
            "panel" => {
                cmd.arg("--no-open");
                15
            }
            "check" => {
                cmd.arg("--release");
                75
            }
            "config" => 10,
            "detect" => 45,
            _ => return Err("不支持此工作台命令。".into()),
        };
        let deadline = Instant::now() + Duration::from_secs(limit);
        check_cancel(cancel)?;
        let mut process = Self {
            child: cmd
                .spawn()
                .map_err(|_| "无法启动内置 AI 工作台，请检查程序文件。")?,
            _runtime: files,
        };
        let stdout = process.child.stdout.take().ok_or(OFFLINE)?;
        let (tx, rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .spawn(move || {
                // A panel writes one pretty-printed JSON object and keeps stdout open.
                let mut json =
                    serde_json::Deserializer::from_reader(BufReader::new(stdout.take(1_048_576)))
                        .into_iter::<Value>();
                let _ = tx.send(json.next().and_then(std::result::Result::ok));
            })
            .map_err(|_| "无法读取工作台启动状态。")?;
        let value = loop {
            check_cancel(cancel)?;
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .ok_or(TIMED_OUT)?;
            match rx.recv_timeout(remaining.min(Duration::from_millis(80))) {
                Ok(Some(data)) if data.is_object() => break data,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                _ => return Err("工作台未返回有效结果，请核对清单、适配器和版本。".into()),
            }
        };
        if op != "panel" {
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                check_cancel(cancel)?;
                if let Some(status) = process.child.try_wait().map_err(|_| OFFLINE)? {
                    return if status.success() {
                        Ok((process, value))
                    } else {
                        Err("工作台命令未完成。".into())
                    };
                }
                thread::sleep(left.min(Duration::from_millis(20)));
            }
            return Err(TIMED_OUT.into());
        }
        Ok((process, value))
    }
    pub(crate) fn pid(&mut self) -> Result<u32> {
        if self.child.try_wait().map_err(|_| OFFLINE)?.is_some() {
            return Err(OFFLINE.into());
        }
        Ok(self.child.id())
    }
    pub(crate) fn wait_close(&mut self) {
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until && self.pid().is_ok() {
            thread::sleep(Duration::from_millis(25));
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // No lookup or kill by a PID supplied by another process.
        if matches!(self.child.try_wait(), Ok(None)) && self.child.kill().is_ok() {
            let _ = self.child.wait();
        }
    }
}

pub(crate) fn panel_port(value: &Value) -> Result<u16> {
    if value["reused"] != false {
        return Err(BUSY.into());
    }
    if value["running"] != true || !value.as_object().is_some_and(|v| v.len() == 3) {
        return Err(OFFLINE.into());
    }
    value["port"]
        .as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .filter(|n| *n > 0)
        .ok_or_else(|| "工作台未返回有效端口。".into())
}

// Called only after validating the fresh, non-reused child and its live loopback socket.
pub(crate) fn read_owned(path: &Path, pid: u32, port: u16) -> Result<[u8; 64]> {
    validate_record(&read_record(path)?, pid, port)
}

fn read_record(path: &Path) -> Result<Value> {
    let err = "无法确认本次工作台会话，连接已停止。";
    if !path.parent().is_some_and(|dir| directories(dir, false)) {
        return Err(err.into());
    }
    let mut buf = Vec::new();
    open_local(path)
        .map_err(|_| err)?
        .take(4097)
        .read_to_end(&mut buf)
        .map_err(|_| err)?;
    if buf.len() > 4096 {
        return Err(err.into());
    }
    let record: Value = serde_json::from_slice(&buf).map_err(|_| err)?;
    buf.fill(0);
    Ok(record)
}

fn validate_record(record: &Value, pid: u32, port: u16) -> Result<[u8; 64]> {
    let err = "无法确认本次工作台会话，连接已停止。";
    if !record["bridge"].as_str().is_some_and(|v| {
        v.len() == 64
            && v.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }) || record["pid"] != pid
        || record["port"] != port
        || !record
            .as_object()
            .is_some_and(|r| r.len() == 4 && r.contains_key("bridge"))
    {
        return Err(err.into());
    }
    record["ui"]
        .as_str()
        .filter(|s| {
            s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .and_then(|s| s.as_bytes().try_into().ok())
        .ok_or_else(|| err.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn active_and_unrecognized_records_are_never_reclaimed() {
        assert!(!owner_gone(std::process::id()));
        assert!(!owner_gone(0));
        assert!(!owner_gone(u32::MAX));
        let tmp = tempfile::tempdir().unwrap();
        let marker = tmp.path().join("session.json");
        for data in [
            json!({"pid":77777}),
            json!({"pid":std::process::id(),"port":1234,"ui":"f".repeat(64),"bridge":"a".repeat(64)}),
        ] {
            fs::write(&marker, data.to_string()).unwrap();
            assert!(!abandoned_session(&marker));
            assert_eq!(fs::read_to_string(&marker).unwrap(), data.to_string());
        }
    }
    #[test]
    fn panel_must_be_new_and_report_a_real_port_without_caller_supplied_addresses() {
        let valid = json!({"running":true,"reused":false,"port":32100});
        assert_eq!(panel_port(&valid).unwrap(), 32100);
        for (k, v) in [
            ("reused", json!(true)),
            ("running", json!(false)),
            ("port", json!(0)),
            ("port", json!(65536)),
            ("port", json!("32100")),
            ("host", json!("other")),
        ] {
            let mut record = valid.clone();
            record[k] = v;
            assert!(panel_port(&record).is_err(), "{k}");
        }
    }

    #[test]
    fn the_session_must_match_process_and_endpoint_without_echoing_its_authorization() {
        let sample = "a".repeat(64);
        let valid = json!({"pid":11,"port":12345,"ui":sample,"bridge":"b".repeat(64)});
        assert!(validate_record(&valid, 11, 12345).is_ok());
        assert!(validate_record(&valid, 22, 12345).is_err());
        assert!(validate_record(&valid, 11, 12000).is_err());
        for (k, v) in [
            ("ui", json!("x".repeat(64))),
            ("ui", json!("a".repeat(63))),
            ("ui", json!(123)),
            ("address", json!("invalid")),
        ] {
            let mut record = valid.clone();
            record[k] = v;
            let Err(e) = validate_record(&record, 11, 12345) else {
                panic!("应拒绝未核实的会话");
            };
            assert!(!e.contains(&sample));
        }
    }
}
