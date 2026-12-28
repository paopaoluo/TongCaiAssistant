//! Insulation and coating take-off. All lengths entering formulas are converted to metres.
use crate::model::*;
use regex::Regex;
use serde_json::json;
use std::{
    collections::{HashMap, HashSet},
    f64::consts::PI,
    sync::LazyLock,
};

static PIPE_OD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:%%c|Φ|φ|Ø)?\s*(\d+(?:\.\d+)?)\s*[×x*]").unwrap());
fn f4(x: f64) -> String {
    format!("{x:.4}")
}
fn amount_text(x: f64, legacy: bool) -> String {
    let a = if legacy { format!("{x:.3}") } else { f4(x) };
    a.trim_end_matches('0').trim_end_matches('.').to_owned()
}
fn numeric(x: f64) -> V {
    if x.fract() == 0. && x.abs() < 9.0e15 {
        json!(x as i64)
    } else {
        json!(x)
    }
}
fn nonempty(choices: &[&V]) -> String {
    choices
        .iter()
        .map(|x| txt(x))
        .find(|x| !x.is_empty())
        .unwrap_or_default()
}
fn valid(x: &V) -> bool {
    positive_number(&txt(x), false, 8)
}
fn dimension(x: &V) -> bool {
    positive_number(&txt(x), true, 8)
}
fn keylist(v: &V, keys: &[&str]) -> V {
    V::Array(
        keys.iter()
            .map(|&k| {
                if v[k].is_null() {
                    json!("")
                } else {
                    v[k].clone()
                }
            })
            .collect(),
    )
}

