use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

const SCOPE: &str = "仅当前管段的匿名统计";
const SCALE: u64 = 10_000;
const LIMIT: u64 = (1 << 53) - 1;
const INVALID: &str = "共享摘要不符合匿名字段约定";
const CATEGORIES: [&str; 9] = [
    "AGZ", "BFM", "CWT", "DGJ", "EQT", "FFL", "GSK", "BLT", "NUT",
];
const CONTINUOUS: [&str; 5] = ["m", "m²", "m³", "kg", "t"];
const COUNTS: [&str; 6] = [
    "usableRows",
    "heldRows",
    "blankRows",
    "errors",
    "reviews",
    "excludedRows",
];
const COMPARISON: [&str; 4] = [
    "groups",
    "quantityDifferences",
    "missingGroups",
    "ambiguousGroups",
];
const FITS: [&str; 5] = [
    "groups",
    "automatic",
    "pending",
    "errors",
    "manualOverrides",
];

fn rows(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn kind_and_unit<'a>(cat: &'a Value, unit: &'a Value) -> Option<(&'a str, &'a str)> {
    let (cat, unit) = (cat.as_str()?, unit.as_str()?);
    (CATEGORIES.contains(&cat) && (tc_mto::count_unit(unit) || CONTINUOUS.contains(&unit)))
        .then_some((cat, unit))
}

// 用引擎相同的万分位合并。永远不把自定义单位混成“个”或把未核量当零。
fn scaled(qty: &Value, unit: &str) -> Option<u64> {
    let q = qty.as_f64()?;
    if !q.is_finite() || q < 0. || (tc_mto::count_unit(unit) && q.fract() != 0.) {
        return None;
    }
    let n = (q * SCALE as f64).round();
    (n <= LIMIT as f64 && q == n / SCALE as f64).then_some(n as u64)
}
fn number(scaled: u64) -> Value {
    if scaled.is_multiple_of(SCALE) {
        (scaled / SCALE).into()
    } else {
        (scaled as f64 / SCALE as f64).into()
    }
}

/// 从已计算的管段明细构造白名单摘要。不要读全工程 totals，其他管段可能使用相同材料。
pub fn from_report(p: &Value, r: &Value, line_id: &str) -> Result<Value, String> {
    const NO_LINE: &str = "请先选择唯一有效的管段并重新计算";
    let mut matching = rows(&p["lines"]).iter().filter(|l| l["id"] == line_id);
    let line = matching.next().ok_or(NO_LINE)?;
    let tag = line["tag"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(NO_LINE)?;
    if line_id.is_empty()
        || matching.next().is_some()
        || rows(&p["lines"]).iter().filter(|l| l["tag"] == tag).count() != 1
        || !r["byLine"][line_id].is_object()
        || !rows(&r["allFeatures"])
            .iter()
            .any(|v| v["id"] == line_id && v["tag"] == tag)
    {
        return Err(NO_LINE.into());
    }
    let selected = |v: &&Value| v["lineId"] == line_id;
    let mut materials = BTreeMap::<(&str, &str), (u64, u64)>::new();
    let (mut usable, mut excluded) = (0u64, 0u64);
    for v in rows(&r["usable"]).iter().filter(selected) {
        usable += 1;
        let Some((cat, unit)) = kind_and_unit(&v["cat"], &v["unit"]) else {
            excluded += 1;
            continue;
        };
        let Some(value) = scaled(&v["qty"], unit) else {
            excluded += 1;
            continue;
        };
        let (qty, n) = materials.entry((cat, unit)).or_default();
        *qty = qty
            .checked_add(value)
            .filter(|q| *q <= LIMIT)
            .ok_or("当前管段汇总量过大")?;
        *n += 1;
    }
    let materials = materials
        .into_iter()
        .map(|((category,unit),(value,n))| {
            json!({"category":category,"unit":unit,"quantity":number(value),"rows":n})
        })
        .collect::<Vec<_>>();
    let held = rows(&r["held"]).iter().filter(selected).count();
    let blank = rows(&r["draft"])
        .iter()
        .filter(selected)
        .filter(|v| v["status"] == "blank")
        .count();
    let issues = rows(&r["issues"]).iter().filter(selected);
    let errors = issues.clone().filter(|v| v["level"] == "error").count();
    let reviews = issues.clone().filter(|v| v["level"] == "review").count();

    let audit = &r["archive"];
    // 新增管段也可能出现在 trace 中。只对有该管号原始行的选区报告历史数据。
    let has_history = ["draft", "formal", "final"].iter().any(|k| {
        rows(&p["legacy"]["stages"][*k])
            .iter()
            .any(|v| v["tag"] == tag)
    });
    let matching_count = |bucket: &Value| {
        if has_history {
            rows(bucket).iter().filter(|v| v["tag"] == tag).count()
        } else {
            0
        }
    };
    let groups = matching_count(&audit["trace"][tag]);
    // 原量为正的偏差在 incomp，原空白、零或无行改为正量的偏差由 REPLAY_ADDED 标出。
    let differences = if groups == 0 {
        0
    } else {
        matching_count(&audit["incomp"]) + issues.filter(|v| v["code"] == "REPLAY_ADDED").count()
    };
    let fits = rows(&r["fits"]).iter().filter(selected);
    let auto = fits.clone().filter(|v| v["auto"] == true).count();
    let pending = fits.clone().filter(|v| v["state"] == "待核").count();
    let failed = fits.clone().filter(|v| v["state"] == "异常").count();
    let overrides = fits
        .clone()
        .filter(|v| {
            ["bolt", "nut", "gasket"]
                .iter()
                .any(|k| v.get(*k).is_some_and(Value::is_null))
        })
        .count();
    let summary = json!({
        "scopeDescription":SCOPE,
        "selection":{"usableRows":usable,"heldRows":held,"blankRows":blank,"errors":errors,
                     "reviews":reviews,"materials":materials,"excludedRows":excluded},
        "comparison":{"available":groups>0,"groups":groups,"quantityDifferences":differences,
                      "missingGroups":matching_count(&audit["missing"]),"ambiguousGroups":matching_count(&audit["ambiguous"])},
        "fittings":{"groups":fits.count(),"automatic":auto,"pending":pending,"errors":failed,"manualOverrides":overrides}
    });
    validate(&summary)?;
    Ok(summary)
}

pub(crate) fn exact(v: &Value, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|m| m.len() == keys.len() && keys.iter().all(|k| m.contains_key(*k)))
}
fn counts(v: &Value, keys: &[&str]) -> bool {
    keys.iter()
        .all(|k| v[*k].as_u64().is_some_and(|x| x <= LIMIT))
}

