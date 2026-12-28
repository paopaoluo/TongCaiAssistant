use crate::{
    catalog::{default_order, make_line, new_document},
    code,
    dbf::{
        STAGES, SUPPORT, append_dbf_rows, business_table, read_dbf, select, table_name, tracing,
    },
    normalized, positive_dn, s,
    tables::{fields, internal, map_old_row, merge_table},
};
use indexmap::IndexMap;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};
use tc_mto::{Lookup, item, parse_tag};

type Tables = HashMap<String, Vec<Value>>;

fn rows<'a>(tables: &'a Tables, name: &str) -> &'a [Value] {
    tables.get(name).map_or(&[], Vec::as_slice)
}

#[derive(Debug)]
struct Source {
    tag: String,
    cat: String,
    dn: String,
    grade: String,
    row: Value,
}

impl Source {
    fn fit_key(&self) -> (&str, &str) {
        (&self.dn, &self.grade)
    }
}

#[derive(Debug)]
struct Stage {
    title: &'static str,
    lines: Vec<Source>,
    segments: usize,
    physical: usize,
    duplicates: usize,
    invalid: Vec<String>,
    orphans: Vec<String>,
}

#[derive(Debug)]
struct Spec {
    kind: &'static str,
    name: String,
    rows: Vec<Value>,
}

/// 已按来源拆开的只读快照，不保存所选目录，也不会再次打开导入源文件。
#[derive(Debug)]
pub struct Batch {
    tables: Tables,
    by: IndexMap<&'static str, Stage>,
    order: Vec<String>,
    specs: IndexMap<String, Spec>,
    notes: Vec<String>,
    ignored: usize,
    count: usize,
}

fn layout(tables: &Tables, notes: &mut Vec<String>) -> Vec<String> {
    let initial = default_order();
    let Some(src) = rows(tables, "管段划分表").first() else {
        return initial;
    };
    let mut order = vec![String::new(); 5];
    for (k, v) in ["物料代号", "管道编号", "公称直径", "管道等级", "隔热代号"]
        .into_iter()
        .zip(&initial)
    {
        let pos = s(&src[k]).parse::<f64>().unwrap_or_default();
        if !(1.0..=5.0).contains(&pos) || pos.fract() != 0.0 || !order[pos as usize - 1].is_empty()
        {
            notes.push("管段划分表位置无效，使用默认五段顺序".into());
            return initial;
        }
        order[pos as usize - 1] = v.clone();
    }
    order
}

fn listing(stage: &str) -> bool {
    matches!(stage, "tags" | "listing")
}

fn read_stage(key: &str, title: &'static str, data: Vec<Value>, order: &[String]) -> Stage {
    let mut seen = HashSet::new();
    let mut lines = vec![];
    let mut invalid = vec![];
    let mut orphans = vec![];
    let mut current = String::new();
    let mut duplicates = 0;
    let physical = data.len();
    for row in data {
        let cat = code(s(&row["排序号"]));
        if cat == "1A" {
            if key == "final" {
                current = s(&row["名称"]).to_owned()
            }
            continue;
        }
        let raw = if key == "final" {
            &current
        } else {
            s(&row["管段编号"])
        };
        let nr = s(&row["#"]);
        let parsed = match parse_tag(raw, order) {
            Ok(v) => v,
            Err(e) => {
                invalid.push(format!(
                    "#{nr} {} {e}",
                    if raw.is_empty() { "无标题" } else { raw }
                ));
                continue;
            }
        };
        let tag = s(&parsed["tag"]);
        let kind = internal(&cat);
        if listing(key) {
            if seen.contains(tag) {
                duplicates += 1;
                continue;
            }
        } else if kind.is_none() {
            orphans.push(format!(
                "#{nr} {raw} 未知行类别 {}",
                if cat.is_empty() { "空白" } else { &cat }
            ));
            continue;
        }
        seen.insert(tag.to_owned());
        // 底稿可沿用管号的 DN 和等级。配套分组、工程明细与历史对账须用相同的有效键。
        let (dn, grade) = material_keys(&parsed, &row);
        lines.push(Source {
            tag: tag.to_owned(),
            cat: kind.unwrap_or_default().to_owned(),
            dn: dn.to_owned(),
            grade,
            row,
        });
    }
    Stage {
        title,
        lines,
        segments: seen.len(),
        physical,
        duplicates,
        invalid,
        orphans,
    }
}

