//! The five legacy CAD tables have different columns and pagination from XLSX.
use crate::drawing::{self, Layout};
use crate::report::{auxiliary, fields, ordered_details, stale, visible_totals};
use crate::value::{length, list, numeric, str_val, text, truthy, weight};
use crate::{Sheet, schedules};
use encoding_rs::GBK;
use serde_json::Value;

pub use crate::drawing::dxf_tags;

const MATERIAL_HEADER: [&str; 9] = [
    "序号",
    "名称",
    "技术规格",
    "材料",
    "数量",
    "单位",
    "单重",
    "总重",
    "备注",
];
const FEATURE_HEADER: [&str; 24] = [
    "序号",
    "管段号",
    "管道规格",
    "管道等级",
    "压力管道级别",
    "介质名称",
    "介质状态",
    "起点",
    "终点",
    "工作表压",
    "工作温度",
    "设计表压",
    "设计温度",
    "绝热代号",
    "绝热材料",
    "厚度",
    "内外防护",
    "试压介质",
    "试验压力",
    "焊缝检测",
    "泄漏试验",
    "清洗介质",
    "流程尾号",
    "备注",
];
const FEATURE_KEYS: [&str; 23] = [
    "tag",
    "管道规格",
    "grade",
    "压力管道代号",
    "介质名称",
    "介质状态",
    "start",
    "end",
    "工作压力",
    "工作温度",
    "设计压力",
    "设计温度",
    "ins",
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
const PIPE_HEADER: [&str; 12] = [
    "序号",
    "管道代号",
    "管道规格",
    "管道长度",
    "介质温度",
    "绝热代号",
    "绝热材料",
    "层数",
    "厚度",
    "表面积",
    "体积",
    "备注",
];
const EQUIPMENT_HEADER: [&str; 13] = [
    "序号",
    "设备位号",
    "设备名称",
    "设备规格",
    "台数",
    "介质温度",
    "绝热代号",
    "绝热材料",
    "层数",
    "厚度",
    "表面积",
    "体积",
    "备注",
];

fn head(no: Value, label: Value) -> Vec<Value> {
    let mut row = vec![no, label];
    row.resize(MATERIAL_HEADER.len(), "".into());
    row
}

fn material(x: &Value, total: bool) -> Vec<Value> {
    let quantity = &x[if total { "adjusted" } else { "qty" }];
    let material = truthy(&x["material"]);
    let unit = if truthy(&x["weight"]) {
        length(&x["weight"]).map(numeric)
    } else {
        None
    };
    let sum = unit
        .as_ref()
        .map(|w| weight(quantity, w, 4))
        .unwrap_or_else(|| "".into());
    let remark = ["standard", "note", "strength"]
        .into_iter()
        .filter(|key| (*key != "strength" || material) && truthy(&x[*key]))
        .map(|key| text(&x[key]))
        .collect::<Vec<_>>()
        .join(" ");
    vec![
        "".into(),
        x["name"].clone(),
        x["spec"].clone(),
        x[if material { "material" } else { "strength" }].clone(),
        quantity.clone(),
        x["unit"].clone(),
        unit.unwrap_or_else(|| "".into()),
        sum,
        remark.into(),
    ]
}

fn total_rows(p: &Value, r: &Value) -> Vec<Vec<Value>> {
    let groups: [(&str, &str, &[&str]); 7] = [
        ("一", "管子", &["AGZ"]),
        ("二", "阀门", &["BFM"]),
        ("三", "管件", &["CWT", "DGJ", "EQT"]),
        ("四", "法兰", &["FFL"]),
        ("五", "法兰紧固件", &["GSK", "BLT", "NUT"]),
        ("六", "保温材料", &["EINS", "PINS"]),
        ("七", "防腐材料", &["COAT"]),
    ];
    let mut rows = Vec::new();
    for (index, title, kinds) in groups {
        let items: Vec<_> = visible_totals(p, r)
            .filter(|x| kinds.contains(&str_val(&x["cat"])))
            .collect();
        if items.is_empty() {
            continue;
        }
        rows.push(head(index.into(), title.into()));
        if index == "六" {
            for (n, label, cat, cold) in [
                ("1", "设备保温材料", "EINS", false),
                ("2", "管道保温材料", "PINS", false),
                ("3", "管道保冷材料", "PINS", true),
            ] {
                let mut subset = items
                    .iter()
                    .filter(|x| x["cat"] == cat && (cat == "EINS" || truthy(&x["cold"]) == cold))
                    .peekable();
                if subset.peek().is_some() {
                    rows.push(head(n.into(), label.into()));
                    rows.extend(subset.map(|x| material(x, true)));
                }
            }
        } else {
            rows.extend(items.into_iter().map(|x| material(x, true)));
        }
    }
    rows
}

fn part_rows(p: &Value, r: &Value) -> Vec<Vec<Value>> {
    let mut rows = Vec::new();
    let mut previous = None;
    let mut sequence = 0_usize;
    for (line, x) in ordered_details(p, r) {
        let id = &line["id"];
        if previous != Some(id) {
            sequence += 1;
            previous = Some(id);
            rows.push(head(sequence.into(), line["tag"].clone()));
        }
        rows.push(material(x, false));
    }
    rows
}

fn numbered(source: &[Value], keys: &[&str]) -> Vec<Vec<Value>> {
    source
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let mut row = vec![(i + 1).into()];
            row.extend(fields(x, keys));
            row
        })
        .collect()
}

