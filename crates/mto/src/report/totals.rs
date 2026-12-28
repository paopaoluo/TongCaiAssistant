use super::{FIT_FIELDS, Issues, NONE, Report};
use crate::value::*;
use icu_collator::{Collator, CollatorBorrowed};
use icu_locale_core::locale;
use serde_json::{Map, Value, json};
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

const LIMIT: u64 = 9_007_199_254_740_991;
const SCALE: u64 = 10_000;
const TOO_LARGE: &str = "汇总数量超出精度，请拆分工程";
const BAD_FACTOR: &str = "系数应在 1.000 至 1.100 之间";
static CHINESE: LazyLock<CollatorBorrowed<'static>> = LazyLock::new(|| {
    Collator::try_new(locale!("zh-CN").into(), Default::default()).expect("中文排序数据不可用")
});
static DEFAULT_COLLATOR: LazyLock<CollatorBorrowed<'static>> = LazyLock::new(|| {
    Collator::try_new(Default::default(), Default::default()).expect("排序数据不可用")
});

fn compare(a: &Value, b: &Value) -> Ordering {
    let rank = |x: &Value| CATS.iter().position(|c| *c == s(&x["cat"]));
    rank(a)
        .cmp(&rank(b))
        .then_with(|| CHINESE.compare(s(&a["name"]), s(&b["name"])))
        .then_with(|| {
            numeric(&a["dn"])
                .partial_cmp(&numeric(&b["dn"]))
                .unwrap_or(Ordering::Equal)
        })
        .then_with(|| DEFAULT_COLLATOR.compare(s(&a["grade"]), s(&b["grade"])))
}

// 与既有 JSON.stringify 覆盖键保持一致，不能把数值字符串转为数字。
fn atom(v: &Value) -> Value {
    if !truthy(v) {
        "".into()
    } else if v.is_number() {
        number(numeric(v))
    } else {
        v.clone()
    }
}
fn group_key(d: &Value, visible: bool) -> String {
    let values = if visible {
        json!([
            "view",
            d["cat"],
            d["name"],
            d["spec"],
            atom(alt(&d["material"], &d["strength"])),
            d["unit"],
            compact(&[s(&d["standard"]), s(&d["note"])])
        ])
    } else {
        Value::Array(GROUP_FIELDS.iter().map(|&k| atom(&d[k])).collect())
    };
    let mut key = if truthy(&d["cold"]) {
        "C:".to_owned()
    } else {
        String::new()
    };
    key.push_str(&values.to_string());
    key
}

struct Group {
    base: Value,
    sources: Vec<Value>,
    scaled: u64,
}

impl Group {
    fn new(d: &Value) -> Self {
        let mut row = json!({"cold":truthy(&d["cold"])});
        for key in GROUP_FIELDS {
            row[key] = atom(&d[key]);
        }
        Self {
            base: row,
            sources: Vec::new(),
            scaled: 0,
        }
    }
    fn add(&mut self, d: &Value) -> Result<(), String> {
        let quantity = (numeric(&d["qty"]) * SCALE as f64).round() as u64;
        self.scaled = self
            .scaled
            .checked_add(quantity)
            .filter(|n| *n <= LIMIT)
            .ok_or(TOO_LARGE)?;
        let mut source = json!({"id":d["id"],"cat":d["cat"],"tag":d["tag"],"qty":d["qty"],"ref":d["ref"],
            "grade":atom(&d["grade"]),"dn":atom(&d["dn"]),"pn":atom(&d["pn"]),"auto":truthy(&d["auto"]),"weight":atom(&d["weight"])});
        if let Some(id) = d.get("lineId") {
            source["lineId"] = id.clone();
        }
        self.sources.push(source);
        Ok(())
    }
    fn merge_visible(&self, x: &mut Value, issues: &mut Issues) {
        for col in ["dn", "pn", "grade", "weight"] {
            let mut values = Vec::new();
            let mut seen = HashSet::new();
            for row in &self.sources {
                if seen.insert(&row[col]) && truthy(&row[col]) {
                    values.push(raw(&row[col]));
                }
            }
            if seen.len() > 1 {
                x[col] = if col == "weight" {
                    "".into()
                } else {
                    values.join("/").into()
                };
                x["mixed"] = true.into();
            }
        }
        if truthy(&x["mixed"]) {
            issues.review(
                NONE,
                &self.base,
                "MIXED_KEY",
                format!(
                    "{} 按样本字段合并了不同等级、口径或单重，请在来源中核对",
                    s(&x["name"])
                ),
            );
        }
    }

