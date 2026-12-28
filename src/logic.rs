//! Domain mutations shared by the application and non-visual regression tests.
use crate::{
    forms::Form,
    model::*,
    tables::{self, EQUIP, EXTRA, Record},
};
use serde_json::json;
use std::collections::{HashMap, HashSet};

pub fn get_name(f: &Form) -> Result<String> {
    let v = f.get("name");
    if v.is_empty() || v.chars().count() > 80 {
        return Err("工程名称必须为 1 至 80 个字".into());
    }
    Ok(v)
}
pub fn metadata(p: &mut V, f: &Form) -> Result<()> {
    p["name"] = json!(get_name(f)?);
    for k in ["revision", "designer", "no"] {
        p[k] = json!(f.get(k))
    }
    Ok(())
}
pub fn save_item(p: &mut V, f: &Form) -> Result<()> {
    let (i, j) = locate_item(p, &f.get("id")).ok_or("材料行已变化，请重新选择")?;
    let cat = f.get("cat");
    let mut it = p["lines"][i]["items"][j].clone();
    for k in [
        "cat", "qty", "name", "unit", "dn", "grade", "spec", "pn", "material", "standard",
        "weight", "note",
    ] {
        it[k] = json!(f.get(k));
    }
    let dn = s(&it["dn"]);
    if !dn.is_empty() && (!positive_number(dn, false, 0) || dn.len() > 5 || dn.starts_with('0')) {
        return Err("行口径应填写正整数或留空".into());
    }
    if !s(&it["weight"]).is_empty() && !positive_number(s(&it["weight"]), true, 3) {
        return Err("单重须为非负数".into());
    }
    if cat == "AGZ" {
        for k in ["thermal", "layers", "insThickness", "shellDN"] {
            it[k] = json!(f.get(k));
        }
        for (k, n, d) in [
            ("layers", "层数", 0),
            ("insThickness", "厚度", 3),
            ("shellDN", "管壳 DN", 0),
        ] {
            if !s(&it[k]).is_empty() && !positive_number(s(&it[k]), false, d) {
                return Err(format!("{n} 需为正数"));
            }
        }
        it["traced"] = json!(f.yes("traced"));
    } else {
        it["traced"] = json!(false);
    }
    if cat == "FFL" {
        for k in ["joints", "gasket"] {
            it[k] = json!(f.get(k))
        }
        let line = &p["lines"][i];
        let prior = &line["items"][j];
        let key = tc_mto::confirmation_key(p, line, &it);
        let old_checked = tc_mto::confirmation_current(p, line, prior);
        let approved = f.yes("fitChecked") && (!old_checked || s(&prior["checkedKey"]) == key);
        it["fitChecked"] = json!(approved);
        it["checkedKey"] = json!(if approved { key } else { String::new() });
    } else {
        it["fitChecked"] = json!(false);
        it["joints"] = json!("");
        it["gasket"] = json!("");
    }
    p["lines"][i]["items"][j] = it;
    Ok(())
}
pub fn apply_parameters(p: &mut V, f: &Form) -> Result<()> {
    if f.id == "thermal" {
        for prefix in ["h", "c"] {
            let a = f.get(&format!("{prefix}1"));
            let b = f.get(&format!("{prefix}2"));
            if !f.get(&format!("{prefix}name")).is_empty()
                && (!positive_number(&a, false, 0)
                    || !positive_number(&b, false, 0)
                    || num(&json!(a)) >= num(&json!(b)))
            {
                return Err(format!(
                    "{}材料的两档口径上限均须为正整数，第二档应大于第一档",
                    if prefix == "h" { "保温" } else { "保冷" }
                ));
            }
        }
        for k in ["ht1", "ht2", "ht3", "ct1", "ct2", "ct3", "pcoat", "ecoat"] {
            if !f.get(k).is_empty() && !positive_number(&f.get(k), false, 4) {
                return Err("厚度必须填写正数或留空".into());
            }
        }
        p["thermal"] = f.values.clone();
    } else {
        for key in ["primer", "finish"] {
            if f.get(key).is_empty() {
                continue;
            }
            if !positive_number(&f.get(&format!("{key}Rate")), false, 6) {
                return Err("已指定涂料时须填写对应的有效单耗".into());
            }
            if f.get("rateUnit") == "g"
                && !(1..=999).contains(
                    &f.get(&format!("{key}Layers"))
                        .parse::<u32>()
                        .unwrap_or_default(),
                )
            {
                return Err("按克制计算需填写 1 至 999 的涂刷遍数".into());
            }
        }
        p["paint"] = f.values.clone();
    }
    Ok(())
}
/// Imported tables may be represented solely by their rows. Editing the final
/// row must not implicitly remove the named table from the project.
pub(crate) fn retain_spec_names<'a>(
    p: &mut V,
    k: &str,
    names: impl IntoIterator<Item = &'a str>,
) -> Result<()> {
    if !tables::pub_table(k) {
        return Err("请先选择规格表管理器".into());
    }
    if p["catalog"][k].is_null() {
        p["catalog"][k] = json!([]);
    }
    let existing = p["catalog"][k].as_array_mut().ok_or("表名列表不正确")?;
    let mut known: HashSet<_> = existing.iter().map(|v| s(v).to_uppercase()).collect();
    for name in names {
        if !name.is_empty() && known.insert(name.to_uppercase()) {
            existing.push(json!(name));
        }
    }
    Ok(())
}

