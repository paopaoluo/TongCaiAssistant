//! Equipment drawing schedules are independent of the equipment insulation input.
use crate::cad::encode_field;
use crate::drawing::{self, Layout};
use crate::value::text;
use crate::{Sheet, decode, read_rows};
use encoding_rs::GBK;
use serde_json::Value;
use std::{fs::File, io::Read, path::Path};

const N: usize = 18;
const API: [&str; N] = [
    "序号",
    "设备位号",
    "设备名称",
    "技术规格",
    "容积",
    "结构形式",
    "型号或图号",
    "材质",
    "数量",
    "单位",
    "主要介质",
    "温度",
    "压力",
    "单重",
    "总重",
    "电机型号",
    "功率",
    "备注",
];
const FORMULATION: [&str; N] = [
    "序号",
    "房间号",
    "房间名",
    "设备位号",
    "设备名称",
    "技术规格",
    "型号或图号",
    "材质",
    "数量",
    "单位",
    "单重",
    "总重",
    "电机型号",
    "功率",
    "备注",
    "原位16（待核）",
    "原位17（待核）",
    "原位18（待核）",
];
const API_NAMES: [&str; 4] = [
    "原料药设备明细表",
    "设备明细表（原料药）",
    "设备明细表(原料药)",
    "原料药设备明细",
];
const FORMULATION_NAMES: [&str; 4] = [
    "制剂设备明细表",
    "设备明细表（制剂）",
    "设备明细表(制剂)",
    "制剂设备明细",
];

fn names(formulation: bool) -> &'static [&'static str] {
    if formulation {
        &FORMULATION_NAMES
    } else {
        &API_NAMES
    }
}

fn note(formulation: bool) -> &'static str {
    if formulation {
        "制剂版第15位为备注，第16至18位含义待核。旧图框可能叠字，DXF 已分栏。参考单位为重量 kg、功率 kW，出图前请核对单位和版次。"
    } else {
        "原料药版参考单位为容积 m³、温度 ℃、压力 MPa、重量 kg、功率 kW。出图前请核对列位、单位和版次。"
    }
}

/// The last three positions in the formulation exchange have no verified field names.
pub fn equipment_headers(formulation: bool) -> Vec<String> {
    let fields = if formulation { FORMULATION } else { API };
    fields.map(String::from).into()
}

fn field(label: &str) -> String {
    let compact: String = label.chars().filter(|c| !c.is_whitespace()).collect();
    let normalized = compact
        .replace('（', "(")
        .replace('）', ")")
        .to_ascii_uppercase();
    let key = match normalized.as_str() {
        "位号" => "设备位号",
        "房间名称" => "房间名",
        "设备规格" => "技术规格",
        "容积(M³)" | "容积(M3)" | "容积M³" | "容积M3" => "容积",
        "型号/图号" => "型号或图号",
        "设备数量" | "台数" => "数量",
        "温度(℃)" | "温度℃" | "温度(°C)" | "温度°C" | "操作温度" => "温度",
        "压力(MPA)" | "压力MPA" | "操作压力" => "压力",
        "单重(KG)" | "单重KG" => "单重",
        "总重(KG)" | "总重KG" => "总重",
        "功率(KW)" | "功率KW" => "功率",
        "原位16" | "原位16(待核)" => FORMULATION[15],
        "原位17" | "原位17(待核)" => FORMULATION[16],
        "原位18" | "原位18(待核)" => FORMULATION[17],
        _ => return compact,
    };
    key.into()
}

fn is_header(row: &[String]) -> bool {
    // A note or literal data cell can itself say “设备名称”.
    row.iter()
        .filter(|v| {
            matches!(
                v.trim(),
                "序号" | "设备位号" | "位号" | "设备名称" | "房间号" | "技术规格" | "型号或图号"
            )
        })
        .take(2)
        .count()
        == 2
}