fn fetch(path: &Path, notes: &mut Vec<String>) -> Vec<Value> {
    read_dbf(path).unwrap_or_else(|e| {
        notes.push(format!("{}.dbf 已跳过。{e}", table_name(path)));
        vec![]
    })
}

fn read_specs(
    files: &IndexMap<String, PathBuf>,
    tables: &Tables,
    notes: &mut Vec<String>,
) -> IndexMap<String, Spec> {
    let mut specs = IndexMap::new();
    for (kind, column, menu) in [
        ("pipes", "管子壁厚表", "管道壁厚表"),
        ("bolts", "螺栓螺母表", "螺栓螺母表"),
    ] {
        let requested = rows(tables, menu)
            .iter()
            .map(|r| s(&r["名称"]))
            .chain(rows(tables, "管件定义表").iter().map(|r| s(&r[column])));
        let mut seen = HashSet::new();
        for table in requested {
            let token = code(table);
            if table.is_empty() || table == "无" || !seen.insert(token.clone()) {
                continue;
            }
            let Some(path) = files.get(&token) else {
                continue;
            };
            let name = table_name(path);
            if business_table(name) {
                continue;
            }
            let mut data = fetch(path, notes);
            if data.is_empty()
                || !data
                    .iter()
                    .all(|r| fields(kind)[1..].iter().all(|&k| r.get(k).is_some()))
            {
                notes.push(format!("{name} 为空或列不完整，未作为口径库"));
                continue;
            }
            for r in &mut data {
                if r.get("表名").is_none() {
                    r["表名"] = name.into()
                }
            }
            specs.insert(
                token,
                Spec {
                    kind,
                    name: name.to_owned(),
                    rows: data,
                },
            );
        }
    }
    specs
}

/// 选择单个目录或同级多个文件。仅按白名单及明确的库表引用读取，绝不拼接 DBF 中的路径。
pub fn open_business(paths: &[PathBuf]) -> Result<Batch, String> {
    let selected = select(paths)?;
    let mut tables = Tables::new();
    let mut notes = vec![];
    for name in STAGES.iter().map(|(_, name)| *name).chain(SUPPORT) {
        if let Some(path) = selected.files.get(&code(name)) {
            tables.insert(name.to_owned(), fetch(path, &mut notes));
        }
    }
    let specs = read_specs(&selected.files, &tables, &mut notes);
    let order = layout(&tables, &mut notes);
    let mut by = IndexMap::new();
    for (key, title) in STAGES {
        let Some(data) = tables.remove(title) else {
            continue;
        };
        if data.is_empty() {
            continue;
        }
        let stage = read_stage(key, title, data, &order);
        if stage.segments == 0 {
            notes.push(format!(
                "{title} 没有合法管号，已跳过 {} 条",
                stage.invalid.len() + stage.orphans.len()
            ))
        } else {
            by.insert(key, stage);
        }
    }
    if by.is_empty() {
        return Err(format!(
            "没有可用的管段表、管段材料表、正式材料表或最终材料表。临时表不会参与导入。{}",
            notes[..notes.len().min(3)].join(" ")
        ));
    }
    Ok(Batch {
        tables,
        by,
        order,
        specs,
        notes,
        ignored: selected.ignored,
        count: selected.files.len() + selected.ignored,
    })
}

impl Batch {
    /// 各阶段分别计数；count 不含标题行，segments 是规范化管号去重后的数量。
    pub fn summary(&self) -> Value {
        let mut by = json!({});
        for (&k, v) in &self.by {
            by[k] = json!({"title":v.title,"segments":v.segments,"count":v.lines.len(),"duplicates":v.duplicates,
                "physical":v.physical,"invalid":v.invalid,"orphans":v.orphans});
        }
        json!({"by":by,"notes":self.notes,"ignored":self.ignored,"count":self.count,"order":self.order,
            "specCount":self.specs.len(),"gradeCount":rows(&self.tables,"管件定义表").len()})
    }

