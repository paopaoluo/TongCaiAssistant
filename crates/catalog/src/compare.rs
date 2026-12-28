//! 旧表的三个版本只作对照，不作为额外用量。顺序与原表首次出现的分组一致。
use crate::{arr, code, normalized, s, text};
use indexmap::IndexMap;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use tc_mto::category;

fn quantity(v: &Value) -> f64 {
    let q = &v["qty"];
    match q {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(raw) if !raw.trim().is_empty() => raw.trim().parse().unwrap_or(f64::NAN),
        _ => 0.0,
    }
}

fn number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0 {
        (n as i64).into()
    } else {
        n.into()
    }
}

fn sum(rows: &[&Value]) -> f64 {
    rows.iter().map(|row| quantity(row)).sum()
}

fn detail(rows: &[&Value]) -> String {
    if rows.is_empty() {
        return "无此行".into();
    }
    rows.iter()
        .map(|row| {
            if row["qty"] == "" {
                "空白".to_owned()
            } else {
                text(&row["qty"])
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

fn indices(rows: &[&Value]) -> String {
    if rows.is_empty() {
        return "—".into();
    }
    rows.iter()
        .map(|row| text(&row["row"]))
        .collect::<Vec<_>>()
        .join(",")
}

fn material(row: &Value) -> String {
    let mat = s(&row["material"]);
    normalized(
        if mat.is_empty() {
            s(&row["strength"])
        } else {
            mat
        },
        true,
    )
}

fn remark(row: &Value) -> String {
    if !row["remark"].is_null() {
        return normalized(s(&row["remark"]), true);
    }
    let parts = [s(&row["standard"]), s(&row["note"])];
    normalized(&parts.join(" "), true)
}

fn total_key(row: &Value) -> [String; 6] {
    [
        text(&row["cat"]),
        normalized(s(&row["name"]), true),
        normalized(s(&row["spec"]), true),
        material(row),
        text(&row["unit"]),
        remark(row),
    ]
}

fn differences(before: &Value, after: &Value, draft: bool) -> Vec<&'static str> {
    let mut result = vec![];
    if normalized(s(&before["name"]), false) != normalized(s(&after["name"]), false) {
        result.push("名称")
    }
    if !draft {
        if normalized(s(&before["spec"]), true) != normalized(s(&after["spec"]), true) {
            result.push("规格")
        }
        if normalized(s(&before["material"]), true) != material(after) {
            result.push("材质或等级")
        }
        if normalized(s(&before["unit"]), true) != normalized(s(&after["unit"]), true) {
            result.push("单位")
        }
        if normalized(s(&before["remark"]), true) != remark(after) {
            result.push("标准或备注")
        }
    }
    result
}

#[derive(Default)]
struct Warnings(Vec<Value>);
impl Warnings {
    fn push(
        &mut self,
        line: Option<&Value>,
        tag: &str,
        id: &str,
        cat: &str,
        code: &str,
        msg: String,
    ) {
        let line_id = line.map_or("", |l| s(&l["id"]));
        let level = if code == "REPLAY_QTY" {
            "error"
        } else {
            "review"
        };
        self.0.push(json!({"lineId":line_id,"tag":tag,"id":id,"cat":cat,"code":code,"msg":msg,"level":level}));
    }
    fn project(&mut self, code: &str, msg: String) {
        self.push(None, "工程", "", "", code, msg)
    }

    fn write(self, r: &mut Value) {
        // A UI may ask for reconciliation repeatedly on the same report.
        let keep = |v: &Value| {
            !matches!(
                s(&v["code"]),
                "LEGACY_DUPLICATE_TOTAL"
                    | "LEGACY_LOSS"
                    | "LEGACY_FINAL_QTY"
                    | "REPLAY_QTY"
                    | "REPLAY_ADDED"
                    | "LEGACY_PRESSURE"
                    | "LEGACY_REVIEW"
                    | "LEGACY_FILE"
                    | "LEGACY_WARNINGS"
            )
        };
        if let Some(by_line) = r.get_mut("byLine").and_then(Value::as_object_mut) {
            for entry in by_line.values_mut() {
                if let Some(issues) = entry.get_mut("issues").and_then(Value::as_array_mut) {
                    issues.retain(keep)
                }
            }
            for issue in &self.0 {
                if let Some(issues) = by_line
                    .get_mut(s(&issue["lineId"]))
                    .and_then(|entry| entry.get_mut("issues"))
                    .and_then(Value::as_array_mut)
                {
                    issues.push(issue.clone());
                }
            }
        }
        if let Some(issues) = r.get_mut("issues").and_then(Value::as_array_mut) {
            issues.retain(keep);
            issues.extend(self.0);
        } else {
            r["issues"] = Value::Array(self.0)
        }
    }
}

fn totals(legacy: &Value, usable: &[&Value], warnings: &mut Warnings) -> Vec<Value> {
    let mut fresh: HashMap<_, f64> = HashMap::new();
    for row in usable {
        *fresh.entry(total_key(row)).or_default() += quantity(row)
    }
    let mut historical: HashMap<_, (f64, Vec<String>)> = HashMap::new();
    for q in arr(&legacy["oldTotal"]) {
        let (qty, ids) = historical.entry(total_key(q)).or_default();
        *qty += quantity(q);
        ids.push(text(&q["row"]));
    }
    let mut info = vec![];
    for q in arr(&legacy["oldTotal"]).iter().filter(|v| v.is_object()) {
        let key = total_key(q);
        let now = fresh.get(&key).copied();
        let (qty, ids) = &historical[&key];
        let equal = now.is_some_and(|n| (n - qty).abs() < 1e-7);
        let mut row = q.clone();
        row["now"] = now.map(number).unwrap_or_default();
        row["same"] = (ids.len() == 1 && equal).into();
        if ids.len() > 1 {
            let first = &ids[0];
            if first == &text(&q["row"]) {
                let tail = if equal {
                    "合计相符，逐行待核"
                } else {
                    "合计不符"
                };
                let rounded = format!("{qty:.4}").parse::<f64>().unwrap_or(*qty);
                let reason = format!("同组 {} 行合计 {rounded}，{tail}", ids.len());
                warnings.project(
                    "LEGACY_DUPLICATE_TOTAL",
                    format!(
                        "{} 旧总表同组行号 {}。{reason}",
                        s(&q["name"]),
                        ids.join("、")
                    ),
                );
                row["reason"] = reason.into();
            } else {
                row["now"] = Value::Null;
                row["reason"] = format!("同组参见第 {first} 行").into();
            }
        }
        info.push(row);
    }
    info
}

type Lines<'a> = HashMap<&'a str, &'a Value>;
type Origins<'a> = HashMap<String, Vec<(&'a Value, &'a Value)>>;

fn direct<'a>(
    origin: &[&Value],
    imported: &Origins<'a>,
    tag: &str,
    cat: &str,
) -> Option<&'a Value> {
    let [single] = origin else { return None };
    let [(line, it)] = imported.get(&text(&single["row"]))?.as_slice() else {
        return None;
    };
    (line["tag"] == tag && it["cat"] == cat).then_some(*it)
}

fn condition_rows(p: &Value, r: &Value, lines: &Lines<'_>) -> (Vec<Value>, usize, usize) {
    let conditions = arr(&p["conditions"])
        .iter()
        .map(|v| {
            (
                (code(s(&v["物料代号"])), code(s(&v["管道等级"]))),
                s(&v["压力管道代号"]),
            )
        })
        .collect::<HashMap<_, _>>();
    let fresh = arr(&r["allFeatures"])
        .iter()
        .map(|v| (code(s(&v["tag"])), s(&v["压力管道代号"])))
        .collect::<HashMap<_, _>>();
    let mut endpoints = 0;
    let mut pressures = 0;
    let mut rows = vec![];
    for feature in arr(&p["legacy"]["features"]) {
        let tag = s(&feature["tag"]);
        let Some(line) = lines.get(tag) else { continue };
        let mismatch = feature["start"] != line["start"] || feature["end"] != line["end"];
        let key = (code(s(&line["media"])), code(s(&line["grade"])));
        let expected = conditions.get(&key).copied().unwrap_or("");
        let conflict = expected != s(&feature["grade"]);
        endpoints += usize::from(mismatch);
        pressures += usize::from(conflict);
        rows.push(json!([
            tag,
            feature["row"],
            line["start"],
            line["end"],
            feature["start"],
            feature["end"],
            if mismatch { "不同" } else { "吻合" },
            expected,
            feature["grade"],
            fresh.get(tag).copied().unwrap_or(""),
            if conflict { "不同" } else { "吻合" }
        ]));
    }
    (rows, endpoints, pressures)
}

#[derive(Default)]
struct Audit {
    missing: Vec<Value>,
    changes: Vec<Value>,
    incomp: Vec<Value>,
    ambiguous: Vec<Value>,
    diffs: Vec<Value>,
    trace: MapByTag,
}
type MapByTag = IndexMap<String, Vec<Value>>;
type Group<'a> = [Vec<&'a Value>; 4];

