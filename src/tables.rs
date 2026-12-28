//! Virtualized report view. A visible row always keeps the original record index.
use crate::{model::*, theme::*};
use egui::{Align2, Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use serde_json::json;
use std::collections::{BTreeMap, HashSet};
use tc_exchange::Sheet;

pub const EQUIP: [&str; 15] = [
    "设备位号",
    "设备名称",
    "直径",
    "直筒高度",
    "椭圆封头",
    "平封头",
    "台数",
    "保温代号",
    "保温厚度",
    "介质温度",
    "封头保温面积",
    "核定面积",
    "核定体积",
    "保护面积",
    "层数",
];
pub const EQUIP_LABELS: [&str; 15] = [
    "设备位号",
    "设备名称",
    "直径mm",
    "直筒高度mm",
    "椭圆封头个数",
    "平封头个数",
    "设备台数",
    "保温代号",
    "保温厚度mm",
    "介质温度℃",
    "封头面积m²/台",
    "核定总面积m²",
    "核定总体积m³",
    "核定保护面积m²",
    "隔热层数",
];
pub const FEAT: [&str; 25] = [
    "tag",
    "start",
    "end",
    "media",
    "grade",
    "dn",
    "ins",
    "管道规格",
    "介质名称",
    "介质状态",
    "工作压力",
    "工作温度",
    "设计压力",
    "设计温度",
    "压力管道代号",
    "隔热材料",
    "隔热厚度",
    "内外防护",
    "试验介质",
    "试验压力",
    "焊缝检测",
    "泄漏试验",
    "清洗介质",
    "流程尾号",
    "备注",
];
pub const EXTRA: [&str; 8] = [
    "tag", "name", "spec", "material", "qty", "unit", "standard", "note",
];
pub fn aux_title(k: &str) -> &str {
    match k {
        "PINS" => "管道绝热表",
        "EINS" => "设备绝热表",
        "COAT" => "管道防腐表",
        _ => k,
    }
}
pub fn pub_table(id: &str) -> bool {
    matches!(id, "pipes" | "gaskets" | "bolts")
}
pub(crate) fn reference_field(page: &str) -> Result<&'static str> {
    match page {
        "pipes" => Ok("管子壁厚表"),
        "gaskets" => Ok("垫片名称"),
        "bolts" => Ok("螺栓螺母表"),
        _ => Err("请先选择规格表管理器".into()),
    }
}

/// Include declared, still empty tables. A dangling reference alone does not create a table.
pub(crate) fn spec_options(p: &V, page: &str) -> Result<Vec<(String, String)>> {
    let field = reference_field(page)?;
    let mut counts = BTreeMap::<String, (&str, usize, usize)>::new();
    for name in arr(&p["catalog"][page])
        .iter()
        .map(s)
        .filter(|t| !t.is_empty())
    {
        counts.entry(name.to_uppercase()).or_insert((name, 0, 0));
    }
    for row in arr(table(p, page)) {
        let name = s(&row["表名"]);
        if !name.is_empty() {
            counts.entry(name.to_uppercase()).or_insert((name, 0, 0)).1 += 1;
        }
    }
    for grade in arr(table(p, "grades")) {
        if let Some(count) = counts.get_mut(&s(&grade[field]).to_uppercase()) {
            count.2 += 1;
        }
    }
    Ok(counts
        .into_values()
        .map(|(name, records, refs)| {
            (
                name.to_owned(),
                format!("{name}　{records} 条规格 · {refs} 个等级引用"),
            )
        })
        .collect())
}
pub fn title(page: &str) -> &str {
    match page {
        "entry" => "管段材料录入",
        "lines" => "管号与端点",
        "pairs" => "物料与等级核对",
        "parts" => "分材料表",
        "total" => "总材料表",
        "features" => "管道特性表",
        "factors" => "总表系数",
        "PINS" | "EINS" | "COAT" => aux_title(page),
        "conditions" => "压力等级与工况",
        "archive" => "旧表对账",
        "grades" => "管件与等级定义",
        "media" => "物料名称",
        "valves" => "阀门选用",
        "pipes" => "管径与壁厚",
        "gaskets" => "垫片厚度",
        "bolts" => "紧固件规格",
        "EINS-basis" => "设备绝热计算依据",
        "PINS-basis" => "管道绝热计算依据",
        "COAT-basis" => "防腐计算依据",
        "archive-conditions" => "原表工况对照",
        "archive-totals" => "历史总表比对",
        "proof" => "菜单与推定对照",
        _ => menu_title(page),
    }
}
fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}
fn cells(x: &V, fields: &[&str]) -> Vec<String> {
    fields.iter().map(|&k| txt(&x[k])).collect()
}
fn category(x: &V) -> String {
    cat_title(s(&x["cat"])).into()
}
pub fn aux_label(k: &str) -> &str {
    match k {
        "tag" => "管号或位号",
        "name" => "名称",
        "spec" => "技术规格",
        "qty" => "数量",
        "material" => "材料",
        "standard" => "标准号",
        "unit" => "单位",
        "grade" => "管道等级",
        "weight" => "单重",
        "joints" => "连接副数",
        "gasket" => "垫片厚度 mm",
        "note" => "备注",
        "dn" => "公称直径 DN",
        "pn" => "公称压力 PN",
        "strength" => "等级或表面处理",
        "thermal" => "管道绝热材料",
        "layers" => "绝热层数",
        "insThickness" => "指定厚度 mm",
        "shellDN" => "伴热管壳 DN",
        "adjusted" => "计入量",
        "start" => "起点",
        "end" => "终点",
        "ins" => "隔热代号",
        "media" => "物料代号",
        "seq" => "管段序号",
        _ => k,
    }
}
pub fn mapped(k: &[&str]) -> Vec<String> {
    k.iter().map(|x| aux_label(x).to_owned()).collect()
}