struct Pipe<'a> {
    id: &'a str,
    tag: &'a str,
    line: &'a str,
    grade: &'a str,
    dn: &'a str,
    spec: &'a str,
    unit: &'a str,
    ins: String,
    length: f64,
    temp: String,
    raw: &'static str,
    item: &'a V,
    feature: &'a V,
}
fn inputs<'a>(p: &'a V, report: &'a V, cat: &str) -> Vec<Pipe<'a>> {
    let features: HashMap<_, _> = arr(&report["allFeatures"])
        .iter()
        .map(|f| (s(&f["id"]), f))
        .collect();
    let temps: HashMap<_, _> = arr(&p["media"])
        .iter()
        .map(|m| (txt(&m["物料代号"]).to_uppercase(), txt(&m["工作温度"])))
        .collect();
    let coating = cat == "COAT";
    let selected: HashSet<_> = arr(&p["paint"]["lines"]).iter().map(s).collect();
    let mut active: HashMap<_, _> = arr(&report["usable"])
        .iter()
        .filter(|x| x["cat"] == "AGZ" && !s(&x["lineId"]).is_empty())
        .map(|x| (s(&x["id"]), x))
        .collect();
    let mut out = Vec::new();
    let modern = num(&p["version"]) >= 2.;
    let mut add = |line: &'a V, it: &'a V, x: &'a V, raw: &'static str| {
        let id = s(&line["id"]);
        if coating
            && !flag(&p["paint"]["allPaint"])
            && (modern || p["paint"]["lines"].is_array())
            && !selected.contains(id)
        {
            return;
        }
        let f = features.get(id).copied().unwrap_or(&V::Null);
        let ins = if modern && f["ins"].is_string() {
            txt(&f["ins"])
        } else {
            txt(&line["ins"])
        }
        .to_uppercase();
        if !coating && (ins.is_empty() || ins == "N") {
            return;
        }
        let temp = if flag(&p["legacy"]["applyConditions"]) {
            temps
                .get(&txt(&line["media"]).to_uppercase())
                .cloned()
                .unwrap_or_default()
        } else {
            txt(&f["工作温度"])
        };
        out.push(Pipe {
            id: s(&x["id"]),
            line: id,
            tag: s(&line["tag"]),
            grade: s(&x["grade"]),
            dn: s(&x["dn"]),
            spec: s(&x["spec"]),
            unit: s(&x["unit"]),
            ins,
            length: if raw == "已录" { num(&x["qty"]) } else { 0. },
            temp,
            raw,
            item: it,
            feature: f,
        });
    };
    for l in arr(&p["lines"]) {
        for it in arr(&l["items"]) {
            if it["cat"] != "AGZ" {
                continue;
            }
            let id = s(&it["id"]);
            if let Some(x) = active.remove(id) {
                add(l, it, x, "已录");
                continue;
            }
            if !modern || flag(&p["formal"][format!("{id}:AGZ")]["hide"]) {
                continue;
            }
            let raw = txt(&it["qty"]);
            let candidate = &report["resolved"][id];
            if candidate.is_object() {
                if raw.is_empty() {
                    add(l, it, candidate, "空白")
                } else if positive_number(&raw, true, 3) && num(&it["qty"]) == 0. {
                    add(l, it, candidate, "零")
                }
            }
        }
    }
    if !active.is_empty() {
        let by_id: HashMap<_, _> = arr(&p["lines"]).iter().map(|l| (s(&l["id"]), l)).collect();
        for x in arr(&report["usable"]) {
            if x["cat"] == "AGZ"
                && active.contains_key(s(&x["id"]))
                && let Some(l) = by_id.get(s(&x["lineId"]))
            {
                add(l, &V::Null, x, "已录")
            }
        }
    }
    out
}
/// Stable basis for a calculation. Metadata that cannot change the quantity is excluded.
fn basis(p: &V, r: &V, cat: &str) -> V {
    let th = &p["thermal"];
    if cat == "EINS" {
        return json!({"schema":"2.1","equipment":p["equipment"],"settings":keylist(th,&["ehot","ecold","ecover","ecoat"])});
    }
    let ins = cat == "PINS";
    let keys = if ins {
        keylist(
            th,
            &[
                "hname", "cname", "h1", "h2", "c1", "c2", "ht1", "ht2", "ht3", "ct1", "ct2", "ct3",
                "pcover", "pcoat",
            ],
        )
    } else {
        keylist(
            &p["paint"],
            &[
                "primer",
                "finish",
                "primerRate",
                "finishRate",
                "rateUnit",
                "primerLayers",
                "finishLayers",
                "skipInsulatedFinish",
            ],
        )
    };
    let mut traced = HashSet::new();
    let mut rows = vec![];
    for x in inputs(p, r, cat) {
        let it = x.item;
        let mut row = vec![
            json!(x.id),
            json!(x.line),
            json!(x.tag),
            json!(x.dn),
            json!(x.grade),
            json!(x.spec),
            json!(x.unit),
            numeric(x.length),
            json!(x.raw),
            json!(x.ins),
            json!(x.temp),
        ];
        if ins {
            let tracing = flag(&it["traced"]);
            if tracing && s(&it["shellDN"]).is_empty() {
                traced.insert(x.dn);
            }
            row.extend([
                json!(tracing),
                json!(txt(&it["shellDN"])),
                json!(nonempty(&[&it["thermal"], &x.feature["隔热材料"]])),
                json!(nonempty(&[&it["insThickness"], &x.feature["隔热厚度"]])),
                json!(txt(&it["layers"])),
            ]);
        }
        rows.push(row);
    }
    rows.sort_by(|a, b| s(&a[0]).cmp(s(&b[0])));
    let tracing: Vec<_> = arr(&p["db"]["tracing"])
        .iter()
        .filter(|v| traced.contains(txt(&v["DN1"]).as_str()))
        .collect();
    json!({"schema":"2.1","settings":keys,"inputs":rows,"tracing":tracing})
}
fn legacy_basis(p: &V, r: &V, cat: &str) -> V {
    if cat == "EINS" {
        let mut snapshot = json!({"equipment":p["equipment"],"settings":p["thermal"]});
        // 1.0 旧公式会忽略核定量。只有实际填过核定量的工程才需要升级复算依据。
        if num(&p["version"]) < 2.
            && arr(&p["equipment"]).iter().any(|e| {
                ["核定面积", "核定体积", "保护面积"]
                    .iter()
                    .any(|&key| !txt(&e[key]).is_empty())
            })
        {
            snapshot["usesMeasuredTotals"] = json!(true);
        }
        return snapshot;
    }
    let modern = num(&p["version"]) >= 2.;
    let by_id: HashMap<_, _> = arr(&p["lines"])
        .iter()
        .map(|l| (s(&l["id"]), &l["ins"]))
        .collect();
    let mut pipes = Vec::new();
    for row in arr(&r["usable"])
        .iter()
        .filter(|x| x["cat"] == "AGZ" && num(&x["qty"]) > 0.)
    {
        let mut a = vec![
            row["lineId"].clone(),
            row["id"].clone(),
            row["tag"].clone(),
            row["dn"].clone(),
            row["spec"].clone(),
            row["unit"].clone(),
            numeric(num(&row["qty"])),
        ];
        if !modern {
            a.push(
                by_id
                    .get(s(&row["lineId"]))
                    .copied()
                    .unwrap_or(&V::Null)
                    .clone(),
            )
        }
        pipes.push(a);
    }
    let mut obj = json!({"pipes":pipes,"settings":p[if cat=="PINS"{"thermal"}else{"paint"}]});
    if modern {
        obj["tracing"] = if cat == "PINS" && p["db"]["tracing"].is_array() {
            p["db"]["tracing"].clone()
        } else {
            json!([])
        };
        obj["info"] = if p["features"].is_object() {
            p["features"].clone()
        } else {
            json!({})
        };
        obj["temps"] = V::Array(
            arr(&p["media"])
                .iter()
                .map(|m| json!([m["物料代号"], txt(&m["工作温度"])]))
                .collect(),
        );
        obj["input"] = V::Array(
            arr(&p["lines"])
                .iter()
                .map(|l| {
                    let items: Vec<_> = arr(&l["items"])
                        .iter()
                        .filter(|x| x["cat"] == "AGZ")
                        .map(|x| {
                            json!([
                                x["id"],
                                flag(&x["traced"]),
                                txt(&x["shellDN"]),
                                txt(&x["thermal"]),
                                txt(&x["insThickness"]),
                                txt(&x["layers"]),
                                x["qty"]
                            ])
                        })
                        .collect();
                    json!([l["id"], l["ins"], items])
                })
                .collect(),
        );
    }
    obj
}
fn same_basis(a: &V, b: &V) -> bool {
    match (a, b) {
        (V::Number(_), V::Number(_)) => num(a) == num(b),
        (V::Object(a), V::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, v)| b.get(k).is_some_and(|x| same_basis(v, x)))
        }
        (V::Array(a), V::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(u, v)| same_basis(u, v))
        }
        _ => a == b,
    }
}
fn stable(mut x: V) -> V {
    for field in ["pipes", "input"] {
        if let Some(rows) = x.get_mut(field).and_then(V::as_array_mut) {
            rows.sort_by(|a, b| (s(&a[0]), s(&a[1])).cmp(&(s(&b[0]), s(&b[1]))))
        }
    }
    x
}

// 2.0 快照漏记了工况表和物料表带出的有效隔热材料、厚度和温度。
// 以保存的逐管复算表补证，不比较新旧自动材料行的随机标识或用户对数量的手改。
fn legacy_pipe_audit_matches(p: &V, r: &V, cat: &str) -> bool {
    let saved = arr(&p["auxAudit"][cat]);
    let mut by_source: HashMap<_, _> = saved.iter().map(|v| (s(&v["source"]), v)).collect();
    if saved.len() != by_source.len()
        || arr(&p["extra"]).iter().any(|row| {
            let source = s(&row["source"]);
            row["cat"] == cat && !source.is_empty() && !by_source.contains_key(source)
        })
    {
        return false;
    }
    // 此处仅复查依据，避免为每行生成新材料、随机标识和另一份来源快照。
    let mut check = Batch::default();
    pipe_rows(p, r, cat, PipeMode::Audit, &mut check);
    let current = check.audit;
    current.len() == saved.len()
        && current.iter().all(|row| {
            by_source.remove(s(&row["source"])).is_some_and(|old| {
                [
                    "tag",
                    "grade",
                    "dn",
                    "spec",
                    "length",
                    "input",
                    "ins",
                    "temp",
                    "name",
                    "thickness",
                    "layers",
                    "shellDN",
                ]
                .iter()
                .all(|&k| txt(&old[k]) == txt(&row[k]))
            })
        })
}