fn by_source<'a>(stages: &'a Value, usable: &[&'a Value]) -> IndexMap<[String; 4], Group<'a>> {
    let mut result: IndexMap<_, Group<'a>> = IndexMap::new();
    let key = |x: &Value| ["tag", "cat", "grade", "dn"].map(|k| text(&x[k]));
    for (i, stage) in ["draft", "formal", "final"].iter().enumerate() {
        for x in arr(&stages[stage]) {
            result.entry(key(x)).or_default()[i].push(x)
        }
    }
    for x in usable {
        result.entry(key(x)).or_default()[3].push(*x)
    }
    result
}

impl Audit {
    fn record(
        &mut self,
        group: &Group<'_>,
        legacy: &Value,
        selected_tags: &HashSet<&str>,
        lines: &Lines<'_>,
        imported: &Origins<'_>,
        warnings: &mut Warnings,
    ) {
        let [draft, formal, last, now] = group;
        let x = formal
            .first()
            .or_else(|| draft.first())
            .or_else(|| last.first())
            .or_else(|| now.first())
            .expect("非空对账组");
        let tag = s(&x["tag"]);
        let cat = s(&x["cat"]);
        let title = category(cat);
        let stage = s(&legacy["stage"]);
        let line = lines.get(tag).copied();
        let mut tr = json!({"tag":tag,"cat":cat,"dn":x["dn"],"grade":x["grade"],"name":x["name"],
            "draft":detail(draft),"formal":detail(formal),"final":detail(last),"now":detail(now),
            "rows":format!("{} / {} / {}",indices(draft),indices(formal),indices(last))});
        let mut flags: Vec<String> = vec![];
        let multiple = group.iter().any(|g| g.len() > 1);
        if multiple {
            flags.push("同类多行，按组对照".into())
        }
        let formal_qty = sum(formal);
        let changed =
            !draft.is_empty() && !formal.is_empty() && (sum(draft) - formal_qty).abs() > 1e-6;
        if changed {
            flags.push("底稿与正式量不同".into())
        }
        let lost =
            !arr(&legacy["stages"]["final"]).is_empty() && formal_qty > 0.0 && last.is_empty();
        let recovered = lost && stage == "final" && !now.is_empty() && matches!(cat, "BLT" | "NUT");
        let now_id = now.first().map_or("", |r| s(&r["id"]));
        // 依据原取数阶段判断整段缺失，不能用编辑后的工程管号反推导入范围。
        if matches!(stage, "draft" | "formal" | "final") && !selected_tags.contains(tag) {
            let sources = [
                ("管段材料表", draft),
                ("正式材料表", formal),
                ("最终材料表", last),
            ]
            .into_iter()
            .filter_map(|(name, rows)| (!rows.is_empty()).then_some(name))
            .collect::<Vec<_>>();
            if !sources.is_empty() {
                let reason = format!(
                    "{}仅作对照，所选{}无此管段",
                    sources.join("、"),
                    s(&legacy["title"])
                );
                if !lost {
                    warnings.push(line, tag, now_id, cat, "LEGACY_REVIEW", reason.clone());
                }
                flags.push(reason);
            }
        }
        if lost {
            flags.push(
                if recovered {
                    "按库补回，原最终缺行"
                } else {
                    "原最终表缺行"
                }
                .into(),
            );
            warnings.push(
                line,
                tag,
                now_id,
                cat,
                "LEGACY_LOSS",
                format!(
                    "{title} 在正式材料表第 {} 行有 {formal_qty}，最终材料表未见，请核是否删行",
                    indices(formal)
                ),
            );
        } else if !formal.is_empty() && !last.is_empty() && (formal_qty - sum(last)).abs() > 1e-6 {
            flags.push("原正式与最终量不同".into());
            warnings.push(
                line,
                tag,
                now_id,
                cat,
                "LEGACY_FINAL_QTY",
                format!(
                    "{title} 原正式量 {formal_qty}，原最终量 {}，请复核",
                    sum(last)
                ),
            );
        }
        let origin = match stage {
            "draft" => Some(draft),
            "formal" => Some(formal),
            "final" => Some(last),
            _ => None,
        };
        let mut incomp = false;
        let mut differences_found = false;
        if let Some(origin) = origin {
            let item = direct(origin, imported, tag, cat);
            let qty = sum(now);
            if sum(origin) > 0.0 {
                if now.is_empty() || (qty - sum(origin)).abs() > 1e-6 {
                    incomp = true;
                    flags.push("重算量有差异".into());
                    let id = if now_id.is_empty() {
                        item.map_or("", |it| s(&it["id"]))
                    } else {
                        now_id
                    };
                    warnings.push(
                        line,
                        tag,
                        id,
                        cat,
                        "REPLAY_QTY",
                        format!("{title} 重算数量与导入阶段不符，请核对"),
                    );
                }
                if let ([a], [b]) = (origin.as_slice(), now.as_slice()) {
                    let difference = differences(a, b, stage == "draft");
                    if !difference.is_empty() {
                        differences_found = true;
                        flags.push(format!("{}有差异", difference.join("、")))
                    }
                }
            } else if qty > 0.0 && !recovered {
                let label = if origin.is_empty() {
                    "本次新增正量"
                } else if origin.iter().all(|q| text(&q["qty"]).is_empty()) {
                    "原空白改为正量"
                } else {
                    "原零量改为正量"
                };
                flags.push(label.into());
                warnings.push(
                    line,
                    tag,
                    now_id,
                    cat,
                    "REPLAY_ADDED",
                    format!("{title} {label} {qty}，请复核"),
                );
            } else if now.is_empty()
                && let Some(it) = item
            {
                let before = text(&origin[0]["qty"]);
                let after = text(&it["qty"]);
                if before.is_empty() && !after.is_empty() && quantity(it) == 0.0 {
                    flags.push("原空白改为零".into());
                    tr["now"] = "明确为零".into();
                }
                if !before.is_empty() && quantity(origin[0]) == 0.0 && after.is_empty() {
                    flags.push("原零量改为空白".into());
                    tr["now"] = "待确认".into();
                }
            }
        }
        // 旗标全部写入后再复制，每个视图显示相同的对照说明。
        tr["flag"] = flags.join("；").into();
        if lost {
            self.missing.push(tr.clone())
        }
        if changed {
            self.changes.push(tr.clone())
        }
        if incomp {
            self.incomp.push(tr.clone())
        }
        if multiple {
            self.ambiguous.push(tr.clone())
        }
        if differences_found {
            self.diffs.push(tr.clone())
        }
        self.trace.entry(tag.to_owned()).or_default().push(tr);
    }
}

/// 在计算完成后调用。按原明细量比较历史数据，不使用总表系数或手工覆盖后的数量。
pub fn compare(p: &Value, r: &mut Value) {
    if !r.is_object() {
        return;
    }
    let mut warnings = Warnings::default();
    let legacy = &p["legacy"];
    if !legacy.is_object() {
        if let Some(report) = r.as_object_mut() {
            report.remove("archive");
            report.remove("legacyConditions");
        }
        warnings.write(r);
        return;
    }
    let stages = &legacy["stages"];
    let usable = arr(&r["usable"])
        .iter()
        .filter(|row| !s(&row["lineId"]).is_empty())
        .collect::<Vec<_>>();
    let info = totals(legacy, &usable, &mut warnings);
    let same_count = info.iter().filter(|v| v["same"] == true).count();
    let mut lines = HashMap::new();
    let mut imported = Origins::new();
    for line in arr(&p["lines"]) {
        lines.insert(s(&line["tag"]), line);
        for it in arr(&line["items"]) {
            let row = text(&it["sourceRow"]);
            if !row.is_empty() && it["sourceStage"] == legacy["stage"] {
                imported.entry(row).or_default().push((line, it));
            }
        }
    }
    let mut audit = Audit::default();
    let selected_tags = arr(&stages[s(&legacy["stage"])])
        .iter()
        .map(|row| s(&row["tag"]))
        .collect::<HashSet<_>>();
    for group in by_source(stages, &usable).values() {
        audit.record(
            group,
            legacy,
            &selected_tags,
            &lines,
            &imported,
            &mut warnings,
        );
    }
    let (conditions, endpoints, pressures) = condition_rows(p, r, &lines);
    if pressures != 0 {
        warnings.project("LEGACY_PRESSURE",format!("{pressures} 段工况候选与历史特性表代号不同。请在原表工况对照中核实，空白不等于非压力管道。"));
    }
    for (count, msg) in [
        (
            audit.changes.len(),
            "行原底稿与正式表数量不同，已按单一来源导入",
        ),
        (endpoints, "段端点与原特性表不同，保留所选材料阶段值"),
        (audit.ambiguous.len(), "组为同类多行，请查看来源"),
        (audit.diffs.len(), "行名称、规格、材质、单位或标准有差异"),
        (
            legacy["duplicates"].as_u64().unwrap_or_default() as usize,
            "条重复管号已跳过",
        ),
    ] {
        if count > 0 {
            warnings.project("LEGACY_REVIEW", format!("{count} {msg}"))
        }
    }
    let notes = arr(&legacy["warnings"]);
    for msg in notes.iter().take(50) {
        warnings.project("LEGACY_FILE", text(msg))
    }
    if notes.len() > 50 {
        warnings.project(
            "LEGACY_WARNINGS",
            format!("导入提示共 {} 条。完整内容在旧表对账。", notes.len()),
        )
    }

    let mut versions = json!({});
    for stage in ["formal", "final", "draft"] {
        versions[stage] = json!(stages[stage].as_array().map(Vec::len))
    }
    let mut archive = json!({"versions":versions,"endpointConflicts":endpoints,"pressureConflicts":pressures,"sameTotals":same_count});
    for (k, v) in [
        ("totals", info),
        ("missing", audit.missing),
        ("baseChanges", audit.changes),
        ("incomp", audit.incomp),
        ("ambiguous", audit.ambiguous),
        ("diffs", audit.diffs),
    ] {
        archive[k] = Value::Array(v);
    }
    archive["trace"] = Value::Object(
        audit
            .trace
            .into_iter()
            .map(|(tag, rows)| (tag, Value::Array(rows)))
            .collect(),
    );
    r["archive"] = archive;
    r["legacyConditions"] = Value::Array(conditions);
    warnings.write(r);
}
