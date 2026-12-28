//! Bound ZIP expansion and parse the selected sheets directly. Unlike a cached
//! value reader this sees empty/shared formulas, repeated cells and malformed
//! string indices even when Excel stored a plausible number next to them.
use super::{MAX_CELLS, MAX_CHARS, MAX_COLS, MAX_TEXT, Rows, Table, select_sheet};
use quick_xml::{
    Reader, XmlVersion,
    events::{BytesStart, Event},
};
use std::{
    collections::{HashMap, HashSet},
    io::{Cursor, Read},
};
use zip::ZipArchive;

const MAX_PART: usize = 16 * 1024 * 1024;
const LARGE: &str = "表格数据过大，请用分表导入";
const XML_ERROR: &str = "工作表 XML 结构无效";

struct Parts<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
    remaining: usize,
}
impl Parts<'_> {
    fn read(&mut self, path: &str) -> Result<String, String> {
        let file = self
            .archive
            .by_name(path)
            .map_err(|_| format!("无法读取工作簿中的 {path}"))?;
        let limit = MAX_PART.min(self.remaining);
        let declared = file.size();
        if declared > limit as u64 {
            return Err(LARGE.into());
        }
        let mut buf = Vec::with_capacity(declared as usize);
        file.take(limit as u64 + 1)
            .read_to_end(&mut buf)
            .map_err(|_| "表格压缩数据损坏")?;
        if buf.len() > limit || buf.len() as u64 != declared {
            return Err("工作表解压大小异常".into());
        }
        self.remaining -= buf.len();
        String::from_utf8(buf).map_err(|_| "工作表不是有效 UTF-8 XML".into())
    }
}