pub fn put_record(p: &mut V, f: &Form) -> Result<()> {
    let k = f.get("_table");
    let row = f.source.as_ref();
    let old = row.map(|x| &x.data).unwrap_or(&V::Null);
    let idx = row.map(|x| x.source);
    let fields = |keys: &[&str]| -> V {
        V::Object(
            keys.iter()
                .map(|&key| (key.to_string(), json!(f.get(key))))
                .collect(),
        )
    };
    match k.as_str() {
        "lines" => {
            let tag = f.get("tag");
            let i = if let Some(i) = idx {
                tc_mto::amend(p, s(&old["id"]), &tag)?;
                for item in p["lines"][i]["items"].as_array_mut().ok_or("无此管段")? {
                    item["fitChecked"] = json!(false)
                }
                i
            } else {
                let parsed = tc_mto::preview(p, &tag, &order(p))?;
                if parsed.len() != 1 || !matches!(s(&parsed[0]["state"]), "ok" | "unknown") {
                    return Err("输入的管号无效或已存在".into());
                }
                tc_mto::insert(p, &parsed)?;
                arr(&p["lines"]).len() - 1
            };
            for key in ["start", "end"] {
                p["lines"][i][key] = json!(f.get(key))
            }
        }
        "equipment" => {
            let tag = f.get("设备位号").to_uppercase();
            if tag.is_empty()
                || arr(&p["equipment"])
                    .iter()
                    .enumerate()
                    .any(|(i, x)| Some(i) != idx && txt(&x["设备位号"]).to_uppercase() == tag)
            {
                return Err("设备位号为空或重复，多台同型设备请填台数".into());
            }
            for k in ["台数", "椭圆封头", "平封头", "层数"] {
                let n = f.get(k);
                if !n.is_empty() && !positive_number(&n, k != "台数" && k != "层数", 0) {
                    return Err(format!("{k} 输入无效"));
                }
            }
            for key in [
                "直径",
                "直筒高度",
                "保温厚度",
                "核定面积",
                "核定体积",
                "保护面积",
                "封头保温面积",
            ] {
                let v = f.get(key);
                if !v.is_empty()
                    && !positive_number(&v, matches!(key, "保护面积" | "封头保温面积"), 6)
                {
                    return Err(format!("{key} 数值无效"));
                }
            }
            let rec = fields(&EQUIP);
            if let Some(i) = idx {
                p["equipment"][i] = rec
            } else {
                table_mut(p, "equipment")?.push(rec)
            }
        }
        "features" => {
            let id = s(&old["id"]);
            if id.is_empty() {
                return Err("请选择已有工况".into());
            }
            let mut delta = if p["features"][id].is_object() {
                p["features"][id].clone()
            } else {
                json!({})
            };
            for fld in &f.fields {
                let key = &fld.key;
                if f.get(key) != txt(&old[key]) {
                    delta[key] = json!(f.get(key));
                }
            }
            p["features"][id] = delta;
        }
        "factors" => {
            let key = s(&old["factorKey"]);
            if key.is_empty() {
                return Err("请先选择一个材料组合".into());
            }
            let val = f.get("factor");
            if !tc_mto::valid_factor(&val) {
                return Err("系数必须介于 1.000 和 1.100，最多三位小数".into());
            }
            if num(&json!(val)) == num(&old["factor"]) {
                if let Some(o) = p["factorDraft"].as_object_mut() {
                    o.remove(key);
                }
            } else {
                p["factorDraft"][key] = json!(val)
            }
        }
        "PINS" | "EINS" | "COAT" => {
            let mut v = fields(&EXTRA);
            if f.get("name").is_empty()
                || f.get("unit").is_empty()
                || !amount(&f.get("qty"), &f.get("unit"), true)
            {
                return Err(
                    "请输入名称、单位和有效数量。计件必须为整数，连续量最多四位小数。".into(),
                );
            }
            if let Some(i) = idx {
                let o = p["extra"][i].as_object_mut().ok_or("该行不再存在")?;
                o.extend(v.as_object().unwrap().clone());
            } else {
                v["cat"] = json!(k);
                v["id"] = json!(tc_mto::uid());
                table_mut(p, "extra")?.push(v)
            }
        }
        "parts" | "total" => {
            let total = k == "total";
            let key = if total && row.is_some() {
                "adjusted"
            } else {
                "qty"
            };
            let values = fields(&[
                "name", "spec", "material", "standard", key, "unit", "dn", "grade", "pn",
                "strength", "weight", "note",
            ]);
            if f.get("name").is_empty()
                || f.get("unit").is_empty()
                || !amount(&f.get(key), &f.get("unit"), AUX.contains(&s(&old["cat"])))
            {
                return Err("名称、单位或数量不正确。离散件须为整数。".into());
            }
            if !f.get("weight").is_empty() && !positive_number(&f.get("weight"), true, 3) {
                return Err("单重应为非负数".into());
            }
            if row.is_none() {
                let mut v = values;
                v["cat"] = json!(f.get("cat"));
                v["id"] = json!(tc_mto::uid());
                v["lineId"] = json!(if total {
                    String::new()
                } else {
                    f.get("lineId")
                });
                v["tag"] = if total {
                    json!("总表补项")
                } else {
                    let i = find_line(p, &f.get("lineId")).ok_or("找不到所选管段")?;
                    p["lines"][i]["tag"].clone()
                };
                table_mut(p, "manual")?.push(v);
            } else if total {
                let id = s(&old["key"]);
                let mut delta = if p["adjust"][id].is_object() {
                    p["adjust"][id].clone()
                } else {
                    json!({})
                };
                for (field, v) in values.as_object().unwrap() {
                    if field == "adjusted" {
                        if num(v) != num(&old["adjusted"]) {
                            delta[field] = v.clone();
                            delta["base"] = old["qty"].clone();
                            delta["factor"] = old["factor"].clone();
                        }
                    } else if txt(v) != txt(&old[field]) {
                        delta[field] = v.clone()
                    }
                }
                if delta.as_object().is_some_and(|o| !o.is_empty()) {
                    p["adjust"][id] = delta;
                }
            } else if let Some(manual) = table_mut(p, "manual")?
                .iter_mut()
                .find(|m| m["id"] == old["id"])
            {
                manual
                    .as_object_mut()
                    .ok_or("补项格式异常")?
                    .extend(values.as_object().unwrap().clone());
            } else {
                tc_mto::edit_formal(p, old, &values)?
            }
        }
        _ if LIBRARIES.contains(&k.as_str()) => {
            let mut v = V::Object(
                columns(&k)
                    .into_iter()
                    .map(|field| {
                        let a = f.get(&field);
                        (field, json!(a))
                    })
                    .collect(),
            );
            let key = tc_mto::key_for(&k, &v);
            if arr(table(p, &k))
                .iter()
                .enumerate()
                .any(|(i, q)| Some(i) != idx && tc_mto::key_for(&k, q) == key)
            {
                return Err("存在相同主键，未提交此行".into());
            }
            if let Some(i) = idx
                && let Some(old) = table(p, &k)[i].as_object()
            {
                let new = v.as_object_mut().ok_or("记录格式有误")?;
                for (name, value) in old {
                    new.entry(name.clone()).or_insert_with(|| value.clone());
                }
            }
            v["记录号"] = json!("项目");
            let mut blank = json!({"db":{},"media":[],"valves":[],"conditions":[]});
            table_mut(&mut blank, &k)?;
            tc_catalog::merge_table(&mut blank, &k, std::slice::from_ref(&v))?;
            if tables::pub_table(&k) && idx.is_some() && old["表名"] != v["表名"] {
                retain_spec_names(p, &k, [s(&old["表名"])])?;
            }
            let records = table_mut(p, &k)?;
            if let Some(i) = idx {
                *records.get_mut(i).ok_or("记录不存在")? = v
            } else {
                records.push(v)
            }
        }
        _ => return Err("这张表只供查阅".into()),
    }
    Ok(())
}
pub fn remove_record(p: &mut V, k: &str, row: &Record) -> Result<()> {
    let x = &row.data;
    let i = row.source;
    match k {
        "total" => {
            let key = s(&x["key"]);
            let value = &mut p["adjust"][key];
            value["adjusted"] = json!("0");
            value["base"] = x["qty"].clone();
            value["factor"] = x["factor"].clone();
        }
        "parts" => {
            let rows = table_mut(p, "manual")?;
            if let Some(n) = rows.iter().position(|q| q["id"] == x["id"]) {
                rows.remove(n);
            } else {
                p["formal"][format!("{}:{}", s(&x["id"]), s(&x["cat"]))] = json!({"hide":true})
            }
        }
        "lines" => {
            let remove = table_mut(p, "lines")?.get(i).ok_or("找不到管段")?.clone();
            let ids: HashSet<_> = arr(&remove["items"])
                .iter()
                .map(|it| s(&it["id"]))
                .collect();
            table_mut(p, "lines")?.remove(i);
            table_mut(p, "manual")?.retain(|v| v["lineId"] != remove["id"]);
            table_mut(p, "extra")?.retain(|v| !ids.contains(s(&v["source"])));
            {
                let k = "features";
                if let Some(o) = p[k].as_object_mut() {
                    o.remove(s(&remove["id"]));
                }
            }
            if let Some(o) = p["formal"].as_object_mut() {
                o.retain(|key, _| !ids.contains(key.split(':').next().unwrap_or("")))
            }
            for key in ["disabledTags", "paint"] {
                let v = if key == "paint" {
                    &mut p[key]["lines"]
                } else {
                    &mut p[key]
                };
                if let Some(a) = v.as_array_mut() {
                    a.retain(|x| x != &remove["id"])
                }
            }
        }
        _ if LIBRARIES.contains(&k) || k == "equipment" || AUX.contains(&k) => {
            if tables::pub_table(k) {
                retain_spec_names(p, k, [s(&x["表名"])])?;
            }
            let t = table_mut(p, if AUX.contains(&k) { "extra" } else { k })?;
            if i >= t.len() {
                return Err("记录已不在当前表".into());
            }
            t.remove(i);
        }
        _ => return Err("此表不能删除记录".into()),
    }
    Ok(())
}
pub fn reset_record(p: &mut V, k: &str, row: &Record) -> Result<()> {
    let x = &row.data;
    if k == "fits" {
        tc_mto::reset_fit(p, s(&x["id"]));
        return Ok(());
    }
    let (key, group) = if k == "total" {
        (txt(&x["key"]), "adjust")
    } else {
        (format!("{}:{}", s(&x["id"]), s(&x["cat"])), "formal")
    };
    let removed = p[group].as_object_mut().and_then(|o| o.remove(&key));
    if removed.is_none() {
        return Err("该记录没有可恢复的手工调整".into());
    }
    Ok(())
}

