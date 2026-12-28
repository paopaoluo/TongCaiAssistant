//! Project-to-drawing graphics and delivery bundles. A complete batch appears together or not at all.
use crate::{
    autocad,
    files::{self, OUTPUTS, TEXT_KEYS},
    model::*,
    store,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tc_exchange::Sheet;

#[derive(Default, Debug, Clone)]
pub struct Plan {
    pub include: [bool; 6],
    pub index: bool,
    pub texts: bool,
    pub dwg: bool,
    pub workbook: bool,
    pub equipment: bool,
}
pub fn quantity(p: &V, r: &V, i: usize) -> usize {
    let valid = arr(&r["usable"]);
    match i {
        0 => arr(&r["totals"])
            .iter()
            .filter(|x| !flag(&p["hideZeros"]) || num(&x["adjusted"]) != 0.)
            .count(),
        1 => valid
            .iter()
            .filter(|x| {
                !s(&x["lineId"]).is_empty()
                    && (!flag(&p["hideDetailedBolts"]) || !matches!(s(&x["cat"]), "NUT" | "BLT"))
            })
            .count(),
        2 => arr(&r["features"]).len(),
        3..=5 => {
            let k = AUX[i - 3];
            valid.iter().filter(|x| x["cat"] == k).count()
        }
        _ => 0,
    }
}
pub fn from_project(p: &V, formulation: bool) -> Result<Sheet> {
    let name = if formulation {
        "制剂设备明细表"
    } else {
        "原料药设备明细表"
    };
    let k = if formulation { "formulation" } else { "api" };
    let header = tc_exchange::equipment_headers(formulation);
    let data = arr(&p["equipmentLists"][k]);
    if data.is_empty() {
        return Err(format!("请先导入{name}。此处不读取设备保温条件。"));
    }
    let mut rows = vec![];
    for (i, row) in data.iter().enumerate() {
        let cols = arr(row);
        if cols.len() != header.len() || cols.iter().any(|v| v.is_array() || v.is_object()) {
            return Err(format!("{name} 第 {} 行列位不正确", i + 1));
        }
        rows.push(cols.to_vec());
    }
    Ok(Sheet::new(name, header, rows))
}
pub fn contents(p: &V, r: &V, plan: &Plan) -> Vec<(String, usize)> {
    let mut items: Vec<_> = OUTPUTS
        .iter()
        .enumerate()
        .filter(|(i, _)| plan.include[*i])
        .filter_map(|(i, k)| {
            let n = quantity(p, r, i);
            (n > 0).then_some(((*k).to_owned(), n))
        })
        .collect();
    if plan.equipment {
        for form in [false, true] {
            if let Ok(sheet) = from_project(p, form) {
                items.push((sheet.name, sheet.rows.len()))
            }
        }
    }
    items
}
pub fn read_drawings(paths: &[PathBuf]) -> Result<(String, String)> {
    if paths.is_empty() || paths.len() > 60 {
        return Err("每批可选 1–60 份管号清单或图纸".into());
    }
    let mut lines = vec![];
    let mut notes = vec![];
    let mut size = 0usize;
    for path in paths {
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let ext = files::extension(path);
        match files::tags(path) {
            Ok((text, note)) => {
                let before = lines.len();
                let mut mixed = 0;
                for raw in text.lines().map(str::trim).filter(|v| !v.is_empty()) {
                    if matches!(ext.as_str(), "dxf" | "dwg") && raw.contains([',', '\t']) {
                        mixed += 1;
                        continue;
                    }
                    size += raw.len();
                    if size > 4_000_000 || lines.len() >= 30_000 {
                        return Err("本次候选超过 30,000 条或 4 MB，请分批导入。".into());
                    }
                    lines.push(raw.to_owned())
                }
                notes.push(format!(
                    "{file} · {} 行。{note}{}",
                    lines.len() - before,
                    if mixed > 0 {
                        format!("已跳过 {mixed} 条含分隔符的图内注释。")
                    } else {
                        String::new()
                    }
                ));
            }
            Err(error) => notes.push(format!("{file} · 未读入。{error}")),
        }
    }
    if lines.is_empty() {
        return Err(format!(
            "未找到可读候选。{}",
            notes.iter().take(3).cloned().collect::<Vec<_>>().join("　")
        ));
    }
    Ok((lines.join("\n"), notes.join("\n")))
}
pub fn export_pack(
    p: &V,
    r: &V,
    plan: &Plan,
    dest: &Path,
    root: &Path,
) -> Result<(PathBuf, usize, Vec<String>)> {
    if !dest.is_dir() {
        return Err("请先选择可写的目标目录".into());
    }
    let parent = dest.canonicalize().map_err(|e| e.to_string())?;
    for name in ["Projects", "Updates", "Workbench"] {
        if let Ok(d) = root.join(name).canonicalize()
            && parent.starts_with(d)
        {
            return Err("请将 CAD 文件放在业务存储目录外".into());
        }
    }
    let items = contents(p, r, plan);
    if items.is_empty() {
        return Err("没有选中有效图表。确认工程量后再导出。".into());
    }
    let short = tc_mto::uid();
    let prefix = files::friendly_name(s(&p["name"]));
    let folder = dest.join(format!("{prefix}-CAD-{}", &short[..8]));
    if folder.exists() {
        return Err("目标目录已存在，请重试".into());
    }
    let temp = tempfile::Builder::new()
        .prefix(".tc-cad-stage-")
        .tempdir_in(dest)
        .map_err(|e| e.to_string())?;
    let mut emitted = vec![];
    let mut skipped = vec![];
    let mut add = |name: &str, b: &[u8]| -> Result<()> {
        if b.is_empty() {
            return Err(format!("{name} 没有有效内容"));
        }
        let target = temp.path().join(name);
        if target.exists() {
            return Err("本批次包含重复的交付文件名".into());
        }
        store::atomic_write(&target, b)?;
        emitted
            .push(json!({"file":name,"bytes":b.len(),"sha256":format!("{:x}",Sha256::digest(b))}));
        Ok(())
    };
    let mut drawing = |name: &str, b: &[u8]| -> Result<()> {
        add(&format!("{name}.dxf"), b)?;
        if plan.dwg {
            add(&format!("{name}.dwg"), &autocad::dwg_from_dxf(b)?)?
        }
        Ok(())
    };
    if plan.index {
        drawing("00-图纸目录", &tc_exchange::directory_dxf(p, &items)?)?;
    }
    for (i, (name, _)) in items.iter().enumerate() {
        let data = if OUTPUTS.contains(&name.as_str()) {
            tc_exchange::dxf(p, r, name)?
        } else {
            let form = name.starts_with("制剂");
            let source = from_project(p, form)?;
            tc_exchange::equipment_list_dxf(p, &source, form)?
        };
        drawing(&format!("{:02}-{name}", i + 1), &data)?;
    }
    if plan.texts {
        for (i, key) in TEXT_KEYS.iter().enumerate() {
            if !plan.include[i] || quantity(p, r, i) == 0 {
                continue;
            }
            let text = tc_exchange::legacy_text(p, r, key);
            match text {
                Ok(bytes) if !bytes.is_empty() => add(&format!("{key}.TXT"), &bytes)?,
                Ok(_) => skipped.push(format!("{key} 无可用原格式记录，已保留 DXF。")),
                Err(e) => skipped.push(format!("{key} 未输出，{e}")),
            }
        }
        if plan.equipment {
            for form in [false, true] {
                if let Ok(sheet) = from_project(p, form) {
                    match tc_exchange::equipment_list_text(&sheet, form) {
                        Ok(b) => add(&format!("{}.txt", sheet.name), &b)?,
                        Err(e) => skipped.push(format!("{} 旧格式未输出，{e}", sheet.name)),
                    }
                }
            }
        }
    }
    if plan.workbook {
        add(
            "核对底稿.xlsx",
            &tc_exchange::xlsx(&tc_exchange::schedules(p, r))?,
        )?;
    }
    let mut note = format!(
        "统材助手 {}　CAD 交接清单\r\n工程 {}　工程号 {}　版次 {}\r\n核对稿生成时间 {}（UTC）\r\n\r\n有效数据统计\r\n",
        VERSION,
        s(&p["name"]),
        txt(&p["no"]),
        txt(&p["revision"]),
        now()
    );
    for (name, n) in &items {
        note.push_str(&format!("  {name}　{n} 条明细\r\n"))
    }
    note.push_str(&format!("\r\n待补材料 {} 行，数据检查 {} 项。旧 CAD 文本使用 GBK。DXF / DWG 为独立重绘图框，正式出图前请核对比例、长文字、材料和项目条件。\r\n",arr(&r["held"]).len(),arr(&r["issues"]).len()));
    if !skipped.is_empty() {
        note.push_str("\r\n未输出的兼容表格\r\n");
        for row in &skipped {
            note.push_str(&format!("  {row}\r\n"))
        }
    }
    let mut report = vec![239, 187, 191];
    report.extend(note.as_bytes());
    add("交接清单.txt", &report)?;
    let manifest =
        json!({"product":"TongCaiAssistant","version":VERSION,"files":emitted,"skipped":skipped});
    store::atomic_write(
        &temp.path().join("manifest.json"),
        &serde_json::to_vec_pretty(&manifest).unwrap(),
    )?;
    fs::rename(temp.path(), &folder).map_err(|e| format!("无法完成目录写入：{e}"))?;
    let _ = temp.keep();
    Ok((folder, emitted.len() + 1, skipped))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_folder_never_replaces_previous_batch_and_user_files() {
        let root = tempfile::tempdir().unwrap();
        let p = tc_catalog::Catalog::public().demo();
        let r = crate::thermal::calculate(&p).unwrap();
        let plan = Plan {
            include: [true; 6],
            index: true,
            texts: true,
            workbook: true,
            ..Default::default()
        };
        let (a, n, _) = export_pack(&p, &r, &plan, root.path(), root.path()).unwrap();
        assert!(a.join("00-图纸目录.dxf").is_file());
        assert!(a.join("ZCL.TXT").is_file());
        assert!(a.join("核对底稿.xlsx").is_file());
        let (b, m, _) = export_pack(&p, &r, &plan, root.path(), root.path()).unwrap();
        assert_eq!(n, m);
        assert_ne!(a, b);
        let manifest: V =
            serde_json::from_slice(&fs::read(a.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(arr(&manifest["files"]).len() + 1, n);
        assert!(export_pack(&p, &r, &Plan::default(), root.path(), root.path()).is_err());
    }
}
