use super::{MAX_CELLS, MAX_CHARS, MAX_COLS, MAX_TEXT, Rows, Table, select_sheet};
use calamine::{Data, Reader, SheetType, Xls, XlsOptions};
use std::io::Cursor;

pub(super) fn read(data: &[u8], preferred: &[&str]) -> Result<Rows, String> {
    if !data.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1") || data.len() < 512 {
        return Err("旧设备表读取失败，请选择有效的 XLS 文件或另存为 XLSX".into());
    }
    let mut options = XlsOptions::default();
    options.max_cells = MAX_CELLS;
    let mut book = Xls::new_with_options(Cursor::new(data), options)
        .map_err(|e| format!("旧工作簿读取失败，请确认文件未损坏、未加密，{e}"))?;
    let names: Vec<_> = book
        .sheets_metadata()
        .iter()
        .filter(|s| s.typ == SheetType::WorkSheet)
        .map(|s| s.name.clone())
        .collect();
    select_sheet(&names, preferred, |i| {
        let name = &names[i];
        let mut table = Table::default();
        let formulas = book
            .worksheet_formula(name)
            .map_err(|e| format!("无法核对工作表“{name}”的公式，{e}"))?;
        if let Some((top, left)) = formulas.start() {
            // Even an unrecognized formula without a cached result occupies a range.
            let (r, c) = formulas
                .used_cells()
                .next()
                .map(|(r, c, _)| (r, c))
                .unwrap_or_default();
            table.issue(
                name,
                top as usize + r + 1,
                left as usize + c,
                "包含公式。请复制后粘贴为值再导入",
            );
        }
        let range = book
            .worksheet_range(name)
            .map_err(|e| format!("无法读取工作表“{name}”，{e}"))?;
        let (top, left) = range.start().unwrap_or_default();
        let width = left as usize + range.width();
        if width > MAX_COLS || width.saturating_mul(range.height()) > MAX_CELLS {
            return Err("工作表行列过多，请拆分后导入".into());
        }
        let mut bytes = 0;
        for (i, row) in range.rows().enumerate() {
            if row.iter().all(|v| matches!(v, Data::Empty)) {
                continue;
            }
            let mut values = vec![String::new(); left as usize];
            for v in row {
                let (r, c) = (top as usize + i + 1, values.len());
                if matches!(v, Data::Error(_)) || matches!(v,Data::Float(n) if !n.is_finite()) {
                    table.issue(name, r, c, "包含错误值，请更正后导入");
                }
                let cell = match v {
                    Data::DateTime(date) => date.as_f64().to_string(),
                    Data::Bool(b) => u8::from(*b).to_string(),
                    _ => v.to_string(),
                };
                if cell.encode_utf16().count() > MAX_CHARS {
                    table.issue(name, r, c, "内容超过 8192 字符");
                }
                bytes += cell.len();
                if bytes > MAX_TEXT {
                    return Err("工作表内容过大，请拆分后导入".into());
                }
                values.push(cell);
            }
            table.rows.push(values);
        }
        Ok(table)
    })
}
