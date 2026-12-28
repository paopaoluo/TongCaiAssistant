//! Non-executing table import. Selection and validation are shared by XLS and XLSX.
mod xls;
mod xlsx;

use crate::value::column_name;
use encoding_rs::{GB18030, UTF_16BE, UTF_16LE};
use serde_json::{Map, Value};
use std::{collections::HashSet, fs::File, io::Read, path::Path};

type Rows = Vec<Vec<String>>;
const MAX_CELLS: usize = 2_000_000;
const MAX_COLS: usize = 301;
const MAX_CHARS: usize = 8192;
const MAX_TEXT: usize = 64 * 1024 * 1024;

#[derive(Default)]
struct Table {
    rows: Rows,
    // Defer cell issues while searching for a matching header. An unrelated
    // worksheet with formulas must not prevent a literal target sheet import.
    issue: Option<String>,
}

impl Table {
    fn issue(&mut self, name: &str, row: usize, col: usize, msg: &str) {
        self.issue
            .get_or_insert_with(|| format!("工作表“{name}” {}{row} {msg}", column_name(col)));
    }

    fn finish(self) -> Result<Rows, String> {
        if let Some(err) = self.issue {
            Err(err)
        } else {
            Ok(self.rows)
        }
    }
}

/// Accept UTF-8 (with or without a BOM), BOM-tagged UTF-16 and GB18030/GBK.
pub fn decode(bytes: &[u8]) -> String {
    match bytes {
        [0xff, 0xfe, rest @ ..] => UTF_16LE.decode_without_bom_handling(rest).0.into_owned(),
        [0xfe, 0xff, rest @ ..] => UTF_16BE.decode_without_bom_handling(rest).0.into_owned(),
        _ => std::str::from_utf8(bytes)
            .map(|s| s.strip_prefix('\u{feff}').unwrap_or(s).to_owned())
            .unwrap_or_else(|_| GB18030.decode_without_bom_handling(bytes).0.into_owned()),
    }
}

fn read_file(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|e| format!("无法打开表格文件，{e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("无法读取文件属性，{e}"))?;
    if !meta.is_file() {
        return Err("请选择普通表格文件".into());
    }
    let too_large = "工作簿文件过大，请拆分后导入";
    if meta.len() > limit {
        return Err(too_large.into());
    }
    let mut data = Vec::with_capacity(meta.len() as usize);
    file.take(limit + 1)
        .read_to_end(&mut data)
        .map_err(|e| format!("无法读取表格文件，{e}"))?;
    if data.len() as u64 > limit {
        return Err(too_large.into());
    }
    Ok(data)
}

fn parse_csv(input: &str) -> Result<Rows, String> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut closed = false;
    let mut count = 0;
    let mut chars = input.chars().peekable();
    loop {
        let c = chars.next();
        if quoted {
            match c {
                None => return Err("CSV 引号未闭合".into()),
                Some('"') if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                Some('"') => {
                    quoted = false;
                    closed = true;
                }
                Some(c) => field.push(c),
            }
            continue;
        }
        match c {
            Some('"') if field.is_empty() && !closed => quoted = true,
            Some('"') => return Err(format!("CSV 第 {} 行引号位置无效", rows.len() + 1)),
            Some(',' | '\n' | '\r') | None => {
                count += 1;
                if count > MAX_CELLS || row.len() >= MAX_COLS {
                    return Err("CSV 行列过多，请拆分后导入".into());
                }
                if field.encode_utf16().count() > MAX_CHARS {
                    return Err(format!("CSV 第 {} 行字段超过 8192 字符", rows.len() + 1));
                }
                let v = field.trim();
                let invalid = if v.starts_with('=') {
                    Some("包含公式，请粘贴为值后导入")
                } else if matches!(
                    v,
                    "#NULL!"
                        | "#DIV/0!"
                        | "#VALUE!"
                        | "#REF!"
                        | "#NAME?"
                        | "#NUM!"
                        | "#N/A"
                        | "#SPILL!"
                        | "#CALC!"
                ) {
                    Some("包含错误值，请更正后导入")
                } else {
                    None
                };
                if let Some(problem) = invalid {
                    return Err(format!(
                        "CSV {}{} {problem}",
                        column_name(row.len()),
                        rows.len() + 1
                    ));
                }
                row.push(std::mem::take(&mut field));
                closed = false;
                if c != Some(',') {
                    if row.iter().any(|s| !s.trim().is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                    if c == Some('\r') && chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    if c.is_none() {
                        break;
                    }
                }
            }
            Some(c) if closed && !c.is_whitespace() => {
                return Err(format!("CSV 第 {} 行引号后有无效字符", rows.len() + 1));
            }
            Some(c) => field.push(c),
        }
    }
    Ok(rows)
}

const EQUIPMENT_TITLES: [&str; 3] = ["设备保温条件", "设备保温表", "设备隔热条件"];
const EQUIPMENT_KEYS: [&str; 15] = [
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
fn equipment_key(header: &str) -> Option<usize> {
    let label = header
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '(' | ')' | '（' | '）'))
        .collect::<String>()
        .to_ascii_uppercase()
        .replace("MM", "")
        .replace("℃", "")
        .replace("°C", "");
    let name = match label.as_str() {
        "保温封头个数" | "椭圆封头个数" => "椭圆封头",
        "保温平盖个数" | "平封头个数" => "平封头",
        "设备台数" => "台数",
        "封头面积M²/台" | "封头面积M2/台" => "封头保温面积",
        "核定总面积M²" | "核定总面积M2" => "核定面积",
        "核定总体积M³" | "核定总体积M3" => "核定体积",
        "核定保护面积M²" | "核定保护面积M2" => "保护面积",
        "隔热层数" => "层数",
        name => name,
    };
    EQUIPMENT_KEYS.iter().position(|&k| k == name)
}