    /// 原量以万分之一存储，系数取千分位；整组相乘后才作一次向上取整或四舍五入。
    fn adjusted(&self, cat: &str, factor: f64, v2: bool) -> Value {
        let product = u128::from(self.scaled) * (factor * 1000.0).round() as u128;
        let base = u128::from(SCALE) * 1000;
        if count_unit(s(&self.base["unit"])) {
            return Value::from(product.div_ceil(base) as u64);
        }
        let places = if v2 && matches!(cat, "COAT" | "PINS" | "EINS") {
            10_000u128
        } else {
            1000
        };
        number(((product * places + base / 2) / base) as f64 / places as f64)
    }

    fn finish(
        self,
        p: &Value,
        key: String,
        issues: &mut Issues,
    ) -> Result<(Value, Option<&'static str>), String> {
        let cat = s(&self.base["cat"]);
        let factor_key = json!([self.base["name"], self.base["material"]]).to_string();
        let factors = &p["factors"];
        let fac = or_text(&factors[&factor_key], or_text(&factors[cat], "1"));
        if !valid_factor(&fac) {
            return Err(BAD_FACTOR.into());
        }
        let factor = fac.parse::<f64>().map_err(|_| BAD_FACTOR)?;
        let qty = self.scaled as f64 / SCALE as f64;
        let adjusted = self.adjusted(cat, factor, numeric(&p["version"]) >= 2.0);
        let mut x = self.base.clone();
        x["qty"] = number(qty);
        x["factor"] = number(factor);
        x["factorKey"] = factor_key.into();
        x["adjusted"] = adjusted.clone();
        if p["grouping"] == "visible" {
            self.merge_visible(&mut x, issues);
        }
        let edit = &p["adjust"][&key];
        let mut definition_changed = false;
        if truthy(edit) {
            for &field in GROUP_FIELDS.iter().skip(1) {
                if edit[field].is_string() {
                    // 比较合并后的值，避免六字段分组把多个来源的等级或口径误判为手改。
                    definition_changed |= FIT_FIELDS.contains(&field) && edit[field] != x[field];
                    x[field] = edit[field].clone();
                }
            }
            if let Some(value) = edit.get("adjusted") {
                if !precision(&txt(value)) {
                    return Err("总表调整数量无效".into());
                }
                if edit["base"].as_f64() == Some(qty) && edit["factor"].as_f64() == Some(factor) {
                    x["adjusted"] = number(numeric(value));
                } else {
                    issues.error(
                        NONE,
                        NONE,
                        "STALE_TOTAL",
                        format!(
                            "{} 的基础用量或系数已变化，原手填用量已停用，请复核",
                            s(&x["name"])
                        ),
                    );
                }
            }
            x["changed"] = true.into();
            if txt(&x["name"]).is_empty()
                || txt(&x["unit"]).is_empty()
                || (count_unit(s(&x["unit"])) && numeric(&x["adjusted"]).fract() != 0.0)
            {
                issues.error(
                    NONE,
                    &self.base,
                    "BAD_TOTAL",
                    "已忽略缺少名称、单位或件数非法的总表调整",
                );
                for field in GROUP_FIELDS {
                    x[field] = self.base[field].clone();
                }
                x["adjusted"] = adjusted.clone();
                x["changed"] = false.into();
            }
        }
        let mut fit_note = None;
        if cat == "FFL" && truthy(&x["changed"]) && x["adjusted"] != adjusted {
            fit_note = Some("总表法兰数量已手调");
            issues.error(
                NONE,
                &self.base,
                "FLANGE_TOTAL",
                format!(
                    "{} 的总表数量已经手调，未更改底稿配套数量，请重新核实",
                    s(&x["name"])
                ),
            );
        }
        if definition_changed
            && truthy(&x["changed"])
            && (cat == "FFL" || self.sources.iter().any(|v| truthy(&v["auto"])))
        {
            fit_note = Some("总表配套定义已手改");
            issues.error(
                NONE,
                &self.base,
                "FIT_TOTAL_OVERRIDE",
                format!(
                    "{}的总表定义与配套依据不同，请从来源核对口径、规格、材质及单位",
                    s(&x["name"])
                ),
            );
        }
        x["key"] = key.into();
        x["sources"] = Value::Array(self.sources);
        Ok((x, fit_note))
    }
}