    fn base_library(&self, p: &mut Value) -> Result<(), String> {
        let grades = rows(&self.tables, "管件定义表");
        if !grades.is_empty() {
            if !grades
                .iter()
                .all(|r| fields("grades").iter().all(|&k| r.get(k).is_some()))
            {
                return Err(
                    "管件定义表结构与已验证的 20 字段不一致，请先只导入材料并选定库".into(),
                );
            }
            p["db"]["grades"] = json!([]);
            append_dbf_rows(p, "grades", grades)?;
            p["db"]["name"] = format!("原工程定义 · {} 补表", s(&p["db"]["name"])).into();
            p["db"]["incoming"] = true.into();
        }
        for kind in ["pipes", "bolts"] {
            let matching = self.specs.values().filter(|spec| spec.kind == kind);
            let replacing = matching
                .clone()
                .map(|spec| code(&spec.name))
                .collect::<HashSet<_>>();
            p["db"][kind]
                .as_array_mut()
                .ok_or("基准库缺少规格表")?
                .retain(|r| !replacing.contains(&code(s(&r["表名"]))));
            let data = matching
                .flat_map(|spec| spec.rows.iter().cloned())
                .collect::<Vec<_>>();
            append_dbf_rows(p, kind, &data)?;
        }
        for (kind, name) in [
            ("media", "物料名称表"),
            ("valves", "阀门选用表"),
            ("conditions", "压力等级表"),
        ] {
            let incoming = rows(&self.tables, name)
                .iter()
                .map(|r| map_old_row(kind, r))
                .collect::<Vec<_>>();
            if !incoming.is_empty() {
                merge_table(p, kind, &incoming)?;
            }
        }
        let tracing_data = rows(&self.tables, "伴热管径对应表");
        if !tracing_data.is_empty() {
            p["db"]["tracing"] = tracing(tracing_data)
        }
        Ok(())
    }
}

fn material_keys<'a>(line: &'a Value, row: &'a Value) -> (&'a str, String) {
    let dn = s(&row["公称直径"]);
    let grade = code(s(&row["管道等级"]));
    (
        if dn.is_empty() { s(&line["dn"]) } else { dn },
        if grade.is_empty() {
            s(&line["grade"]).to_owned()
        } else {
            grade
        },
    )
}

fn qty(raw: &str, cat: &str) -> String {
    if cat != "AGZ"
        && let Some((int, frac)) = raw.split_once('.')
        && !int.is_empty()
        && int.bytes().all(|b| b.is_ascii_digit())
        && !frac.is_empty()
        && frac.bytes().all(|b| b == b'0')
    {
        let value = int.trim_start_matches('0');
        return if value.is_empty() {
            "0".into()
        } else {
            value.to_owned()
        };
    }
    raw.to_owned()
}