fn equipment_header(row: &[String]) -> bool {
    // A general equipment list also starts with a tag and a name. Match all
    // ten insulation fields before treating it as a candidate.
    if row.len() < 10 || !row.iter().any(|s| s.contains('径')) {
        return false;
    }
    let mut found = [false; 10];
    for key in row
        .iter()
        .filter_map(|s| equipment_key(s))
        .filter(|i| *i < 10)
    {
        found[key] = true;
    }
    found.iter().all(|v| *v)
}

// V2 imported tables can be titled differently from their exported counterparts.
// Require a type-specific pair of labels, never a match on a generic "DN" alone.
fn matches_header(row: &[String], preferred: &[&str]) -> bool {
    let has = |key: &str| row.iter().any(|h| h.trim() == key);
    let first = row.first().map(|h| h.trim()).unwrap_or_default();
    preferred.iter().any(|&name| match name {
        name if EQUIPMENT_TITLES.contains(&name) || name == "equipment" => equipment_header(row),
        "管件定义" | "管件定义表" | "编辑管件定义表" | "grades" => {
            first == "管道等级" && (has("管子名称") || has("弯头名称"))
        }
        "管子壁厚" | "管子壁厚表" | "管子壁厚管理器" | "pipes" => {
            has("DN") && has("壁厚")
        }
        "紧固件" | "紧固件表" | "螺栓螺母表" | "螺栓螺母管理器" | "bolts" => {
            has("DN") && (has("螺栓名称") || has("螺栓规格"))
        }
        "垫片厚度" | "垫片厚度表" | "垫片厚度管理器" | "gaskets" => {
            has("DN") && has("厚度")
        }
        "物料名称" | "物料名称表" | "编辑物料名称表" | "media" => {
            first == "物料代号" && has("介质名称") && !has("管道等级")
        }
        "阀门选用" | "阀门选用表" | "编辑阀门选用表" | "valves" => {
            first == "物料代号" && has("管道等级") && has("阀门名称")
        }
        "压力等级" | "压力等级表" | "conditions" => {
            first == "物料代号" && has("管道等级") && has("设计压力")
        }
        "管道绝热表"
        | "设备绝热表"
        | "管道隔热材料表"
        | "设备隔热材料表"
        | "管道防腐表"
        | "PINS"
        | "EINS"
        | "COAT" => matches!(first, "管号或位号" | "tag") && (has("名称") || has("name")),
        "总材料表" | "编辑总材料表" => has("名称") && has("计入量") && has("系数"),
        "管段材料表" | "编辑分材料表" => has("管段编号") && has("名称") && has("数量"),
        "管道特性表" => has("管段编号") && has("管道规格") && has("介质名称"),
        _ => false,
    })
}

