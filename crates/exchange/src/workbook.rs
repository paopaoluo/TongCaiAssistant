//! Presentation and serialization of non-executable report snapshots.
use crate::Sheet;
use crate::value::{display_width, text};
use rust_xlsxwriter::{Format, FormatAlign, FormatBorder, Workbook, Worksheet, XlsxError};
use std::borrow::Cow;

fn quoted_csv(out: &mut String, s: &str, is_number: bool) {
    out.push('"');
    let trimmed = s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if !is_number && trimmed.starts_with(['=', '+', '@', '-']) {
        out.push('\'');
    }
    for c in s.chars() {
        if c == '"' {
            out.push('"');
        }
        out.push(c);
    }
    out.push('"');
}

/// UTF-8 BOM, RFC-style quoted fields, CRLF between rows. Only text is
/// prefixed to prevent spreadsheets interpreting it as formulas.
pub fn csv(sheet: &Sheet) -> Vec<u8> {
    let mut output = String::from("\u{feff}");
    for (i, h) in sheet.header.iter().enumerate() {
        if i > 0 {
            output.push(',');
        }
        quoted_csv(&mut output, h, false);
    }
    for row in &sheet.rows {
        output.push_str("\r\n");
        for (i, v) in row.iter().enumerate() {
            if i > 0 {
                output.push(',');
            }
            quoted_csv(&mut output, &text(v), v.is_number());
        }
    }
    output.into_bytes()
}

fn xml_text(s: &str) -> Cow<'_, str> {
    let valid =
        |c: char| !matches!(c,'\0'..='\x08'|'\x0b'|'\x0c'|'\x0e'..='\x1f'|'\u{fffe}'|'\u{ffff}');
    if !s.contains('\r') && s.chars().all(valid) {
        Cow::Borrowed(s)
    } else {
        // V2 inline XML normalizes CRLF/CR to LF. Avoid visible _x000D_
        // sequences in readers that don't interpret Excel's escape codes.
        Cow::Owned(
            s.replace("\r\n", "\n")
                .replace('\r', "\n")
                .chars()
                .filter(|&c| valid(c))
                .collect(),
        )
    }
}

struct Styles {
    title: Format,
    subtitle: Format,
    header: Format,
    body: Format,
    number: Format,
}

impl Styles {
    fn new() -> Self {
        let base = Format::new()
            .set_font_name("Microsoft YaHei")
            .set_font_size(10)
            .set_font_color(0x1C333A)
            .set_align(FormatAlign::VerticalCenter);
        let ruled = base
            .clone()
            .set_border_bottom(FormatBorder::Thin)
            .set_border_bottom_color(0xD8E4E3);
        Self {
            title: base
                .clone()
                .set_bold()
                .set_font_size(16)
                .set_font_color(0x105C57)
                .set_align(FormatAlign::Left),
            subtitle: base.set_align(FormatAlign::Left),
            header: ruled
                .clone()
                .set_bold()
                .set_font_color(0xFFFFFF)
                .set_background_color(0x176C6B)
                .set_align(FormatAlign::Center),
            body: ruled.clone().set_align(FormatAlign::Left).set_text_wrap(),
            number: ruled.set_align(FormatAlign::Right),
        }
    }
}

fn write_page(ws: &mut Worksheet, s: &Sheet, fmt: &Styles) -> Result<(), XlsxError> {
    let last = (s.header.len() - 1) as u16;
    ws.set_name(&s.name)?
        .set_screen_gridlines(false)
        .set_freeze_panes(3, 1)?
        .set_landscape()
        .set_paper_size(9)
        .set_print_fit_to_pages(1, 0)
        .set_margins(0.28, 0.28, 0.45, 0.45, 0.2, 0.2);
    ws.autofilter(2, 0, s.rows.len() as u32 + 2, last)?;
    let subtitle = if s.subtitle.is_empty() {
        "统材助手 • 项目数据"
    } else {
        &s.subtitle
    };
    for (i, value, style) in [
        (0, s.name.as_str(), &fmt.title),
        (1, subtitle, &fmt.subtitle),
    ] {
        let title = xml_text(value);
        if last > 0 {
            ws.merge_range(i, 0, i, last, title.as_ref(), style)?;
        } else {
            ws.write_string_with_format(i, 0, title.as_ref(), style)?;
        }
    }
    ws.set_row_height(0, 30)?
        .set_row_height(1, 24)?
        .set_row_height(2, 24)?;
    let mut widths: Vec<_> = s
        .header
        .iter()
        .map(|title| (display_width(title) + 5).clamp(13, 72))
        .collect();
    for row in &s.rows {
        for (width, v) in widths.iter_mut().zip(row) {
            *width = (*width).max(display_width(&text(v)) + 3).min(72);
        }
    }
    for (j, (title, width)) in s.header.iter().zip(&widths).enumerate() {
        let col = j as u16;
        ws.set_column_width(col, *width as f64)?
            .write_string_with_format(2, col, xml_text(title).as_ref(), &fmt.header)?;
    }
    for (i, row) in s.rows.iter().enumerate() {
        let dest = i as u32 + 3;
        let mut max_lines = 1;
        for (j, v) in row.iter().enumerate() {
            let col = j as u16;
            let value = text(v);
            let lines = value
                .lines()
                .map(|line| display_width(line).div_ceil(widths[j] - 2).max(1))
                .sum::<usize>();
            max_lines = max_lines.max(lines);
            if let Some(n) = v.as_f64() {
                ws.write_number_with_format(dest, col, n, &fmt.number)?;
            } else {
                // Explicit string writing keeps leading '=', URLs and zero-padded IDs literal.
                ws.write_string_with_format(dest, col, xml_text(&value).as_ref(), &fmt.body)?;
            }
        }
        ws.set_row_height(dest, (max_lines * 18).min(200) as f64)?;
    }
    Ok(())
}

/// Produce a standalone XLSX without formulas, external links, temporary files or macros.
pub fn xlsx(sheets: &[Sheet]) -> Result<Vec<u8>, String> {
    if sheets.is_empty() {
        return Err("请至少选择一张输出表".into());
    }
    let mut book = Workbook::new();
    let fmt = Styles::new();
    for s in sheets {
        if s.name.trim().is_empty() || s.header.is_empty() {
            return Err("工作表需填写表名和表头".into());
        }
        if s.header.len() > 16_384 || s.rows.len() > 1_048_573 {
            return Err(format!("工作表“{}”超过 Excel 行列上限，请拆表", s.name));
        }
        if s.rows.iter().any(|row| row.len() > s.header.len()) {
            return Err(format!("工作表“{}”的数据列多于表头，请核对列位", s.name));
        }
        write_page(book.add_worksheet(), s, &fmt)
            .map_err(|e| format!("工作表“{}”写入失败，{e}", s.name))?;
    }
    book.save_to_buffer()
        .map_err(|e| format!("无法生成 Excel 工作簿，{e}"))
}