fn exchange(p: &Value, r: &Value, key: &str) -> Result<(Sheet, Layout), String> {
    let (name, header, rows, layout): (&str, &[&str], _, _) = match key {
        "ZCL" => (
            "总材料明细表",
            &MATERIAL_HEADER,
            total_rows(p, r),
            Layout::Double,
        ),
        "FCL" => (
            "管段材料明细表",
            &MATERIAL_HEADER,
            part_rows(p, r),
            Layout::Double,
        ),
        "GDTXB" => (
            "管道特性表",
            &FEATURE_HEADER,
            numbered(list(&r["features"]), &FEATURE_KEYS),
            Layout::Features,
        ),
        "GDGRCL" | "SBGRCL" => {
            let cat = if key == "GDGRCL" { "PINS" } else { "EINS" };
            if stale(r, cat) {
                return Err("绝热数据已变化，请先刷新原附表再出图".into());
            }
            let source = list(&p["auxAudit"][cat]);
            if cat == "PINS" {
                let rows = numbered(
                    source,
                    &[
                        "tag",
                        "spec",
                        "length",
                        "temp",
                        "ins",
                        "name",
                        "layers",
                        "thickness",
                        "area",
                        "volume",
                        "note",
                    ],
                );
                ("管道绝热材料一览表", &PIPE_HEADER, rows, Layout::Insulation)
            } else {
                let rows = numbered(
                    source,
                    &[
                        "tag",
                        "description",
                        "spec",
                        "count",
                        "temp",
                        "ins",
                        "name",
                        "layers",
                        "thickness",
                        "area",
                        "volume",
                        "note",
                    ],
                );
                (
                    "设备绝热材料一览表",
                    &EQUIPMENT_HEADER,
                    rows,
                    Layout::Insulation,
                )
            }
        }
        _ => return Err("请选择总表、分表、特性表或两张绝热表".into()),
    };
    Ok((
        Sheet::new(name, header.iter().map(|h| (*h).into()).collect(), rows),
        layout,
    ))
}

pub(crate) fn encode_field(out: &mut String, value: &Value, delimiter: char) {
    let s = text(value);
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            'Φ' | 'φ' | 'Ø' => out.push_str("%%C"),
            '°' => out.push_str("%%D"),
            '×' => out.push('X'),
            '²' => out.push('2'),
            '³' => out.push('3'),
            ';' if delimiter == ';' => out.push('；'),
            '!' if delimiter == ';' => out.push('！'),
            ',' if delimiter == ',' => out.push('，'),
            '\r' if delimiter == ',' && chars.peek() == Some(&'\n') => {
                chars.next();
                out.push(' ');
            }
            '\r' | '\n' | '\t' | '\0' => out.push(' '),
            _ => out.push(c),
        }
    }
}