fn walk(
    xml: &str,
    root: &str,
    mut handle: impl FnMut(Event<'_>) -> Result<(), String>,
) -> Result<(), String> {
    let mut reader = Reader::from_str(xml.trim_start_matches('\u{feff}'));
    reader.config_mut().expand_empty_elements = true;
    let mut depth = 0usize;
    let mut seen = false;
    loop {
        let event = reader
            .read_event()
            .map_err(|e| format!("{XML_ERROR}，{e}"))?;
        match &event {
            Event::DocType(_) => return Err("不支持含 DOCTYPE 的工作表".into()),
            Event::Start(e) => {
                if depth == 0 {
                    if seen || e.local_name().as_ref() != root {
                        return Err(XML_ERROR.into());
                    }
                    seen = true;
                }
                depth += 1;
                if depth > 128 {
                    return Err("工作表 XML 嵌套过深".into());
                }
            }
            Event::End(_) => depth = depth.checked_sub(1).ok_or(XML_ERROR)?,
            Event::Text(t) if depth == 0 && !t.trim().is_empty() => return Err(XML_ERROR.into()),
            Event::Eof => break,
            _ => {}
        }
        handle(event)?;
    }
    if !seen || depth != 0 {
        return Err(XML_ERROR.into());
    }
    Ok(())
}

fn attr(e: &BytesStart<'_>, name: &str) -> Result<Option<String>, String> {
    let mut value = None;
    for a in e.attributes() {
        let a = a.map_err(|_| XML_ERROR)?;
        if a.key.local_name().as_ref() == name {
            if value.is_some() {
                return Err("XML 属性重复".into());
            }
            value = Some(
                a.normalized_value(XmlVersion::default())
                    .map_err(|_| XML_ERROR)?
                    .into_owned(),
            );
        }
    }
    Ok(value)
}

fn append(event: Event<'_>, target: &mut String) -> Result<(), String> {
    match event {
        Event::Text(x) => target.push_str(&x.xml10_content()),
        Event::CData(x) => target.push_str(&x.xml10_content()),
        Event::GeneralRef(x) => {
            if let Some(ch) = x.resolve_char_ref().map_err(|_| XML_ERROR)? {
                target.push(ch);
            } else {
                target.push_str(quick_xml::escape::resolve_predefined_entity(&x).ok_or(XML_ERROR)?);
            }
        }
        _ => {}
    }
    Ok(())
}

// OOXML escapes CR and literal sequences such as "_x0041_" as UTF-16 code units.
// Decode once so an escaped underscore cannot introduce a second escape.
fn unescape_excel(raw: String) -> String {
    if !raw.contains("_x") {
        return raw;
    }
    let mut input = raw.as_str();
    let mut out = Vec::with_capacity(raw.len());
    while !input.is_empty() {
        if input.starts_with("_x")
            && input.as_bytes().get(6) == Some(&b'_')
            && let Some(code) = input.get(2..6)
            && let Ok(unit) = u16::from_str_radix(code, 16)
        {
            out.push(unit);
            input = &input[7..];
        } else {
            let c = input.chars().next().unwrap();
            out.extend_from_slice(c.encode_utf16(&mut [0; 2]));
            input = &input[c.len_utf8()..];
        }
    }
    String::from_utf16_lossy(&out)
}

fn strings(xml: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let (mut inside, mut literal, mut phonetic) = (false, false, false);
    walk(xml, "sst", |event| {
        match event {
            Event::Start(e) => match e.local_name().as_ref() {
                "si" => {
                    if inside {
                        return Err(XML_ERROR.into());
                    }
                    inside = true;
                }
                "rPh" => phonetic = true,
                "t" if inside && !phonetic => literal = true,
                _ => {}
            },
            Event::End(e) => match e.local_name().as_ref() {
                "si" => {
                    inside = false;
                    if out.len() >= MAX_CELLS {
                        return Err(LARGE.into());
                    }
                    out.push(unescape_excel(std::mem::take(&mut current)));
                }
                "t" => literal = false,
                "rPh" => phonetic = false,
                _ => {}
            },
            other if literal => append(other, &mut current)?,
            _ => {}
        }
        Ok(())
    })?;
    Ok(out)
}

fn relationships(xml: &str) -> Result<HashMap<String, String>, String> {
    let mut rels = HashMap::new();
    walk(xml, "Relationships", |event| {
        if let Event::Start(e) = event
            && e.local_name().as_ref() == "Relationship"
        {
            let id = attr(&e, "Id")?.ok_or(XML_ERROR)?;
            let target = attr(&e, "Target")?.ok_or(XML_ERROR)?;
            if attr(&e, "TargetMode")?.as_deref() == Some("External") {
                return Ok(());
            }
            if rels.insert(id, target).is_some() {
                return Err("工作簿关系标识重复".into());
            }
        }
        Ok(())
    })?;
    Ok(rels)
}

fn worksheet_path(target: &str) -> Result<String, String> {
    let target = target.strip_prefix("/xl/").unwrap_or(target);
    let file = target.strip_prefix("worksheets/").ok_or("工作表路径无效")?;
    if file.contains(['/', '\\', ':', '\0']) || !file.to_ascii_lowercase().ends_with(".xml") {
        return Err("工作表路径无效".into());
    }
    Ok(format!("xl/{target}"))
}

pub(super) fn read(data: &[u8], preferred: &[&str]) -> Result<Rows, String> {
    let archive = ZipArchive::new(Cursor::new(data))
        .map_err(|_| "XLSX 工作簿无效，请确认文件格式且未加密")?;
    let mut parts = Parts {
        archive,
        remaining: MAX_TEXT,
    };
    let mut names = Vec::new();
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    walk(&parts.read("xl/workbook.xml")?, "workbook", |event| {
        if let Event::Start(e) = event
            && e.local_name().as_ref() == "sheet"
        {
            let name = attr(&e, "name")?.ok_or("工作表名称缺失")?;
            if name.trim().is_empty() || !seen.insert(name.to_lowercase()) {
                return Err("工作表名称为空或重复".into());
            }
            names.push(name);
            ids.push(attr(&e, "id")?.ok_or("工作表缺少关联标识")?);
        }
        Ok(())
    })?;
    let rels = relationships(&parts.read("xl/_rels/workbook.xml.rels")?)?;
    let shared = if parts
        .archive
        .index_for_name("xl/sharedStrings.xml")
        .is_some()
    {
        strings(&parts.read("xl/sharedStrings.xml")?)?
    } else {
        Vec::new()
    };
    select_sheet(&names, preferred, |index| {
        let path = worksheet_path(rels.get(&ids[index]).ok_or("未找到工作表路径")?)?;
        let xml = parts.read(&path)?;
        worksheet(&xml, &names[index], &shared)
    })
}

fn coordinate(reference: &str) -> Result<(usize, usize), String> {
    let invalid = "工作表单元格位置无效";
    let split = reference
        .bytes()
        .take_while(u8::is_ascii_alphabetic)
        .count();
    let (letters, digits) = reference.split_at(split);
    if letters.is_empty()
        || letters.len() > 3
        || digits.is_empty()
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(invalid.into());
    }
    let col = letters.bytes().fold(0, |n, c| {
        n * 26 + (c.to_ascii_uppercase() - b'A' + 1) as usize
    });
    let row = digits.parse::<usize>().map_err(|_| invalid)?;
    if !(1..=1_048_576).contains(&row) {
        return Err(invalid.into());
    }
    Ok((row, col - 1))
}

struct Cell {
    kind: String,
    col: usize,
    raw: String,
    seen_value: bool,
}

impl Cell {
    fn finish(self, shared: &[String]) -> Result<String, &'static str> {
        match self.kind.as_str() {
            "s" => {
                let value = self.raw.trim();
                if !value.bytes().all(|c| c.is_ascii_digit()) {
                    return Err("文字索引无效");
                }
                value
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| shared.get(i))
                    .cloned()
                    .ok_or("文字索引无效")
            }
            "inlineStr" | "str" => Ok(unescape_excel(self.raw)),
            "e" => Err("包含错误值，请更正后导入"),
            "n" | ""
                if !self.raw.trim().is_empty()
                    && !self.raw.trim().parse::<f64>().is_ok_and(f64::is_finite) =>
            {
                Err("数值格式无效")
            }
            "n" | "" | "b" | "d" => Ok(self.raw),
            _ => Err("单元格类型不支持，请粘贴为值后导入"),
        }
    }
}

