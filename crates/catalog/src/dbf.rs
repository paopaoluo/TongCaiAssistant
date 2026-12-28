//! 只读取普通文件中的固定长度记录。忽略索引、备注、宏、程序及子目录。
use crate::tables::{fields, key_names, legacy_project_table, map_old_row, merge_table};
use crate::{code, s};
use encoding_rs::{GB18030, GBK, UTF_16BE, UTF_16LE};
use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use std::{
    collections::HashSet,
    fs::{self, File, Metadata},
    io::Read,
    path::{Path, PathBuf},
};

pub(crate) const STAGES: [(&str, &str); 5] = [
    ("formal", "正式材料表"),
    ("final", "最终材料表"),
    ("draft", "管段材料表"),
    ("tags", "管段表"),
    ("listing", "管段明细表"),
];
pub(crate) const SUPPORT: [&str; 17] = [
    "管段划分表",
    "管件定义表",
    "物料名称表",
    "阀门选用表",
    "压力等级表",
    "管道特性表",
    "总材料表",
    "管道壁厚表",
    "螺栓螺母表",
    "伴热管径对应表",
    "保温厚度表",
    "管道防腐表",
    "设备保温条件",
    "管道隔热材料表",
    "管道防腐面积表",
    "设备隔热材料表",
    "总材料系数表",
];
const MAX_BYTES: u64 = 60_000_000;
const MAX_FILES: usize = 700;

pub(crate) fn business_table(name: &str) -> bool {
    SUPPORT.contains(&name) || STAGES.iter().any(|(_, t)| *t == name)
}

fn linked(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

fn metadata(path: &Path) -> Result<Metadata, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("无法读取文件信息：{e}"))?;
    if linked(&meta) {
        return Err("不读取链接或重解析点".into());
    }
    Ok(meta)
}

pub(crate) fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let meta = metadata(path)?;
    if !meta.is_file() {
        return Err("请选择普通文件".into());
    }
    if meta.len() > limit {
        return Err(format!("文件超过 {} MB", limit / 1_000_000));
    }
    let f = File::open(path).map_err(|e| format!("无法打开文件：{e}"))?;
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    f.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("读取失败：{e}"))?;
    if bytes.len() as u64 > limit {
        return Err("文件超过允许大小".into());
    }
    Ok(bytes)
}

fn extension(path: &Path, ext: &str) -> bool {
    path.extension()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(ext))
}

fn stem(path: &Path) -> Result<&str, String> {
    path.file_stem()
        .and_then(|n| n.to_str())
        .filter(|n| !n.trim().is_empty())
        .ok_or_else(|| "DBF 文件名无效".to_owned())
}

fn temporary(name: &str) -> bool {
    if matches!(
        name,
        "FOXUSER" | "材料统计_APP" | "挽救管段材料表" | "临时管段表" | "伴热临时表" | "11"
    ) {
        return true;
    }
    ["LSBA", "LSB", "TMP", "TEMP"].iter().any(|&prefix| {
        name.strip_prefix(prefix).is_some_and(|tail| {
            (!tail.is_empty() || matches!(prefix, "TEMP" | "TMP"))
                && tail.bytes().all(|c| c.is_ascii_digit())
        })
    })
}

#[derive(Debug)]
pub(crate) struct Selection {
    pub files: IndexMap<String, PathBuf>,
    pub ignored: usize,
}