/// Both the host boundary and the worker boundary reject additional fields, even in nested rows.
pub(crate) fn validate(v: &Value) -> Result<(), String> {
    let sel = &v["selection"];
    let fit = &v["fittings"];
    let cmp = &v["comparison"];
    if !exact(
        v,
        &["scopeDescription", "selection", "comparison", "fittings"],
    ) || v["scopeDescription"] != SCOPE
        || !counts(sel, &COUNTS)
        || !sel.as_object().is_some_and(|m| m.len() == COUNTS.len() + 1)
        || !counts(cmp, &COMPARISON)
        || !cmp
            .as_object()
            .is_some_and(|m| m.len() == COMPARISON.len() + 1)
        || cmp["available"] != (cmp["groups"] != 0)
        || !exact(fit, &FITS)
        || !counts(fit, &FITS)
    {
        return Err(INVALID.into());
    }
    for (bucket, keys) in [(fit, &FITS[1..]), (cmp, &COMPARISON[1..])] {
        if keys
            .iter()
            .any(|k| bucket[*k].as_u64() > bucket["groups"].as_u64())
        {
            return Err(INVALID.into());
        }
    }
    let items = sel["materials"].as_array().ok_or(INVALID)?;
    let mut rows = sel["excludedRows"].as_u64().ok_or(INVALID)?;
    let mut seen = HashSet::new();
    for item in items {
        let key = kind_and_unit(&item["category"], &item["unit"]).ok_or(INVALID)?;
        if !exact(item, &["category", "quantity", "unit", "rows"])
            || !seen.insert(key)
            || scaled(&item["quantity"], key.1).is_none()
        {
            return Err(INVALID.into());
        }
        let n = item["rows"].as_u64().filter(|&n| n > 0).ok_or(INVALID)?;
        rows = rows.checked_add(n).ok_or(INVALID)?;
    }
    if sel["usableRows"] != rows {
        return Err(INVALID.into());
    }
    Ok(())
}

/// 使用真正的管段计算和系数合并。预期值在独立清单中手填，避免测试自证。
pub(crate) fn verify_engine() -> Result<Value, String> {
    let p = json!({"version":2,"factors":{"AGZ":"1.100"},
        "db":{"grades":[{"管道等级":"QA","管子名称":"样例管","管子材料":"示例","管子标准号":"示例","管子壁厚表":"无"}]},
        "lines":[{"id":"line","tag":"TEST-01-25-QA","media":"TEST","dn":"25","grade":"QA",
            "start":"A","end":"B","items":[{"cat":"AGZ","id":"a","qty":"2.5","unit":"m"},{"cat":"AGZ","id":"b","qty":"3.75","unit":"m"}]}]});
    let report = tc_mto::build(&p).map_err(|_| "ENGINE_ERROR")?;
    let [total] = rows(&report["totals"]) else {
        return Err("ENGINE_ERROR".into());
    };
    Ok(
        json!({"inputRows":rows(&report["usable"]).len(),"totalRows":rows(&report["totals"]).len(),
        "quantity":total["qty"],"adjusted":total["adjusted"],"unit":total["unit"]}),
    )
}
