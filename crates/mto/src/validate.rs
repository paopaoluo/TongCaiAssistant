use crate::{ORDER, build, entry::order_of, identity, parse_tag, tables::*, value::*};
use serde_json::Value;
use std::collections::HashSet;

const FORMAT: &str = "工程文件格式不正确";
const SIZE: &str = "工程超过 2500 万字符或 60 MB，请分项目备份及保存";

fn ensure(ok: bool, message: &str) -> Result<(), String> {
    if ok { Ok(()) } else { Err(message.to_owned()) }
}
fn flat(row: &Value) -> bool {
    row.as_object()
        .is_some_and(|r| r.values().all(|v| !v.is_object() && !v.is_array()))
}
fn array_of(v: &Value, test: impl Fn(&Value) -> bool) -> bool {
    v.as_array().is_some_and(|list| list.iter().all(test))
}
fn map_of(v: &Value, test: impl Fn(&Value) -> bool) -> bool {
    v.as_object().is_some_and(|obj| obj.values().all(test))
}
fn strings(v: &Value) -> bool {
    array_of(v, Value::is_string)
}

fn check_fields(v: &Value, depth: usize) -> Result<(), String> {
    ensure(depth <= 128, "工程字段嵌套过深")?;
    match v {
        Value::Object(obj) => {
            for (key, child) in obj {
                ensure(
                    !matches!(key.as_str(), "__proto__" | "prototype" | "constructor"),
                    "文件存在无效字段",
                )?;
                check_fields(child, depth + 1)?;
            }
        }
        Value::Array(list) => {
            for child in list {
                check_fields(child, depth + 1)?;
            }
        }
        Value::String(st) if st.len() > 8192 => {
            ensure(st.encode_utf16().count() <= 8192, "工程字段过长")?
        }
        _ => {}
    }
    Ok(())
}

fn record<'a>(row: &'a Value, ids: &mut HashSet<&'a str>) -> Result<(), String> {
    let id = s(&row["id"]);
    ensure(
        id.len() == 24
            && id
                .bytes()
                .all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(&x)),
        FORMAT,
    )?;
    ensure(ids.insert(id), "记录标识重复")
}

fn check_legacy(l: &Value) -> Result<(), String> {
    let msg = "原表对照索引无效";
    ensure(
        l["version"].as_f64() == Some(1.0)
            && matches!(
                s(&l["stage"]),
                "formal" | "draft" | "final" | "tags" | "listing"
            )
            && l["title"].is_string()
            && map_of(&l["profiles"], flat)
            && array_of(&l["oldTotal"], flat)
            && array_of(&l["features"], flat)
            && strings(&l["warnings"]),
        msg,
    )?;
    for (k, stage) in l["stages"].as_object().ok_or(msg)? {
        ensure(
            matches!(k.as_str(), "draft" | "formal" | "final")
                && array_of(stage, |v| {
                    flat(v) && v["tag"].is_string() && CATS.contains(&s(&v["cat"]))
                }),
            msg,
        )?;
    }
    Ok(())
}

fn check_options(p: &Value) -> Result<(), String> {
    for k in ["formal", "features", "adjust"] {
        ensure(p.get(k).is_none_or(|v| map_of(v, flat)), "调整表结构不正确")?;
    }
    ensure(
        p.get("factorDraft")
            .is_none_or(|v| map_of(v, Value::is_string)),
        "待应用系数格式有误",
    )?;
    ensure(p.get("equipment").is_none_or(|v| array_of(v, flat)), FORMAT)?;
    ensure(p.get("disabledTags").is_none_or(strings), FORMAT)?;
    for k in ["specTrace", "catalog"] {
        ensure(p.get(k).is_none_or(|v| map_of(v, strings)), FORMAT)?;
    }
    if let Some(arr) = p["db"].get("tracing") {
        ensure(
            array_of(arr, |t| {
                flat(t) && valid_dn(&raw(&t["DN1"])) && valid_dn(&raw(&t["DN2"]))
            }),
            "伴热对应表无效",
        )?;
    }
    ensure(p.get("thermal").is_none_or(flat), FORMAT)?;
    if let Some(paint) = p.get("paint") {
        ensure(
            paint.as_object().is_some_and(|obj| {
                obj.iter().all(|(k, v)| {
                    if k == "lines" {
                        strings(v)
                    } else {
                        !v.is_array() && !v.is_object()
                    }
                })
            }),
            FORMAT,
        )?;
    }
    ensure(
        p.get("auxAudit")
            .is_none_or(|v| map_of(v, |a| array_of(a, flat))),
        FORMAT,
    )?;
    if let Some(l) = p.get("legacy") {
        check_legacy(l)?;
    }
    Ok(())
}