// 旧算法可能已按 DN 0 给手补管道选了第一档。只在缓存仍引用该管时要求刷新。
fn cached_invalid_pipe(p: &V) -> bool {
    let invalid: HashSet<_> = arr(&p["manual"])
        .iter()
        .filter(|x| x["cat"] == "AGZ" && !tc_mto::valid_dn(s(&x["dn"])))
        .map(|x| s(&x["id"]))
        .collect();
    !invalid.is_empty()
        && arr(&p["extra"])
            .iter()
            .any(|x| x["cat"] == "PINS" && invalid.contains(s(&x["source"])))
}

pub fn calculate(p: &V) -> Result<V> {
    let mut report = tc_mto::build(p)?;
    let mut stale = vec![];
    for cat in AUX {
        let old = &p["auxSources"][cat];
        if old.is_null() {
            // 历史工程可有自动行却没有计算依据。仅暂停这些自动行，保留独立补项。
            if arr(&p["extra"])
                .iter()
                .any(|row| row["cat"] == cat && !s(&row["source"]).is_empty())
            {
                stale.push(cat);
            }
            continue;
        }
        let fresh = if old["schema"] == "2.1" {
            same_basis(old, &basis(p, &report, cat))
        } else {
            same_basis(&stable(old.clone()), &stable(legacy_basis(p, &report, cat)))
                && (num(&p["version"]) < 2.
                    || cat == "EINS"
                    || legacy_pipe_audit_matches(p, &report, cat))
        };
        if !fresh || (cat == "PINS" && cached_invalid_pipe(p)) {
            stale.push(cat)
        }
    }
    if !stale.is_empty() {
        report = tc_mto::build_with_stale(p, &stale)?
    }
    if p["legacy"].is_object() {
        tc_catalog::compare(p, &mut report)
    }
    Ok(report)
}
#[derive(Default)]
pub struct Batch {
    pub rows: Vec<V>,
    pub missing: Vec<String>,
    pub audit: Vec<V>,
    pub source: V,
}
struct Material<'a> {
    tag: &'a str,
    name: &'a str,
    spec: String,
    value: f64,
    unit: &'a str,
    note: String,
    source: &'a str,
    attrs: V,
}
impl Batch {
    fn add(&mut self, cat: &str, m: Material<'_>, old: bool) {
        let value = m.value;
        if m.name.trim().is_empty() || !value.is_finite() || value <= 0. || value > 9_999_999. {
            self.missing.push(format!("{} 缺材料名称或数量超限", m.tag));
            return;
        }
        let qty = amount_text(value, old);
        if qty == "0" {
            self.missing
                .push(format!("{} 理论量不足最小精度，需核定用量", m.tag));
            return;
        }
        let mut row = json!({"id":tc_mto::uid(),"cat":cat,"tag":m.tag,"name":m.name,"spec":m.spec,"qty":qty,"unit":m.unit,"material":"","standard":"","note":m.note,"source":m.source});
        if let (Some(o), Some(extra)) = (row.as_object_mut(), m.attrs.as_object()) {
            o.extend(extra.clone())
        }
        self.rows.push(row)
    }
}
pub fn preview(p: &V, r: &V, cat: &str) -> Batch {
    let old = num(&p["version"]) < 2.;
    let mut out = Batch {
        source: if old {
            legacy_basis(p, r, cat)
        } else {
            basis(p, r, cat)
        },
        ..Default::default()
    };
    if cat == "EINS" {
        equipment(p, old, &mut out);
    } else {
        let mode = if old {
            PipeMode::Legacy
        } else {
            PipeMode::Current
        };
        pipe_rows(p, r, cat, mode, &mut out);
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PipeMode {
    Legacy,
    Current,
    Audit,
}

fn pipe_rows(p: &V, r: &V, cat: &str, mode: PipeMode, out: &mut Batch) {
    for x in inputs(p, r, cat) {
        let od = PIPE_OD
            .captures(x.spec)
            .and_then(|c| c.get(1))
            .map_or("", |m| m.as_str());
        let d = od.parse::<f64>().unwrap_or_default() / 1000.;
        if x.unit != "m" || d <= 0. || !d.is_finite() {
            if x.length > 0. {
                out.missing
                    .push(format!("{} 缺少有效管外径或管长单位非 m", x.tag))
            }
            continue;
        }
        let meta = json!({"tag":x.tag,"source":x.id,"spec":x.spec,"grade":x.grade,"dn":x.dn,"od":od,"ins":x.ins,"length":x.length.to_string(),"temp":x.temp,"input":x.raw});
        if cat == "COAT" {
            coating(&p["paint"], &x, d, meta, mode, out)
        } else {
            insulation(p, &x, d, meta, mode, out)
        }
    }
}
fn insulation(p: &V, x: &Pipe, d: f64, mut meta: V, mode: PipeMode, out: &mut Batch) {
    let old = mode == PipeMode::Legacy;
    let cfg = &p["thermal"];
    let prefix = match x.ins.chars().next() {
        Some('H') => "h",
        Some('C') => "c",
        _ => {
            out.missing
                .push(format!("{} 未识别的隔热代号 {}", x.tag, x.ins));
            return;
        }
    };
    let Some(dn) = x.dn.parse::<u32>().ok().filter(|_| tc_mto::valid_dn(x.dn)) else {
        if x.length > 0. {
            out.missing.push(format!(
                "{} {} 缺少有效 DN，暂停该管绝热计算，请补充公称直径",
                x.tag, x.spec
            ));
        }
        return;
    };
    let lo = num(&cfg[format!("{prefix}1")]);
    let hi = num(&cfg[format!("{prefix}2")]);
    let mut thickness = if old {
        String::new()
    } else {
        nonempty(&[&x.item["insThickness"], &x.feature["隔热厚度"]])
    };
    if thickness.is_empty() {
        if !(lo > 0. && hi > lo) {
            out.missing.push(format!("{} 请核对隔热分档口径", x.tag));
            return;
        }
        let part = if (dn as f64) <= lo {
            1
        } else if (dn as f64) <= hi {
            2
        } else {
            3
        };
        thickness = txt(&cfg[format!("{prefix}t{part}")]);
    }
    if !positive_number(&thickness, false, 6) {
        out.missing.push(format!("{} 缺有效隔热厚度", x.tag));
        return;
    }
    let t = thickness.parse::<f64>().unwrap_or_default() / 1000.;
    let mut name = txt(&cfg[format!("{prefix}name")]);
    if !old {
        name = nonempty(&[&x.item["thermal"], &x.feature["隔热材料"], &json!(name)])
    }
    if name.is_empty() {
        out.missing.push(format!("{} 缺隔热材料", x.tag));
        return;
    }
    let mut shell = x.dn.to_string();
    let traced = !old && flag(&x.item["traced"]);
    if traced {
        let matches: Vec<_> = arr(&p["db"]["tracing"])
            .iter()
            .filter(|v| txt(&v["DN1"]) == x.dn)
            .collect();
        shell = txt(&x.item["shellDN"]);
        if shell.is_empty() && matches.len() == 1 {
            shell = txt(&matches[0]["DN2"])
        }
        if !tc_mto::valid_dn(&shell) || shell.parse::<u32>().unwrap_or_default() <= dn {
            out.missing.push(format!(
                "{} 伴热管壳 DN 对应不唯一或不大于原口径，请手填核定值",
                x.tag
            ));
            return;
        }
    }
    let note = if traced {
        "伴热仅调整管壳 DN，几何量未计伴管"
    } else if old {
        "直管几何量，未计管件"
    } else {
        "直管几何量"
    };
    let area = PI * (d + 2. * t) * x.length;
    let volume = PI * (d + t) * t * x.length;
    if !old {
        let mut layers = txt(&x.item["layers"]);
        if layers.is_empty() && t <= 0.080 {
            layers = "1".into()
        }
        if !positive_number(&layers, false, 0) && x.length > 0. {
            out.missing.push(format!("{} 请核定绝热层数", x.tag))
        }
        meta["shellDN"] = json!(shell);
        meta["name"] = json!(name);
        meta["layers"] = json!(layers);
        meta["thickness"] = json!(thickness);
        meta["area"] = json!(f4(area));
        meta["volume"] = json!(f4(volume));
        meta["note"] = json!(note);
        out.audit.push(meta);
    }
    if x.length <= 0. || mode == PipeMode::Audit {
        return;
    }
    let (spec, value, unit) = if old {
        (format!("δ{}", amount_text(t * 1000., true)), volume, "m³")
    } else {
        (format!("DN{shell},厚度{thickness}"), x.length, "m")
    };
    out.add(
        "PINS",
        Material {
            tag: x.tag,
            name: &name,
            spec,
            value,
            unit,
            note: note.into(),
            source: x.id,
            attrs: json!({"kind":"insulation","ins":x.ins,"area":f4(area),"volume":f4(volume)}),
        },
        old,
    );
    let cover = s(&cfg["pcover"]);
    if !cover.is_empty() {
        out.add(
            "PINS",
            Material {
                tag: x.tag,
                name: cover,
                spec: spec_thickness(&cfg["pcoat"], old),
                value: area,
                unit: "m²",
                note: if old {
                    "直管外护层展开面积".into()
                } else {
                    "外护层，未计搭接".into()
                },
                source: x.id,
                attrs: json!({"kind":"cover","ins":x.ins}),
            },
            old,
        )
    }
}
fn spec_thickness(value: &V, old: bool) -> String {
    let t = txt(value);
    if t.is_empty() {
        return t;
    }
    format!("{}{t}", if old { "δ" } else { "厚度" })
}
fn coating(cfg: &V, x: &Pipe, d: f64, mut meta: V, mode: PipeMode, out: &mut Batch) {
    let old = mode == PipeMode::Legacy;
    let area = PI * d * x.length;
    if s(&cfg["primer"]).is_empty() && s(&cfg["finish"]).is_empty() {
        out.missing.push(format!("{} 未设置涂层", x.tag));
        return;
    }
    meta["area"] = json!(f4(area));
    meta["primed"] = json!("");
    meta["finished"] = json!("");
    meta["note"] = json!("直管外壁");
    for key in ["primer", "finish"] {
        let name = s(&cfg[key]);
        if name.is_empty() {
            continue;
        }
        if key == "finish" && flag(&cfg["skipInsulatedFinish"]) && x.ins.starts_with(['C', 'H']) {
            continue;
        }
        let grams = !old && cfg["rateUnit"] == "g";
        let rate = &cfg[format!("{key}Rate")];
        let layers = if grams {
            txt(&cfg[format!("{key}Layers")])
                .parse::<u32>()
                .unwrap_or_default()
        } else {
            1
        };
        if !valid(rate) || !(1..=999).contains(&layers) {
            out.missing
                .push(format!("{} {name} 缺有效单耗或层数", x.tag));
            continue;
        }
        let value = area * num(rate) * f64::from(layers) / if grams { 1000. } else { 1. };
        meta[if key == "primer" {
            "primed"
        } else {
            "finished"
        }] = json!(f4(value));
        meta[key] = json!(name);
        meta[format!("{key}Layers")] = json!(if grams {
            layers.to_string()
        } else {
            String::new()
        });
        if x.length <= 0. || mode == PipeMode::Audit {
            continue;
        }
        let note = if grams {
            format!("{} g/m²/层 × {layers} 层", num(rate))
        } else if old {
            format!(
                "管外表面 {} m²，单耗 {} kg/m²",
                amount_text(area, true),
                num(rate)
            )
        } else {
            format!("总单耗 {} kg/m²", num(rate))
        };
        out.add(
            "COAT",
            Material {
                tag: x.tag,
                name,
                spec: String::new(),
                value,
                unit: "kg",
                note,
                source: x.id,
                attrs: json!({"area":f4(area),"kind":key}),
            },
            old,
        );
    }
    if !old {
        out.audit.push(meta)
    }
}
fn equipment(p: &V, old: bool, out: &mut Batch) {
    let th = &p["thermal"];
    let mut seen = HashSet::new();
    let mut duplicates = HashSet::new();
    for e in arr(&p["equipment"]) {
        let id = txt(&e["设备位号"]).to_uppercase();
        if !id.is_empty() && !seen.insert(id.clone()) && duplicates.insert(id.clone()) {
            out.missing.push(format!("{id} 位号重复，相关设备暂停核量"))
        }
    }
    for e in arr(&p["equipment"]) {
        let tag = s(&e["设备位号"]);
        if duplicates.contains(&tag.to_uppercase()) {
            continue;
        }
        let ins = txt(&e["保温代号"]).to_uppercase();
        let d = num(&e["直径"]) / 1000.;
        let l = num(&e["直筒高度"]) / 1000.;
        let t = num(&e["保温厚度"]) / 1000.;
        let count = num(&e["台数"]);
        let cap = num(&e["封头保温面积"]);
        let deck = ["椭圆封头", "平封头"];
        if tag.is_empty()
            || !ins.starts_with(['C', 'H'])
            || !positive_number(&txt(&e["台数"]), false, 0)
            || ["直径", "直筒高度", "保温厚度"]
                .iter()
                .any(|&k| !valid(&e[k]))
            || (!txt(&e["封头保温面积"]).is_empty() && !dimension(&e["封头保温面积"]))
            || deck
                .iter()
                .any(|&k| !txt(&e[k]).is_empty() && !positive_number(&txt(&e[k]), true, 0))
        {
            out.missing.push(format!(
                "{} 缺位号、有效尺寸、台数、封头条件或 H/C 代号",
                if tag.is_empty() { "设备" } else { tag }
            ));
            continue;
        }
        let measured = valid(&e["核定面积"]) && valid(&e["核定体积"]);
        if !measured
            && ["核定面积", "核定体积"]
                .iter()
                .any(|&k| !txt(&e[k]).is_empty())
        {
            out.missing.push(format!("{tag} 请同时填写核定面积、体积"));
            continue;
        }
        if !measured && cap <= 0. && deck.iter().any(|&k| num(&e[k]) > 0.) {
            out.missing.push(format!(
                "{tag} 有封头或平盖，需提供单台封头总面积或核定总量"
            ));
            continue;
        }
        let area = if measured {
            num(&e["核定面积"])
        } else {
            (PI * (d + 2. * t) * l + cap) * count
        };
        let volume = if measured {
            num(&e["核定体积"])
        } else {
            (PI * (d + t) * l + cap) * t * count
        };
        let name = s(&th[if ins.starts_with('C') {
            "ecold"
        } else {
            "ehot"
        }]);
        // 备注参与严格分组与六字段分组；原算法的措辞也是旧工程手工调整键的一部分。
        let desc = if measured {
            "核定总量"
        } else if old {
            "直筒几何量，封头按输入面积近似"
        } else {
            "筒体几何量，封头按输入面积估算"
        };
        let source = format!("设备 {tag}");
        if !old {
            out.audit.push(json!({"tag":tag,"name":name,"description":txt(&e["设备名称"]),
   "spec":format!("DN{}X{}",txt(&e["直径"]),txt(&e["直筒高度"])),"count":count.to_string(),"temp":txt(&e["介质温度"]),
   "ins":ins,"layers":txt(&e["层数"]),"thickness":txt(&e["保温厚度"]),"area":f4(area),"volume":f4(volume),"note":desc}));
        }
        out.add(
            "EINS",
            Material {
                tag,
                name,
                spec: spec_thickness(&e["保温厚度"], old),
                value: if old { volume } else { area },
                unit: if old { "m³" } else { "m²" },
                note: desc.into(),
                source: &source,
                attrs: json!({"volume":f4(volume),"kind":"insulation"}),
            },
            old,
        );
        let cover = s(&th["ecover"]);
        if cover.is_empty() {
            continue;
        }
        let hand = !txt(&e["保护面积"]).is_empty();
        if hand && !dimension(&e["保护面积"]) {
            out.missing
                .push(format!("{tag} 保护面积无效，未计入保护层"));
            continue;
        }
        let size = if hand { num(&e["保护面积"]) } else { area };
        if size > 0. {
            out.add(
                "EINS",
                Material {
                    tag,
                    name: cover,
                    spec: spec_thickness(&th["ecoat"], old),
                    value: size,
                    unit: "m²",
                    note: if hand {
                        "核定保护层面积".into()
                    } else if old {
                        "外护层展开面积".into()
                    } else {
                        "未计搭接，展开面积".into()
                    },
                    source: &source,
                    attrs: json!({"kind":"cover"}),
                },
                old,
            );
        }
    }
}
pub fn apply(p: &mut V, k: &str, b: Batch) -> Result<()> {
    if !AUX.contains(&k) {
        return Err("未知附表".into());
    }
    let extra = table_mut(p, "extra")?;
    extra.retain(|x| x["cat"] != k || s(&x["source"]).is_empty());
    extra.extend(b.rows);
    p["specTrace"][k] = json!(b.missing);
    // 只在用户应用复算时重建无法按类别读取的来源表，其余自动材料仍需各自刷新。
    if !p["auxSources"].is_object() {
        p["auxSources"] = json!({});
    }
    p["auxSources"][k] = b.source;
    p["auxAudit"][k] = json!(b.audit);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> V {
        let mut p = tc_catalog::Catalog::public().demo();
        normalized(&mut p);
        p["thermal"] = json!({"hname":"教学材料","cname":"示范保冷","h1":"40","h2":"80","ht1":"30","c1":"40","c2":"80","ct1":"40","pcover":"护层","ehot":"设备保温","ecover":"金属板"});
        p
    }
    #[test]
    fn missing_snapshot_parks_only_generated_material_until_a_refresh() {
        let mut p = fixture();
        p["lines"].as_array_mut().unwrap().truncate(1);
        let batch = preview(&p, &calculate(&p).unwrap(), "PINS");
        apply(&mut p, "PINS", batch).unwrap();
        p["extra"].as_array_mut().unwrap().push(json!({
            "id":tc_mto::uid(), "cat":"PINS", "name":"补项", "unit":"m", "qty":"2"
        }));
        p.as_object_mut().unwrap().remove("auxSources");
        let mut restored = tc_mto::restore(&p.to_string()).unwrap();
        normalized(&mut restored);
        restored["lines"][0]["items"][1]["qty"] = json!("40");
        let r = calculate(&restored).unwrap();
        assert_eq!(r["stale"], json!(["PINS"]));
        let insulation: Vec<_> = arr(&r["totals"])
            .iter()
            .filter(|x| x["cat"] == "PINS")
            .collect();
        assert_eq!(insulation.len(), 1);
        assert_eq!(insulation[0]["name"], "补项");
        assert_eq!(insulation[0]["qty"], 2);
        let next = preview(&restored, &r, "PINS");
        apply(&mut restored, "PINS", next).unwrap();
        let updated = calculate(&restored).unwrap();
        assert_eq!(updated["stale"], json!([]));
        assert!(
            arr(&updated["totals"])
                .iter()
                .any(|x| x["cat"] == "PINS" && x["qty"] == 40)
        );
    }

    #[test]
    fn unrecognized_old_snapshot_can_be_read_and_recalculated() {
        let mut p = fixture();
        let generated = preview(&p, &calculate(&p).unwrap(), "PINS");
        apply(&mut p, "PINS", generated).unwrap();
        for source in [
            json!("旧格式"),
            json!(false),
            json!([]),
            json!({"schema":"未知版本"}),
        ] {
            p["auxSources"]["PINS"] = source;
            let mut restored = tc_mto::restore(&p.to_string()).unwrap();
            let r = calculate(&restored).unwrap();
            assert_eq!(r["stale"], json!(["PINS"]));
            let fresh = preview(&restored, &r, "PINS");
            apply(&mut restored, "PINS", fresh).unwrap();
            assert_eq!(calculate(&restored).unwrap()["stale"], json!([]));
        }
        // 旧工程也可能把整张来源表存为非对象。刷新一类不能放行另一类自动量。
        p["paint"] = json!({"primer":"底漆","primerRate":"0.2","allPaint":true});
        let coating = preview(&p, &calculate(&p).unwrap(), "COAT");
        apply(&mut p, "COAT", coating).unwrap();
        p["auxSources"] = json!([]);
        let mut restored = tc_mto::restore(&p.to_string()).unwrap();
        let r = calculate(&restored).unwrap();
        assert_eq!(r["stale"], json!(["PINS", "COAT"]));
        let fresh = preview(&restored, &r, "PINS");
        apply(&mut restored, "PINS", fresh).unwrap();
        assert_eq!(calculate(&restored).unwrap()["stale"], json!(["COAT"]));
    }

    #[test]
    fn legacy_pipe_snapshot_checks_effective_conditions_and_retains_unrelated_changes() {
        let mut p = fixture();
        p["lines"].as_array_mut().unwrap().truncate(1);
        p["media"].as_array_mut().unwrap().truncate(1);
        p["conditions"][0]["隔热厚度"] = json!("31");
        p["conditions"][0]["隔热材料"] = json!("原保温");
        p["conditions"][0]["工作温度"] = json!("88");
        let r = calculate(&p).unwrap();
        let pipe = arr(&r["usable"])
            .iter()
            .find(|x| x["cat"] == "AGZ")
            .unwrap();
        let batch = preview(&p, &r, "PINS");
        assert_eq!(batch.audit[0]["thickness"], "31");
        apply(&mut p, "PINS", batch).unwrap();
        // 2.0 的快照只记录了物料温度和逐管覆盖，工况表的实际取值留在复算表中。
        let l = &p["lines"][0];
        p["auxSources"]["PINS"] = json!({
            "settings":p["thermal"],"tracing":p["db"]["tracing"],"info":{},
            "temps":[[l["media"],""]],
            "pipes":[[l["id"],pipe["id"],l["tag"],l["dn"],pipe["spec"],"m",12.5]],
            "input":[[l["id"],"H",[[pipe["id"],false,"","","","","12.5"]]]]
        });
        let mut p = tc_mto::restore(&p.to_string()).unwrap();
        p["conditions"][0]["备注"] = json!("无关改动");
        assert_eq!(calculate(&p).unwrap()["stale"], json!([]));
        for key in ["隔热厚度", "隔热材料", "工作温度"] {
            let mut changed = p.clone();
            changed["conditions"][0][key] = json!("55");
            let r = calculate(&changed).unwrap();
            assert_eq!(r["stale"], json!(["PINS"]), "{key}");
            assert!(!arr(&r["totals"]).iter().any(|x| x["cat"] == "PINS"));
        }
        p["auxAudit"] = json!({});
        assert_eq!(calculate(&p).unwrap()["stale"], json!(["PINS"]));
    }

    #[test]
    fn manual_pipe_requires_a_real_dn_for_insulation_but_not_for_coating() {
        let mut p = fixture();
        p["lines"].as_array_mut().unwrap().truncate(1);
        p["lines"][0]["items"][1]["qty"] = json!("0");
        p["thermal"]["ht3"] = json!("47");
        p["paint"] = json!({"allPaint":true,"primer":"底漆","primerRate":"0.2"});
        p["manual"] = json!([{"id":tc_mto::uid(),"lineId":p["lines"][0]["id"],
            "cat":"AGZ","name":"手工补管","spec":"Φ219×6","qty":"10","unit":"m"}]);
        for version in [1, 2] {
            p["version"] = json!(version);
            for dn in ["", "0", "-1", "020", "+2", "6.5", "无", "123456"] {
                p["manual"][0]["dn"] = json!(dn);
                let r = calculate(&p).unwrap();
                let result = preview(&p, &r, "PINS");
                assert!(result.rows.is_empty(), "DN={dn}");
                assert!(result.missing.iter().any(|m| m.contains("DN")));
                assert_eq!(preview(&p, &r, "COAT").rows.len(), 1);
            }
            p["manual"][0]["dn"] = json!("200");
            let result = preview(&p, &calculate(&p).unwrap(), "PINS");
            assert!(result.missing.is_empty());
            assert_eq!(
                result.rows[0]["spec"],
                if version == 2 {
                    "DN200,厚度47"
                } else {
                    "δ47"
                }
            );
        }
    }

    #[test]
    fn cached_insulation_with_a_blank_manual_dn_is_parked_until_recalculation() {
        let mut p = fixture();
        p["lines"].as_array_mut().unwrap().truncate(1);
        let id = tc_mto::uid();
        p["manual"] = json!([{"id":id,"lineId":p["lines"][0]["id"],"cat":"AGZ",
            "name":"手工补管","spec":"Φ219×6","qty":"10","unit":"m","dn":""}]);
        for version in [1, 2] {
            p["version"] = json!(version);
            let fresh = preview(&p, &calculate(&p).unwrap(), "PINS");
            apply(&mut p, "PINS", fresh).unwrap();
            assert_eq!(calculate(&p).unwrap()["stale"], json!([]));
            // 旧版曾把空 DN 的手录管按第一档计量，快照中的输入与当前输入完全相同。
            p["extra"].as_array_mut().unwrap().push(json!({
                "id":tc_mto::uid(),"cat":"PINS","name":"旧管壳","spec":"DN,厚度30",
                "qty":"10","unit":"m","source":id
            }));
            let r = calculate(&p).unwrap();
            assert_eq!(r["stale"], json!(["PINS"]));
            assert!(!arr(&r["totals"]).iter().any(|x| x["name"] == "旧管壳"));
            let fresh = preview(&p, &r, "PINS");
            apply(&mut p, "PINS", fresh).unwrap();
            let repaired = calculate(&p).unwrap();
            assert_eq!(repaired["stale"], json!([]));
            assert!(
                arr(&repaired["issues"])
                    .iter()
                    .any(|x| x["code"] == "AUX_MISSING")
            );
        }
    }

    #[test]
    fn v1_equipment_uses_measured_totals_and_zero_cover_without_changing_the_unit() {
        let mut p = fixture();
        p["version"] = json!(1);
        p["equipment"] = json!([{"设备位号":"V-1","保温代号":"H","直径":"1000","台数":"2",
            "保温厚度":"60","直筒高度":"3000","椭圆封头":"2","核定面积":"71.1",
            "核定体积":"4.2","保护面积":"0"}]);
        let batch = preview(&p, &V::Null, "EINS");
        assert!(batch.missing.is_empty());
        assert_eq!(batch.rows.len(), 1);
        assert_eq!(batch.rows[0]["unit"], "m³");
        assert_eq!(batch.rows[0]["qty"], "4.2");
        assert_eq!(batch.rows[0]["note"], "核定总量");
        apply(&mut p, "EINS", batch).unwrap();
        assert_eq!(calculate(&p).unwrap()["stale"], json!([]));
        // 老算法即使记录了输入也没采用核定量，不能放行旧值。
        p["auxSources"]["EINS"] = json!({"equipment":p["equipment"],"settings":p["thermal"]});
        assert_eq!(calculate(&p).unwrap()["stale"], json!(["EINS"]));
        for (cover, expected) in [("", "71.1"), ("8.125", "8.125")] {
            p["equipment"][0]["保护面积"] = json!(cover);
            let batch = preview(&p, &V::Null, "EINS");
            assert_eq!(batch.rows[1]["qty"], expected);
            assert_eq!(batch.rows[1]["unit"], "m²");
        }
        p["equipment"][0]["核定面积"] = json!("");
        let partial = preview(&p, &V::Null, "EINS");
        assert!(partial.rows.is_empty());
        assert!(partial.missing[0].contains("同时"));
    }

    #[test]
    fn v1_pipe_refresh_keeps_the_original_thickness_text_and_paint_scope() {
        let mut p = fixture();
        p["lines"].as_array_mut().unwrap().truncate(1);
        p["version"] = json!(1);
        p["thermal"]["ht1"] = json!("30.0000");
        p["paint"] = json!({"primer":"底漆","primerRate":"0.2"});
        let r = calculate(&p).unwrap();
        assert_eq!(preview(&p, &r, "PINS").rows[0]["spec"], "δ30");
        // 1.0 工程没有选择数组时按全部管段处理，显式空数组始终表示未选中任何管段。
        let legacy = preview(&p, &r, "COAT");
        assert_eq!(legacy.rows.len(), 1);
        assert_eq!(legacy.rows[0]["qty"], "0.285");
        p["paint"]["lines"] = json!([]);
        assert!(preview(&p, &r, "COAT").rows.is_empty());
        p["version"] = json!(2);
        p["paint"].as_object_mut().unwrap().remove("lines");
        assert!(preview(&p, &r, "COAT").rows.is_empty());
    }

    #[test]
    fn v1_refresh_preserves_equipment_adjustments_for_both_grouping_modes() {
        let mut p = fixture();
        p["version"] = json!(1);
        p["equipment"] = json!([{"设备位号":"V-1","保温代号":"H","直径":"1000",
            "台数":"1","保温厚度":"60","直筒高度":"3000"}]);
        p["thermal"]["ecoat"] = json!("0.5");
        p["extra"] = json!([
            {"id":tc_mto::uid(),"cat":"EINS","name":"设备保温","tag":"V-1","source":"设备 V-1",
             "spec":"δ60","qty":"0.599","unit":"m³","note":"直筒几何量，封头按输入面积近似"},
            {"id":tc_mto::uid(),"cat":"EINS","name":"金属板","tag":"V-1","source":"设备 V-1",
             "spec":"δ0.5","qty":"10.556","unit":"m²","note":"外护层展开面积"}
        ]);
        p["auxSources"]["EINS"] = json!({"equipment":p["equipment"],"settings":p["thermal"]});
        for grouping in ["strict", "visible"] {
            let mut doc = p.clone();
            doc["grouping"] = json!(grouping);
            let initial = calculate(&doc).unwrap();
            assert_eq!(initial["stale"], json!([]));
            let items: Vec<_> = arr(&initial["totals"])
                .iter()
                .filter(|x| x["cat"] == "EINS")
                .collect();
            assert_eq!(items.len(), 2);
            for row in &items {
                let qty = if row["unit"] == "m³" { "0.8" } else { "11" };
                doc["adjust"][s(&row["key"])] =
                    json!({"base":row["qty"],"factor":1,"adjusted":qty});
            }
            let batch = preview(&doc, &initial, "EINS");
            apply(&mut doc, "EINS", batch).unwrap();
            let refreshed = calculate(&tc_mto::restore(&doc.to_string()).unwrap()).unwrap();
            for row in &items {
                let updated = arr(&refreshed["totals"])
                    .iter()
                    .find(|x| x["key"] == row["key"])
                    .expect("丢失旧设备分组");
                assert_eq!(
                    num(&updated["adjusted"]),
                    if row["unit"] == "m³" { 0.8 } else { 11. }
                );
            }
            assert!(
                !arr(&refreshed["issues"])
                    .iter()
                    .any(|x| x["code"] == "ORPHAN_TOTAL")
            );
        }
    }

    #[test]
    fn zero_cover_is_not_missing_and_heads_require_data() {
        let mut p = fixture();
        p["equipment"] = json!([{"设备位号":"V-7","保温代号":"H","椭圆封头":"2","直径":"1000","台数":"1","保温厚度":"60","直筒高度":"3000","保护面积":"0"}]);
        let b = preview(&p, &V::Null, "EINS");
        assert!(b.rows.is_empty());
        assert_eq!(b.missing.len(), 1);
        p["equipment"][0]["核定面积"] = json!("71.1");
        p["equipment"][0]["核定体积"] = json!("4.2");
        let b = preview(&p, &V::Null, "EINS");
        assert_eq!(b.rows.len(), 1);
        assert_eq!(b.rows[0]["qty"], "71.1");
        assert_eq!(b.audit[0]["volume"], "4.2000");
        assert!(b.missing.is_empty());
        let mut dup = p["equipment"][0].clone();
        dup["设备位号"] = json!(" v-7 ");
        p["equipment"].as_array_mut().unwrap().push(dup);
        assert!(preview(&p, &V::Null, "EINS").rows.is_empty());
    }
    #[test]
    fn coating_rate_units_and_reorder() {
        let mut p = fixture();
        p["paint"] = json!({"allPaint":true,"primer":"底漆","primerRate":"100","rateUnit":"g","primerLayers":"2"});
        let r = calculate(&p).unwrap();
        let b = preview(&p, &r, "COAT");
        assert!(!b.rows.is_empty());
        let q = b.rows[0]["qty"].clone();
        p["paint"]["rateUnit"] = json!("kg");
        p["paint"]["primerRate"] = json!("0.2");
        let k = preview(&p, &r, "COAT");
        assert_eq!(k.rows[0]["qty"], q);
        apply(&mut p, "COAT", k).unwrap();
        p["lines"].as_array_mut().unwrap().reverse();
        assert!(arr(&calculate(&p).unwrap()["stale"]).is_empty());
        let line = p["lines"].as_array_mut().unwrap().last_mut().unwrap();
        line["items"][1]["qty"] = json!("7.5");
        assert!(arr(&calculate(&p).unwrap()["stale"]).contains(&json!("COAT")));
    }
    #[test]
    fn insulation_uses_selected_line_and_keeps_manual_additions() {
        let mut p = fixture();
        let id = txt(&p["lines"][0]["id"]);
        p["features"][&id] = json!({"隔热厚度":"51","隔热材料":"用户保温"});
        p["disabledTags"] = json!([id]);
        let r = calculate(&p).unwrap();
        let b = preview(&p, &r, "PINS");
        assert_eq!(b.audit[0]["thickness"], "51");
        assert_eq!(b.audit[0]["name"], "用户保温");
        p["extra"] = json!([{"id":tc_mto::uid(),"tag":"补项","cat":"PINS","name":"保护带","qty":"2","unit":"m"}]);
        apply(&mut p, "PINS", b).unwrap();
        let n = p["extra"].as_array().unwrap().len();
        let b = preview(&p, &calculate(&p).unwrap(), "PINS");
        apply(&mut p, "PINS", b).unwrap();
        assert_eq!(p["extra"].as_array().unwrap().len(), n);
        assert_eq!(p["extra"][0]["name"], "保护带");
    }
}