fn make_items(
    line: &mut Value,
    group: &[&Source],
    index: &Lookup<'_>,
    stage: &str,
    warnings: &mut Vec<String>,
) {
    let lead = group
        .iter()
        .find(|r| r.cat == "AGZ")
        .copied()
        .unwrap_or(group[0]);
    line["start"] = s(&lead.row["起始点"]).into();
    line["end"] = s(&lead.row["终点"]).into();
    let mut parents = HashMap::new();
    for src in group.iter().filter(|r| r.cat == "FFL") {
        *parents.entry(src.fit_key()).or_insert(0usize) += 1;
    }
    let mut items = Vec::new();
    let tag = s(&line["tag"]);
    for src in group {
        let cat = src.cat.as_str();
        let row = &src.row;
        let k = src.fit_key();
        if matches!(cat, "GSK" | "BLT" | "NUT")
            && let Some(count) = parents.get(&k)
        {
            if stage != "draft" {
                if *count != 1 {
                    warnings.push(format!(
                        "{tag} 配套来源有多个候选，按法兰行重算并保留原行用于比较"
                    ))
                }
                continue;
            }
            // 底稿手填件必须保留，包括明确的零量。引擎按来源、类别和有效键暂停对应自动项。
            if !s(&row["数量"]).is_empty() {
                warnings.push(format!(
                    "{tag} 管段材料表 #{} {} DN{} {} 已填写数量，保留底稿行，暂停同组该类自动配套，请复核",
                    s(&row["#"]), src.grade, src.dn, tc_mto::category(cat)
                ));
            }
        }
        let (dn, grade) = k;
        let mut it = item(cat);
        it["sourceRow"] = row["#"].clone();
        it["sourceStage"] = stage.into();
        let raw_qty = s(&row["数量"]);
        it["qty"] = qty(raw_qty, cat).into();
        let unit = s(&row["单位"]);
        if !unit.is_empty() {
            it["unit"] = unit.into()
        } else if cat == "FFL" {
            it["unit"] = "个".into()
        }
        if !positive_dn(dn) {
            warnings.push(format!(
                "{tag} 第 {} 行 DN 非数值，需手工核实",
                s(&row["#"])
            ));
            it["dn"] = dn.into();
        } else if dn != s(&line["dn"]) {
            it["dn"] = dn.into()
        }
        if grade != s(&line["grade"]) {
            it["grade"] = grade.into()
        }
        let base = index.resolve(line, &it);
        let same = |a: &str, b: &str| normalized(a, true) == normalized(b, true);
        let name = s(&row["名称"]);
        let spec = s(&row["技术规格"]);
        let material = s(&row["材料"]);
        let remark = s(&row["备注"]);
        if !name.is_empty() && !same(name, s(&base["name"])) {
            it["name"] = name.into()
        }
        let elbow = cat == "CWT" && same(spec, s(&index.grade(grade)["弯头代号"]));
        if !spec.is_empty() && !same(spec, s(&base["spec"])) && !elbow {
            it["spec"] = spec.into()
        }
        if !material.is_empty() && material != s(&base["material"]) {
            it["material"] = material.into()
        }
        if !remark.is_empty() && !same(remark, s(&base["standard"])) {
            let key = if stage != "draft" && s(&base["standard"]).is_empty() {
                "standard"
            } else {
                "note"
            };
            it[key] = remark.into();
        }
        let pn = s(&row["PN"]);
        if !pn.is_empty() && code(pn) != code(s(&base["pn"])) {
            it["pn"] = pn.into()
        }
        if !s(&row["单重"]).is_empty() {
            it["weight"] = row["单重"].clone()
        }
        it["originalName"] = name.into();
        it["originalSpec"] = spec.into();
        it["originalQty"] = raw_qty.into();
        items.push(it);
    }
    line["items"] = Value::Array(items);
}

fn mapped(src: &Value, fields: &[(&str, &str)]) -> Value {
    let mut out = json!({});
    for &(to, from) in fields {
        out[to] = s(&src[from]).into()
    }
    out
}

// 仅向取数阶段实际建成的管段挂接工况。关联表和材料表共用工程段序及管号规范化规则。
struct LineLinks<'a> {
    order: &'a [String],
    by_tag: IndexMap<&'a str, &'a str>,
}

impl<'a> LineLinks<'a> {
    fn find(
        &self,
        row: &Value,
        table: &str,
        column: &str,
        warnings: &mut Vec<String>,
    ) -> Option<(&'a str, &'a str)> {
        let raw = s(&row[column]);
        let reason = match parse_tag(raw, self.order) {
            Ok(parsed) => {
                if let Some((&tag, &id)) = self.by_tag.get_key_value(s(&parsed["tag"])) {
                    return Some((tag, id));
                }
                "所选阶段未找到该管段".to_owned()
            }
            Err(reason) => reason,
        };
        warnings.push(format!(
            "{table} #{} {column}“{raw}”未关联，{reason}",
            s(&row["#"])
        ));
        None
    }
}