pub fn project_text(p: &Value) -> Result<String, String> {
    let out = serde_json::to_string(p).map_err(|e| e.to_string())?;
    ensure(
        out.len() <= 60_000_000
            && (out.len() <= 25_000_000 || out.encode_utf16().count() <= 25_000_000),
        SIZE,
    )?;
    Ok(out)
}

pub fn restore(input: &str) -> Result<Value, String> {
    ensure(input.len() <= 60_000_000, "工程文件过大或类型不正确")?;
    let p: Value = serde_json::from_str(input.strip_prefix('\u{feff}').unwrap_or(input))
        .map_err(|e| format!("{FORMAT}：{e}"))?;
    validate(&p)?;
    Ok(p)
}

/// 读取工程时进行结构、全局标识和业务检查。底稿待补行允许保留。
pub fn validate(p: &Value) -> Result<(), String> {
    ensure(
        matches!(p["version"].as_f64(), Some(1.0 | 2.0)) && p["format"] == "tongcai-project",
        "仅支持统材助手的 .tcproj 或工程 JSON",
    )?;
    check_fields(p, 0)?;
    project_text(p)?;
    ensure(
        p["takeoff"].is_null() || matches!(s(&p["takeoff"]), "observed" | "explicit"),
        "配套计算方式无效",
    )?;
    ensure(
        p["grouping"].is_null() || matches!(s(&p["grouping"]), "strict" | "visible"),
        "汇总方式无效",
    )?;
    let mut ids = HashSet::new();
    record(p, &mut ids)?;
    ensure(
        !trim(s(&p["name"])).is_empty()
            && p["db"].is_object()
            && p["lines"].is_array()
            && rows(&p["lines"]).len() <= 30_000
            && p["extra"].is_array(),
        FORMAT,
    )?;
    let order = order_of(p);
    ensure(
        strings(&p["order"])
            && order.len() == 5
            && ORDER
                .iter()
                .all(|&k| rows(&p["order"]).iter().any(|v| v == k)),
        FORMAT,
    )?;
    for table in TABLE_NAMES {
        for row in table_rows(p, table).as_array().ok_or(FORMAT)? {
            ensure(
                key_names(table)
                    .iter()
                    .all(|&key| !trim(s(&row[key])).is_empty())
                    && map_of(row, |v| v.is_string() || v.is_number()),
                FORMAT,
            )?;
        }
    }
    ensure(
        flat(&p["factors"])
            && ["no", "designer", "revision"]
                .iter()
                .all(|&k| p[k].is_string()),
        "工程信息缺少必要字段",
    )?;
    check_options(p)?;
    if let Some(manual) = p.get("manual") {
        for row in manual.as_array().ok_or(FORMAT)? {
            ensure(flat(row) && CATS.contains(&s(&row["cat"])), FORMAT)?;
            record(row, &mut ids)?;
        }
    }
    let mut tags = HashSet::new();
    for l in rows(&p["lines"]) {
        record(l, &mut ids)?;
        ensure(
            ORDER.iter().all(|&k| l[k].is_string())
                && l["tag"].is_string()
                && l["items"].is_array(),
            FORMAT,
        )?;
        ensure(
            valid_dn(s(&l["dn"])) && ["media", "seq", "grade"].iter().all(|&k| truthy(&l[k])),
            "管号字段不完整",
        )?;
        let key = identity(l);
        let parsed = parse_tag(s(&l["tag"]), &order);
        ensure(
            parsed.is_ok_and(|v| identity(&v) == key),
            "管号与拆分字段不一致",
        )?;
        ensure(tags.insert(key), "管号重复")?;
        for it in rows(&l["items"]) {
            record(it, &mut ids)?;
            ensure(flat(it) && CATS[..9].contains(&s(&it["cat"])), FORMAT)?;
        }
    }
    for row in rows(&p["extra"]) {
        record(row, &mut ids)?;
        ensure(flat(row) && CATS[9..].contains(&s(&row["cat"])), FORMAT)?;
    }
    build(p).map(|_| ())
}