fn worksheet(xml: &str, name: &str, shared: &[String]) -> Result<Table, String> {
    let mut table = Table::default();
    let (mut cell_count, mut bytes) = (0usize, 0usize);
    let (mut in_data, mut literal, mut phonetic) = (false, false, false);
    let mut row: Option<Vec<String>> = None;
    let mut row_number = 0usize;
    let mut explicit_row = false;
    let mut occupied = [false; MAX_COLS];
    let mut cell: Option<Cell> = None;
    walk(xml, "worksheet", |event| {
        match event {
            Event::Start(e) => match e.local_name().as_ref() {
                "sheetData" => in_data = true,
                "row" if in_data => {
                    if row.is_some() {
                        return Err(XML_ERROR.into());
                    }
                    let index = attr(&e, "r")?;
                    explicit_row = index.is_some();
                    let n = match index {
                        Some(s) => s.parse::<usize>().map_err(|_| "工作表行号无效")?,
                        None => row_number + 1,
                    };
                    if n <= row_number || n > 1_048_576 {
                        return Err(format!("工作表“{name}”行号 {n} 重复或无效"));
                    }
                    row_number = n;
                    row = Some(Vec::new());
                    occupied.fill(false);
                }
                "c" if in_data => {
                    if cell.is_some() {
                        return Err(XML_ERROR.into());
                    }
                    let values = row.as_ref().ok_or(XML_ERROR)?;
                    let col = if let Some(reference) = attr(&e, "r")? {
                        let (r, c) = coordinate(&reference)?;
                        if !explicit_row && values.is_empty() {
                            if r < row_number {
                                return Err(format!("工作表“{name}” {reference} 行号重复或无效"));
                            }
                            row_number = r;
                            explicit_row = true;
                        }
                        if row_number != r {
                            return Err(format!("工作表“{name}” {reference} 行号不一致"));
                        }
                        c
                    } else {
                        values.len()
                    };
                    if col >= MAX_COLS {
                        table.issue(name, row_number, col, "列数过多");
                    } else if std::mem::replace(&mut occupied[col], true) {
                        table.issue(name, row_number, col, "单元格重复");
                    }
                    cell = Some(Cell {
                        col,
                        kind: attr(&e, "t")?.unwrap_or_default(),
                        raw: String::new(),
                        seen_value: false,
                    });
                }
                "f" if cell.is_some() => {
                    let col = cell.as_ref().unwrap().col;
                    table.issue(name, row_number, col, "包含公式。请复制后粘贴为值再导入");
                }
                "rPh" => phonetic = true,
                "v" if cell.is_some() => {
                    let current = cell.as_mut().ok_or(XML_ERROR)?;
                    if current.seen_value || current.kind == "inlineStr" {
                        table.issue(name, row_number, current.col, "单元格数值重复或类型冲突");
                    }
                    current.seen_value = true;
                    literal = true;
                }
                "t" if !phonetic && cell.as_ref().is_some_and(|c| c.kind == "inlineStr") => {
                    literal = true
                }
                _ => {}
            },
            Event::End(e) => match e.local_name().as_ref() {
                "sheetData" => in_data = false,
                "row" if in_data => {
                    let values = row.take().ok_or(XML_ERROR)?;
                    cell_count += values.len().max(1);
                    if cell_count > MAX_CELLS {
                        return Err(LARGE.into());
                    }
                    table.rows.push(values);
                }
                "c" if in_data => {
                    let current = cell.take().ok_or(XML_ERROR)?;
                    let col = current.col;
                    if col >= MAX_COLS {
                        return Ok(());
                    }
                    let values = row.as_mut().ok_or(XML_ERROR)?;
                    let value = match current.finish(shared) {
                        Ok(v) => v,
                        Err(err) => {
                            table.issue(name, row_number, col, err);
                            String::new()
                        }
                    };
                    if value.encode_utf16().count() > MAX_CHARS {
                        table.issue(name, row_number, col, "内容超过 8192 字符");
                    }
                    bytes += value.len();
                    if bytes > MAX_TEXT {
                        return Err(LARGE.into());
                    }
                    if col >= values.len() {
                        values.resize(col + 1, String::new());
                    }
                    values[col] = value;
                }
                "t" | "v" => literal = false,
                "rPh" => phonetic = false,
                _ => {}
            },
            other if literal => {
                let cell = cell.as_mut().ok_or(XML_ERROR)?;
                append(other, &mut cell.raw)?;
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(table)
}