fn attach_conditions(p: &mut Value, t: &Tables, links: &LineLinks<'_>, warnings: &mut Vec<String>) {
    let mut equipment = vec![];
    for eq in rows(t, "设备保温条件") {
        if matches!(s(&eq["设备位号"]), "" | "设备位号") {
            continue;
        }
        let mut record = mapped(
            eq,
            &[
                ("设备位号", "设备位号"),
                ("设备名称", "设备名称"),
                ("直径", "直径MM"),
                ("直筒高度", "直筒高度MM"),
                ("椭圆封头", "BWFTGS"),
                ("平封头", "BWPGGS"),
                ("台数", "设备台数"),
                ("保温代号", "保温代号"),
                ("保温厚度", "保温厚度MM"),
                ("介质温度", "介质温度"),
            ],
        );
        record["封头保温面积"] = "".into();
        equipment.push(record);
    }
    p["equipment"] = Value::Array(equipment);
    if let Some(row) = rows(t, "保温厚度表").first() {
        p["thermal"] = mapped(
            row,
            &[
                ("hname", "BWCLMC"),
                ("cname", "BLCLMC"),
                ("h1", "DN1"),
                ("h2", "DN2"),
                ("c1", "DNC1"),
                ("c2", "DNC2"),
                ("ehot", "SBBWCLMC"),
                ("ecold", "SBBLCLMC"),
                ("ecover", "SBBHCMC"),
                ("pcover", "GDBHCMC"),
                ("pcoat", "GDBHCHD"),
                ("ecoat", "SBBHCHD"),
                ("ht1", "保温厚度1"),
                ("ct1", "保冷厚度1"),
                ("ht2", "保温厚度2"),
                ("ct2", "保冷厚度2"),
                ("ht3", "保温厚度3"),
                ("ct3", "保冷厚度3"),
            ],
        );
    }
    if let Some(c) = rows(t, "管道防腐表").first() {
        let applied = rows(t, "管道防腐面积表")
            .iter()
            .filter_map(|v| {
                links
                    .find(v, "管道防腐面积表", "管道代号", warnings)
                    .map(|(_, id)| id)
            })
            .collect::<HashSet<_>>();
        let lines = links
            .by_tag
            .values()
            .copied()
            .filter(|id| applied.contains(id))
            .collect::<Vec<_>>();
        p["paint"] = json!({"primer":s(&c["FXDQMC"]),"finish":s(&c["面漆名称"]),"primerRate":s(&c["底漆单耗"]),"finishRate":s(&c["面漆单耗"]),
            "rateUnit":"g","primerLayers":s(&c["底漆层数"]),"finishLayers":s(&c["面漆层数"]),"allPaint":false,"lines":lines,"skipInsulatedFinish":true});
    }
}

fn stage_record(source: &Source) -> Value {
    let r = &source.row;
    let mut record = json!({"tag":source.tag,"cat":source.cat,"row":r["#"],"qty":s(&r["数量"]),"unit":s(&r["单位"]),
        "grade":source.grade,"dn":source.dn,"name":s(&r["名称"]),"spec":s(&r["技术规格"]),
        "material":s(&r["材料"]),"remark":s(&r["备注"])});
    for (key, raw, effective) in [
        ("rawGrade", s(&r["管道等级"]), &source.grade),
        ("rawDn", s(&r["公称直径"]), &source.dn),
    ] {
        if raw != effective {
            record[key] = raw.into();
        }
    }
    record
}

fn old_totals(t: &Tables) -> Vec<Value> {
    rows(t,"总材料表").iter().filter_map(|r|{
        let cat=internal(s(&r["排序号"]))?;
        Some(json!({"row":r["#"],"cat":cat,"name":s(&r["名称"]),"spec":s(&r["技术规格"]),
            "material":s(&r["材料"]),"unit":s(&r["单位"]),"remark":s(&r["备注"]),"qty":s(&r["数量"])}))
    }).collect()
}

