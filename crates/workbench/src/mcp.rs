//! 离线备用服务与 WorkbenchKit 使用同一清单、同一摘要及同一个业务分发器。
use serde_json::{Value, json};
use std::{path::Path, sync::LazyLock};
use tc_workbench::dispatch;

static MANIFEST: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../workbench.json")).expect("内置清单应为 JSON")
});
const URI: &str = "workbench://tongcai_assistant/context";
const CONTEXT: &str = "get_context";
const SUPPORTED: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

fn tool_definitions() -> Vec<Value> {
    let mut tools = vec![
        json!({"name":CONTEXT,"description":"读取当前管段的授权状态、匿名摘要和版本。",
            "inputSchema":{"type":"object","properties":{},"additionalProperties":false},
            "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}}),
    ];
    for tool in MANIFEST["tools"].as_array().expect("内置清单需声明工具") {
        let read = tool["kind"] == "read";
        tools.push(json!({"name":tool["name"],"description":tool["description"],"inputSchema":tool["inputSchema"],
             "annotations":{"readOnlyHint":read,"destructiveHint":false,"idempotentHint":read,"openWorldHint":false}}));
    }
    tools
}

pub(super) fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn tool_error(code: &str) -> Value {
    let message = match code {
        "NOT_SHARED" => "请先在统材助手中共享当前管段的匿名摘要。",
        "STALE" => "授权或选区已变化，请重新读取上下文。",
        "BAD_ARGUMENTS" => "该工具不接受参数。",
        "UNKNOWN_TOOL" => "工具未开放。",
        _ => "无法安全完成本次请求。",
    };
    json!({"isError":true,"content":[{"type":"text","text":json!({"code":code,"message":message}).to_string()}]})
}

#[derive(Default)]
pub(super) struct Server {
    initialized: bool,
    // Never cache data. Pin only the opaque version until the client explicitly refreshes context.
    revision: Option<String>,
}

impl Server {
    fn call(&mut self, root: &Path, name: &str, args: &Value) -> Result<Value, String> {
        if !args.as_object().is_some_and(|obj| obj.is_empty()) {
            return Err("BAD_ARGUMENTS".into());
        }
        let context = || dispatch(root, &json!({"op":"context"}));
        if name == CONTEXT {
            let ctx = context()?;
            self.revision = ctx["revision"].as_str().map(str::to_owned);
            return Ok(ctx);
        }
        let tool = MANIFEST["tools"]
            .as_array()
            .and_then(|tools| tools.iter().find(|t| t["name"] == name))
            .ok_or("UNKNOWN_TOOL")?;
        let revision = context()?["revision"]
            .as_str()
            .ok_or("ACCESS_DENIED")?
            .to_owned();
        if name != "verify_engine" && self.revision.as_ref().is_some_and(|last| last != &revision) {
            return Err("STALE".into());
        }
        let result = dispatch(
            root,
            &json!({"op":tool["kind"],"name":name,"args":args,"revision":revision}),
        )?;
        if context()?["revision"] != revision {
            return Err("STALE".into());
        }
        if name != "verify_engine" {
            self.revision = Some(revision.clone())
        }
        if tool["kind"] == "preview" {
            return Ok(
                json!({"revision":revision,"preview":{"status":"preview_only","name":name,
                "summary":result["summary"],"changes":result["changes"]}}),
            );
        }
        Ok(json!({"revision":revision,"data":result}))
    }

    pub(super) fn respond(&mut self, root: &Path, req: &Value) -> Option<Value> {
        let Some(method) = req["method"].as_str() else {
            return Some(error(&Value::Null, -32600, "请求格式错误"));
        };
        if req["jsonrpc"] != "2.0" {
            return Some(error(&Value::Null, -32600, "请求格式错误"));
        }
        let id = req.get("id")?;
        if !(id.is_string() || id.is_i64() || id.is_u64()) {
            return Some(error(&Value::Null, -32600, "请求编号无效"));
        }
        let empty = json!({});
        let params = req.get("params").unwrap_or(&empty);
        let Some(obj) = params.as_object() else {
            return Some(error(id, -32602, "参数需为对象"));
        };
        let only = |allowed: &[&str]| {
            obj.keys()
                .all(|k| k == "_meta" || allowed.contains(&k.as_str()))
        };
        let result = match method {
            "initialize" if !self.initialized => {
                let Some(version) = params["protocolVersion"].as_str() else {
                    return Some(error(id, -32602, "缺少协议版本"));
                };
                let version = if SUPPORTED.contains(&version) {
                    version
                } else {
                    SUPPORTED[0]
                };
                self.initialized = true;
                json!({"protocolVersion":version,
                     "capabilities":{"tools":{},"resources":{}},
                     "serverInfo":{"name":MANIFEST["id"],"version":MANIFEST["version"],"title":MANIFEST["title"]},
                     "instructions":"仅查询用户共享的单管段匿名摘要或提出预览。选区、确认和撤销由统材助手用户操作。"})
            }
            "ping" => empty,
            _ if !self.initialized => return Some(error(id, -32002, "请先初始化")),
            "initialize" => return Some(error(id, -32600, "已初始化")),
            "tools/list" if only(&["cursor"]) => json!({"tools":tool_definitions()}),
            "resources/list" if only(&["cursor"]) => {
                json!({"resources":[{"uri":URI,"name":"统材助手当前授权摘要","mimeType":"application/json"}]})
            }
            "resources/read" if only(&["uri"]) && params["uri"] == URI => {
                match self.call(root, CONTEXT, &empty) {
                    Ok(ctx) => {
                        json!({"contents":[{"uri":URI,"mimeType":"application/json","text":ctx.to_string()}]})
                    }
                    Err(_) => return Some(error(id, -32603, "无法读取当前授权状态")),
                }
            }
            "tools/call" if only(&["name", "arguments"]) => {
                let Some(name) = params["name"].as_str() else {
                    return Some(error(id, -32602, "缺少工具名"));
                };
                match self.call(root, name, params.get("arguments").unwrap_or(&empty)) {
                    Ok(value) => {
                        json!({"content":[{"type":"text","text":value.to_string()}],"structuredContent":value})
                    }
                    Err(code) => tool_error(&code),
                }
            }
            "resources/read" | "tools/call" | "tools/list" | "resources/list" => {
                return Some(error(id, -32602, "参数或资源未开放"));
            }
            _ => return Some(error(id, -32601, "方法未开放")),
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
}