#[derive(Default, Clone)]
pub struct Record {
    pub data: V,
    pub cells: Vec<String>,
    pub source: usize,
}
#[derive(Default, Clone)]
pub struct Table {
    pub title: String,
    pub headers: Vec<String>,
    pub rows: Vec<Record>,
    pub widths: Vec<f32>,
    page: String,
}
impl Table {
    pub fn new(title: &str, headers: Vec<String>) -> Self {
        Self {
            title: title.into(),
            headers,
            ..Self::default()
        }
    }
    pub fn labels(title: &str, headers: &[&str]) -> Self {
        Self::new(title, strings(headers))
    }
    pub fn push(&mut self, data: V, cells: Vec<String>, index: usize) {
        self.rows.push(Record {
            data,
            cells,
            source: index,
        })
    }
    pub fn from_sheet(sheet: &Sheet) -> Self {
        let mut t = Self::new(&sheet.name, sheet.header.clone());
        for (i, row) in sheet.rows.iter().enumerate() {
            t.push(V::Null, row.iter().map(txt).collect(), i)
        }
        t.measure();
        t
    }
    pub fn as_sheet(&self) -> Sheet {
        Sheet::new(
            &self.title,
            self.headers.clone(),
            self.rows
                .iter()
                .map(|r| r.cells.iter().map(|x| json!(x)).collect())
                .collect(),
        )
    }
    // Positions and source indices both change after a sort, deletion or
    // recalculation. Only keep a selection when it has a unique successor.
    fn successor(&self, old: &Record) -> Option<usize> {
        let key = &old.data;
        let library_key = LIBRARIES
            .contains(&self.page.as_str())
            .then(|| tc_mto::key_for(&self.page, key));
        let same = |row: &Record| {
            let candidate = &row.data;
            if let Some(previous) = &library_key {
                return tc_mto::key_for(&self.page, candidate) == *previous;
            }
            match self.page.as_str() {
                "total" => key["key"] == candidate["key"],
                "factors" => key["factorKey"] == candidate["factorKey"],
                "equipment" => key["设备位号"] == candidate["设备位号"],
                "issues" => ["lineId", "id", "cat", "code", "tag", "msg"]
                    .iter()
                    .all(|&k| key[k] == candidate[k]),
                _ if !s(&key["id"]).is_empty() => {
                    key["id"] == candidate["id"] && key["cat"] == candidate["cat"]
                }
                _ if key.is_null() => old.cells == row.cells,
                _ => key == candidate,
            }
        };
        let mut matches = self.rows.iter().enumerate().filter(|(_, row)| same(row));
        let (index, _) = matches.next()?;
        matches.next().is_none().then_some(index)
    }
    pub fn measure(&mut self) {
        if !self.widths.is_empty() {
            return;
        }
        let width = |t: &str| {
            t.chars()
                .take(54)
                .map(|c| if c.is_ascii() { 7.8 } else { 13.8 })
                .sum::<f32>()
                + 24.
        };
        self.widths = self
            .headers
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let mut w = width(s);
                for row in self.rows.iter().take(140) {
                    if let Some(a) = row.cells.get(i) {
                        w = w.max(width(a))
                    }
                }
                w.clamp(
                    if s.contains("管号") || s.contains("管段编") {
                        186.
                    } else {
                        76.
                    },
                    if s.contains("说明") || s.contains("原因") {
                        455.
                    } else {
                        310.
                    },
                )
            })
            .collect();
    }
    pub fn simple(title: &str, headers: &[&str], rows: Vec<Vec<String>>) -> Self {
        let mut t = Self::labels(title, headers);
        for (n, row) in rows.into_iter().enumerate() {
            t.push(V::Null, row, n)
        }
        t.measure();
        t
    }
}
pub fn make(page: &str, p: &V, r: &V) -> Table {
    let mut grid = Table::default();
    let tag = title(page);
    if LIBRARIES.contains(&page) {
        let names = columns(page);
        grid = Table::new(tag, names.clone());
        for (i, x) in arr(table(p, page)).iter().enumerate() {
            grid.push(x.clone(), names.iter().map(|k| txt(&x[k])).collect(), i)
        }
    } else {
        match page {
            "lines" => {
                grid = Table::labels(
                    tag,
                    &[
                        "序号",
                        "管段编号",
                        "物料代号",
                        "序号字段",
                        "DN",
                        "管道等级",
                        "隔热",
                        "起点",
                        "终点",
                    ],
                );
                for (i, l) in arr(&p["lines"]).iter().enumerate() {
                    let mut v = vec![(i + 1).to_string()];
                    v.extend(cells(
                        l,
                        &["tag", "media", "seq", "dn", "grade", "ins", "start", "end"],
                    ));
                    grid.push(json!({"id":l["id"],"tag":l["tag"],"lineId":l["id"],"start":l["start"],"end":l["end"]}),v,i)
                }
            }
            "pairs" => {
                let mut groups: BTreeMap<(&str, &str), usize> = BTreeMap::new();
                for l in arr(&p["lines"]) {
                    *groups.entry((s(&l["media"]), s(&l["grade"]))).or_default() += 1;
                }
                let exists = |k: &str, field: &str, v: &str| {
                    arr(table(p, k))
                        .iter()
                        .any(|x| v.eq_ignore_ascii_case(s(&x[field])))
                };
                grid = Table::labels(
                    tag,
                    &[
                        "物料代号",
                        "管道等级",
                        "管段数",
                        "物料名称",
                        "等级定义",
                        "阀门选用",
                    ],
                );
                for (i, ((m, g), n)) in groups.into_iter().enumerate() {
                    let val = |ok| {
                        if ok {
                            "已定义".into()
                        } else {
                            "待补".into()
                        }
                    };
                    grid.push(
                        json!({"media":m,"grade":g}),
                        vec![
                            m.into(),
                            g.into(),
                            n.to_string(),
                            val(exists("media", "物料代号", m)),
                            val(exists("grades", "管道等级", g)),
                            val(arr(&p["valves"]).iter().any(|x| {
                                x["物料代号"] == m
                                    && x["管道等级"] == g
                                    && !s(&x["阀门名称"]).is_empty()
                            })),
                        ],
                        i,
                    )
                }
            }
            "issues" => {
                grid = Table::labels(tag, &["状态", "管段编号", "类别", "核对项", "说明"]);
                for (i, x) in arr(&r["issues"]).iter().enumerate() {
                    let level = if x["code"] == "MISSING_QTY" {
                        "未填数量"
                    } else if x["level"] == "error" {
                        "需处理"
                    } else {
                        "待核实"
                    };
                    grid.push(
                        x.clone(),
                        vec![
                            level.into(),
                            txt(&x["tag"]),
                            category(x),
                            txt(&x["code"]),
                            txt(&x["msg"]),
                        ],
                        i,
                    );
                }
            }
            "pending" => {
                grid = Table::labels(
                    tag,
                    &[
                        "管号或位号",
                        "类别",
                        "名称",
                        "管道等级",
                        "DN",
                        "原数量",
                        "单位",
                        "未计入原因",
                    ],
                );
                for (i, x) in arr(&r["held"]).iter().enumerate() {
                    let mut v = vec![txt(&x["tag"]), category(x)];
                    v.extend(cells(x, &["name", "grade", "dn", "qty", "unit", "hold"]));
                    grid.push(x.clone(), v, i)
                }
            }
            "fits" => {
                grid = Table::labels(
                    tag,
                    &[
                        "管段编号",
                        "状态",
                        "管道等级",
                        "DN",
                        "PN",
                        "法兰数量",
                        "计量方式",
                        "配套基数",
                        "密封",
                        "每副栓",
                        "每副母",
                        "应配栓",
                        "应配母",
                        "引用表",
                        "表记录",
                        "说明",
                    ],
                );
                for (i, x) in arr(&r["fits"]).iter().enumerate() {
                    let mut v = cells(x, &["tag", "state", "grade", "dn", "pn", "qty"]);
                    v.push(if flag(&x["auto"]) {
                        "法兰栏试算".into()
                    } else {
                        "手填副数".into()
                    });
                    v.extend(cells(
                        x,
                        &[
                            "basis", "gasket", "rateB", "rateN", "bolt", "nut", "table", "record",
                            "note",
                        ],
                    ));
                    grid.push(x.clone(), v, i)
                }
            }
            "parts" => {
                grid = Table::labels(
                    tag,
                    &[
                        "管段编号",
                        "类别",
                        "名称",
                        "技术规格",
                        "数量",
                        "单位",
                        "DN",
                        "PN",
                        "管道等级",
                        "材料",
                        "材料等级",
                        "标准",
                        "单重",
                        "备注",
                        "来源",
                    ],
                );
                let mut map: std::collections::HashMap<String, Vec<usize>> =
                    std::collections::HashMap::new();
                let src = arr(&r["usable"]);
                for (i, x) in src.iter().enumerate() {
                    if s(&x["lineId"]).is_empty()
                        || flag(&p["hideDetailedBolts"]) && matches!(s(&x["cat"]), "BLT" | "NUT")
                    {
                        continue;
                    }
                    map.entry(txt(&x["lineId"])).or_default().push(i);
                }
                for line in arr(&p["lines"]) {
                    let Some(mut entries) = map.remove(s(&line["id"])) else {
                        continue;
                    };
                    entries.sort_by_key(|i| {
                        (
                            CATEGORIES
                                .iter()
                                .position(|t| t.0 == src[*i]["cat"])
                                .unwrap_or(15),
                            num(&src[*i]["dn"]) as usize,
                        )
                    });
                    for i in entries {
                        let x = &src[i];
                        let mut v = vec![txt(&x["tag"]), category(x)];
                        v.extend(cells(
                            x,
                            &[
                                "name", "spec", "qty", "unit", "dn", "pn", "grade", "material",
                                "strength", "standard", "weight", "note", "ref",
                            ],
                        ));
                        grid.push(x.clone(), v, i)
                    }
                }
            }
            "total" => {
                grid = Table::labels(
                    tag,
                    &[
                        "类别",
                        "名称",
                        "技术规格",
                        "材料",
                        "原数量",
                        "系数",
                        "计入量",
                        "单位",
                        "来源数",
                        "管道等级",
                        "DN",
                        "PN",
                        "材料等级",
                        "标准",
                        "单重",
                        "备注",
                        "调整",
                    ],
                );
                for (i, x) in arr(&r["totals"]).iter().enumerate() {
                    if flag(&p["hideZeros"]) && num(&x["adjusted"]) == 0. {
                        continue;
                    }
                    let mut v = vec![category(x)];
                    v.extend(cells(
                        x,
                        &[
                            "name", "spec", "material", "qty", "factor", "adjusted", "unit",
                        ],
                    ));
                    v.push(arr(&x["sources"]).len().to_string());
                    v.extend(cells(
                        x,
                        &[
                            "grade", "dn", "pn", "strength", "standard", "weight", "note",
                        ],
                    ));
                    v.push(if flag(&x["changed"]) {
                        "手工调整".into()
                    } else {
                        "".into()
                    });
                    grid.push(x.clone(), v, i)
                }
            }
            "features" => {
                grid = Table::new(tag, mapped(&FEAT));
                for (i, x) in arr(&r["features"]).iter().enumerate() {
                    grid.push(x.clone(), cells(x, &FEAT), i)
                }
            }
            "equipment" => {
                grid = Table::labels(tag, &EQUIP_LABELS);
                for (i, x) in arr(&p["equipment"]).iter().enumerate() {
                    grid.push(x.clone(), cells(x, &EQUIP), i)
                }
            }
            "EINS" | "PINS" | "COAT" => {
                let mut names = mapped(&EXTRA);
                names.push("状态".into());
                grid = Table::new(tag, names);
                let stale = arr(&r["stale"]).iter().any(|m| m == page);
                for (i, x) in arr(&p["extra"]).iter().enumerate() {
                    if x["cat"] != page {
                        continue;
                    }
                    let mut v = cells(x, &EXTRA);
                    v.push(
                        if s(&x["source"]).is_empty() {
                            "手工"
                        } else if stale {
                            "已失效"
                        } else {
                            "自动计算"
                        }
                        .into(),
                    );
                    grid.push(x.clone(), v, i)
                }
            }
            "factors" => {
                grid = Table::labels(tag, &["原名称", "材料", "待应用系数", "现用系数", "状态"]);
                let mut seen = HashSet::new();
                for (i, x) in arr(&r["totals"]).iter().enumerate() {
                    let k = txt(&x["factorKey"]);
                    if !seen.insert(k.clone()) {
                        continue;
                    }
                    let names: V =
                        serde_json::from_str(&k).unwrap_or(json!([x["name"], x["material"]]));
                    let current = txt(&x["factor"]);
                    let draft = &p["factorDraft"][&k];
                    grid.push(
                        json!({"factorKey":k,"factor":current}),
                        vec![
                            txt(&names[0]),
                            txt(&names[1]),
                            if draft.is_null() {
                                current.clone()
                            } else {
                                txt(draft)
                            },
                            current,
                            if draft.is_null() {
                                "已生效"
                            } else {
                                "待应用"
                            }
                            .into(),
                        ],
                        i,
                    )
                }
            }
            "archive" => {
                grid = Table::labels(
                    tag,
                    &[
                        "管号",
                        "类别",
                        "DN",
                        "等级",
                        "名称",
                        "旧底稿",
                        "旧正式",
                        "旧最终",
                        "本次分表",
                        "原行（底/正/终）",
                        "核对结果",
                    ],
                );
                if let Some(groups) = r["archive"]["trace"].as_object() {
                    for lines in groups.values() {
                        for row in arr(lines) {
                            let mut values = vec![
                                txt(&row["tag"]),
                                tc_catalog::original(s(&row["cat"])).into(),
                            ];
                            values.extend(cells(
                                row,
                                &[
                                    "dn", "grade", "name", "draft", "formal", "final", "now",
                                    "rows", "flag",
                                ],
                            ));
                            grid.push(row.clone(), values, grid.rows.len());
                        }
                    }
                }
            }
            "proof" => {
                grid = Table::labels(
                    "菜单与推定依据",
                    &[
                        "一级菜单",
                        "命令",
                        "菜单依据",
                        "窗口依据",
                        "参考位置",
                        "本版处理",
                    ],
                );
                for (group, items) in MENUS.iter() {
                    for (id, name) in items {
                        let mut v = vec![group.clone(), name.clone()];
                        v.extend(arr(&PROOF[id]).iter().map(txt));
                        grid.push(json!({"id":id}), v, grid.rows.len())
                    }
                }
            }
            "lib-report" => {
                let c = tc_catalog::coverage(&p["db"]);
                grid = Table::labels(
                    "材料库引用核对",
                    &["管道等级", "字段", "未找到的引用", "建议名称"],
                );
                for issue in arr(&c["issues"]) {
                    let hit = arr(&c["suggestions"])
                        .iter()
                        .find(|x| x["grade"] == issue[0] && x["field"] == issue[1])
                        .cloned()
                        .unwrap_or_default();
                    let mut cells = arr(issue).iter().map(txt).collect::<Vec<_>>();
                    cells.push(txt(&hit["to"]));
                    grid.push(hit, cells, grid.rows.len());
                }
                let mut counts = BTreeMap::new();
                for it in arr(&p["db"]["pipes"]) {
                    counts
                        .entry((s(&it["表名"]), s(&it["DN"])))
                        .or_insert_with(Vec::new)
                        .push(tc_mto::normalize(s(&it["壁厚"])));
                }
                for ((name, dn), opts) in counts {
                    if opts.len() > 1 {
                        grid.push(
                            V::Null,
                            vec![
                                format!("DN{dn}"),
                                "多规格".into(),
                                name.into(),
                                opts.join(" / "),
                            ],
                            grid.rows.len(),
                        );
                    }
                }
            }
            _ => {
                if let Some(sheet) = tc_exchange::schedules(p, r)
                    .into_iter()
                    .find(|sheet| sheet.name == tag)
                {
                    grid = Table::from_sheet(&sheet)
                }
            }
        }
    }
    grid.page = page.into();
    grid.measure();
    grid
}

