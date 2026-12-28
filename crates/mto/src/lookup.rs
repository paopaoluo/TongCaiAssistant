use crate::value::*;
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

pub(crate) static NAMED_DN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)DN\s*([0-9]+)").unwrap());
static SIZE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^Φ?([0-9]+(?:\.[0-9]+)?)×([0-9]+(?:\.[0-9]+)?)$").unwrap());

fn spec_key(spec: &str) -> String {
    let token = normalize(spec)
        .to_uppercase()
        .replace(char::is_whitespace, "")
        .replace('Ø', "Φ")
        .replace(['X', '*'], "×");
    if let Some(m) = SIZE.captures(&token) {
        let canonical = |n: &str| {
            n.parse::<f64>()
                .map_or_else(|_| n.to_owned(), |n| n.to_string())
        };
        return format!("Φ{}×{}", canonical(&m[1]), canonical(&m[2]));
    }
    token
}

type Index<'p> = HashMap<String, &'p Value>;
pub(crate) fn pair(a: &str, b: &str) -> String {
    format!("{}\u{1f}{}", trim(a).to_uppercase(), trim(b).to_uppercase())
}
fn index<'p>(data: &'p Value, fields: &[&str]) -> Result<Index<'p>, String> {
    let mut map = HashMap::with_capacity(rows(data).len());
    for r in rows(data) {
        let key = fields
            .iter()
            .map(|&f| code(&r[f]))
            .collect::<Vec<_>>()
            .join("\u{1f}");
        if map.insert(key, r).is_some() {
            return Err(format!(
                "库内有重复主键：{}",
                fields
                    .iter()
                    .map(|&k| raw(&r[k]))
                    .collect::<Vec<_>>()
                    .join(" / ")
            ));
        }
    }
    Ok(map)
}

/// 一个工程只需建立一次索引。大批量导入时请复用本对象。
pub struct Lookup<'p> {
    pub(crate) original: bool,
    grades: Index<'p>,
    pipes: HashMap<String, Vec<&'p Value>>,
    by_spec: HashMap<String, Vec<String>>,
    bolts: Index<'p>,
    gaskets: Index<'p>,
    valves: Index<'p>,
    media: Index<'p>,
    conditions: Index<'p>,
}

