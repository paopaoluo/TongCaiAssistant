use crate::{arr, code, s, text};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap, HashSet},
};
pub use tc_mto::{init_library, reset_fit};

/// 使用计算引擎的列顺序和主键，伴热映射仅属于外部库包。
pub fn fields(kind: &str) -> &'static [&'static str] {
    if kind == "tracing" {
        &["DN1", "DN2"]
    } else {
        tc_mto::fields(kind)
    }
}

pub(crate) fn key_names(kind: &str) -> &'static [&'static str] {
    if kind == "tracing" {
        &["DN1"]
    } else {
        tc_mto::key_names(kind)
    }
}

pub(crate) fn key(kind: &str, row: &Value) -> Vec<String> {
    key_names(kind).iter().map(|k| code(s(&row[k]))).collect()
}

pub fn internal(cat: &str) -> Option<&str> {
    match cat {
        "GDP" => Some("GSK"),
        "HLS" => Some("BLT"),
        "ILM" => Some("NUT"),
        "AGZ" | "BFM" | "CWT" | "DGJ" | "EQT" | "FFL" => Some(cat),
        _ => None,
    }
}

pub fn original(cat: &str) -> &str {
    match cat {
        "GSK" => "GDP",
        "BLT" => "HLS",
        "NUT" => "ILM",
        other => other,
    }
}

pub(crate) fn legacy_project_table(kind: &str) -> bool {
    matches!(kind, "media" | "valves" | "conditions")
}

/// 旧表按实际列名和别名映射。源表缺列不出现在结果中，明确空白仍保留。
pub fn map_old_row(kind: &str, row: &Value) -> Value {
    let mut out = json!({});
    for &k in fields(kind) {
        let aliases: &[&str] = match k {
            "物料代号" => &["物料名称"],
            "介质状态" => &["状态"],
            "工作压力" => &["工作表压"],
            "设计压力" => &["设计表压"],
            "压力管道代号" => &["YLGDDH", "压力代号"],
            "试验介质" => &["试压介质"],
            _ => &[],
        };
        let v = std::iter::once(k)
            .chain(aliases.iter().copied())
            .find_map(|name| row.get(name).filter(|v| !v.is_null()));
        if let Some(v) = v {
            out[k] = text(v).into();
        }
    }
    out
}

/// 返回 (新增行数, 更新行数)。所有主键和数量检查都通过后才落入工程。
pub fn merge_table(p: &mut Value, kind: &str, imports: &[Value]) -> Result<(usize, usize), String> {
    if !tc_mto::TABLE_NAMES.contains(&kind) {
        return Err("材料表类型无效".into());
    }
    let data = tc_mto::table_rows(p, kind)
        .as_array()
        .ok_or("工程缺少材料表")?;
    let mut known = HashMap::with_capacity(data.len());
    for row in data {
        if known.insert(tc_mto::key_for(kind, row), row).is_some() {
            return Err("库内有重复主键，请核对原表".into());
        }
    }
    // 引擎按整行替换。只为同主键的旧选用表补齐未提供的列，整批仍由引擎校验后写入。
    let mut prepared = Cow::Borrowed(imports);
    for (i, src) in imports.iter().enumerate() {
        if !src.is_object() {
            return Err("材料记录格式无效".into());
        }
        let prior = if legacy_project_table(kind) {
            known.get(&tc_mto::key_for(kind, src)).copied()
        } else {
            None
        };
        for &k in fields(kind) {
            if src.get(k).is_none()
                && let Some(original) = prior.and_then(|row| row.get(k))
            {
                prepared.to_mut()[i][k] = original.clone();
            }
            let v = &src[k];
            if v.is_array() || v.is_object() {
                return Err(format!("{k} 字段格式无效"));
            }
            if s(v).encode_utf16().count() > 8192 {
                return Err(format!("{k} 字段超过 8192 字符"));
            }
        }
    }
    let result = tc_mto::merge_table(p, kind, &prepared)?;
    Ok((
        result["added"].as_u64().unwrap_or_default() as usize,
        result["updated"].as_u64().unwrap_or_default() as usize,
    ))
}

/// 只报告缺表和可能的括号修复建议，不自动改动库。
pub fn coverage(db: &Value) -> Value {
    let names = |kind: &str| {
        arr(&db[kind])
            .iter()
            .map(|r| code(s(&r["表名"])))
            .collect::<HashSet<_>>()
    };
    let pipes = names("pipes");
    let bolts = names("bolts");
    let mut issues = vec![];
    let mut suggestions = vec![];
    for g in arr(&db["grades"]) {
        for (field, available) in [("管子壁厚表", &pipes), ("螺栓螺母表", &bolts)] {
            let from = s(&g[field]);
            if from == "无" || available.contains(&code(from)) {
                continue;
            }
            issues.push(json!([
                g["管道等级"],
                field,
                if from.is_empty() {
                    "表名空白"
                } else {
                    from
                }
            ]));
            if field == "螺栓螺母表" && from.contains('（') && !from.ends_with('）') {
                let wanted = format!("{}）", code(from));
                if let Some(to) = arr(&db["bolts"])
                    .iter()
                    .find(|r| code(s(&r["表名"])) == wanted)
                {
                    suggestions.push(
                        json!({"grade":g["管道等级"],"field":field,"from":from,"to":to["表名"]}),
                    );
                }
            }
        }
    }
    json!({"pipe":pipes.len(),"bolt":bolts.len(),"issues":issues,"suggestions":suggestions})
}

fn grade_index(db: &Value) -> HashMap<String, &Value> {
    arr(&db["grades"])
        .iter()
        .map(|g| (code(s(&g["管道等级"])), g))
        .collect()
}

fn describe(grade: Option<&&Value>) -> String {
    let Some(g) = grade else {
        return "无此等级".into();
    };
    ["管子名称", "管子材料", "法兰类型", "PN"]
        .iter()
        .map(|k| s(&g[k]))
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(" / ")
}

/// 统计一段内主管与行级覆盖涉及的等级。同一等级每段最多计一次。
pub fn compare_editions(source: &Value, dest: &Value, lines: &[Value]) -> Value {
    let a = grade_index(source);
    let b = grade_index(dest);
    let mut uses: HashMap<String, usize> = HashMap::new();
    for l in lines {
        let keys = std::iter::once(l)
            .chain(arr(&l["items"]))
            .map(|v| code(s(&v["grade"])))
            .collect::<HashSet<_>>();
        for grade in keys.into_iter().filter(|g| !g.is_empty()) {
            *uses.entry(grade).or_default() += 1
        }
    }
    let keys = a
        .keys()
        .chain(b.keys())
        .chain(uses.keys())
        .collect::<BTreeSet<_>>();
    Value::Array(keys.into_iter().map(|grade|{
        let from=a.get(grade);let to=b.get(grade);
        let mut changed=vec![];
        let state=match (from,to) {
            (None,None)=>"均未定义",(Some(_),None)=>"目标缺失",(None,Some(_))=>"目标新增",
            (Some(x),Some(y))=>{
                changed=fields("grades").iter().filter(|&&k|x.get(k)!=y.get(k)).copied().collect();
                if changed.is_empty(){"定义相同"}else{"定义不同"}
            }
        };
        json!({"grade":grade,"from":describe(from),"to":describe(to),"changed":changed,"uses":uses.get(grade).copied().unwrap_or_default(),"state":state})
    }).collect())
}