#[derive(Default)]
pub struct Browser {
    pub table: Table,
    pub query: String,
    /// Exact selection in a pipe, gasket or fastener manager, including empty tables.
    pub table_name: String,
    /// Last conditions per page. Reset together with the browser on project change.
    pub(crate) field_queries: V,
    pub subset: String,
    pub selected: Option<usize>,
    pub shown: Vec<usize>,
    filter: String,
    epoch: u64,
    jump: Option<usize>,
    pub revision: u64,
}
impl Browser {
    pub fn display(&mut self, t: Table, revision: u64, keep: bool) {
        let keep = keep && self.table.page == t.page;
        if keep {
            self.selected = self.row().ok().and_then(|old| t.successor(old));
        } else {
            self.query.clear();
            self.table_name.clear();
            self.subset.clear();
            self.selected = None;
            self.epoch += 1;
            self.jump = None;
        }
        self.table = t;
        self.revision = revision;
        self.filter.clear();
        self.rebuild_filter(!keep);
    }
    pub fn row(&self) -> Result<&Record> {
        self.selected
            .and_then(|i| self.table.rows.get(i))
            .ok_or_else(|| "请选择一条记录".into())
    }
    pub fn subset(&mut self, mode: &str) {
        self.subset = mode.into();
        self.refilter()
    }
    pub fn refilter(&mut self) {
        self.rebuild_filter(true);
    }
    fn rebuild_filter(&mut self, select_first: bool) {
        let key = format!("{}\n{}\n{}", self.query, self.subset, self.table_name);
        if self.filter == key {
            return;
        }
        let query = self.query.trim().to_uppercase();
        self.shown = self
            .table
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let v = &r.data;
                if !self.table_name.is_empty()
                    && !s(&v["表名"]).eq_ignore_ascii_case(&self.table_name)
                {
                    return None;
                }
                let allowed = match self.subset.as_str() {
                    "diff" => !s(&v["flag"]).is_empty(),
                    "bad" => v["state"] == "异常",
                    "missing" => v["code"] == "MISSING_QTY",
                    "error" => v["level"] == "error" && v["code"] != "MISSING_QTY",
                    "review" => v["level"] == "review",
                    _ => true,
                };
                (allowed
                    && (query.is_empty()
                        || r.cells.iter().any(|x| x.to_uppercase().contains(&query))))
                .then_some(i)
            })
            .collect();
        if self.selected.is_none_or(|k| !self.shown.contains(&k)) {
            self.selected = if select_first {
                self.shown.first().copied()
            } else {
                None
            };
        }
        self.jump = self
            .selected
            .and_then(|k| self.shown.iter().position(|x| *x == k));
        self.filter = key;
    }
    pub(crate) fn filtered(&self) -> bool {
        !self.query.trim().is_empty() || !self.subset.is_empty() || !self.table_name.is_empty()
    }
    pub(crate) fn visible_rows(&self) -> impl Iterator<Item = &Record> {
        self.shown.iter().map(|&index| &self.table.rows[index])
    }
    /// Apply a filter to a one-to-one, ordered sheet without converting numeric
    /// fields to strings. Calculated auxiliary rows require their own ID join.
    pub(crate) fn filter_sheet(&self, mut sheet: Sheet) -> Result<Sheet> {
        if !self.filtered() {
            return Ok(sheet);
        }
        if sheet.rows.len() != self.table.rows.len() {
            return Err("当前表的数据已变化，请刷新后重新筛选".into());
        }
        let mut visible = self.shown.iter().copied().peekable();
        let mut index = 0;
        sheet.rows.retain(|_| {
            let keep = visible.next_if_eq(&index).is_some();
            index += 1;
            keep
        });
        Ok(sheet)
    }
    pub fn go(&mut self, pos: usize) {
        if self.shown.is_empty() {
            self.selected = None;
            return;
        }
        let pos = pos.min(self.shown.len() - 1);
        self.selected = Some(self.shown[pos]);
        self.jump = Some(pos);
    }
    pub fn step(&mut self, move_by: isize) {
        if let Some(i) = self
            .selected
            .and_then(|x| self.shown.iter().position(|v| *v == x))
        {
            self.go(i.saturating_add_signed(move_by));
        } else {
            self.go(if move_by < 0 { usize::MAX } else { 0 });
        }
    }
    pub fn show(&mut self, ui: &mut Ui, id: &str, compact: bool, classic: bool) -> bool {
        self.refilter();
        let h = if compact { 24.0 } else { 30.0 };
        let header = h + 3.;
        let data = &self.table;
        let visible = &self.shown;
        let total = data.widths.iter().sum::<f32>() + 43.;
        let mut open = false;
        let mut scroll = egui::ScrollArea::both()
            .auto_shrink([false, false])
            .id_salt(("sheet", id, self.epoch));
        if let Some(pos) = self.jump.take() {
            scroll = scroll.vertical_scroll_offset((pos.saturating_sub(3) as f32) * h);
        }
        let area = ui.available_size();
        let w = area.x.max(total);
        let full_height = (header + visible.len() as f32 * h).max(area.y);
        let blank = visible.is_empty();
        scroll.show_viewport(ui, |ui, vp| {
            let (rect, _) = ui.allocate_exact_size(vec2(w, full_height), Sense::hover());
            let start = (vp.top() / h).floor().max(0.) as usize;
            let end = (((vp.bottom() + h) / h).ceil() as usize).min(visible.len());
            let top = rect.top() + vp.min.y;
            let painter = ui.painter().clone();
            let line = if classic {
                Color32::from_rgb(157, 169, 188)
            } else {
                LINE
            };
            painter.rect_filled(rect, 0, PAPER);
            for (j, &index) in visible.iter().enumerate().take(end).skip(start) {
                let row = &data.rows[index];
                let y = rect.top() + j as f32 * h + header;
                let rr = Rect::from_min_size(pos2(rect.left(), y), vec2(w, h));
                let rc = rr.intersect(ui.clip_rect()).intersect(Rect::from_min_max(
                    pos2(rect.left(), top + header),
                    rect.max,
                ));
                if !rc.is_positive() {
                    continue;
                }
                let response = ui.interact(rc, ui.make_persistent_id((id, index)), Sense::click());
                if response.clicked() || response.double_clicked() {
                    self.selected = Some(index);
                }
                if response.double_clicked() {
                    open = true
                }
                let selected = self.selected == Some(index);
                let bg = if selected {
                    Color32::from_rgb(216, 228, 248)
                } else if response.hovered() {
                    SOFT
                } else if j % 2 == 0 {
                    PAPER
                } else {
                    Color32::from_rgb(247, 249, 252)
                };
                painter.rect_filled(rr, 0, bg);
                if selected {
                    painter.rect_filled(
                        Rect::from_min_size(pos2(rect.left() + vp.left(), y), vec2(3., h)),
                        0,
                        ACCENT,
                    );
                }
                painter.text(
                    pos2(rect.left() + 21., y + h / 2.),
                    Align2::CENTER_CENTER,
                    (j + 1).to_string(),
                    font(12.),
                    MUTED,
                );
                let mut left = rect.left() + 43.;
                let mut over = None;
                for (c, width) in data.widths.iter().enumerate() {
                    if left > ui.clip_rect().right() {
                        break;
                    }
                    if left + width >= ui.clip_rect().left() {
                        let cell = Rect::from_min_size(pos2(left, y), vec2(*width, h));
                        let text = row.cells.get(c).map(String::as_str).unwrap_or_default();
                        let head = data.headers[c].as_str();
                        let numeric = matches!(
                            head,
                            "原数量"
                                | "数量"
                                | "计入量"
                                | "系数"
                                | "DN"
                                | "单重"
                                | "待应用系数"
                                | "现用系数"
                                | "来源数"
                        );
                        let col = if text == "需处理"
                            || text == "已失效"
                            || text == "异常"
                            || (!text.is_empty() && head == "核对结果")
                        {
                            ERROR
                        } else if text == "未填数量" || text == "待应用" {
                            AMBER
                        } else if c == 0 || head == "管段编号" {
                            DEEP
                        } else {
                            INK
                        };
                        if !selected && matches!(head, "计入量" | "待应用系数") {
                            painter.rect_filled(cell, 0, WARM);
                        }
                        let align = if numeric {
                            Align2::RIGHT_CENTER
                        } else {
                            Align2::LEFT_CENTER
                        };
                        let x = if numeric {
                            left + width - 8.
                        } else {
                            left + 8.
                        };
                        let sub = painter.with_clip_rect(cell.shrink2(vec2(5., 1.)));
                        let bounds = sub.text(
                            pos2(x, y + h / 2.),
                            align,
                            text,
                            font(if compact { 12.5 } else { 13.5 }),
                            col,
                        );
                        if (bounds.width() > width - 10. || text.contains('\n'))
                            && response.hover_pos().is_some_and(|p| cell.contains(p))
                        {
                            over = Some(text)
                        }
                        painter.vline(left, y..=y + h, Stroke::new(1_f32, line));
                    }
                    left += width;
                }
                if let Some(full) = over {
                    response.on_hover_text(full);
                }
                painter.hline(
                    rect.left()..=rect.right(),
                    rr.bottom(),
                    Stroke::new(1_f32, line),
                );
            }
            painter.rect_filled(
                Rect::from_min_size(pos2(rect.left(), top), vec2(w, header)),
                0,
                Color32::from_rgb(229, 235, 245),
            );
            painter.text(
                pos2(rect.left() + 21., top + header / 2.),
                Align2::CENTER_CENTER,
                "#",
                font(12.),
                MUTED,
            );
            let mut x = rect.left() + 43.;
            for (name, width) in data.headers.iter().zip(&data.widths) {
                painter.vline(x, top..=top + header, Stroke::new(1_f32, line));
                painter.text(
                    pos2(x + 8., top + header / 2.),
                    Align2::LEFT_CENTER,
                    name,
                    font(13.),
                    DEEP,
                );
                x += width;
            }
            painter.hline(
                rect.left()..=rect.right(),
                top + header,
                Stroke::new(1_f32, line),
            );
            if blank {
                let note = if self.query.is_empty() && self.subset.is_empty() {
                    "暂无记录"
                } else {
                    "没有匹配的记录"
                };
                painter.text(
                    pos2(
                        rect.left() + vp.left() + vp.width() / 2.,
                        top + header + 60.,
                    ),
                    Align2::CENTER_CENTER,
                    note,
                    font(15.),
                    MUTED,
                );
            }
        });
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_underlying_indices_across_filter() {
        let mut b = Browser::default();
        let mut t = Table::labels("表格", &["管号"]);
        for i in 0..400 {
            t.push(
                json!({"tag":i}),
                vec![format!("{}-{i}", if i % 2 == 0 { "ABC" } else { "XYZ" })],
                i,
            )
        }
        t.measure();
        b.display(t, 0, false);
        b.query = "xyZ".into();
        b.refilter();
        assert_eq!(b.shown.len(), 200);
        b.go(usize::MAX);
        assert_eq!(b.row().unwrap().source, 399);
        b.go(0);
        assert_eq!(b.row().unwrap().source, 1);
    }
}