type Totals = (Vec<Value>, Map<String, Value>);

impl Report<'_> {
    pub(super) fn totals(&mut self) -> Result<Totals, String> {
        let visible = self.p["grouping"] == "visible";
        let mut by_key = HashMap::new();
        let mut groups = Vec::new();
        for &i in &self.usable {
            let d = &self.details[i];
            let key = group_key(d, visible);
            let pos = *by_key.entry(key.clone()).or_insert_with(|| {
                groups.push((key, Group::new(d)));
                groups.len() - 1
            });
            groups[pos].1.add(d)?;
        }
        let edits = self.p["factorDraft"].as_object().map_or(0, Map::len);
        if edits > 0 {
            self.issues.error(
                NONE,
                NONE,
                "FACTOR_PENDING",
                format!(
                    "{edits} 项系数尚未应用，仍按上次系数汇总。请在总材料表打系数中应用或放弃草稿。"
                ),
            );
        }
        let fits: HashMap<_, _> = self
            .fits
            .iter()
            .enumerate()
            .map(|(i, x)| (txt(&x["id"]), i))
            .collect();
        let mut totals = Vec::with_capacity(groups.len());
        for (key, group) in groups {
            let (x, mut fit_note) = group.finish(self.p, key, &mut self.issues)?;
            if matches!(s(&x["cat"]), "GSK" | "BLT" | "NUT")
                && numeric(&x["adjusted"]) < numeric(&x["qty"])
            {
                self.issues.error(
                    NONE,
                    &x,
                    "FASTENER_TOTAL",
                    format!(
                        "{} 计入量 {} 少于配套原量 {}，请核实总表调整",
                        s(&x["name"]),
                        raw(&x["adjusted"]),
                        raw(&x["qty"])
                    ),
                );
                fit_note = Some("总表人工减量");
            }
            if let Some(note) = fit_note {
                for source in rows(&x["sources"]) {
                    if let Some(&i) = fits.get(s(&source["id"])) {
                        let fit = &mut self.fits[i];
                        fit["state"] = "异常".into();
                        let prior = s(&fit["note"]);
                        fit["note"] = if prior.is_empty() {
                            note.into()
                        } else {
                            format!("{prior}。{note}").into()
                        };
                    }
                }
            }
            totals.push(x);
        }
        totals.sort_by(compare);
        if let Some(edits) = self.p["adjust"].as_object() {
            for key in edits.keys() {
                if !by_key.contains_key(key) {
                    self.issues.review(
                        NONE,
                        NONE,
                        "ORPHAN_TOTAL",
                        "有总表调整已不对应当前组合，原值未套用",
                    );
                }
            }
        }
        let mut sources = Map::with_capacity(self.usable.len());
        for (i, total) in totals.iter().enumerate() {
            let list = rows(&total["sources"]);
            // 只复制标量和排序后的下标。逐来源复制整组 sources 会使同规格长清单占用平方级空间。
            let summary = json!({"key":total["key"],"cat":total["cat"],"qty":total["qty"],"adjusted":total["adjusted"],
                "factor":total["factor"],"totalIndex":i,"sourceCount":list.len()});
            for row in list {
                sources.insert(source_key(row), summary.clone());
            }
        }
        Ok((totals, sources))
    }
}