pub(crate) fn select(paths: &[PathBuf]) -> Result<Selection, String> {
    if paths.is_empty() {
        return Err("请选择同一目录中的业务 DBF 文件".into());
    }
    let from_folder = paths.len() == 1 && metadata(&paths[0])?.is_dir();
    let mut selected = vec![];
    if from_folder {
        let entries = fs::read_dir(&paths[0]).map_err(|e| format!("无法读取所选目录：{e}"))?;
        for entry in entries {
            let path = entry.map_err(|e| format!("读取目录项失败：{e}"))?.path();
            if extension(&path, "dbf") {
                selected.push(path)
            }
        }
        selected.sort();
    } else {
        selected.extend_from_slice(paths);
    }
    let mut root = None;
    let mut files = IndexMap::new();
    let mut ignored = 0;
    let mut bytes = 0u64;
    for path in selected {
        if !extension(&path, "dbf") {
            if !from_folder && path.is_dir() {
                return Err("请选择单个目录或同级的多个文件".into());
            }
            ignored += 1;
            continue;
        }
        let token = code(stem(&path)?);
        if temporary(&token) {
            ignored += 1;
            continue;
        }
        let meta =
            fs::symlink_metadata(&path).map_err(|e| format!("无法读取 DBF 文件信息：{e}"))?;
        if linked(&meta) || !meta.is_file() {
            if from_folder {
                ignored += 1;
                continue;
            }
            return Err("DBF 只接受同级普通文件".into());
        }
        if !from_folder {
            let absolute = fs::canonicalize(&path).map_err(|e| format!("无法定位所选文件：{e}"))?;
            let dir = absolute.parent().ok_or("无法定位文件所在目录")?.to_owned();
            if root.get_or_insert_with(|| dir.clone()) != &dir {
                return Err("多个 DBF 必须来自同一目录".into());
            }
        }
        bytes = bytes.saturating_add(meta.len());
        if bytes > MAX_BYTES || files.len() >= MAX_FILES {
            return Err("DBF 最多 700 个文件和 60 MB".into());
        }
        if files.insert(token.clone(), path).is_some() {
            return Err(format!("存在同名 DBF，请分开导入：{token}"));
        }
    }
    Ok(Selection { files, ignored })
}

pub(crate) fn table_name(path: &Path) -> &str {
    path.file_stem().and_then(|n| n.to_str()).unwrap_or("")
}

#[derive(Debug)]
struct Field {
    name: String,
    offset: usize,
    size: usize,
    binary_int: bool,
}

struct Dbf<'a> {
    data: &'a [u8],
    fields: Vec<Field>,
    width: usize,
}

fn gbk(bytes: &[u8]) -> Result<String, String> {
    let raw = GBK
        .decode_without_bom_handling_and_without_replacement(bytes)
        .ok_or("DBF 含无效的 GBK 编码")?;
    Ok(raw.replace('\0', "").trim().to_owned())
}

impl<'a> Dbf<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self, String> {
        if bytes.len() < 65 || !matches!(bytes[0], 3 | 48 | 49 | 131 | 245) {
            return Err("未识别的 DBF 类型".into());
        }
        let n = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        let start = u16::from_le_bytes(bytes[8..10].try_into().unwrap()) as usize;
        let width = u16::from_le_bytes(bytes[10..12].try_into().unwrap()) as usize;
        if width < 2
            || n > 50_000
            || start < 65
            || start > bytes.len()
            || n > (bytes.len() - start) / width
        {
            return Err("DBF 表头或记录数异常".into());
        }
        let mut fields = vec![];
        let mut names = HashSet::new();
        let mut offset = 1;
        let mut pos = 32;
        while pos + 32 <= start && bytes[pos] != 13 {
            let column = &bytes[pos..pos + 32];
            let raw = column[..11].split(|&b| b == 0).next().unwrap_or_default();
            let name = gbk(raw)?;
            let size = column[16] as usize;
            if !b"CNFLDI".contains(&column[11]) {
                return Err("暂不读取带二进制或备注字段的 DBF".into());
            }
            if size == 0 || offset + size > width {
                return Err("DBF 字段长度异常".into());
            }
            if name.is_empty()
                || matches!(
                    name.as_str(),
                    "__proto__" | "constructor" | "prototype" | "#"
                )
                || !names.insert(name.clone())
            {
                return Err("DBF 字段名非法或重复".into());
            }
            fields.push(Field {
                name,
                offset,
                size,
                binary_int: column[11] == b'I' && size == 4,
            });
            offset += size;
            pos += 32;
        }
        // Visual FoxPro may have a database-container backlink after the terminator.
        if pos >= start || bytes[pos] != 13 || fields.is_empty() || offset != width {
            return Err("DBF 字段宽度或表头结束标志不匹配".into());
        }
        Ok(Self {
            data: &bytes[start..start + n * width],
            fields,
            width,
        })
    }

    fn has(&self, keys: &[&str]) -> bool {
        keys.iter()
            .all(|&name| self.fields.iter().any(|f| f.name == name))
    }

    fn rows(&self, name: &str, physical: bool) -> Result<Vec<Value>, String> {
        let mut rows = vec![];
        for (i, record) in self.data.chunks_exact(self.width).enumerate() {
            match record[0] {
                b'*' => continue,
                b' ' => {}
                _ => return Err(format!("记录标志位异常 {name}.dbf #{}", i + 1)),
            }
            // 某些旧设备表把列名又抄入首条记录，其他列可能截断了双字节字形。
            if physical
                && i == 0
                && name == "设备隔热材料表"
                && let Some(c) = self.fields.iter().find(|f| f.name == "设备位号")
                && gbk(&record[c.offset..c.offset + c.size])? == "设备位号"
            {
                continue;
            }
            let mut row = Map::with_capacity(self.fields.len() + usize::from(physical));
            let mut any = false;
            for f in &self.fields {
                let bytes = &record[f.offset..f.offset + f.size];
                let value = if f.binary_int {
                    i32::from_le_bytes(bytes.try_into().unwrap()).to_string()
                } else {
                    gbk(bytes).map_err(|e| format!("{e}，第 {} 行字段 {}", i + 1, f.name))?
                };
                any |= !value.is_empty();
                row.insert(f.name.clone(), value.into());
            }
            if !any {
                continue;
            }
            if physical {
                row.insert("#".into(), (i + 1).to_string().into());
            }
            rows.push(Value::Object(row));
        }
        Ok(rows)
    }
}