fn attach_features(
    p: &mut Value,
    t: &Tables,
    links: &LineLinks<'_>,
    conditions: bool,
    warnings: &mut Vec<String>,
) -> Result<Vec<Value>, String> {
    let mut features = vec![];
    let mut overrides = json!({});
    let mut original_rows = HashMap::new();
    for r in rows(t, "管道特性表") {
        let Some((tag, id)) = links.find(r, "管道特性表", "管段号", warnings) else {
            continue;
        };
        let mut fields = map_old_row("conditions", r);
        features.push(json!({"tag":tag,"row":r["#"],"start":s(&r["起点"]),"end":s(&r["终点"]),"grade":s(&fields["压力管道代号"]),"note":s(&r["备注"]),"tail":s(&r["流程尾号"])}));
        if !conditions {
            continue;
        }
        // 物料和等级以所选管段为准。旧工况别名、缺列与明确空白沿用单表映射规则。
        let columns = fields.as_object_mut().expect("旧工况映射返回对象");
        columns.remove("物料代号");
        columns.remove("管道等级");
        for k in [
            "焊缝检测",
            "泄漏试验",
            "内外防护",
            "流程尾号",
            "隔热材料",
            "隔热厚度",
        ] {
            if let Some(v) = r.get(k) {
                columns.insert(k.into(), v.clone());
            }
        }
        if columns.is_empty() {
            continue;
        }
        let nr = s(&r["#"]);
        if let Some(first) = original_rows.get(id) {
            if overrides[id] != fields {
                return Err(format!(
                    "管道特性表 #{first} 与 #{nr} 关联到同一管段 {tag}，工况不同。请核对原表或取消同步工况后仅作对照"
                ));
            }
        } else {
            original_rows.insert(id, nr);
            overrides[id] = fields;
        }
    }
    if overrides != json!({}) {
        p["features"] = overrides
    }
    Ok(features)
}

impl Batch {
    /// 仅从所选阶段建立工程。材料三阶段取并集作对照，台账导入只对照所选管号。
    pub fn import(
        &self,
        stage: &str,
        db: &Value,
        name: &str,
        use_tables: bool,
        policy: &str,
        conditions: bool,
    ) -> Result<Value, String> {
        let src = self.by.get(stage).ok_or("所选阶段不可用")?;
        if src.segments > 30_000 {
            return Err("超过单工程 30,000 段上限".into());
        }
        let mut p = new_document(name, db.clone(), policy)?;
        p["order"] = json!(self.order);
        let mut warnings = self.notes.clone();
        warnings.extend_from_slice(&src.invalid);
        warnings.extend_from_slice(&src.orphans);
        if use_tables {
            self.base_library(&mut p)?
        }
        let mut groups: IndexMap<&str, Vec<&Source>> = IndexMap::new();
        for row in &src.lines {
            groups.entry(&row.tag).or_default().push(row)
        }
        let index = Lookup::new(&p)?;
        let mut lines = Vec::with_capacity(groups.len());
        for (&tag, group) in &groups {
            let mut line = make_line(tag, &self.order, listing(stage))?;
            if !listing(stage) {
                make_items(&mut line, group, &index, stage, &mut warnings)
            }
            lines.push(line);
        }
        let links = LineLinks {
            order: &self.order,
            by_tag: lines.iter().map(|l| (s(&l["tag"]), s(&l["id"]))).collect(),
        };
        if conditions {
            attach_conditions(&mut p, &self.tables, &links, &mut warnings)
        }
        let features = attach_features(&mut p, &self.tables, &links, conditions, &mut warnings)?;
        p["lines"] = Value::Array(lines);
        let mut stages = json!({});
        for key in ["draft", "formal", "final"] {
            if let Some(source) = self.by.get(key) {
                let matches = source
                    .lines
                    .iter()
                    .filter(|row| !listing(stage) || groups.contains_key(row.tag.as_str()));
                stages[key] = Value::Array(matches.map(stage_record).collect());
            }
        }
        let mut profiles = json!({});
        for (&k, v) in &self.by {
            profiles[k] = json!({"title":v.title,"segments":v.segments,"count":v.lines.len()});
        }
        let mut legacy = json!({"version":1,"stage":stage,"title":src.title,"oldTotal":old_totals(&self.tables),
            "warnings":warnings,"duplicates":src.duplicates,"usedTables":use_tables,"inputCount":src.lines.len(),
            "applyConditions":conditions,"ignored":self.ignored,"profiles":profiles});
        legacy["stages"] = stages;
        legacy["features"] = Value::Array(features);
        p["legacy"] = legacy;
        let text = tc_mto::project_text(&p)?;
        if text.len() > 24_500_000 && text.encode_utf16().count() > 24_500_000 {
            return Err("含对照记录的工程超过容量，请选择单阶段文件或分项目导入".into());
        }
        drop(text);
        tc_mto::validate(&p)?;
        Ok(p)
    }
}
