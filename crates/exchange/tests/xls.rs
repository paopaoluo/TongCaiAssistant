//! Build small BIFF8 compound documents entirely in memory. No private workbook is needed.
mod support;
use cfb::CompoundFile;
use std::io::{Cursor, Write};
use support::Input;
use tc_exchange::{equipment_headers, read_equipment, read_equipment_list, read_rows};

fn record(out: &mut Vec<u8>, kind: u16, body: &[u8]) {
    out.extend(kind.to_le_bytes());
    out.extend(u16::try_from(body.len()).unwrap().to_le_bytes());
    out.extend(body);
}

fn begin(stream_type: u16) -> Vec<u8> {
    let mut body = vec![0u8; 16];
    body[..2].copy_from_slice(&0x600u16.to_le_bytes());
    body[2..4].copy_from_slice(&stream_type.to_le_bytes());
    let mut out = Vec::new();
    record(&mut out, 0x809, &body);
    out
}

fn workbook(sheets: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut stream = begin(5);
    record(&mut stream, 0x42, &1200u16.to_le_bytes());
    let mut positions = Vec::new();
    for (name, _) in sheets {
        let mut info = vec![0u8; 6];
        info.push(name.encode_utf16().count() as u8);
        info.push(1);
        info.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
        positions.push(stream.len() + 4);
        record(&mut stream, 0x85, &info);
    }
    record(&mut stream, 0x0a, &[]);
    for (pos, (_, sheet)) in positions.into_iter().zip(sheets) {
        let start = stream.len() as u32;
        stream[pos..pos + 4].copy_from_slice(&start.to_le_bytes());
        stream.extend(begin(0x10));
        stream.extend(sheet);
        record(&mut stream, 0x0a, &[]);
    }
    let mut ole = CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    ole.create_stream("Workbook")
        .unwrap()
        .write_all(&stream)
        .unwrap();
    ole.into_inner().into_inner()
}

fn cell(row: u16, col: u16) -> Vec<u8> {
    [row, col, 0]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn label(sheet: &mut Vec<u8>, row: u16, col: u16, text: &str) {
    let mut b = cell(row, col);
    b.extend((text.encode_utf16().count() as u16).to_le_bytes());
    b.push(1);
    b.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    record(sheet, 0x204, &b);
}

fn equipment_sheet() -> Vec<u8> {
    let mut sheet = Vec::new();
    for (i, v) in [
        "设备位号",
        "设备名称",
        "直径 mm",
        "直筒高度 mm",
        "保温封头个数",
        "保温平盖个数",
        "设备台数",
        "保温代号",
        "保温厚度",
        "介质温度",
    ]
    .iter()
    .enumerate()
    {
        label(&mut sheet, 0, i as u16, v);
    }
    for (i, tag) in ["V-001", "V-002"].iter().enumerate() {
        let row = 1 + i as u16;
        label(&mut sheet, row, 0, tag);
        label(&mut sheet, row, 1, "合成设备");
        let mut diameter = cell(row, 2);
        diameter.extend(850.5f64.to_le_bytes());
        record(&mut sheet, 0x203, &diameter);
        for (col, value) in [(3, 2500), (4, 1), (5, 0), (6, 2), (8, 45), (9, -5)] {
            let mut rk = cell(row, col);
            rk.extend((value * 4i32 + 2).to_le_bytes());
            record(&mut sheet, 0x27e, &rk);
        }
        label(&mut sheet, row, 7, "H");
    }
    sheet
}

#[test]
fn biff8_equipment_filters_unrelated_inventory_and_reads_rk_numbers() {
    let mut inventory = Vec::new();
    for (i, v) in [
        "序号",
        "设备位号",
        "设备名称",
        "设备规格",
        "设备数量",
        "型号",
        "单重",
        "材质",
        "总重",
        "功率",
        "备注",
    ]
    .iter()
    .enumerate()
    {
        label(&mut inventory, 0, i as u16, v);
    }
    let bytes = workbook(&[
        ("Sheet1", equipment_sheet()),
        ("Sheet2", inventory),
        ("Sheet3", vec![]),
    ]);
    let f = Input::new("XLS", &bytes);
    let rows = read_equipment(&f).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["设备位号"], "V-001");
    assert_eq!(rows[0]["设备名称"], "合成设备");
    assert_eq!(rows[0]["直径"], "850.5");
    assert_eq!(rows[0]["直筒高度"], "2500");
    assert_eq!(rows[0]["台数"], "2");
    assert_eq!(rows[1]["设备位号"], "V-002");
    assert_eq!(rows[1]["保温厚度"], "45");
    assert_eq!(rows[1]["介质温度"], "-5");
    assert_eq!(read_rows(&f, &["Sheet2"]).unwrap()[0][1], "设备位号");
    assert!(
        read_rows(&f, &["Sheet1", "Sheet2"])
            .unwrap_err()
            .contains("多张")
    );
    assert!(read_rows(&Input::new("xls", &bytes[..511]), &[]).is_err());
    assert!(read_rows(&Input::new("xls", &[0u8; 4096]), &[]).is_err());
}