pub fn init_entries(p: &mut V, reset: bool) -> Result<()> {
    let len = if p["tagLength"].is_null() {
        5
    } else {
        let raw = txt(&p["tagLength"]);
        raw.parse::<usize>()
            .ok()
            .filter(|n| (1..=99).contains(n) && raw == n.to_string())
            .ok_or("设备位号长度须为 1 至 99 的整数")?
    };
    let source = tc_mto::template(p);
    for line in table_mut(p, "lines")? {
        let prefix: String = s(&line["seq"]).chars().take(len).collect();
        for endpoint in ["start", "end"] {
            if s(&line[endpoint]).is_empty() {
                line[endpoint] = json!(prefix);
            }
        }
        if reset {
            line["items"] = json!([])
        }
        let a = line["items"].as_array_mut().ok_or("材料底稿无效")?;
        for it in &source {
            if !a.iter().any(|x| x["cat"] == it["cat"]) {
                a.push(clone_item(it))
            }
        }
    }
    if reset {
        p["adjust"] = json!({});
        p["formal"] = json!({});
        p["manual"] = json!([]);
        p["factorDraft"] = json!({});
    }
    Ok(())
}
pub fn merge(p: &mut V, other: &V) -> Result<usize> {
    let mut present: HashSet<_> = arr(&p["lines"]).iter().map(tc_mto::identity).collect();
    let mut imported = vec![];
    let keys = order(p);
    for row in arr(&other["lines"]) {
        if !present.insert(tc_mto::identity(row)) {
            continue;
        }
        let mut l = row.clone();
        l["id"] = json!(tc_mto::uid());
        l["items"] = V::Array(arr(&row["items"]).iter().map(clone_item).collect());
        l["tag"] = json!(
            keys.iter()
                .map(|k| txt(&row[k]))
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join("-")
        );
        imported.push(l);
    }
    let n = imported.len();
    if present.len() > 30000 {
        return Err("合并后超过工程上限".into());
    }
    table_mut(p, "lines")?.extend(imported);
    Ok(n)
}
pub fn apply_tag_list(p: &mut V, text: &str, keys: &[String]) -> Result<String> {
    if !arr(&p["lines"]).is_empty() && keys != order(p) {
        return Err("当前工程已有管段，不能混用拆号顺序".into());
    }
    let entries = tc_mto::preview(p, text, keys)?;
    p["order"] = json!(keys);
    let added = tc_mto::insert(p, &entries)?;
    if added.is_empty() {
        return Err("没有可添加的新管号，请预览并检查重复与无效项。".into());
    }
    Ok(txt(&added[0]["items"][0]["id"]))
}
pub fn row_action(p: &mut V, id: &str, op: &str, clip: Option<&V>) -> Result<String> {
    let (i, j) = locate_item(p, id).ok_or("请先选择录入行")?;
    let line = &p["lines"][i];
    let src = &line["items"][j];
    let extra = match op {
        "duplicate" => Some(clone_item(src)),
        "paste" => Some(tc_mto::paste_item(
            &clone_item(clip.ok_or("请先复制到剪贴板")?),
            line,
            src,
        )),
        "blank" => Some(tc_mto::item("EQT")),
        "delete" => None,
        _ => return Err("未知行操作".into()),
    };
    let items = p["lines"][i]["items"]
        .as_array_mut()
        .ok_or("管段底稿异常")?;
    if let Some(item) = extra {
        let index = if op == "duplicate" { j + 1 } else { j };
        let next = txt(&item["id"]);
        items.insert(index, item);
        Ok(next)
    } else {
        items.remove(j);
        if items.is_empty() {
            items.push(tc_mto::item("EQT"))
        }
        let next = txt(&items[j.min(items.len() - 1)]["id"]);
        if let Some(o) = p["formal"].as_object_mut() {
            o.retain(|key, _| !key.starts_with(&format!("{id}:")))
        }
        Ok(next)
    }
}
/// Keep each quick-entry value in its own column so the grade can still supply the specification.
pub(crate) fn quick_field(cat: &str) -> &'static str {
    match cat {
        "FFL" => "pn",
        "AGZ" => "material",
        _ => "spec",
    }
}

