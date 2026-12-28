use super::{APP, Result, VERSION, Value};
use std::collections::BTreeSet;

const FORBIDDEN: &str = "统材助手没有开放此操作或参数。";
const TOOL_NAMES: [&str; 5] = [
    "selection_summary",
    "compare_quantities",
    "check_fittings",
    "preview_review",
    "verify_engine",
];

pub(crate) fn complete_report(names: &Value) -> bool {
    names.as_array().is_some_and(|tools| {
        tools.len() == TOOL_NAMES.len() + 1
            && std::iter::once("get_context")
                .chain(TOOL_NAMES)
                .all(|name| tools.iter().any(|item| item == name))
    })
}

fn text(value: &Value, max: usize) -> Result<&str> {
    value
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.encode_utf16().count() <= max)
        .ok_or_else(|| "工作台参数为空、格式不对或过长。".into())
}

fn rows(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

#[derive(Default)]
pub(crate) struct Policy {
    read: BTreeSet<String>,
    software: BTreeSet<String>,
    local: BTreeSet<String>,
    magpie: BTreeSet<String>,
}

impl Policy {
    pub(crate) fn from_spec(spec: &Value) -> Result<Self> {
        let adapter = &spec["adapter"];
        if spec["id"] != APP
            || spec["version"] != VERSION
            || spec["sample"] != false
            // In this release the adapter owns the shared data. CLI checks must never
            // attach to a pre-existing panel via WorkbenchKit's live bridge.
            || spec["live"] != false
            || adapter["kind"] != "process"
            || adapter["entry"] != "tc-workbench.exe"
            || adapter
                .get("args")
                .is_some_and(|a| !a.as_array().is_some_and(Vec::is_empty))
        {
            return Err("不是本版统材助手的工作台清单。".into());
        }
        let mut policy = Self::default();
        policy.read.insert("get_context".into());
        let mut seen = BTreeSet::new();
        for tool in rows(&spec["tools"]) {
            let name = text(&tool["name"], 48)?;
            if !TOOL_NAMES.contains(&name) || !seen.insert(name) {
                return Err("清单含未知或重复的业务工具。".into());
            }
            // These five tools all use the host's current selection. No paths, commands,
            // endpoints or other caller-specified data sources are part of their API.
            let schema = &tool["inputSchema"];
            if schema["type"] != "object"
                || schema["additionalProperties"] != false
                || !schema["properties"]
                    .as_object()
                    .is_some_and(|s| s.is_empty())
            {
                return Err("本版统材助手工具不接受外部参数。".into());
            }
            match (name, tool["kind"].as_str()) {
                ("preview_review", Some("preview")) => {}
                (name, Some("read")) if name != "preview_review" => {
                    policy.read.insert(name.to_owned());
                }
                _ => return Err(FORBIDDEN.into()),
            }
        }
        if seen.len() != TOOL_NAMES.len() {
            return Err("工作台业务工具不完整，请重新运行统材助手安装包。".into());
        }
        Ok(policy)
    }

    pub(crate) fn validate(&self, request: &Value) -> Result<()> {
        let obj = request.as_object().ok_or(FORBIDDEN)?;
        let op = text(&request["op"], 32)?;
        let keys: &[&str] = match op {
            "state" | "apps" | "local_list" | "local_stop" | "models" => &[],
            "app_choice" | "local_connect" => {
                let choices = if op == "app_choice" {
                    &self.software
                } else {
                    &self.local
                };
                if !choices.contains(text(&request["id"], 200)?) {
                    return Err("请先检测并选择当前可用的入口。".into());
                }
                &["id"]
            }
            "dismiss" => {
                let id = text(&request["id"], 36)?;
                if id.len() != 36
                    || !id.bytes().enumerate().all(|(i, b)| match i {
                        8 | 13 | 18 | 23 => b == b'-',
                        _ => b.is_ascii_hexdigit(),
                    })
                {
                    return Err("无效的待处理项。".into());
                }
                &["id"]
            }
            "ask" => {
                let choices = match request.get("backend").map(Value::as_str) {
                    Some(Some("software")) => &self.software,
                    Some(Some("local")) | None => &self.local,
                    Some(Some("magpie")) => &self.magpie,
                    _ => return Err(FORBIDDEN.into()),
                };
                if !choices.contains(text(&request["model"], 200)?) {
                    return Err("入口不在本次检测结果里，请重新选择。".into());
                }
                text(&request["question"], 4000)?;
                text(&request["revision"], 128)?;
                &["backend", "model", "question", "revision"]
            }
            "call" => {
                let name = text(&request["name"], 48)?;
                if !self.read.contains(name) {
                    return Err("仅允许本应用已声明的只读业务查询。".into());
                }
                if let Some(args) = request.get("args")
                    && !args.as_object().is_some_and(|a| a.is_empty())
                {
                    return Err(FORBIDDEN.into());
                }
                if let Some(rev) = request.get("revision") {
                    text(rev, 128)?;
                }
                &["name", "args", "revision"]
            }
            _ => return Err(FORBIDDEN.into()),
        };
        if obj.keys().any(|k| k != "op" && !keys.contains(&k.as_str())) {
            return Err(FORBIDDEN.into());
        }
        Ok(())
    }

    pub(crate) fn remember(&mut self, op: &str, response: &Value) {
        let id = |v: &Value| v["id"].as_str().map(str::to_owned);
        match op {
            "apps" => {
                self.software = rows(&response["apps"])
                    .flat_map(|app| rows(&app["routes"]))
                    .filter_map(id)
                    .collect()
            }
            "models" => {
                self.magpie = rows(&response["models"])
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            }
            "local_list" => self.local = rows(&response["models"]).filter_map(id).collect(),
            "local_connect" => self.local.extend(id(response)),
            "local_stop" => self.local.clear(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spec() -> Value {
        let empty = json!({"type":"object","additionalProperties":false,"properties":{}});
        json!({
            "id": "tongcai_assistant", "version": VERSION, "sample":false,"live":false,
            "adapter":{"kind":"process","entry":"tc-workbench.exe","args":[]},
            "tools":[
                {"name":"selection_summary","kind":"read","inputSchema":empty},
                {"name":"preview_review","kind":"preview","inputSchema":empty},
                {"name":"compare_quantities","kind":"read","inputSchema":empty},
                {"name":"check_fittings","kind":"read","inputSchema":empty},
                {"name":"verify_engine","kind":"read","inputSchema":empty}
            ]
        })
    }

    #[test]
    fn manifest_binds_application_version_and_fixed_adapter() {
        Policy::from_spec(&spec()).unwrap();
        for (key, value) in [
            ("id", json!("test_app")),
            ("version", json!("0.1.0")),
            ("sample", json!(true)),
            ("live", json!(true)),
            ("adapter", json!({"kind":"node","entry":"tc-workbench.exe"})),
            (
                "adapter",
                json!({"kind":"process","entry":"../tc-workbench.exe"}),
            ),
            (
                "adapter",
                json!({"kind":"process","entry":"tc-workbench.exe","args":["--other"]}),
            ),
            ("tools", json!([{"kind":"read","name":"anything"}])),
        ] {
            let mut changed = spec();
            changed[key] = value;
            assert!(Policy::from_spec(&changed).is_err(), "{key}");
        }
    }

    #[test]
    fn a_modified_schema_cannot_enable_an_argument_or_relabel_a_preview() {
        let mut changed = spec();
        changed["tools"][1]["kind"] = json!("read");
        assert!(Policy::from_spec(&changed).is_err());
        changed = spec();
        changed["tools"][0]["inputSchema"]["properties"]["path"] = json!({"type":"string"});
        assert!(Policy::from_spec(&changed).is_err());
    }

    #[test]
    fn refuses_missing_or_substituted_tools_even_when_arithmetic_works() {
        for i in 0..TOOL_NAMES.len() {
            let mut partial = spec();
            partial["tools"].as_array_mut().unwrap().remove(i);
            assert!(Policy::from_spec(&partial).is_err());
        }
        let names: Vec<_> = std::iter::once("get_context").chain(TOOL_NAMES).collect();
        assert!(complete_report(&json!(names)));
        let mut bad = names.clone();
        bad[0] = "verify_engine";
        assert!(!complete_report(&json!(bad)));
        assert!(!complete_report(&json!(["verify_engine", "get_context"])));
    }

    #[test]
    fn all_declared_tongcai_reads_match_the_installed_contract() {
        let policy = Policy::from_spec(&spec()).unwrap();
        for name in [
            "get_context",
            "selection_summary",
            "compare_quantities",
            "check_fittings",
            "verify_engine",
        ] {
            policy
                .validate(&json!({"op":"call","name":name,"args":{}}))
                .unwrap();
        }
        policy
            .validate(&json!({"op":"dismiss","id":"00000000-0000-4000-8000-000000000000"}))
            .unwrap();
        assert!(
            policy
                .validate(&json!({"op":"dismiss","id":"-".repeat(36)}))
                .is_err()
        );
    }

    #[test]
    fn calls_require_declared_reads_and_never_accept_transport_settings() {
        let p = Policy::from_spec(&spec()).unwrap();
        for op in ["state", "apps", "local_list", "local_stop", "models"] {
            p.validate(&json!({"op":op})).unwrap();
            assert!(p.validate(&json!({"op":op,"url":"invalid"})).is_err());
        }
        for name in ["get_context", "selection_summary"] {
            p.validate(&json!({"op":"call","name":name,"args":{},"revision":"v1"}))
                .unwrap();
        }
        for name in ["confirm", "undo", "preview_review", "other"] {
            assert!(
                p.validate(&json!({"op":"call","name":name,"args":{}}))
                    .is_err()
            );
        }
        for op in [
            "confirm",
            "undo",
            "gateway_connect",
            "gateway_clear",
            "close",
            "ping",
            "selection",
            "config",
            "check",
        ] {
            assert!(p.validate(&json!({"op":op})).is_err());
        }
        assert!(
            p.validate(&json!({"op":"call","name":"selection_summary","args":{"path":"other"}}))
                .is_err()
        );
        assert!(
            p.validate(&json!({"op":"call","name":"selection_summary","command":"other"}))
                .is_err()
        );
    }

    #[test]
    fn only_routes_discovered_by_this_client_can_be_selected() {
        let mut p = Policy::from_spec(&spec()).unwrap();
        let ask = json!({"op":"ask","model":"route1","backend":"software","question":"核对","revision":"v1"});
        assert!(p.validate(&ask).is_err());
        p.remember("apps", &json!({"apps":[{"routes":[{"id":"route1"}]}]}));
        p.validate(&ask).unwrap();
        p.validate(&json!({"op":"app_choice","id":"route1"}))
            .unwrap();
        for key in ["port", "server", "connection", "key", "command", "url"] {
            let mut invalid = ask.clone();
            invalid[key] = json!("unused");
            assert!(p.validate(&invalid).is_err());
        }
        p.remember("apps", &json!({"apps":[]}));
        assert!(p.validate(&ask).is_err());
        p.remember("local_list", &json!({"models":[{"id":"id2"}]}));
        p.validate(&json!({"op":"local_connect","id":"id2"}))
            .unwrap();
        p.remember("local_connect", &json!({"id":"loaded"}));
        p.validate(&json!({"op":"ask","backend":"local","model":"loaded","revision":"r","question":"核对"})).unwrap();
        p.remember("models", &json!({"models":["model3"]}));
        p.validate(&json!({"op":"ask","backend":"magpie","model":"model3","revision":"r","question":"核对"})).unwrap();
        assert!(p.validate(&json!({"op":"ask","backend":"custom","model":"model3","revision":"r","question":"核对"})).is_err());
    }
}