/// 以 GBK 严格读取 DBF，跳过删除行和空行，# 保留原表从 1 起算的物理行号。
pub fn read_dbf(path: &Path) -> Result<Vec<Value>, String> {
    let bytes = read_limited(path, MAX_BYTES)?;
    Dbf::parse(&bytes)?.rows(stem(path)?, true)
}

pub(crate) fn tracing(rows: &[Value]) -> Value {
    Value::Array(
        rows.iter()
            .filter(|r| {
                ["DN1", "DN2"]
                    .iter()
                    .all(|k| s(&r[k]).parse::<f64>().is_ok_and(|v| v > 0.0))
            })
            .map(|r| json!({"DN1":r["DN1"],"DN2":r["DN2"],"记录号":r["#"]}))
            .collect(),
    )
}

/// 成批读入 DBF 材料定义，保持原记录号；不读取工程量，不用其他版型补缺。
pub fn read_library(paths: &[PathBuf]) -> Result<Value, String> {
    let selected = select(paths)?;
    let mut notes = Vec::new();
    let mut grades = vec![];
    let mut pipes = vec![];
    let mut bolts = vec![];
    let mut project = json!({"db":{"id":"custom","name":"自有 DBF 材料库","revision":"项目自备","grades":[],"pipes":[],"bolts":[],"gaskets":[],"tracing":[]}});
    for (token, path) in selected.files {
        let name = stem(&path)?;
        let grade = token == "管件定义表";
        let trace = token == "伴热管径对应表";
        if !grade && !trace && business_table(name) {
            continue;
        }
        let bytes = read_limited(&path, MAX_BYTES)?;
        let dbf = match Dbf::parse(&bytes) {
            Ok(dbf) => dbf,
            Err(e) if grade || trace => return Err(format!("{name} 读取失败。{e}")),
            Err(_) => {
                notes.push(format!("{name} 格式未识别，已跳过"));
                continue;
            }
        };
        let target = if grade {
            if !dbf.has(fields("grades")) {
                return Err("管件定义表缺少必要字段".into());
            }
            &mut grades
        } else if trace {
            if !dbf.has(fields("tracing")) {
                return Err("伴热管径对应表需要 DN1、DN2".into());
            }
            project["db"]["tracing"] = tracing(&dbf.rows(name, true)?);
            continue;
        } else if dbf.has(&fields("bolts")[1..]) {
            &mut bolts
        } else if dbf.has(&fields("pipes")[1..]) {
            &mut pipes
        } else {
            continue;
        };
        for mut row in dbf
            .rows(name, true)
            .map_err(|e| format!("{name} 读取失败。{e}"))?
        {
            row["表名"] = name.into();
            target.push(row);
        }
    }
    if grades.is_empty() {
        return Err("请选择有效的管件定义表.dbf 及配套规格表".into());
    }
    for (kind, data) in [("grades", grades), ("pipes", pipes), ("bolts", bolts)] {
        append_dbf_rows(&mut project, kind, &data)?;
    }
    let mut result = json!({"notes":notes});
    result["db"] = project["db"].take();
    Ok(result)
}