impl<'p> Lookup<'p> {
    pub fn new(p: &'p Value) -> Result<Self, String> {
        let db = &p["db"];
        let mut pipes: HashMap<_, Vec<_>> = HashMap::new();
        let mut by_spec: HashMap<_, Vec<_>> = HashMap::new();
        let mut seen = HashSet::new();
        for r in rows(&db["pipes"]) {
            let table = txt(&r["表名"]);
            let dn = txt(&r["DN"]);
            let id = pair(&table, &dn);
            if !seen.insert((id.clone(), code(&r["壁厚"]))) {
                return Err(format!("同一口径存在重复规格：{table} / {dn}"));
            }
            pipes.entry(id).or_default().push(r);
            let dns = by_spec
                .entry(pair(&table, &spec_key(&txt(&r["壁厚"]))))
                .or_default();
            if !dns.contains(&dn) {
                dns.push(dn);
            }
        }
        let tagged = ["物料代号", "管道等级"];
        let named = ["表名", "DN"];
        Ok(Self {
            original: p["formatting"] == "original",
            grades: index(&db["grades"], &["管道等级"])?,
            pipes,
            by_spec,
            bolts: index(&db["bolts"], &named)?,
            gaskets: index(&db["gaskets"], &named)?,
            valves: index(&p["valves"], &tagged)?,
            media: index(&p["media"], &["物料代号"])?,
            conditions: index(&p["conditions"], &tagged)?,
        })
    }
    pub fn grade(&self, g: &str) -> &'p Value {
        self.grades
            .get(&trim(g).to_uppercase())
            .copied()
            .unwrap_or(&Value::Null)
    }
    pub fn medium(&self, m: &str) -> &'p Value {
        self.media
            .get(&trim(m).to_uppercase())
            .copied()
            .unwrap_or(&Value::Null)
    }
    pub fn condition(&self, m: &str, g: &str) -> &'p Value {
        self.conditions
            .get(&pair(m, g))
            .copied()
            .unwrap_or(&Value::Null)
    }
    pub fn valve(&self, m: &str, g: &str) -> &'p Value {
        self.valves
            .get(&pair(m, g))
            .copied()
            .unwrap_or(&Value::Null)
    }
    pub fn bolt(&self, name: &str, dn: &str) -> &'p Value {
        self.bolts
            .get(&pair(name, dn))
            .copied()
            .unwrap_or(&Value::Null)
    }
    pub fn gasket(&self, name: &str, dn: &str) -> &'p Value {
        self.gaskets
            .get(&pair(name, dn))
            .copied()
            .unwrap_or(&Value::Null)
    }
    pub fn pipe_options(&self, name: &str, dn: &str) -> &[&'p Value] {
        self.pipes
            .get(&pair(name, dn))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    pub fn pipe_dns(&self, name: &str, spec: &str) -> &[String] {
        self.by_spec
            .get(&pair(name, &spec_key(spec)))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    pub fn pipe(&self, name: &str, dn: &str, spec: &str) -> &'p Value {
        let candidates = self.pipe_options(name, dn);
        if trim(spec).is_empty() {
            return if let [one] = candidates {
                one
            } else {
                &Value::Null
            };
        }
        let needle = normalize(spec).to_uppercase();
        if let Some(&row) = candidates
            .iter()
            .find(|r| normalize(&txt(&r["壁厚"])).to_uppercase() == needle)
        {
            return row;
        }
        let key = spec_key(spec);
        let mut matches = candidates
            .iter()
            .filter(|r| spec_key(&txt(&r["壁厚"])) == key);
        match (matches.next(), matches.next()) {
            (Some(&one), None) => one,
            _ => &Value::Null,
        }
    }

    pub fn resolve(&self, l: &Value, it: &Value) -> Value {
        let cat = s(&it["cat"]);
        let dn = or_text(&it["dn"], txt(&l["dn"]));
        let grade = if txt(&it["grade"]).is_empty() {
            txt(&l["grade"])
        } else {
            code(&it["grade"])
        };
        let g = self.grade(&grade);
        let manual = txt(&it["spec"]);
        let table = txt(&g["管子壁厚表"]);
        let pipe = if cat == "AGZ" {
            self.pipe(&table, &dn, &manual)
        } else {
            &Value::Null
        };
        let media = s(&l["media"]);
        let selected = self.valve(media, &grade);
        let medium = self.medium(media);
        let has_valve = |v: &Value| truthy(&v["阀门名称"]) || truthy(&v["阀门型号"]);
        let fallback = self.original && !has_valve(selected) && has_valve(medium);
        let v = if fallback { medium } else { selected };
        let pn = or_text(
            &it["pn"],
            if cat == "FFL" {
                txt(&g["PN"])
            } else {
                String::new()
            },
        );
        let size = format!("DN{dn}");
        let suffix = if self.original { "," } else { " " };
        let (name_key, material_key, standard_key, base) = match cat {
            "AGZ" => ("管子名称", "管子材料", "管子标准号", g),
            "CWT" => ("弯头名称", "弯头材料", "弯头标准号", g),
            "BFM" => ("阀门名称", "材料", "标准号", v),
            "FFL" => ("法兰名称", "法兰材料", "法兰标准号", g),
            _ => ("", "", "", &Value::Null),
        };
        let base_name = txt(&base[name_key]);
        let name = or_text(
            &it["name"],
            if cat == "CWT" {
                normalize(&base_name)
            } else {
                base_name
            },
        );
        let material = or_text(&it["material"], txt(&base[material_key]));
        let standard = or_text(&it["standard"], txt(&base[standard_key]));
        let spec = if cat == "AGZ" && !pipe.is_null() {
            normalize(&txt(&pipe["壁厚"]))
        } else if !manual.is_empty() {
            if NAMED_DN.is_match(&manual) {
                manual
            } else {
                match cat {
                    "BFM" => format!("{manual}{suffix}{size}"),
                    "CWT" | "EQT" => format!(
                        "{size}{suffix}{}",
                        if self.original {
                            normalize(&manual)
                        } else {
                            manual
                        }
                    ),
                    _ => manual,
                }
            }
        } else {
            let original = self.original && !truthy(&it["spec"]);
            match cat {
                "AGZ" if table == "无" => size,
                "CWT" => {
                    let code = normalize(&txt(&g["弯头代号"]));
                    if original {
                        format!("{size},{code}")
                    } else {
                        compact(&[&size, &code])
                    }
                }
                "BFM" => {
                    let model = txt(&v["阀门型号"]);
                    if model.is_empty() || NAMED_DN.is_match(&model) {
                        model
                    } else if original {
                        format!("{model},{size}")
                    } else {
                        format!("{model} {size}")
                    }
                }
                "FFL" => {
                    let style = format!(
                        "{}{}{}",
                        or_text(&g["法兰类型"], "DN"),
                        dn,
                        txt(&g["法兰系列号"])
                    );
                    let face = txt(&g["法兰面"]);
                    if original {
                        format!("{style},{pn},{face}")
                    } else {
                        compact(&[&style, &pn, &face])
                    }
                }
                _ => String::new(),
            }
        };
        let reference = if cat == "AGZ" && !pipe.is_null() {
            let rec = pipe
                .get("记录号")
                .map(raw)
                .unwrap_or_else(|| "undefined".into());
            format!("{table} #{rec}")
        } else if cat == "BFM" && truthy(&v["阀门名称"]) {
            format!(
                "{} {media} / {grade}",
                if fallback {
                    "物料初选"
                } else {
                    "阀门选用"
                }
            )
        } else if truthy(&g["记录号"]) {
            format!("管件定义 #{}", raw(&g["记录号"]))
        } else {
            "项目录入".into()
        };
        json!({"id":it["id"],"lineId":l["id"],"tag":l["tag"],"cat":cat,"grade":grade,
            "dn":dn,"pn":pn,"name":name,"spec":spec,"material":material,"standard":standard,
            "unit":txt(&it["unit"]),"qty":it.get("qty").map(|v|number(numeric(v))),
            "note":txt(&it["note"]),"strength":"","weight":txt(&it["weight"]),
            "useMedium":cat=="BFM" && fallback,"ref":reference})
    }
}

/// 单行便捷接口。库有重复主键时不选取任意一行，详细错误由 Lookup::new 或 build 返回。
pub fn resolve(p: &Value, line: &Value, item: &Value) -> Value {
    Lookup::new(p).map_or(Value::Null, |idx| idx.resolve(line, item))
}
