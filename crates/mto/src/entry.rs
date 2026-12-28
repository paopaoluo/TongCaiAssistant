use crate::{ORDER, item, parse_tag, uid, value::*};
use serde_json::{Value, json};
use std::collections::HashSet;

pub fn identity(line: &Value) -> String {
    ORDER
        .iter()
        .map(|&k| code(&line[k]))
        .collect::<Vec<_>>()
        .join("|")
}

pub(crate) fn order_of(p: &Value) -> Vec<String> {
    rows(&p["order"]).iter().map(txt).collect()
}

pub fn template(p: &Value) -> Vec<Value> {
    let original = p["formatting"] == "original";
    let cats = if original {
        ["BFM", "AGZ", "CWT", "FFL"]
    } else {
        ["AGZ", "BFM", "CWT", "FFL"]
    };
    cats.iter()
        .map(|cat| {
            let mut it = item(cat);
            if original && *cat == "FFL" {
                it["unit"] = "个".into();
            }
            it
        })
        .collect()
}

pub fn preview(p: &Value, text: &str, order: &[String]) -> Result<Vec<Value>, String> {
    if order.len() != ORDER.len() || ORDER.iter().any(|&k| !order.iter().any(|t| t == k)) {
        return Err("各字段位置只能选择一次".into());
    }
    let mut known: HashSet<_> = rows(&p["lines"]).iter().map(identity).collect();
    let grades: HashSet<_> = rows(&p["db"]["grades"])
        .iter()
        .map(|g| code(&g["管道等级"]))
        .collect();
    let mut result = Vec::new();
    for raw in text.split(['\r', '\n']).map(trim).filter(|x| !x.is_empty()) {
        if result.len() >= 30_000 {
            return Err("每批最多读取 30,000 行，请分批导入".into());
        }
        let mut cells = raw.split(['\t', ',']).map(|t| {
            let t = trim(t);
            t.strip_prefix('"')
                .and_then(|q| q.strip_suffix('"'))
                .unwrap_or(t)
        });
        let index = result.len() + 1;
        match parse_tag(cells.next().unwrap_or_default(), order) {
            Err(e) => result.push(json!({"index":index,"raw":raw,"state":"invalid","reason":e})),
            Ok(mut row) => {
                let (state, reason) = if !known.insert(identity(&row)) {
                    ("duplicate", "已存在相同管号")
                } else if grades.contains(s(&row["grade"])) {
                    ("ok", "可导入")
                } else {
                    ("unknown", "等级未建，可导入待补")
                };
                row["index"] = index.into();
                row["raw"] = raw.into();
                row["start"] = cells.next().unwrap_or_default().into();
                row["end"] = cells.next().unwrap_or_default().into();
                row["state"] = state.into();
                row["reason"] = reason.into();
                result.push(row);
            }
        }
    }
    Ok(result)
}

pub fn insert(p: &mut Value, records: &[Value]) -> Result<Vec<Value>, String> {
    let mut existing: HashSet<_> = rows(&p["lines"]).iter().map(identity).collect();
    let mut added = Vec::new();
    for row in records {
        if !matches!(s(&row["state"]), "ok" | "unknown") || !existing.insert(identity(row)) {
            continue;
        }
        if existing.len() > 30_000 {
            return Err("超过单工程 30,000 段上限".into());
        }
        let mut line = json!({"id":uid(),"tag":row["tag"],"start":raw(&row["start"]),"end":raw(&row["end"]),"note":"","items":template(p)});
        for k in ORDER {
            line[k] = row[k].clone();
        }
        added.push(line);
    }
    p["lines"]
        .as_array_mut()
        .ok_or("工程缺少管段表")?
        .extend(added.iter().cloned());
    Ok(added)
}

