//! Read and write interchange files. File dialogs belong to the caller.
use crate::{
    model::*,
    store::{export_copy, read_small},
    tables::{EQUIP, EQUIP_LABELS, EXTRA, aux_title, mapped, title},
};
use cadrender_dwg::EntityKind;
use regex::Regex;
use serde_json::json;
use std::{collections::HashSet, path::Path, sync::LazyLock};
use tc_exchange::Sheet;

pub const TEXT_KEYS: [&str; 5] = ["ZCL", "FCL", "GDTXB", "GDGRCL", "SBGRCL"];
pub const OUTPUTS: [&str; 6] = [
    "总材料表",
    "管段材料表",
    "管道特性表",
    "管道绝热表",
    "设备绝热表",
    "管道防腐表",
];
pub fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
pub fn friendly_name(text: &str) -> String {
    let t: String = text
        .chars()
        .take(94)
        .map(|c| {
            if r#"\/:*?"<>|"#.contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    t.trim_matches(['.', ' ']).to_owned()
}
pub fn tags(path: &Path) -> Result<(String, String)> {
    let data = read_small(path, 32_000_000)?;
    match extension(path).as_str() {
        "dwg" => dwg(&data),
        "dxf" => {
            if data.starts_with(b"AutoCAD Binary DXF") {
                return Err("请选择文本格式的 DXF".into());
            }
            let found = tc_exchange::dxf_tags(&tc_exchange::decode(&data));
            let n = found.len();
            Ok((
                found.join("\n"),
                format!("DXF 文字与属性共 {n} 条候选，请先核对。"),
            ))
        }
        "csv" => {
            let rows = tc_exchange::read_rows(path, &[])?;
            let raw = rows
                .iter()
                .map(|v| {
                    v.iter()
                        .take(3)
                        .map(|c| c.replace(['\r', '\n', '\t'], " "))
                        .collect::<Vec<_>>()
                        .join("\t")
                })
                .collect::<Vec<_>>();
            Ok((
                raw.join("\n"),
                format!("CSV 读取 {} 行，按管号、起点、终点三列识别。", raw.len()),
            ))
        }
        _ => Ok((
            tc_exchange::decode(&data),
            "按每行一个管号识别。起点、终点可用制表符分隔。".into(),
        )),
    }
}
fn cad_text(raw: &str, tags: &mut Vec<String>) -> Result<()> {
    static ESC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\[fFHCWQA][^;]*;").unwrap());
    static UNICODE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\U\+([A-Fa-f0-9]{4})").unwrap());
    if raw.len() > 100_000 {
        return Err("DWG 含超长文字，请转为文本 DXF 核对".into());
    }
    let source = UNICODE.replace_all(raw, |c: &regex::Captures| {
        u32::from_str_radix(&c[1], 16)
            .ok()
            .and_then(char::from_u32)
            .unwrap_or('\u{fffd}')
            .to_string()
    });
    let plain = ESC
        .replace_all(&source, "")
        .replace(['{', '}'], "")
        .replace("\\P", "\n")
        .replace(['－', '–', '—', '−', '‑'], "-");
    for line in plain.lines().map(str::trim) {
        // A five-field number can exceed 280 characters. The project parser
        // validates individual fields after annotation text is collected.
        if line.len() <= 1536 && line.matches('-').count() >= 3 {
            tags.push(line.to_owned());
        }
        if tags.len() > 30000 {
            return Err("候选多于 30,000 条，请分图导入".into());
        }
    }
    Ok(())
}
// The AC1018 reader represents legacy ANSI bytes as individual Latin-1 characters.
fn legacy_gbk(text: &str) -> std::borrow::Cow<'_, str> {
    if text.is_ascii() || text.chars().any(|ch| ch as u32 > 255) {
        return std::borrow::Cow::Borrowed(text);
    }
    let bytes: Vec<u8> = text.chars().map(|ch| ch as u8).collect();
    let (string, had_errors) = encoding_rs::GBK.decode_without_bom_handling(&bytes);
    if had_errors {
        std::borrow::Cow::Borrowed(text)
    } else {
        std::borrow::Cow::Owned(string.into_owned())
    }
}
pub fn dwg(data: &[u8]) -> Result<(String, String)> {
    if data.len() < 32 || data.len() > 32_000_000 || !data.starts_with(b"AC10") {
        return Err("不支持此 DWG，请选择 32 MB 以内的图纸或转为文本 DXF".into());
    }
    let drawing = std::panic::catch_unwind(|| cadrender_dwg::read_bytes(data, &Default::default()))
        .map_err(|_| "DWG 结构异常，已停止读取。请使用文本 DXF。")?
        .map_err(|e| format!("DWG 读取失败：{e}。可转为文本 DXF"))?;
    let mut results = vec![];
    let mut count = 0usize;
    let gbk = data.starts_with(b"AC1018") && drawing.file_header.codepage == 39;
    let read = |v: &str, tags: &mut Vec<String>| {
        if gbk {
            cad_text(&legacy_gbk(v), tags)
        } else {
            cad_text(v, tags)
        }
    };
    for obj in &drawing.objects {
        let Some(entity) = obj.entity() else { continue };
        match &entity.kind {
            EntityKind::Text(t) => read(&t.value, &mut results)?,
            EntityKind::MText(t) => read(&t.value, &mut results)?,
            EntityKind::Attrib(t) => read(
                t.mtext.as_ref().map_or(&t.text.value, |x| &x.value),
                &mut results,
            )?,
            _ => continue,
        }
        count += 1;
    }
    let status = format!(
        "DWG {}　文字及属性 {count} 个，候选 {} 条，未解对象 {} 个，警告 {} 项。含块内文字，不含外部参照，请对照原图。",
        String::from_utf8_lossy(&data[..6]),
        results.len(),
        drawing.failed.len(),
        drawing.warnings.len()
    );
    Ok((results.join("\n"), status))
}
pub fn data_rows(p: &V, k: &str, path: &Path) -> Result<Vec<V>> {
    let library = LIBRARIES.contains(&k);
    let records = if k == "equipment" {
        tc_exchange::read_equipment(path)?
    } else if library && extension(path) == "dbf" {
        tc_catalog::read_table(path, k)?
    } else {
        let mut names = vec![title(k), menu_title(k)];
        if AUX.contains(&k) {
            names.push(aux_title(k))
        }
        let data = tc_exchange::read_rows(path, &names)?;
        let keys = if library {
            columns(k)
        } else {
            EXTRA.iter().map(|x| x.to_string()).collect()
        };
        let labels = if library {
            keys.clone()
        } else {
            mapped(&EXTRA)
        };
        let start = data
            .iter()
            .position(|r| {
                r.iter()
                    .any(|c| c.trim() == keys[0] || c.trim() == labels[0])
            })
            .ok_or("请使用导出的表格作为模板，未找到表头")?;
        let header = &data[start];
        let mut seen = HashSet::new();
        for field in header.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            if !seen.insert(field.to_uppercase()) {
                return Err(format!("表头重复：{field}"));
            }
        }
        let idx = keys
            .iter()
            .zip(labels)
            .map(|(k, col)| {
                let mut matches = header
                    .iter()
                    .enumerate()
                    .filter_map(|(i, x)| (x.trim() == k || x.trim() == col).then_some(i));
                let pos = matches.next().ok_or_else(|| format!("表头缺少 {col}"))?;
                if matches.next().is_some() {
                    return Err(format!("列名冲突：{col}"));
                }
                Ok(pos)
            })
            .collect::<Result<Vec<_>>>()?;
        let mut rows = vec![];
        for (i, row) in data.iter().enumerate().skip(start + 1) {
            if row.iter().all(|v| v.trim().is_empty()) {
                continue;
            }
            if (extension(path) == "csv" && row.len() != header.len())
                || row.iter().skip(header.len()).any(|x| !x.trim().is_empty())
            {
                return Err(format!("第 {} 行列数与表头不一致，未导入任何记录", i + 1));
            }
            if row
                .iter()
                .filter(|x| header.iter().any(|y| x.trim() == y.trim()))
                .count()
                >= keys.len().min(3)
            {
                if row
                    .iter()
                    .map(|x| x.trim())
                    .eq(header.iter().map(|x| x.trim()))
                {
                    continue;
                }
                return Err(format!(
                    "第 {} 行疑似重复表头且列序发生变化，未导入任何记录",
                    i + 1
                ));
            }
            if row.iter().any(|v| v.chars().count() > 8192) {
                return Err(format!("第 {} 行字段过长", i + 1));
            }
            let mut record = json!({});
            for (k, &j) in keys.iter().zip(&idx) {
                record[k] = json!(row.get(j).map_or("", |f| f.trim()));
            }
            rows.push(record)
        }
        rows
    };
    if records.is_empty() {
        return Err("没有可导入的数据".into());
    }
    if k == "equipment" {
        let mut tags: HashSet<_> = arr(&p["equipment"])
            .iter()
            .map(|x| txt(&x["设备位号"]).to_uppercase())
            .collect();
        for record in &records {
            let tag = txt(&record["设备位号"]).to_uppercase();
            if tag.is_empty() || !tags.insert(tag.clone()) {
                return Err(format!("设备位号为空或重复：{tag}。未导入，请核对台数。"));
            }
        }
    }
    Ok(records)
}
pub fn apply_data(p: &mut V, k: &str, records: &[V]) -> Result<(usize, usize)> {
    if LIBRARIES.contains(&k) {
        return tc_catalog::merge_table(p, k, records);
    }
    if k == "equipment" {
        table_mut(p, k)?.extend_from_slice(records)
    } else if AUX.contains(&k) {
        let dest = table_mut(p, "extra")?;
        for v in records {
            let mut row = v.clone();
            row["id"] = json!(tc_mto::uid());
            row["cat"] = json!(k);
            dest.push(row)
        }
    } else {
        return Err("不支持导入该表".into());
    }
    Ok((records.len(), 0))
}
pub fn source_sheet(p: &V, k: &str) -> Result<Sheet> {
    let keys = if k == "equipment" {
        EQUIP.iter().map(|s| s.to_string()).collect::<Vec<_>>()
    } else {
        columns(k)
    };
    let labels = if k == "equipment" {
        EQUIP_LABELS.iter().map(|s| s.to_string()).collect()
    } else {
        keys.clone()
    };
    if keys.is_empty() {
        return Err("无可用字段".into());
    }
    Ok(Sheet::new(
        title(k),
        labels,
        arr(table(p, k))
            .iter()
            .map(|x| keys.iter().map(|key| x[key].clone()).collect())
            .collect(),
    ))
}

