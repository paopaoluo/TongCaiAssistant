//! A read-only acceptance probe. Run the probe next to the installed mcp/ directory.
//! No provider discovery, model, browser, command shell or installation is launched.
use serde_json::json;
use std::{env, sync::atomic::AtomicBool};
fn main() -> Result<(), String> {
    let manifest = env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or("未找到应用目录")?
        .join("mcp")
        .join("workbench.json");
    let runtime = manifest.with_file_name("runtime");
    let config = tc_kitlink::cli(&manifest, "config")?;
    let entry = &config["mcpServers"]["tongcai_assistant"];
    if entry["command"] != json!(runtime.join("node.exe"))
        || entry["args"] != json!([runtime.join("wk.cjs"), "serve", manifest])
    {
        return Err("客户端配置未使用当前安装包的内置工作台。".into());
    }
    println!("MCP configuration uses this installation's private runtime");
    let answer = tc_kitlink::cli(&manifest, "check")?;
    if answer["ok"] != true
        || answer["sample"] != false
        || answer["rejectedUnknown"] != true
        || answer["verifiedResult"] != true
    {
        return Err("正式版自检失败".into());
    }
    println!(
        "verified {} declared tools and resource",
        answer["tools"].as_array().map_or(0, Vec::len)
    );
    let mut host = tc_kitlink::Client::start(&manifest)?;
    let stop = AtomicBool::new(false);
    let state = host.request(&json!({"op":"state"}), &stop)?;
    if state["context"]["data"]["shared"] != false {
        return Err("调试前请先关闭当前工程共享。".into());
    }
    let ver = state["context"]["revision"].clone();
    let result = host.request(
        &json!({"op":"call","name":"verify_engine","args":{},"revision":ver}),
        &stop,
    )?;
    if result["data"]["quantity"] != 6.25 || result["data"]["adjusted"] != 6.875 {
        return Err("算量验证失败".into());
    }
    if host
        .request(&json!({"op":"confirm","id":"denied"}), &stop)
        .is_ok()
    {
        return Err("禁止外部写入".into());
    }
    drop(host);
    println!("WorkbenchKit OK | 6.25 -> 6.875 | shared: false | external write rejected");
    Ok(())
}
