//! Manual offline acceptance. The test host, read-only adapter and session root are disposable.
//! Never launches the application, software discovery, models or a browser.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, BufRead, Write},
    path::Path,
    process::Command,
    sync::atomic::AtomicBool,
};
use tc_kitlink::{Client, cli, installed};

fn adapter() {
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(row) = serde_json::from_str::<Value>(&line) else {
            break;
        };
        let request = &row["request"];
        let out = if request["op"] == "context" {
            json!({"id":row["id"],"result":{"revision":"fixture1","data":{"count":2}}})
        } else if request["op"] == "read" && request["name"] == "verify_engine" {
            json!({"id":row["id"],"result":{"total":2+3}})
        } else {
            json!({"id":row["id"],"error":"UNSUPPORTED"})
        };
        println!("{out}");
        io::stdout().flush().unwrap();
    }
}

fn host(root: &Path) {
    let manifest = root.join("mcp/workbench.json");
    let hash = Sha256::digest(
        manifest
            .to_str()
            .unwrap()
            .replace('/', "\\")
            .to_lowercase()
            .as_bytes(),
    );
    let marker = root
        .join("isolated/WorkbenchKit/run")
        .join(format!("{hash:x}.json"));
    fn require_send<T: Send>() {}
    require_send::<Client>();
    let none = AtomicBool::new(false);
    assert!(installed());
    assert!(cli(&manifest, "serve").is_err());
    assert!(cli(&manifest, "panel").is_err());
    assert!(cli(&root.join("workbench.json"), "check").is_err());
    let config = cli(&manifest, "config").unwrap();
    assert_eq!(
        config["mcpServers"]["tongcai_assistant"]["args"][1],
        "serve"
    );
    let check = cli(&manifest, "check").unwrap();
    assert_eq!(check["ok"], true);
    assert_eq!(check["verifiedResult"], true);
    assert_eq!(check["rejectedUnknown"], true);
    println!("隔离 MCP 自检通过，核对了手算结果和拒绝写入。");
    for _ in 0..2 {
        let mut client = Client::start(&manifest).unwrap();
        assert!(marker.is_file());
        assert!(Client::start(&manifest).is_err());
        let state = client.request(&json!({"op":"state"}), &none).unwrap();
        assert_eq!(state["app"]["id"], "tongcai_assistant");
        assert_eq!(state["context"]["data"]["count"], 2);
        let read = json!({"op":"call","name":"verify_engine","args":{},"revision":"fixture1"});
        assert!(client.request(&read, &AtomicBool::new(true)).is_err());
        for denied in [
            json!({"op":"confirm"}),
            json!({"op":"close"}),
            json!({"op":"call","name":"preview_review","args":{}}),
            json!({"op":"call","name":"verify_engine","args":{"extra":1}}),
            json!({"op":"state","port":1}),
        ] {
            assert!(client.request(&denied, &none).is_err());
        }
        let out = client.request(&read, &none).unwrap();
        assert_eq!(out["data"]["total"], 5);
        drop(client);
        assert!(!marker.try_exists().unwrap());
    }
    // A valid record from an already exited child should not block a restart.
    // The actual runtime must reclaim it, never our host deleting it blindly.
    let mut finished = Command::new(root.join("mcp/tc-workbench.exe"));
    finished.stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        finished.creation_flags(0x0800_0000);
    }
    let mut proc = finished.spawn().unwrap();
    let former = proc.id();
    assert!(proc.wait().unwrap().success());
    drop(proc);
    fs::write(
        &marker,
        json!({"pid":former,"port":12345,"ui":"a".repeat(64),"bridge":"b".repeat(64)}).to_string(),
    )
    .unwrap();
    drop(Client::start(&manifest).expect("已退出的旧会话应当可以安全恢复"));
    assert!(!marker.try_exists().unwrap());
    println!("已核对异常退出后重新建立会话。");
    // An unrecognized session must never be overwritten.
    fs::write(&marker, b"test marker").unwrap();
    assert!(Client::start(&manifest).is_err());
    assert_eq!(fs::metadata(&marker).unwrap().len(), 11);
    println!("两轮原生面板查询、拒绝复用、取消、关闭和重启通过。");
}

fn exercise(root: &Path, exe: &Path) -> io::Result<bool> {
    let mcp = root.join("mcp");
    fs::create_dir(&mcp)?;
    let runtime = env::var_os("TC_WORKBENCHKIT_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            env::current_exe()
                .ok()?
                .parent()
                .map(|p| p.join(tc_kitlink::runtime::SUBDIR))
        })
        .ok_or_else(|| io::Error::other("请设置 TC_WORKBENCHKIT_DIR 指向本版的运行文件"))?;
    tc_kitlink::runtime::stage(&runtime, &mcp.join("runtime")).map_err(io::Error::other)?;
    let app = root.join("host-test.exe");
    fs::copy(exe, &app)?;
    fs::copy(exe, mcp.join("tc-workbench.exe"))?;
    let schema = json!({"type":"object","properties":{},"additionalProperties":false});
    let spec = json!({
        "id":"tongcai_assistant","version":env!("CARGO_PKG_VERSION"),"title":"隔离验收",
        "sample":false,"live":false,"modelContext":false,
        "adapter":{"kind":"process","entry":"tc-workbench.exe","args":[]},
        "tools":[
            {"name":"verify_engine","kind":"read","description":"合成样本求和","inputSchema":schema},
            {"name":"selection_summary","kind":"read","description":"示例摘要","inputSchema":schema},
            {"name":"compare_quantities","kind":"read","description":"示例用量","inputSchema":schema},
            {"name":"check_fittings","kind":"read","description":"示例配套","inputSchema":schema},
            {"name":"preview_review","kind":"preview","description":"用于拒绝测试","inputSchema":schema}
        ],
        "smoke":{"name":"verify_engine","args":{},"expect":{"total":5}}
    });
    fs::write(mcp.join("workbench.json"), spec.to_string())?;
    let mut cmd = Command::new(app);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.env_remove("WORKBENCHKIT_HOME");
    Ok(cmd
        .env("LOCALAPPDATA", root.join("isolated"))
        .current_dir(root)
        .status()?
        .success())
}

fn main() -> io::Result<()> {
    let exe = env::current_exe()?;
    match exe.file_name().and_then(|x| x.to_str()) {
        Some("tc-workbench.exe") => adapter(),
        Some("host-test.exe") => host(exe.parent().unwrap()),
        _ => {
            let temp = env::temp_dir();
            let root = temp.join(format!(
                "统材助手 合成验收-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir(&root)?;
            let scratch = root.canonicalize()?;
            if scratch.parent() != Some(temp.canonicalize()?.as_path()) {
                return Err(io::Error::other("测试目录位置异常。"));
            }
            let result = exercise(&root, &exe);
            // This exact, newly created scratch directory belongs only to this test.
            if root.canonicalize()? != scratch {
                return Err(io::Error::other("测试目录已改变。"));
            }
            fs::remove_dir_all(scratch)?;
            if !result? {
                return Err(io::Error::other("隔离验收未通过。"));
            }
        }
    }
    Ok(())
}