fn select_sheet(
    names: &[String],
    preferred: &[&str],
    mut read: impl FnMut(usize) -> Result<Table, String>,
) -> Result<Rows, String> {
    if names.is_empty() {
        return Err("工作簿中没有数据表".into());
    }
    let target = preferred.first().copied().unwrap_or("目标表");
    let ambiguous =
        || format!("有多张工作表可能符合，请只保留目标工作表，或将目标表命名为“{target}”");
    let mut named = names
        .iter()
        .enumerate()
        .filter(|(_, n)| preferred.contains(&n.as_str()));
    if let Some((i, _)) = named.next() {
        if named.next().is_some() {
            return Err(ambiguous());
        }
        return read(i)?.finish();
    }
    if names.len() == 1 {
        return read(0)?.finish();
    }
    if preferred.is_empty() {
        return Err(ambiguous());
    }
    let mut chosen = None;
    for i in 0..names.len() {
        let sheet = read(i)?;
        if !sheet.rows.iter().any(|row| matches_header(row, preferred)) {
            continue;
        }
        if chosen.replace(sheet).is_some() {
            return Err(ambiguous());
        }
    }
    chosen
        .ok_or_else(|| format!("未找到与“{target}”表头匹配的工作表"))?
        .finish()
}

fn check_headers(rows: &Rows, preferred: &[&str]) -> Result<(), String> {
    let header = rows
        .iter()
        .find(|row| matches_header(row, preferred))
        .or_else(|| {
            rows.iter()
                .find(|row| row.iter().filter(|s| !s.trim().is_empty()).take(2).count() == 2)
        });
    if let Some(row) = header {
        let mut seen = HashSet::new();
        for label in row.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            if !seen.insert(label) {
                return Err(format!("表头重复：{label}。请保留一列后再导入"));
            }
        }
    }
    Ok(())
}

/// Return raw rows, including title/header rows. For a multi-sheet workbook,
/// prefer an exact sheet name and otherwise require one recognizable header.
pub fn read_rows(path: &Path, preferred: &[&str]) -> Result<Rows, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let rows = match ext.as_str() {
        "csv" => parse_csv(&decode(&read_file(path, 20_000_000)?))?,
        "xlsx" => xlsx::read(&read_file(path, 20_000_000)?, preferred)?,
        "xls" => xls::read(&read_file(path, 32_000_000)?, preferred)?,
        _ => return Err("请选择 XLS、XLSX 或 CSV 表格".into()),
    };
    check_headers(&rows, preferred)?;
    Ok(rows)
}

/// Read the ten original equipment fields and any of the five V2 supplemental fields.
pub fn read_equipment(path: &Path) -> Result<Vec<Value>, String> {
    let rows = read_rows(path, &EQUIPMENT_TITLES)?;
    let start = rows.iter().position(|row| equipment_header(row)).ok_or(
        "设备保温表应有位号、名称、直径、直筒高度、封头数、平盖数、台数、保温代号、厚度和温度",
    )?;
    let mut indices = [None; EQUIPMENT_KEYS.len()];
    for (i, label) in rows[start].iter().enumerate() {
        if let Some(key) = equipment_key(label)
            && indices[key].replace(i).is_some()
        {
            return Err(format!("同一字段出现多个表头：{}", EQUIPMENT_KEYS[key]));
        }
    }
    if let Some(missing) = indices[..10].iter().position(Option::is_none) {
        return Err(format!(
            "设备保温表表头不全，缺少{}",
            EQUIPMENT_KEYS[missing]
        ));
    }
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for (i, row) in rows.iter().enumerate().skip(start + 1) {
        if !row.iter().any(|s| !s.trim().is_empty()) {
            continue;
        }
        if equipment_header(row) {
            let before = rows[start].iter().map(|x| equipment_key(x));
            if !before.eq(row.iter().map(|x| equipment_key(x))) {
                return Err(format!(
                    "设备表第 {} 行表头顺序发生变化，未导入。请统一列位。",
                    i + 1
                ));
            }
            continue;
        }
        if row
            .iter()
            .skip(rows[start].len())
            .any(|v| !v.trim().is_empty())
        {
            return Err(format!("设备记录第 {} 行超出表头列数，请核对列位", i + 1));
        }
        let mut record = Map::new();
        for (key, index) in EQUIPMENT_KEYS.iter().zip(indices) {
            if let Some(col) = index {
                let field = row.get(col).map(|s| s.trim()).unwrap_or_default();
                record.insert((*key).into(), field.into());
            }
        }
        let tag = record["设备位号"].as_str().unwrap_or_default();
        if tag.is_empty() {
            return Err(format!("设备记录第 {} 行缺少位号，未导入", i + 1));
        }
        if !seen.insert(tag.to_uppercase()) {
            return Err(format!("设备位号重复：{tag}，请核实台数和已有记录"));
        }
        result.push(Value::Object(record));
    }
    if result.is_empty() {
        return Err("没有设备记录".into());
    }
    Ok(result)
}