pub fn output(
    project: &V,
    report: &V,
    kind: &str,
    sheet: usize,
    path: &Path,
    root: &Path,
    single: Option<Sheet>,
) -> Result<String> {
    let wanted = match kind {
        "excel" => "xlsx",
        "cad" => "dxf",
        "legacy-text" => "txt",
        "text" => "csv",
        _ => return Err("未知导出格式".into()),
    };
    if extension(path) != wanted {
        return Err(format!("请选择 .{wanted} 文件"));
    }
    let bytes = match kind {
        "cad" => tc_exchange::dxf(project, report, OUTPUTS.get(sheet).ok_or("无此 CAD 表格")?)?,
        "legacy-text" => tc_exchange::legacy_text(
            project,
            report,
            TEXT_KEYS.get(sheet).ok_or("该表没有旧 CAD 文本接口")?,
        )?,
        _ => {
            let sheets = if let Some(sheet) = single {
                vec![sheet]
            } else {
                tc_exchange::schedules(project, report)
            };
            if kind == "excel" && sheet == usize::MAX {
                tc_exchange::xlsx(&sheets)?
            } else {
                let one = sheets.get(sheet).ok_or("未找到导出表")?;
                if kind == "excel" {
                    tc_exchange::xlsx(std::slice::from_ref(one))?
                } else {
                    tc_exchange::csv(one)
                }
            }
        }
    };
    if bytes.is_empty() {
        return Err("无有效数据，请先生成并核对相应表格".into());
    }
    export_copy(path, &bytes, root)?;
    Ok(format!(
        "已导出 {}　{} 字节",
        path.file_name().unwrap_or_default().to_string_lossy(),
        bytes.len()
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_extracts_a_multiline_formatted_label_and_ignores_plain_note() {
        let mut tags = Vec::new();
        cad_text(
            r"{\fArial;TEST-20-25-TC1-H}\P备注\PTEST－01－25－TC1",
            &mut tags,
        )
        .unwrap();
        assert_eq!(tags, ["TEST-20-25-TC1-H", "TEST-01-25-TC1"]);
        let long = format!(
            "{}-{}-80-{}-{}",
            "A".repeat(70),
            "B".repeat(70),
            "X".repeat(70),
            "H".repeat(70)
        );
        cad_text(&long, &mut tags).unwrap();
        assert_eq!(tags.last(), Some(&long));
        assert!(dwg(b"bad").is_err());
        assert_eq!(legacy_gbk("¹ÜµÀ"), "管道");
        assert_eq!(legacy_gbk("管道"), "管道");
    }
    #[test]
    fn extra_columns_in_csv_are_never_silently_discarded() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("test.csv");
        std::fs::write(&f, "表名,DN,壁厚\n教学,25,3,5").unwrap();
        assert!(
            data_rows(&V::Null, "pipes", &f)
                .unwrap_err()
                .contains("列数")
        );
    }
    #[test]
    fn material_table_template_round_trip() {
        let p = tc_catalog::Catalog::public().demo();
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("pipe.xlsx");
        export_copy(
            &f,
            &tc_exchange::xlsx(&[source_sheet(&p, "pipes").unwrap()]).unwrap(),
            d.path(),
        )
        .unwrap();
        let rows = data_rows(&p, "pipes", &f).unwrap();
        assert_eq!(rows.len(), arr(&p["db"]["pipes"]).len());
    }
}
