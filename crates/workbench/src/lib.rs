//! 统材助手的单管段匿名复核接口。
mod session;
mod summary;

use serde_json::{Value, json};
pub use session::Share;
use std::path::Path;
pub use summary::from_report;

const OFF: &str = "unshared";

fn context(root: &Path) -> Result<Value, String> {
    match session::read(root)? {
        Some((revision, summary)) => {
            Ok(json!({"revision":revision,"data":{"shared":true,"summary":summary}}))
        }
        None => Ok(json!({"revision":OFF,"data":{"shared":false}})),
    }
}

/// 固定 WorkbenchKit 进程协议。宿主的确认、撤销、文件和选区操作均没有外部分发入口。
pub fn dispatch(root: &Path, request: &Value) -> Result<Value, String> {
    if request["op"] == "context" && summary::exact(request, &["op"]) {
        return context(root);
    }
    if !summary::exact(request, &["op", "name", "args", "revision"])
        || !summary::exact(&request["args"], &[])
        || !request["revision"].is_string()
    {
        return Err("BAD_ARGUMENTS".into());
    }
    let operation = (request["op"].as_str(), request["name"].as_str());
    let part = match operation {
        (Some("read"), Some("selection_summary")) => "selection",
        (Some("read"), Some("compare_quantities")) => "comparison",
        (Some("read"), Some("check_fittings")) => "fittings",
        (Some("read"), Some("verify_engine")) => "verify",
        (Some("preview"), Some("preview_review")) => "preview",
        _ => return Err("UNKNOWN_TOOL".into()),
    };
    let ctx = context(root)?;
    if request["revision"] != ctx["revision"] {
        return Err("STALE".into());
    }
    if part == "verify" {
        return summary::verify_engine();
    }
    if ctx["data"]["shared"] != true {
        return Err("NOT_SHARED".into());
    }
    if part == "preview" {
        return Ok(
            json!({"summary":"建议将当前管段标记为待复核，需在统材助手中确认。",
              "changes":[{"scope":"selected_line","action":"mark_for_review"}],"plan":{}}),
        );
    }
    Ok(ctx["data"]["summary"][part].clone())
}
