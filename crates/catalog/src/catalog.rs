use crate::dbf::read_limited;
use crate::tables::{coverage, fields, init_library, key, key_names};
use crate::{arr, code, positive_dn, s};
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value, json};
use std::{collections::HashSet, fmt, path::Path};
use tc_mto::{ORDER, parse_tag, uid};
use time::{OffsetDateTime, macros::format_description};

const DEMO_GRADES: [&str; 3] = ["TC1", "TC2", "TC3"];
const LOCAL_GRADES: [&str; 3] = ["L1B", "L2E", "L1E"];
const MAX_CATALOG: u64 = 6_000_000;

fn now() -> String {
    OffsetDateTime::now_utc()
        .format(format_description!(
            "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z"
        ))
        .expect("固定的 UTC 时间格式")
}

// An external catalog is data only. Reject duplicate keys before converting it
// to Value, including duplicates inside a single revision record.
struct Input(Value);
impl<'de> Deserialize<'de> for Input {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Reader;
        impl<'de> Visitor<'de> for Reader {
            type Value = Input;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("材料库对象、数组、字符串或布尔值")
            }
            fn visit_bool<E>(self, b: bool) -> Result<Input, E> {
                Ok(Input(Value::Bool(b)))
            }
            fn visit_str<E>(self, raw: &str) -> Result<Input, E> {
                Ok(Input(raw.into()))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Input, A::Error> {
                let mut v = vec![];
                while let Some(Input(x)) = seq.next_element()? {
                    v.push(x)
                }
                Ok(Input(Value::Array(v)))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Input, A::Error> {
                let mut entries = Map::new();
                while let Some(k) = map.next_key::<String>()? {
                    if entries.contains_key(&k) {
                        return Err(serde::de::Error::custom("材料库含重复字段"));
                    }
                    entries.insert(k, map.next_value::<Input>()?.0);
                }
                Ok(Input(Value::Object(entries)))
            }
        }
        d.deserialize_any(Reader)
    }
}

fn parse(bytes: &[u8]) -> Result<Value, String> {
    let data = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    serde_json::from_slice::<Input>(data)
        .map(|v| v.0)
        .map_err(|e| format!("材料库 JSON 无效：{e}"))
}

fn require(ok: bool, where_: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(format!("材料库格式不正确或资料不完整（{where_}）"))
    }
}

fn exact_fields(v: &Value, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|obj| obj.len() == keys.len() && keys.iter().all(|&k| obj.contains_key(k)))
}

fn valid_text(value: &Value) -> bool {
    value.as_str().is_some_and(|v| {
        v.encode_utf16().count() <= 512 && !v.chars().any(|c| c < ' ' || c == '<' || c == '>')
    })
}