// Output position -> source column. A labelled 15-column formulation table has
// three *empty* optional positions. Never fill them from other project data.
fn mapping(row: &[String], formulation: bool) -> Result<[Option<usize>; N], String> {
    let expected = if formulation { &FORMULATION } else { &API };
    let name = names(formulation)[0];
    let mut columns = [None; N];
    for (index, title) in row.iter().enumerate().filter(|(_, t)| !t.trim().is_empty()) {
        let key = field(title);
        let Some(position) = expected.iter().position(|&k| k == key) else {
            return Err(format!(
                "{name}无法对应第 {} 列“{title}”，请核对表型、单位和列位",
                index + 1
            ));
        };
        if columns[position].replace(index).is_some() {
            return Err(format!("{name}表头重复：{key}"));
        }
    }
    let required = if formulation { 15 } else { N };
    if let Some(i) = columns[..required].iter().position(Option::is_none) {
        return Err(format!(
            "{name}缺少“{}”，请核对版式。设备保温表不能用作明细表。",
            expected[i]
        ));
    }
    if formulation
        && columns[..15].iter().copied().eq((0..15).map(Some))
        && columns[15..].iter().all(Option::is_none)
    {
        // A 15-label sheet can still carry unlabelled data in P:R. This is
        // unambiguous only when all labelled fields are in their original slots.
        return Ok(std::array::from_fn(Some));
    }
    Ok(columns)
}

// Only use quote-aware splitting for CSV that the normal parser has already
// validated, but whose first data row was mistaken for a duplicate header.
// The two quotes in an escaped pair simply toggle twice. TXT is always literal.
fn separators(csv: bool, delimiters: &'static [char]) -> impl FnMut(char) -> bool {
    let mut quoted = false;
    move |ch| {
        if csv && ch == '"' {
            quoted = !quoted;
        }
        !quoted && delimiters.contains(&ch)
    }
}

fn positional_rows(path: &Path, csv: bool) -> Result<Vec<Vec<String>>, String> {
    const LIMIT: u64 = 20_000_000;
    let file = File::open(path).map_err(|e| format!("无法打开设备明细，{e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("无法读取设备明细，{e}"))?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err("请选择不超过20 MB的设备明细文本".into());
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("无法读取设备明细，{e}"))?;
    if bytes.len() as u64 > LIMIT {
        return Err("设备明细文本过大，请拆分后导入".into());
    }
    let content = decode(&bytes);
    if content.contains(['\0', '\u{fffd}']) {
        return Err("设备明细文本的编码或分隔符无效".into());
    }
    let mut result = Vec::new();
    for (i, line) in content.split(separators(csv, &['\n'])).enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.trim().is_empty() {
            continue;
        }
        if result.len() >= 2_000_000 / N {
            return Err("设备明细行数过多，请拆分后导入".into());
        }
        let row: Vec<_> = line
            .split(separators(csv, &[',']))
            .take(N + 1)
            .map(|cell| {
                if csv
                    && let Some(quoted) = cell
                        .strip_prefix('"')
                        .and_then(|s| s.trim_end().strip_suffix('"'))
                {
                    quoted.replace("\"\"", "\"")
                } else {
                    cell.to_owned()
                }
            })
            .collect();
        if row.len() != N {
            return Err(format!(
                "设备明细第 {} 行应为18列，请核对英文逗号和换行",
                i + 1
            ));
        }
        if row
            .iter()
            .any(|v| v.encode_utf16().count() > 8192 || v.trim_start().starts_with('='))
        {
            return Err(format!(
                "设备明细第 {} 行包含公式或超长字段，请更正后导入",
                i + 1
            ));
        }
        result.push(row);
    }
    Ok(result)
}

