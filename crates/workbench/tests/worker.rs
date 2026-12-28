//! Isolated client tests. The debug-only selector cannot address arbitrary paths.
#![cfg(debug_assertions)]
mod common;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdout, Command, Stdio},
};
use tc_workbench::Share;

const PREFIX: &str = "tc-workbench-qa-";

fn sandbox() -> (tempfile::TempDir, String) {
    let dir = tempfile::Builder::new()
        .prefix(PREFIX)
        .rand_bytes(24)
        .tempdir()
        .unwrap();
    let id = dir
        .path()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .strip_prefix(PREFIX)
        .unwrap()
        .to_owned();
    (dir, id)
}
fn child(executable: &Path) -> Command {
    let mut cmd = Command::new(executable);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

struct Client {
    process: Child,
    reader: BufReader<ChildStdout>,
    id: u64,
}
impl Client {
    fn start(id: &str, mcp: bool) -> Self {
        let mut cmd = child(Path::new(env!("CARGO_BIN_EXE_tc-workbench")));
        if mcp {
            cmd.arg("--mcp");
        }
        Self::from_command(cmd.args(["--qa-id", id]))
    }
    fn from_command(cmd: &mut Command) -> Self {
        let mut process = cmd.spawn().unwrap();
        let reader = BufReader::new(process.stdout.take().unwrap());
        Self {
            process,
            reader,
            id: 0,
        }
    }
    fn write(&mut self, value: &Value) {
        let writer = self.process.stdin.as_mut().unwrap();
        writeln!(writer, "{value}").unwrap();
        writer.flush().unwrap();
    }
    fn request(&mut self, mut v: Value) -> Value {
        self.id += 1;
        v["id"] = self.id.into();
        self.write(&v);
        let mut text = String::new();
        assert_ne!(self.reader.read_line(&mut text).unwrap(), 0);
        let response: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(response["id"], self.id);
        response
    }
    fn raw(&mut self, data: Value) -> Value {
        self.request(json!({"request":data}))
    }
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.request(json!({"jsonrpc":"2.0","method":method,"params":params}))
    }
    fn tool(&mut self, name: &str, args: Value) -> Value {
        self.rpc("tools/call", json!({"name":name,"arguments":args}))["result"].take()
    }
    fn close(mut self) {
        drop(self.process.stdin.take());
        assert!(self.process.wait().unwrap().success());
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
fn adapter_roundtrip_live_authorization_and_clean_restart() {
    let (dir, id) = sandbox();
    let mut cli = Client::start(&id, false);
    let context = json!({"op":"context"});
    let off = cli.raw(context.clone())["result"].take();
    assert_eq!(off["data"], json!({"shared":false}));
    let summary = common::summary();
    let share = Share::start(dir.path(), "private", &summary).unwrap();
    let ctx = cli.raw(context.clone());
    assert_eq!(ctx["result"]["data"]["summary"], summary);
    assert_eq!(ctx["result"]["revision"], share.revision());
    let read =
        json!({"op":"read","name":"selection_summary","args":{},"revision":share.revision()});
    assert_eq!(cli.raw(read.clone())["result"], summary["selection"]);
    assert_eq!(
        cli.raw(
            json!({"op":"apply","name":"preview_review","args":{},"revision":share.revision()})
        )["error"],
        "UNKNOWN_TOOL"
    );
    cli.close();
    let mut cli = Client::start(&id, false);
    assert_eq!(cli.raw(read.clone())["result"], summary["selection"]);
    drop(share);
    assert_eq!(cli.raw(read)["error"], "STALE");
    assert_eq!(cli.raw(context)["result"], off);
    cli.close();
}

#[test]
fn native_mcp_discovers_tools_locks_revision_and_returns_preview_without_a_plan() {
    let (dir, id) = sandbox();
    let mut cli = Client::start(&id, true);
    assert!(cli.rpc("tools/list", json!({}))["error"].is_object());
    let hello=cli.rpc("initialize",json!({"protocolVersion":"2025-06-18","clientInfo":{"name":"offline","version":"1"},"capabilities":{}}));
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(hello["result"]["serverInfo"]["name"], "tongcai_assistant");
    cli.write(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    assert_eq!(cli.rpc("ping", json!({}))["result"], json!({}));
    let tools = cli.rpc("tools/list", json!({}));
    let names = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "get_context",
            "selection_summary",
            "compare_quantities",
            "check_fittings",
            "preview_review",
            "verify_engine"
        ]
    );
    let resources = cli.rpc("resources/list", json!({}));
    let uri = &resources["result"]["resources"][0]["uri"];
    assert_eq!(uri, "workbench://tongcai_assistant/context");
    assert!(cli.rpc("resources/read", json!({"uri":"file:///not_open"}))["error"].is_object());
    let read = cli.rpc("resources/read", json!({"uri":uri}));
    let off: Value =
        serde_json::from_str(read["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(off["data"], json!({"shared":false}));
    for name in [
        "selection_summary",
        "preview_review",
        "confirm",
        "apply",
        "undo",
        "unknown",
    ] {
        assert_eq!(cli.tool(name, json!({}))["isError"], true);
    }
    assert_eq!(
        cli.tool("verify_engine", json!({}))["structuredContent"]["data"]["adjusted"],
        6.875
    );
    let summary = common::summary();
    let share = Share::start(dir.path(), "rev", &summary).unwrap();
    assert!(
        cli.tool("selection_summary", json!({}))
            .to_string()
            .contains("STALE")
    );
    let ctx = cli.tool("get_context", json!({}));
    assert_eq!(ctx["structuredContent"]["revision"], share.revision());
    for (tool, part) in [
        ("selection_summary", "selection"),
        ("compare_quantities", "comparison"),
        ("check_fittings", "fittings"),
    ] {
        let res = cli.tool(tool, json!({}));
        assert_eq!(res["structuredContent"]["data"], summary[part]);
        assert_eq!(cli.tool(tool, json!({"lineId":"another"}))["isError"], true);
    }
    let preview = cli.tool("preview_review", json!({}));
    assert_eq!(
        preview["structuredContent"]["preview"]["status"],
        "preview_only"
    );
    assert!(!preview.to_string().contains("plan"));
    for name in ["confirm", "apply", "undo", "select", "open_project"] {
        assert_eq!(cli.tool(name, json!({}))["isError"], true);
    }
    drop(share);
    assert_eq!(cli.tool("selection_summary", json!({}))["isError"], true);
    assert_eq!(cli.tool("get_context", json!({}))["structuredContent"], off);
    cli.close();
}

#[test]
fn crash_owner() {
    let Ok(id) = std::env::var("TC_TEST_OWNER_ID") else {
        return;
    };
    assert!(id.len() == 24 && id.bytes().all(|c| c.is_ascii_alphanumeric()));
    let root = std::env::temp_dir().join(format!("{PREFIX}{id}"));
    let _share = Share::start(&root, "crash-owner", &common::summary()).unwrap();
    println!("READY-TO-TERMINATE");
    std::io::stdout().flush().unwrap();
    let _ = std::io::stdin().read_line(&mut String::new());
}

#[test]
fn worker_rechecks_owner_lifetime_even_after_abnormal_exit() {
    let (dir, id) = sandbox();
    let mut cmd = child(&std::env::current_exe().unwrap());
    cmd.args(["--exact", "crash_owner", "--nocapture"])
        .env("TC_TEST_OWNER_ID", &id);
    let mut owner = cmd.spawn().unwrap();
    let mut reader = BufReader::new(owner.stdout.take().unwrap());
    let mut output = String::new();
    while !output.contains("READY-TO-TERMINATE") {
        assert_ne!(reader.read_line(&mut output).unwrap(), 0, "{output}");
    }
    let mut cli = Client::start(&id, false);
    let context = json!({"op":"context"});
    let active = cli.raw(context.clone());
    assert_eq!(active["result"]["data"]["shared"], true);
    owner.kill().unwrap();
    owner.wait().unwrap();
    let stale=cli.raw(json!({"op":"read","name":"selection_summary","revision":active["result"]["revision"],"args":{}}));
    assert_eq!(stale["error"], "STALE");
    assert_eq!(cli.raw(context)["result"]["data"], json!({"shared":false}));
    #[cfg(windows)]
    assert_eq!(
        std::fs::read_dir(dir.path().join("Workbench"))
            .unwrap()
            .count(),
        0
    );
    #[cfg(not(windows))]
    drop(dir);
    cli.close();
}

#[test]
fn command_line_has_no_path_parameter() {
    for args in [
        ["--root", "."],
        ["--qa-id", "../../not-allowed"],
        ["--mcp", "--unknown"],
    ] {
        let out = child(Path::new(env!("CARGO_BIN_EXE_tc-workbench")))
            .args(args)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
}