/// GBK, fixed-width semicolon records, no BOM or header. Reject unencodable
/// characters instead of silently changing a material name to a replacement.
pub fn legacy_text(p: &Value, r: &Value, key: &str) -> Result<Vec<u8>, String> {
    let (mut sheet, _) = exchange(p, r, key)?;
    // Only the old text protocol expects the insulation code in its own
    // column. Keep full identifiers on drawings so they can be read back.
    if key == "GDGRCL" {
        let position = list(&p["order"])
            .iter()
            .position(|k| k == "ins")
            .unwrap_or(4);
        for row in &mut sheet.rows {
            let mut parts: Vec<_> = str_val(&row[1]).split('-').collect();
            if parts.len() == 5 && parts.get(position) == Some(&str_val(&row[5])) {
                parts.remove(position);
                row[1] = parts.join("-").into();
            }
        }
    }
    if !sheet.rows.is_empty() && matches!(key, "GDGRCL" | "SBGRCL") {
        let cat = if key == "GDGRCL" { "PINS" } else { "EINS" };
        let omitted = list(&r["usable"])
            .iter()
            .filter(|x| x["cat"] == cat && !truthy(&x["source"]))
            .count();
        if omitted > 0 {
            return Err(format!(
                "此固定格式无法表达 {omitted} 条手工补量，已停止导出。请选择 DXF 或 XLSX 保留全部材料。"
            ));
        }
    }
    let mut out = String::new();
    for row in sheet.rows {
        if row.len() != sheet.header.len() {
            return Err("旧 CAD 列位不匹配，请核实表格类型".into());
        }
        for (i, v) in row.iter().enumerate() {
            if i > 0 {
                out.push(';');
            }
            encode_field(&mut out, v, ';');
        }
        out.push_str("\r\n");
    }
    let (bytes, _, errors) = GBK.encode(&out);
    if errors {
        return Err("旧 CAD 文本含 GBK 无法表示的字符，请核对或改用 DXF".into());
    }
    Ok(bytes.into_owned())
}

/// Build a cover and drawing index from the caller's ordered selection. Each
/// count is a record count, never an inferred number of pages or drawing ID.
pub fn directory_dxf(p: &Value, contents: &[(String, usize)]) -> Result<Vec<u8>, String> {
    let mut directory = Sheet::new(
        "图纸目录",
        ["序号", "图纸标题", "条目数"].map(String::from).into(),
        contents
            .iter()
            .enumerate()
            .map(|(i, (name, count))| vec![(i + 1).into(), name.as_str().into(), (*count).into()])
            .collect(),
    );
    directory.subtitle = "条目数按所选表格统计。出图前请核对图纸范围和版次。".into();
    drawing::render(p, &directory, Layout::Directory)
}

/// Generate a standalone UTF-8 DXF for the Chinese sheet title. A manually
/// entered insulation schedule can still be drawn without a calculation audit.
pub fn dxf(p: &Value, r: &Value, name: &str) -> Result<Vec<u8>, String> {
    let (sheet, layout) = match name {
        "总材料表" | "总材料明细表" => exchange(p, r, "ZCL")?,
        "管段材料表" | "管段材料明细表" => exchange(p, r, "FCL")?,
        "管道特性表" => exchange(p, r, "GDTXB")?,
        "管道绝热表" | "管道绝热材料一览表" | "设备绝热表" | "设备绝热材料一览表" =>
        {
            let (key, cat) = if name.starts_with("管道") {
                ("GDGRCL", "PINS")
            } else {
                ("SBGRCL", "EINS")
            };
            let mut table = exchange(p, r, key)?;
            if table.0.rows.is_empty() {
                (auxiliary(r, cat), Layout::General)
            } else {
                // Keep the calculated geometry intact. A manual quantity is not a length, area or volume by implication.
                let (spec, name, note) = if cat == "PINS" {
                    (2, 6, 11)
                } else {
                    (3, 7, 12)
                };
                for x in list(&r["usable"])
                    .iter()
                    .filter(|x| x["cat"] == cat && !truthy(&x["source"]))
                {
                    let mut row = vec![Value::from(""); table.0.header.len()];
                    row[0] = (table.0.rows.len() + 1).into();
                    row[1] = x["tag"].clone();
                    row[spec] = x["spec"].clone();
                    row[name] = x["name"].clone();
                    row[note] = format!(
                        "手工补量 {} {}  {} {} {}",
                        text(&x["qty"]),
                        text(&x["unit"]),
                        text(&x["material"]),
                        text(&x["standard"]),
                        text(&x["note"])
                    )
                    .trim()
                    .into();
                    table.0.rows.push(row);
                }
                table
            }
        }
        "管道防腐表" => (auxiliary(r, "COAT"), Layout::General),
        _ => {
            let sheet = schedules(p, r)
                .into_iter()
                .find(|s| s.name == name)
                .ok_or("未知的成果表")?;
            (sheet, Layout::General)
        }
    };
    drawing::render(p, &sheet, layout)
}