pub(crate) fn append_dbf_rows(p: &mut Value, kind: &str, data: &[Value]) -> Result<(), String> {
    if data.is_empty() {
        return Ok(());
    }
    let start = p["db"][kind].as_array().ok_or("材料表结构不完整")?.len();
    let (_, updated) = merge_table(p, kind, data)?;
    if updated != 0 {
        return Err("导入的规格表与保留表存在重复记录".into());
    }
    for (i, raw) in data.iter().enumerate() {
        p["db"][kind][start + i]["记录号"] = raw["#"].clone();
    }
    Ok(())
}

fn decode_csv(bytes: &[u8]) -> Result<String, String> {
    let (decoder, input) = if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        (UTF_16LE, rest)
    } else if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        (UTF_16BE, rest)
    } else if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.trim_start_matches('\u{feff}').to_owned());
    } else {
        (GB18030, bytes)
    };
    decoder
        .decode_without_bom_handling_and_without_replacement(input)
        .map(|s| s.into_owned())
        .ok_or_else(|| "CSV 文本编码无效".into())
}

// Preserve embedded commas, quotes and line breaks. Empty rows are not records.
fn csv_rows(raw: &str) -> Result<Vec<Value>, String> {
    let mut it = raw.chars().peekable();
    let mut quoted = false;
    let mut value = String::new();
    let mut row = vec![];
    let mut header: Option<Vec<String>> = None;
    let mut output = vec![];
    loop {
        let next = it.next();
        match next {
            Some('"') if quoted && it.peek() == Some(&'"') => {
                it.next();
                value.push('"')
            }
            Some('"') => quoted = !quoted,
            Some(',') if !quoted => row.push(std::mem::take(&mut value)),
            Some(ch) if quoted || !matches!(ch, '\r' | '\n') => value.push(ch),
            end => {
                if quoted {
                    return Err("引号未闭合".into());
                }
                if end == Some('\r') && it.peek() == Some(&'\n') {
                    it.next();
                }
                row.push(std::mem::take(&mut value));
                if row.iter().any(|v| !v.trim().is_empty()) {
                    if let Some(keys) = &header {
                        if row.len() != keys.len() {
                            return Err(format!("CSV 第 {} 行列数与表头不一致", output.len() + 2));
                        }
                        output.push(Value::Object(
                            keys.iter()
                                .zip(row.drain(..))
                                .map(|(k, v)| (k.clone(), v.trim().into()))
                                .collect(),
                        ));
                    } else {
                        let keys = row
                            .drain(..)
                            .map(|v| v.trim().to_owned())
                            .collect::<Vec<_>>();
                        let mut seen = HashSet::new();
                        for k in &keys {
                            if !k.is_empty() && !seen.insert(k) {
                                return Err(format!("表头重复：{k}"));
                            }
                        }
                        header = Some(keys);
                    }
                }
                row.clear();
                if end.is_none() {
                    break;
                }
            }
        }
    }
    if header.is_none() {
        return Err("表为空".into());
    }
    Ok(output)
}

/// 单张项目表导入。DBF 使用旧字段映射并补文件名；CSV 要求列名完整且没有重复。
pub fn read_table(path: &Path, kind: &str) -> Result<Vec<Value>, String> {
    let expected = fields(kind);
    if expected.is_empty() {
        return Err("材料表类型无效".into());
    }
    let bytes = read_limited(path, MAX_BYTES)?;
    let sparse = extension(path, "dbf") && legacy_project_table(kind);
    let data = if extension(path, "dbf") {
        let name = stem(path)?;
        let mut data = Dbf::parse(&bytes)?.rows(name, false)?;
        for row in &mut data {
            if sparse {
                *row = map_old_row(kind, row)
            }
            if expected.contains(&"表名") && s(&row["表名"]).is_empty() {
                row["表名"] = name.into()
            }
        }
        data
    } else if extension(path, "csv") {
        csv_rows(&decode_csv(&bytes)?)?
    } else {
        return Err("请选择 DBF 或 CSV 材料表".into());
    };
    let first = data.first().ok_or("没有可导入的非空记录")?;
    let required = if sparse { key_names(kind) } else { expected };
    let missing = required
        .iter()
        .copied()
        .filter(|&k| first.get(k).is_none())
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        return Err(format!("当前表头不匹配，缺少 {}", missing.join("、")));
    }
    Ok(data)
}
