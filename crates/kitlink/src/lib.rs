//! Native WorkbenchKit client for the installed TongCai assistant.
use host::{Manifest, Process};
use serde_json::Value;
use std::{
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const APP: &str = "tongcai_assistant";
const VERSION: &str = env!("CARGO_PKG_VERSION");
type Result<T> = std::result::Result<T, String>;

mod host;
mod peer;
mod policy;
mod wire;
static START: Mutex<()> = Mutex::new(());

/// Only inspects fixed installation candidates. Does not start WorkbenchKit or any AI.
pub fn installed() -> bool {
    host::home().is_some()
}

/// Run one built-in command. The check command always uses the official release probe.
pub fn cli(manifest: &Path, command: &str) -> Result<Value> {
    if !matches!(command, "config" | "check" | "detect") {
        return Err("只支持清单自检、配置和入口检测。".into());
    }
    let manifest = Manifest::open(manifest)?;
    let (_, value) = Process::run(&manifest, command)?;
    if command == "check"
        && (value["ok"] != true
            || value["app"] != APP
            || value["sample"] != false
            || value["checked"] != "verify_engine"
            || value["verifiedResult"] != true
            || value["rejectedUnknown"] != true)
    {
        return Err("工作台自检未验证业务结果或权限边界。".into());
    }
    Ok(value)
}

/// One owned, non-reusable local UI session. Deliberately neither Clone nor Debug.
pub struct Client {
    manifest: Manifest,
    process: Process,
    port: u16,
    ui: [u8; 64],
}
impl Client {
    /// Start the official panel without a browser. The supplied path must be next to this host.
    pub fn start(manifest: &Path) -> Result<Self> {
        let manifest = Manifest::open(manifest)?;
        let _guard = START.lock().unwrap_or_else(|e| e.into_inner());
        let path = manifest.unused_session()?;
        let (mut process, start) = Process::run(&manifest, "panel")?;
        let port = host::panel_port(&start)?;
        let pid = process.pid()?;
        let stream = peer::connect(port, pid)?;
        let ui = host::read_owned(&path, process.pid()?, port)?;
        let mut client = Self {
            manifest,
            process,
            port,
            ui,
        };
        let state = wire::post(
            stream,
            port,
            &client.ui,
            br#"{"op":"state"}"#,
            &AtomicBool::new(false),
            Duration::from_secs(18),
        )?;
        client.accept("state", &state)?;
        Ok(client)
    }

    fn accept(&mut self, op: &str, value: &Value) -> Result<()> {
        if op == "state" && (value["app"]["id"] != APP || value["app"]["version"] != VERSION) {
            return Err("工作台应用或版本不匹配。".into());
        }
        self.manifest.policy.remember(op, value);
        Ok(())
    }

    /// Send an allowlisted UI operation. Cancellation closes this request's socket.
    pub fn request(&mut self, request: &Value, cancel: &AtomicBool) -> Result<Value> {
        if cancel.load(Ordering::Acquire) {
            return Err(wire::CANCELLED.into());
        }
        self.manifest.policy.validate(request)?;
        let op = request["op"].as_str().ok_or("操作名称无效。")?;
        let timeout = Duration::from_secs(match op {
            "ask" | "local_connect" => 210,
            "apps" | "local_list" => 60,
            _ => 25,
        });
        let body = serde_json::to_vec(request).map_err(|_| "请求格式错误。")?;
        if body.len() > 65536 {
            return Err("工作台请求超过 64 KiB。".into());
        }
        let stream = peer::connect(self.port, self.process.pid()?)?;
        let value = wire::post(stream, self.port, &self.ui, &body, cancel, timeout)?;
        self.accept(op, &value)?;
        Ok(value)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if let Ok(pid) = self.process.pid()
            && let Ok(stream) = peer::connect(self.port, pid)
        {
            let _ = wire::post(
                stream,
                self.port,
                &self.ui,
                br#"{"op":"close"}"#,
                &AtomicBool::new(false),
                Duration::from_secs(1),
            );
            self.process.wait_close();
        }
        self.ui.fill(0);
    }
}