/// Load a named or single XLS/XLSX sheet, a CSV, or unquoted legacy TXT.
/// Spreadsheet inputs need a verifiable header. Positional text needs exactly
/// 18 fields, including all empty positions and the user's explicit variant.
pub fn read_equipment_list(path: &Path, formulation: bool) -> Result<Sheet, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let rows = match ext.as_str() {
        "txt" => positional_rows(path, false)?,
        "csv" => read_rows(path, names(formulation)).or_else(|err| {
            if err.starts_with("表头重复") {
                positional_rows(path, true).map_err(|_| err)
            } else {
                Err(err)
            }
        })?,
        "xls" | "xlsx" => read_rows(path, names(formulation))?,
        _ => return Err("请选择设备明细 CSV、XLS、XLSX 或18列逗号 TXT".into()),
    };
    let start = rows.iter().position(|row| is_header(row));
    let source_width = start.map_or(N, |i| rows[i].len());
    let columns = match start {
        Some(i) => {
            if rows[..i]
                .iter()
                .any(|r| r.iter().filter(|v| !v.trim().is_empty()).count() > 1)
            {
                return Err("设备明细表头之前存在多列数据，请核对文件内容".into());
            }
            mapping(&rows[i], formulation)?
        }
        None if matches!(ext.as_str(), "csv" | "txt") => std::array::from_fn(Some),
        None => return Err(format!("没有找到{}表头，请核对版式", names(formulation)[0])),
    };
    let mut result = Sheet::new(
        names(formulation)[0],
        equipment_headers(formulation),
        vec![],
    );
    if start.is_none() {
        result.subtitle.push_str("无表头，按所选版式读取。");
    }
    result.subtitle.push_str(note(formulation));
    for (i, row) in rows
        .into_iter()
        .enumerate()
        .skip(start.map_or(0, |n| n + 1))
    {
        if row.iter().all(|v| v.trim().is_empty()) {
            continue;
        }
        if is_header(&row) {
            if mapping(&row, formulation)? != columns {
                return Err(format!(
                    "设备明细第 {} 行表头顺序发生变化，请统一列位",
                    i + 1
                ));
            }
            continue;
        }
        if row.iter().any(|v| v.contains(['\0', '\u{fffd}'])) {
            return Err(format!(
                "设备明细第 {} 行有无法识别的字符，请核对文件编码",
                i + 1
            ));
        }
        let labelled_tail = formulation && start.is_some() && source_width == 15 && row.len() == N;
        if (matches!(ext.as_str(), "csv" | "txt") && row.len() != source_width && !labelled_tail)
            || row
                .iter()
                .enumerate()
                .any(|(j, v)| !v.trim().is_empty() && !columns.contains(&Some(j)))
        {
            return Err(format!(
                "设备明细第 {} 行与18列位置不符，请核对分隔符或表头",
                i + 1
            ));
        }
        result.rows.push(
            columns
                .iter()
                .map(|col| {
                    col.and_then(|j| row.get(j))
                        .map_or("", String::as_str)
                        .into()
                })
                .collect(),
        );
    }
    if result.rows.is_empty() {
        return Err("没有可导入的设备明细记录".into());
    }
    Ok(result)
}

fn validate(sheet: &Sheet, formulation: bool) -> Result<(), String> {
    if sheet.header != equipment_headers(formulation) {
        return Err(format!(
            "请使用{}的18列表头，核对表型和列位",
            names(formulation)[0]
        ));
    }
    if let Some(i) = sheet
        .rows
        .iter()
        .position(|r| r.len() != N || r.iter().any(|v| v.is_object() || v.is_array()))
    {
        return Err(format!("设备明细第 {} 条应为18列，请保留空位置", i + 1));
    }
    Ok(())
}

/// Draw all positions independently, including formulation positions 15–18.
pub fn equipment_list_dxf(p: &Value, sheet: &Sheet, formulation: bool) -> Result<Vec<u8>, String> {
    validate(sheet, formulation)?;
    drawing::render(
        p,
        sheet,
        Layout::Equipment {
            title: names(formulation)[0],
            note: note(formulation),
        },
    )
}

/// Emit exactly 18 GBK fields without a BOM, header or CSV quote escapes.
/// Legacy consumers share a drawing position for the formulation tail.
pub fn equipment_list_text(sheet: &Sheet, formulation: bool) -> Result<Vec<u8>, String> {
    validate(sheet, formulation)?;
    let mut out = String::new();
    for (index, row) in sheet.rows.iter().enumerate() {
        if formulation
            && row[14..]
                .iter()
                .filter(|v| !text(v).trim().is_empty())
                .take(2)
                .count()
                == 2
        {
            return Err(format!(
                "制剂设备明细第 {} 条的第15至18位有多项内容，在旧图框中可能叠字。请用分栏 DXF 保留所有字段。",
                index + 1
            ));
        }
        for (i, v) in row.iter().enumerate() {
            if i != 0 {
                out.push(',');
            }
            encode_field(&mut out, v, ',');
        }
        out.push_str("\r\n");
    }
    let (bytes, _, errors) = GBK.encode(&out);
    if errors {
        return Err("设备明细含 GBK 无法表示的字符，请核对或改用 DXF".into());
    }
    Ok(bytes.into_owned())
}