fn digest(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|d| d.len() == 64 && d.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn unpack_table(input: &Value, kind: &str, count: usize, packed: bool) -> Result<Value, String> {
    let mut names = vec!["记录号"];
    names.extend_from_slice(fields(kind));
    let (columns, data) = if packed {
        require(arr(input).len() == 2, kind)?;
        let cols = arr(&input[0]);
        require(
            cols.len() == names.len() && names.iter().all(|&k| cols.iter().any(|c| c == k)),
            kind,
        )?;
        (Some(cols), arr(&input[1]))
    } else {
        (None, arr(input))
    };
    require(data.len() == count, kind)?;
    let mut seen = HashSet::new();
    let mut record_ids = HashSet::new();
    let mut rows = Vec::with_capacity(count);
    for (i, raw) in data.iter().enumerate() {
        let at = format!("{kind} #{}", i + 1);
        let row = if let Some(cols) = columns {
            require(arr(raw).len() == names.len(), &at)?;
            Value::Object(
                cols.iter()
                    .zip(arr(raw))
                    .map(|(k, v)| (s(k).to_owned(), v.clone()))
                    .collect(),
            )
        } else {
            require(exact_fields(raw, &names), &at)?;
            raw.clone()
        };
        require(
            names.iter().all(|&k| valid_text(&row[k]))
                && key_names(kind).iter().all(|&k| !s(&row[k]).is_empty()),
            &at,
        )?;
        let number = |k: &str| positive_dn(row[k].as_str().unwrap_or(""));
        require(
            number("记录号")
                && seen.insert(key(kind, &row))
                && record_ids.insert((code(s(&row["表名"])), s(&row["记录号"]).to_owned())),
            &at,
        )?;
        let nonempty = |keys: &[&str]| keys.iter().all(|&k| !s(&row[k]).is_empty());
        let valid = match kind {
            "tracing" => {
                number("DN1")
                    && number("DN2")
                    && s(&row["DN2"]).parse::<u32>().ok() > s(&row["DN1"]).parse::<u32>().ok()
            }
            "grades" => nonempty(&["弯头名称", "管子名称", "法兰名称", "垫片名称", "螺栓螺母表"]),
            "pipes" => number("DN"),
            "bolts" => {
                number("DN")
                    && number("螺栓数量")
                    && number("螺母数量")
                    && nonempty(&["螺栓名称", "螺栓规格", "螺母名称", "螺母规格"])
            }
            _ => false,
        };
        require(valid, &at)?;
        rows.push(row);
    }
    Ok(Value::Array(rows))
}

/// 已整体验证的库包。每次取库均返回独立的工程快照。
#[derive(Clone, Debug)]
pub struct Catalog {
    public: bool,
    installed: Value,
    patched: Value,
    patch: Value,
}

impl Catalog {
    pub fn public() -> Self {
        let primary = include_str!("../../../data/installed.json");
        let revision = include_str!("../../../data/library.json");
        let pair = format!(r#"{{"primary":{primary},"revision":{revision}}}"#);
        let catalog = Self::from_bytes(pair.as_bytes()).expect("内置合成教学库必须通过校验");
        assert!(catalog.is_public(), "内置库必须标有 publicDemo:true");
        catalog
    }

    /// 从本机单一 JSON 文件读取完整库对。失败时没有可供使用的半套库。
    pub fn load(path: &Path) -> Result<Self, String> {
        Self::from_bytes(&read_limited(path, MAX_CATALOG)?)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        require(bytes.len() <= MAX_CATALOG as usize, "最大 6 MB")?;
        let pair = parse(bytes)?;
        require(
            exact_fields(&pair, &["primary", "revision"]),
            "primary / revision",
        )?;
        let a = &pair["primary"];
        let b = &pair["revision"];
        let public = a.get("publicDemo").is_some();
        let mut primary = vec!["source", "grades", "pipes", "bolts", "tracing"];
        let mut revision = vec![
            "name", "revision", "digest", "grades", "pipes", "bolts", "gaskets",
        ];
        if public {
            primary.push("publicDemo");
            revision.push("publicDemo");
            require(
                a["publicDemo"] == true && b["publicDemo"] == true,
                "publicDemo",
            )?;
        }
        require(
            exact_fields(a, &primary) && exact_fields(b, &revision),
            "primary / revision",
        )?;
        require(
            digest(&a["source"]) && digest(&b["digest"]),
            "source / digest",
        )?;
        require(
            valid_text(&b["name"])
                && !s(&b["name"]).is_empty()
                && b["revision"] == if public { "DEMO-B" } else { "20190923" },
            "revision",
        )?;
        require(
            b["gaskets"].as_array().is_some_and(Vec::is_empty),
            "gaskets",
        )?;

        // Both source formats have fixed row counts. Empty or truncated tables
        // must not silently become a partial override of the active catalog.
        let first_count = if public {
            [3, 3, 3, 2]
        } else {
            [18, 195, 2468, 22]
        };
        let second_count = if public { [3, 3, 3] } else { [23, 24, 258] };
        let mut first = json!({"gaskets":[],"digest":a["source"]});
        let mut second = json!({"id":"patch","revision":b["revision"],"digest":b["digest"],"tracing":[],"gaskets":[]});
        for (kind, n) in ["grades", "pipes", "bolts", "tracing"]
            .into_iter()
            .zip(first_count)
        {
            first[kind] = unpack_table(&a[kind], kind, n, true)?;
        }
        for (kind, n) in ["grades", "pipes", "bolts"].into_iter().zip(second_count) {
            second[kind] = unpack_table(&b[kind], kind, n, false)?;
        }
        let grades = arr(&first["grades"])
            .iter()
            .map(|r| code(s(&r["管道等级"])))
            .collect::<HashSet<_>>();
        let required = if public { DEMO_GRADES } else { LOCAL_GRADES };
        require(
            required.iter().all(|&k| grades.contains(k))
                && arr(&coverage(&first)["issues"]).is_empty(),
            "primary 等级及引用",
        )?;
        if public {
            require(
                arr(&coverage(&second)["issues"]).is_empty()
                    && arr(&second["grades"])
                        .iter()
                        .all(|g| grades.contains(&code(s(&g["管道等级"])))),
                "示例库引用",
            )?;
            let blank = json!({"id":"installed","name":"空白自建库","revision":"自建","grades":[],"pipes":[],"bolts":[],"tracing":[],"gaskets":[]});
            first["id"] = "patched".into();
            first["name"] = "示例A".into();
            first["revision"] = "DEMO-A".into();
            first["publicDemo"] = true.into();
            second["name"] = "示例B".into();
            second["publicDemo"] = true.into();
            Ok(Self {
                public,
                installed: blank,
                patched: first,
                patch: second,
            })
        } else {
            first["id"] = "installed".into();
            first["name"] = "2015 原版安装库".into();
            first["revision"] = "2.09.20150413".into();
            second["name"] = "2019 独立修订表（1.0）".into();
            let mut patched = json!({"id":"patched","name":"2019 修订 + 安装底表（试配）","revision":"20190923+20150413","digest":a["source"],"patchDigest":b["digest"],"gaskets":[],"tracing":first["tracing"],"grades":second["grades"]});
            for kind in ["pipes", "bolts"] {
                let revised = arr(&second[kind]);
                let names = revised
                    .iter()
                    .map(|r| code(s(&r["表名"])))
                    .collect::<HashSet<_>>();
                let retained = arr(&first[kind])
                    .iter()
                    .filter(|r| !names.contains(&code(s(&r["表名"]))));
                patched[kind] = Value::Array(revised.iter().chain(retained).cloned().collect());
            }
            Ok(Self {
                public,
                installed: first,
                patched,
                patch: second,
            })
        }
    }

    pub fn is_public(&self) -> bool {
        self.public
    }
    pub fn default_policy(&self) -> &'static str {
        if self.public { "explicit" } else { "observed" }
    }

    pub fn editions(&self) -> Value {
        json!({"installed":self.installed["name"],"patched":self.patched["name"],"patch":self.patch["name"]})
    }

    pub fn edition(&self, id: &str) -> Result<Value, String> {
        match id {
            "installed" => Ok(self.installed.clone()),
            "patched" => Ok(self.patched.clone()),
            "patch" => Ok(self.patch.clone()),
            _ => Err("请选择项目库版本".into()),
        }
    }

    /// 空策略沿用当前版本默认值，独立修订表始终默认手填副数。
    pub fn new_project(&self, name: &str, edition: &str, policy: &str) -> Result<Value, String> {
        let policy = if !policy.is_empty() {
            policy
        } else if edition == "patch" {
            "explicit"
        } else {
            self.default_policy()
        };
        new_document(name, self.edition(edition)?, policy)
    }

    pub fn demo(&self) -> Value {
        let mut p = self
            .new_project(
                "管段与配套教学演示",
                if self.public { "patched" } else { "installed" },
                "observed",
            )
            .expect("内置工程模板");
        p["sample"] = true.into();
        p["no"] = "DEMO-02".into();
        p["designer"] = "演示".into();
        let [main, quick, branch] = if self.public {
            DEMO_GRADES
        } else {
            LOCAL_GRADES
        };
        let examples = [
            (
                format!("DEMO-A001-25-{main}-H"),
                "演示进液",
                "教学槽一",
                "演示盘一",
                ["1", "12.5", "1", "11"],
            ),
            (
                format!("DEMO2-A002-25-{main}-H"),
                "演示回流",
                "演示盘一",
                "教学槽一",
                ["1", "8.2", "1", "1"],
            ),
            (
                format!("DEMO3-A003-20-{quick}"),
                "演示快装",
                "教学槽二",
                "快装接口",
                ["0", "6", "2", "3"],
            ),
            (
                format!("DEMO4-A004-32-{main}-C"),
                "演示冷液",
                "冷源模型",
                "演示盘二",
                ["0", "5.8", "1", "0"],
            ),
            (
                format!("DEMO5-A005-25-{branch}"),
                "演示支路",
                "演示盘二",
                "支路模型",
                ["1", "3.5", "2", "0"],
            ),
        ];
        let order = default_order();
        let mut lines = vec![];
        let mut media = vec![];
        let mut valves = vec![];
        for (tag, medium, start, end, qty) in examples {
            let mut line = make_line(&tag, &order, true).expect("演示管号");
            line["start"] = start.into();
            line["end"] = end.into();
            for (i, q) in qty.into_iter().enumerate() {
                line["items"][i]["qty"] = q.into()
            }
            media.push(json!({"物料代号":line["media"],"介质名称":medium}));
            let name = if line["grade"] == quick {
                "隔膜阀"
            } else if line["grade"] == branch {
                "球阀"
            } else {
                "截止阀"
            };
            valves.push(json!({"物料代号":line["media"],"管道等级":line["grade"],"阀门名称":name,"阀门型号":format!("演示-{name}"),"材料":"演示阀材","标准号":"演示阀规则"}));
            lines.push(line);
        }
        p["lines"] = Value::Array(lines);
        p["media"] = Value::Array(media);
        p["valves"] = Value::Array(valves);
        if self.public {
            p["thermal"] = json!({"hname":"演示保温层","cname":"演示保冷层","h1":"40","h2":"80","c1":"40","c2":"80","ht1":"27","ht2":"37","ht3":"47","ct1":"31","ct2":"41","ct3":"51"});
        }
        init_library(&mut p, "conditions").expect("演示工况");
        p
    }
}

pub(crate) fn default_order() -> Vec<String> {
    ORDER.map(String::from).to_vec()
}

pub(crate) fn make_line(tag: &str, order: &[String], template: bool) -> Result<Value, String> {
    let mut line = parse_tag(tag, order)?;
    line["id"] = uid().into();
    for k in ["start", "end", "note"] {
        line[k] = "".into()
    }
    let items = if template {
        tc_mto::template(&json!({"formatting":"original"}))
    } else {
        Vec::new()
    };
    line["items"] = Value::Array(items);
    Ok(line)
}

pub(crate) fn new_document(name: &str, db: Value, policy: &str) -> Result<Value, String> {
    if !matches!(policy, "explicit" | "observed") {
        return Err("配套计算方式无效".into());
    }
    if !["grades", "pipes", "bolts", "gaskets"]
        .iter()
        .all(|&k| db[k].is_array())
    {
        return Err("工程材料库缺少必要表".into());
    }
    let name = if name.trim().is_empty() {
        "未命名工程"
    } else {
        name.trim()
    };
    if name.encode_utf16().count() > 8192 {
        return Err("工程名称过长".into());
    }
    let mut p = json!({"format":"tongcai-project","version":2,"id":uid(),"name":name,"no":"","designer":"","revision":"A","updated":now(),
        "media":[],"valves":[],"conditions":[],"lines":[],"extra":[],"order":ORDER,"factors":{},"sample":false,"takeoff":policy,
        "grouping":"strict","formatting":"original","createdWith":env!("CARGO_PKG_VERSION")});
    p["db"] = db;
    Ok(p)
}

/// 仅在副本中换库。保留原始录入和手工附表，清除所有依赖原库的调整。
pub fn swap_copy(p: &Value, db: &Value, policy: &str, name: &str) -> Value {
    let mut q = p.clone();
    if !q.is_object() {
        return Value::Null;
    }
    q["db"] = db.clone();
    q["version"] = 2.into();
    q["id"] = uid().into();
    q["name"] = if name.is_empty() {
        format!("{}（换库）", s(&p["name"]))
    } else {
        name.to_owned()
    }
    .into();
    q["takeoff"] = if policy.is_empty() {
        "explicit"
    } else {
        policy
    }
    .into();
    if s(&p["grouping"]).is_empty() {
        q["grouping"] = "strict".into()
    }
    if s(&p["formatting"]).is_empty() {
        q["formatting"] = "legacy".into()
    }
    q["rebasedFrom"] = json!({"name":p["name"],"library":p["db"]["name"],"when":now()});
    for k in [
        "catalog",
        "formal",
        "adjust",
        "factors",
        "auxSources",
        "auxAudit",
        "specTrace",
    ] {
        q[k] = json!({})
    }
    q.as_object_mut().unwrap().remove("factorDraft");
    q["manual"] = json!([]);
    q["hideDetailedBolts"] = false.into();
    if let Some(rows) = q["extra"].as_array_mut() {
        rows.retain(|r| match &r["source"] {
            Value::Null | Value::Bool(false) => true,
            Value::String(value) => value.is_empty(),
            Value::Number(n) => n.as_f64() == Some(0.0),
            _ => false,
        });
    }
    for line in q["lines"].as_array_mut().into_iter().flatten() {
        for it in line
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if it.is_object() {
                it["fitChecked"] = false.into()
            }
        }
    }
    q
}