pub fn amend(p: &mut Value, id: &str, text: &str) -> Result<(), String> {
    let v = parse_tag(text, &order_of(p))?;
    let key = identity(&v);
    let lines = p["lines"].as_array_mut().ok_or("工程缺少管段表")?;
    if lines.iter().any(|l| l["id"] != id && identity(l) == key) {
        return Err("相同管号已存在".into());
    }
    let line = lines
        .iter_mut()
        .find(|l| l["id"] == id)
        .ok_or("未找到管段")?;
    for k in ORDER.into_iter().chain(["tag"]) {
        line[k] = v[k].clone();
    }
    Ok(())
}

pub fn paste_item(src: &Value, line: &Value, dest: &Value) -> Value {
    let mut it = src.clone();
    it["id"] = uid().into();
    it["qty"] = dest["qty"].clone();
    it["dn"] = alt(&dest["dn"], &line["dn"]).clone();
    it["grade"] = raw(&dest["grade"]).into();
    it["joints"] = "".into();
    it["fitChecked"] = false.into();
    it
}

/// 写入差异字段；恢复底稿用量时撤销该数量覆盖，保留其余修改。
pub fn edit_formal(p: &mut Value, src: &Value, values: &Value) -> Result<(), String> {
    let key = source_key(src);
    if p["formal"].is_null() {
        p["formal"] = json!({});
    }
    let store = p["formal"].as_object_mut().ok_or("调整表结构不正确")?;
    let mut adjusted = store
        .get(&key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (field, v) in values.as_object().ok_or("调整表结构不正确")? {
        if field == "qty" {
            if numeric(v) == numeric(&src["qty"]) {
                continue;
            }
            if src.get("baseQty").is_some_and(|q| numeric(v) == numeric(q)) {
                adjusted.remove("qty");
                adjusted.remove("baseQty");
                adjusted.remove("baseUnit");
            } else {
                adjusted.insert("qty".into(), txt(v).into());
                adjusted.insert(
                    "baseUnit".into(),
                    src.get("baseUnit").unwrap_or(&src["unit"]).clone(),
                );
                adjusted.insert(
                    "baseQty".into(),
                    src.get("baseQty")
                        .filter(|q| !q.is_null())
                        .unwrap_or(&src["qty"])
                        .clone(),
                );
            }
        } else if EDIT_FIELDS.contains(&field.as_str()) && txt(v) != txt(&src[field]) {
            adjusted.insert(field.clone(), txt(v).into());
        }
    }
    if adjusted.is_empty() {
        store.remove(&key);
    } else {
        store.insert(key, Value::Object(adjusted));
    }
    Ok(())
}

/// 应用整份系数草稿。传入当前工程的完整报表（含所有页），任何一项无效均不修改工程。
pub fn apply_factor_draft(p: &mut Value, report: &Value) -> Result<usize, String> {
    let Some(draft) = p.get("factorDraft") else {
        return Ok(0);
    };
    let changes = draft.as_object().ok_or("待应用系数格式有误")?;
    if changes.is_empty() {
        return Ok(0);
    }
    let keys: HashSet<_> = rows(&report["totals"])
        .iter()
        .map(|t| s(&t["factorKey"]))
        .collect();
    for (key, factor) in changes {
        if !keys.contains(key.as_str()) {
            return Err("暂存系数的材料已不在总表，请核实材料或放弃待应用项".into());
        }
        if !valid_factor(s(factor)) {
            return Err("系数应在 1.000 至 1.100 之间，最多三位小数。全部待应用项均保留。".into());
        }
    }
    let mut updated = p["factors"].as_object().ok_or("工程系数格式有误")?.clone();
    let count = changes.len();
    updated.extend(changes.clone());
    let project = p.as_object_mut().ok_or("工程文件格式不正确")?;
    project.insert("factors".into(), Value::Object(updated));
    project.remove("factorDraft");
    Ok(count)
}

pub fn reset_fit(p: &mut Value, id: &str) {
    if let Some(store) = p["formal"].as_object_mut() {
        for cat in ["GSK", "BLT", "NUT"] {
            store.remove(&format!("{id}:{cat}"));
        }
    }
}