#[test]
fn biff8_does_not_use_formula_cache_or_excel_errors() {
    let mut formula = cell(3, 2);
    formula.extend(7f64.to_le_bytes());
    formula.extend([0u8; 6]);
    formula.extend([3, 0, 0x1e, 7, 0]); // cached seven and PtgInt(7).
    let mut error = cell(3, 2);
    error.extend([0x07, 1]);
    for (id, content, expected) in [(0x06, formula, "公式"), (0x205, error, "错误")] {
        let mut sheet = Vec::new();
        record(&mut sheet, id, &content);
        let bytes = workbook(&[("问题表", sheet), ("目标表", equipment_sheet())]);
        let f = Input::new("xls", &bytes);
        let err = read_rows(&f, &["问题表"]).unwrap_err();
        assert!(err.contains("C4") && err.contains(expected), "{err}");
        assert_eq!(read_rows(&f, &["目标表"]).unwrap().len(), 3);
    }
}

#[test]
fn multiple_biff8_equipment_sheets_require_a_unique_target() {
    let bytes = workbook(&[("一区", equipment_sheet()), ("二区", equipment_sheet())]);
    let f = Input::new("xls", &bytes);
    assert!(read_equipment(&f).unwrap_err().contains("多张"));
    let bytes = workbook(&[
        ("一区", equipment_sheet()),
        ("设备保温条件", equipment_sheet()),
    ]);
    assert_eq!(read_equipment(&Input::new("xls", &bytes)).unwrap().len(), 2);
}

#[test]
fn biff8_equipment_drawing_uses_its_own_sheet_and_preserves_tail_positions() {
    let mut details = Vec::new();
    for (i, key) in equipment_headers(true).iter().enumerate() {
        label(&mut details, 0, i as u16, key);
    }
    for (col, value) in [
        (0, "1"),
        (1, "A02"),
        (3, "V-01"),
        (4, "演示罐"),
        (17, "末项"),
    ] {
        label(&mut details, 1, col, value);
    }
    let bytes = workbook(&[
        ("设备保温条件", equipment_sheet()),
        ("设备明细表（制剂）", details),
    ]);
    let path = Input::new("XLS", &bytes);
    let sheet = read_equipment_list(&path, true).unwrap();
    assert_eq!(sheet.rows.len(), 1);
    assert_eq!(sheet.rows[0][1], "A02");
    assert_eq!(sheet.rows[0][3], "V-01");
    assert_eq!(sheet.rows[0][16], "");
    assert_eq!(sheet.rows[0][17], "末项");
    assert!(read_equipment_list(&path, false).is_err());
    assert_eq!(read_equipment(&path).unwrap().len(), 2);
}