/// Preview and commit must use the same intersection; an empty filter is not consent.
pub(crate) fn bulk_targets(p: &V, f: &Form) -> Result<Vec<usize>> {
    let grade = f.get("grade");
    let media = f.get("media");
    if !f.yes("all") || f.get("name").is_empty() {
        return Err("请填写批量插入的材料名称".into());
    }
    if grade.is_empty() && media.is_empty() {
        if !f.yes("entire") {
            return Err("请指定管道等级或物料代号。要插入全部管段，请明确勾选全工程。".into());
        }
    } else if f.yes("entire") {
        return Err("已指定筛选条件，请取消全工程选项，或清空条件后再选全工程".into());
    }
    let matches: Vec<_> = arr(&p["lines"])
        .iter()
        .enumerate()
        .filter_map(|(i, l)| {
            ((grade.is_empty() || grade.eq_ignore_ascii_case(s(&l["grade"])))
                && (media.is_empty() || media.eq_ignore_ascii_case(s(&l["media"]))))
            .then_some(i)
        })
        .collect();
    if matches.is_empty() {
        return Err("没有匹配的物料或等级".into());
    }
    Ok(matches)
}

pub fn insert_material(p: &mut V, id: &str, f: &Form) -> Result<String> {
    let (i, j) = locate_item(p, id).ok_or("请先选择管段")?;
    let grade = f.get("grade");
    let mut selected = String::new();
    let all = f.yes("all");
    if !all && f.yes("entire") {
        return Err("全工程插入需先启用批量插入".into());
    }
    let cat = f.get("cat");
    if !CATEGORIES[..9].iter().any(|x| x.0 == cat) {
        return Err("不支持的材料类别".into());
    }
    let targets = if all { bulk_targets(p, f)? } else { vec![i] };
    let lines = table_mut(p, "lines")?;
    for index in targets {
        let l = &mut lines[index];
        let mut item = tc_mto::item(&cat);
        for k in [
            "name", "spec", "material", "qty", "unit", "standard", "dn", "pn", "note",
        ] {
            let v = f.get(k);
            if !v.is_empty() {
                item[k] = json!(v)
            }
        }
        if !all && !grade.is_empty() {
            item["grade"] = json!(grade);
        }
        if selected.is_empty() || index == i {
            selected = txt(&item["id"])
        }
        let a = l["items"].as_array_mut().ok_or("底稿异常")?;
        let n = if all { a.len() } else { j };
        a.insert(n, item);
    }
    Ok(selected)
}
pub fn line_summary(p: &V, r: &V, line_id: &str) -> Result<(String, tables::Table)> {
    let idx = find_line(p, line_id).ok_or("原管段已不存在")?;
    let line = &p["lines"][idx];
    let tag = txt(&line["tag"]);
    let mut rows = vec![];
    let states: HashMap<_, _> = arr(&r["draft"])
        .iter()
        .filter(|x| x["lineId"] == line_id)
        .map(|x| (s(&x["id"]), x))
        .collect();
    let historical = arr(&r["archive"]["trace"][&tag]);
    for x in arr(&r["usable"]).iter().filter(|x| x["lineId"] == line_id) {
        let summary = tc_mto::source_total(r, s(&x["id"]), s(&x["cat"])).unwrap_or(&V::Null);
        let old = historical
            .iter()
            .find(|row| {
                row["cat"] == x["cat"] && row["dn"] == x["dn"] && row["grade"] == x["grade"]
            })
            .unwrap_or(&V::Null);
        rows.push(vec![
            cat_title(s(&x["cat"])).into(),
            txt(&x["name"]),
            txt(&x["spec"]),
            txt(&x["qty"]),
            txt(&x["unit"]),
            txt(&summary["qty"]),
            txt(&summary["adjusted"]),
            arr(&summary["sources"]).len().to_string(),
            txt(&x["ref"]),
            txt(&old["formal"]),
            txt(&old["final"]),
            txt(&old["rows"]),
            txt(&old["flag"]),
        ]);
    }
    for it in arr(&line["items"]) {
        let Some(state) = states.get(s(&it["id"])) else {
            continue;
        };
        if state["status"] == "ok" {
            continue;
        }
        rows.push(vec![
            cat_title(s(&it["cat"])).into(),
            txt(&r["resolved"][s(&it["id"])]["name"]),
            txt(&r["resolved"][s(&it["id"])]["spec"]),
            txt(&it["qty"]),
            txt(&it["unit"]),
            "-".into(),
            "-".into(),
            "0".into(),
            txt(&state["reason"]),
            String::new(),
            String::new(),
            txt(&state["source"]),
            match s(&state["status"]) {
                "blank" => "空白",
                "zero" => "零量",
                "held" => "待补",
                "removed" => "已移除",
                _ => "核对",
            }
            .into(),
        ]);
    }
    let description = format!(
        "{tag}　{} → {}　　DN{} / {}　　全工程同组合计只作追溯，不可重复相加。",
        txt(&line["start"]),
        txt(&line["end"]),
        txt(&line["dn"]),
        txt(&line["grade"])
    );
    Ok((
        description,
        tables::Table::simple(
            "逐管追溯",
            &[
                "类别",
                "名称",
                "技术规格",
                "本段量",
                "单位",
                "全工程原量",
                "计入量",
                "来源数",
                "依据",
                "旧正式",
                "旧最终",
                "旧表行号",
                "核对结果",
            ],
            rows,
        ),
    ))
}
pub fn sort_lines(p: &mut V, key: &str) -> Result<()> {
    if !["seq", "media", "grade", "tag"].contains(&key) {
        return Err("选择有效的排序字段".into());
    }
    let lines = table_mut(p, "lines")?;
    lines.sort_by(|a, b| {
        natural(s(&a[key]), s(&b[key])).then_with(|| natural(s(&a["seq"]), s(&b["seq"])))
    });
    Ok(())
}
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    while !a.is_empty() && !b.is_empty() {
        if a[0].is_ascii_digit() && b[0].is_ascii_digit() {
            let n = a.iter().take_while(|x| x.is_ascii_digit()).count();
            let m = b.iter().take_while(|x| x.is_ascii_digit()).count();
            let x = &a[..n];
            let y = &b[..m];
            let x = &x[x.iter().take_while(|&&c| c == b'0').count()..];
            let y = &y[y.iter().take_while(|&&c| c == b'0').count()..];
            let order = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
            if order != Ordering::Equal {
                return order;
            }
            a = &a[n..];
            b = &b[m..]
        } else {
            if a[0] != b[0] {
                return a[0].cmp(&b[0]);
            }
            a = &a[1..];
            b = &b[1..]
        }
    }
    a.len().cmp(&b.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn demo() -> V {
        let mut p = tc_catalog::Catalog::public().demo();
        normalized(&mut p);
        p
    }
    #[test]
    fn merged_rows_have_no_old_identity_or_formal_overrides() {
        let other = demo();
        let mut p = demo();
        assert_eq!(merge(&mut p, &other).unwrap(), 0);
        p["lines"].as_array_mut().unwrap().pop();
        assert_eq!(merge(&mut p, &other).unwrap(), 1);
        assert_ne!(p["lines"][4]["id"], other["lines"][4]["id"]);
        tc_mto::validate(&p).unwrap()
    }
    #[test]
    fn delete_copy_and_paste_keep_destination_quantity() {
        let mut p = demo();
        let id = first_item(&p);
        let copy = p["lines"][0]["items"][1].clone();
        let new = row_action(&mut p, &id, "paste", Some(&copy)).unwrap();
        assert_eq!(p["lines"][0]["items"][0]["qty"], "1");
        assert_eq!(p["lines"][0]["items"][0]["cat"], "AGZ");
        assert_eq!(row_action(&mut p, &new, "delete", None).unwrap(), id);
    }
    #[test]
    fn ordered_reference_and_multi_digit_tags() {
        assert!(natural("M22", "M120").is_lt());
        let mut d = demo();
        let r = crate::thermal::calculate(&d).unwrap();
        let (_, view) = line_summary(&d, &r, s(&d["lines"][0]["id"])).unwrap();
        assert!(
            view.rows
                .iter()
                .any(|row| row.cells[3] == "44" && row.cells[5] == "48")
        );
        let n = arr(&d["lines"]).len();
        init_entries(&mut d, false).unwrap();
        assert_eq!(arr(&d["lines"]).len(), n);
    }
}
