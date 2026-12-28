//! Native printing is available only from a user-confirmed preview.
//! Split wide sheets into column panels, repeating the first two reference columns.
use crate::model::*;
use tc_exchange::Sheet;
fn panels(columns: usize, limit: usize) -> Vec<Vec<usize>> {
    let mut out = vec![];
    let mut next = 0usize;
    while next < columns {
        let mut current = if next == 0 { vec![] } else { vec![0, 1] };
        let stop = columns.min(next + limit.max(3) - current.len());
        current.extend(next..stop);
        next = stop;
        out.push(current);
    }
    out
}
#[cfg(windows)]
pub fn print(sheet: &Sheet) -> Result<bool> {
    use std::mem::size_of;
    use windows_sys::Win32::{
        Foundation::{GlobalFree, RECT},
        Graphics::Gdi::*,
        Storage::Xps::*,
        UI::Controls::Dialogs::*,
    };
    struct PrintDialog(PRINTDLGW);
    impl Drop for PrintDialog {
        fn drop(&mut self) {
            // SAFETY: these are the three allocations owned by the successful PrintDlgW call.
            unsafe {
                if !self.0.hDC.is_null() {
                    DeleteDC(self.0.hDC);
                }
                if !self.0.hDevNames.is_null() {
                    GlobalFree(self.0.hDevNames);
                }
                if !self.0.hDevMode.is_null() {
                    GlobalFree(self.0.hDevMode);
                }
            }
        }
    }
    let mut dialog = PrintDialog(PRINTDLGW {
        lStructSize: size_of::<PRINTDLGW>() as u32,
        Flags: PD_RETURNDC
            | PD_NOPAGENUMS
            | PD_NOSELECTION
            | PD_USEDEVMODECOPIESANDCOLLATE
            | PD_HIDEPRINTTOFILE,
        nMinPage: 1,
        nMaxPage: 65535,
        nCopies: 1,
        ..Default::default()
    });
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    if sheet.header.is_empty() || sheet.rows.is_empty() {
        return Err("没有可打印的数据".into());
    }
    // SAFETY: all string buffers and DLL-owned handles stay live until the page or document is closed.
    unsafe {
        if PrintDlgW(&mut dialog.0) == 0 {
            let reason = CommDlgExtendedError();
            return if reason == 0 {
                Ok(false)
            } else {
                Err(format!("无法打开打印设置，错误 {reason}"))
            };
        }
        let dc = dialog.0.hDC;
        if dc.is_null() {
            return Err("打印机不可用".into());
        }
        let width = GetDeviceCaps(dc, HORZRES as i32);
        let height = GetDeviceCaps(dc, VERTRES as i32);
        let dpi = GetDeviceCaps(dc, LOGPIXELSY as i32).max(72);
        let margin = dpi / 5;
        let h = dpi * 20 / 72;
        let size = dpi * 9 / 72;
        if height < margin * 2 + h * 6 || width < dpi * 2 {
            return Err("纸张可打印区域过小".into());
        }
        let cols = panels(
            sheet.header.len(),
            ((width - margin * 2) / (dpi * 11 / 10)).clamp(3, 12) as usize,
        );
        let rows_per = ((height - 2 * margin) / h - 4).max(1) as usize;
        let pages = sheet.rows.len().div_ceil(rows_per) * cols.len();
        let name = wide(&sheet.name);
        let info = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: name.as_ptr(),
            ..Default::default()
        };
        if StartDocW(dc, &info) <= 0 {
            return Err("打印作业未开始".into());
        }
        let face = wide("Microsoft YaHei");
        let font = CreateFontW(
            -size,
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            0,
            0,
            face.as_ptr(),
        );
        if font.is_null() {
            AbortDoc(dc);
            return Err("未能创建打印字体".into());
        }
        let mut pg = 0;
        let mut ok = true;
        let draw = |text: &str, mut rect: RECT, boxed: bool| {
            let content = wide(text);
            if boxed {
                Rectangle(dc, rect.left, rect.top, rect.right, rect.bottom);
            }
            rect.left += dpi / 32;
            rect.right -= dpi / 32;
            DrawTextW(
                dc,
                content.as_ptr(),
                -1,
                &mut rect,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
        };
        'printing: for chunk in sheet.rows.chunks(rows_per) {
            for fields in &cols {
                pg += 1;
                if StartPage(dc) <= 0 {
                    ok = false;
                    break 'printing;
                }
                let old = SelectObject(dc, font);
                let title = format!("统材助手  /  {}      核对稿     {pg} / {pages}", sheet.name);
                draw(
                    &title,
                    RECT {
                        left: margin,
                        top: margin,
                        right: width - margin,
                        bottom: margin + h,
                    },
                    false,
                );
                draw(
                    &sheet.subtitle,
                    RECT {
                        left: margin,
                        top: margin + h,
                        right: width - margin,
                        bottom: margin + 2 * h,
                    },
                    false,
                );
                let col = (width - margin * 2) / fields.len() as i32;
                for i in 0..=chunk.len() {
                    let top = margin + (i as i32 + 2) * h;
                    for (j, index) in fields.iter().enumerate() {
                        let x = margin + j as i32 * col;
                        let text = if i == 0 {
                            sheet.header[*index].clone()
                        } else {
                            chunk[i - 1].get(*index).map(txt).unwrap_or_default()
                        };
                        draw(
                            &text,
                            RECT {
                                left: x,
                                top,
                                right: x + col + 1,
                                bottom: top + h + 1,
                            },
                            true,
                        );
                    }
                }
                SelectObject(dc, old);
                if EndPage(dc) <= 0 {
                    ok = false;
                    break 'printing;
                }
            }
        }
        DeleteObject(font);
        if !ok {
            AbortDoc(dc);
            return Err("打印未完成".into());
        }
        if EndDoc(dc) <= 0 {
            return Err("系统未接收完整打印任务".into());
        }
    }
    Ok(true)
}
#[cfg(not(windows))]
pub fn print(_: &Sheet) -> Result<bool> {
    Err("打印需要 Windows 桌面".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_columns_have_a_panel_and_reference() {
        for count in 1..32 {
            for limit in 3..12 {
                let p = panels(count, limit);
                assert!(p.iter().all(|v| v.len() <= limit));
                assert!(p.iter().skip(1).all(|v| v.starts_with(&[0, 1])));
                let indices: Vec<_> = p
                    .iter()
                    .enumerate()
                    .flat_map(|(i, v)| v.iter().skip(if i == 0 { 0 } else { 2 }).copied())
                    .collect();
                assert_eq!(indices, (0..count).collect::<Vec<_>>());
            }
        }
    }
}
