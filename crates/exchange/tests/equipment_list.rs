//! Synthetic CAD correspondence tests. No CAD process, original drawing or project is needed.
mod support;

use encoding_rs::GBK;
use serde_json::{Value, json};
use support::Input;
use tc_exchange::{
    Sheet, csv, directory_dxf, equipment_headers, equipment_list_dxf, equipment_list_text,
    read_equipment_list, xlsx,
};

fn project() -> Value {
    json!({"name":"演示工程甲","no":"P-002","revision":"B2","designer":"设计甲","sample":true})
}

fn equipment(formulation: bool, n: usize) -> Sheet {
    let name = if formulation {
        "制剂设备明细表"
    } else {
        "原料药设备明细表"
    };
    let rows = (1..=n)
        .map(|i| {
            let mut row = vec![Value::from(""); 18];
            row[0] = i.to_string().into();
            row[if formulation { 3 } else { 1 }] = format!("V-{i:03}").into();
            row[if formulation { 4 } else { 2 }] = "罐".into();
            row[8] = "1".into();
            row[9] = "台".into();
            row
        })
        .collect();
    Sheet::new(name, equipment_headers(formulation), rows)
}

#[test]
fn equipment_variants_use_separate_schemas_and_round_trip_named_workbooks() {
    let raw = equipment(false, 2);
    let formulation = equipment(true, 1);
    assert_eq!(raw.header.len(), 18);
    assert_eq!(&raw.header[1..4], ["设备位号", "设备名称", "技术规格"]);
    assert_eq!(&raw.header[10], "主要介质");
    assert_eq!(&raw.header[17], "备注");
    assert_eq!(formulation.header.len(), 18);
    assert_eq!(
        &formulation.header[1..5],
        ["房间号", "房间名", "设备位号", "设备名称"]
    );
    assert_eq!(&formulation.header[14], "备注");
    for (i, name) in formulation.header.iter().enumerate().skip(15) {
        assert!(name.contains(&(i + 1).to_string()) && name.contains("待核"));
    }
    let book = Input::new("xlsx", &xlsx(&[raw.clone(), formulation.clone()]).unwrap());
    for (flavor, original) in [(false, raw), (true, formulation)] {
        for path in [&*book, &*Input::new("CSV", &csv(&original))] {
            let actual = read_equipment_list(path, flavor).unwrap();
            assert_eq!(actual.header, original.header);
            assert_eq!(actual.rows, original.rows);
            assert!(actual.subtitle.contains("核"));
        }
        assert!(read_equipment_list(&Input::new("csv", &csv(&original)), !flavor).is_err());
        assert!(equipment_list_dxf(&project(), &original, !flavor).is_err());
        assert!(equipment_list_text(&original, !flavor).is_err());
    }
}

#[test]
fn legacy_records_preserve_empty_positions_repeated_values_and_cad_symbols() {
    for flavor in [true, false] {
        let mut table = equipment(flavor, 1);
        let spec = if flavor { 5 } else { 3 };
        table.rows[0][spec] = "%%C800×2 45° 1m² 2m³".into();
        table.rows[0][if flavor { 14 } else { 17 }] = "甲,乙\r\n丙".into();
        let bytes = equipment_list_text(&table, flavor).unwrap();
        assert!(!bytes.starts_with(b"\xef\xbb\xbf"));
        let body = GBK
            .decode_without_bom_handling_and_without_replacement(&bytes)
            .unwrap();
        let record = body.strip_suffix("\r\n").unwrap();
        assert!(!record.contains(['\r', '\n']));
        assert_eq!(record.split(',').count(), 18);
        assert!(record.contains("甲，乙 丙") && record.contains("%%C800X2 45%%D 1m2 2m3"));
        for ext in ["txt", "CSV"] {
            let imported = read_equipment_list(&Input::new(ext, &bytes), flavor).unwrap();
            assert_eq!(imported.rows.len(), 1);
            assert_eq!(imported.rows[0].len(), 18);
            assert_eq!(imported.rows[0][spec], "%%C800X2 45%%D 1m2 2m3");
            assert_eq!(equipment_list_text(&imported, flavor).unwrap(), bytes);
            let drawing =
                String::from_utf8(equipment_list_dxf(&project(), &imported, flavor).unwrap())
                    .unwrap();
            assert!(drawing.contains("Φ800") && drawing.contains("45°"));
        }
        table.rows[0][spec] = "😀".into();
        assert!(
            equipment_list_text(&table, flavor)
                .unwrap_err()
                .contains("GBK")
        );
    }
}

#[test]
fn import_remaps_headers_handles_sparse_excel_rows_and_rejects_mixed_schemas() {
    let original = equipment(false, 1);
    let mut changed = original.clone();
    changed.header.swap(1, 3);
    changed.rows[0].swap(1, 3);
    changed.rows[0].truncate(10);
    changed.header[4] = "容积（m³）".into();
    let path = Input::new("XLSX", &xlsx(&[changed.clone()]).unwrap());
    assert_eq!(
        read_equipment_list(&path, false).unwrap().rows,
        original.rows
    );
    changed.rows[0].resize(18, Value::from(""));
    changed
        .rows
        .push(original.header.iter().cloned().map(Value::from).collect());
    assert!(read_equipment_list(&Input::new("csv", &csv(&changed)), false).is_err());
    let mut short = equipment(true, 1);
    short.header.truncate(15);
    short.rows[0].truncate(15);
    let path = Input::new("csv", &csv(&short));
    assert_eq!(
        read_equipment_list(&path, true).unwrap().rows,
        equipment(true, 1).rows
    );
    let input = "设备位号,设备名称,直径,直筒高度,椭圆封头,平封头,台数,保温代号,保温厚度,介质温度\r\nV-01,罐,100,200,1,0,1,H,50,80";
    for flavor in [false, true] {
        assert!(read_equipment_list(&Input::new("csv", input.as_bytes()), flavor).is_err());
        for count in [10, 15, 17, 19] {
            let text = vec!["a"; count].join(",");
            assert!(read_equipment_list(&Input::new("txt", text.as_bytes()), flavor).is_err());
        }
        let mut bad = equipment(flavor, 1);
        bad.rows[0].push("多余".into());
        assert!(equipment_list_text(&bad, flavor).is_err());
        assert!(equipment_list_dxf(&project(), &bad, flavor).is_err());
        assert!(read_equipment_list(&Input::new("csv", &csv(&bad)), flavor).is_err());
        let formula = ["=1+1", &vec!["0"; 17].join(",")].join(",");
        assert!(read_equipment_list(&Input::new("txt", formula.as_bytes()), flavor).is_err());
    }
}

#[test]
fn all_four_formulation_tail_values_have_independent_x_positions() {
    let mut sheet = equipment(true, 1);
    for (i, value) in sheet.rows[0].iter_mut().enumerate().skip(14) {
        *value = format!("尾项{}", i + 1).into();
    }
    let bytes = equipment_list_dxf(&project(), &sheet, true).unwrap();
    let drawing = String::from_utf8(bytes).unwrap();
    let mut positions = Vec::new();
    for entity in drawing.split("\r\n0\r\nTEXT\r\n").skip(1) {
        let mut x = None;
        for &[group, value] in entity.lines().collect::<Vec<_>>().as_chunks::<2>().0 {
            if group.trim() == "0" {
                break;
            }
            if group.trim() == "10" {
                x = value.parse::<f64>().ok();
            }
            if group.trim() == "1" && value.starts_with("尾项") {
                positions.push(x.unwrap());
            }
        }
    }
    assert_eq!(positions.len(), 4);
    assert!(positions.windows(2).all(|p| p[1] > p[0]));
    assert!(drawing.contains("待核") && drawing.contains("版次"));
    let err = equipment_list_text(&sheet, true).unwrap_err();
    assert!(err.contains("叠字") && err.contains("DXF"));
    sheet.rows[0][14..17].fill(Value::Null);
    let raw = equipment_list_text(&sheet, true).unwrap();
    assert_eq!(
        read_equipment_list(&Input::new("txt", &raw), true)
            .unwrap()
            .rows[0][17],
        "尾项18"
    );
}

#[test]
fn unlabelled_formulation_tail_stays_positional_and_csv_quotes_do_not_shift_data() {
    let mut table = equipment(true, 1);
    table.header.truncate(15);
    table.rows[0][4] = "合成设备，型号 \"甲,乙\"\n另一行".into();
    table.rows[0][15] = "设备名称".into();
    table.rows[0][17] = "末项".into();
    for (ext, data) in [
        ("csv", csv(&table)),
        ("xlsx", {
            let mut book = table.clone();
            book.header.resize(18, String::new());
            xlsx(&[book]).unwrap()
        }),
    ] {
        let input = read_equipment_list(&Input::new(ext, &data), true).unwrap();
        assert_eq!(input.rows, table.rows);
        assert_eq!(input.header, equipment_headers(true));
    }
}

#[test]
fn malformed_csv_records_and_invalid_matrices_are_not_silently_shifted() {
    let mut table = equipment(false, 1);
    table.rows[0].remove(5);
    assert!(read_equipment_list(&Input::new("csv", &csv(&table)), false).is_err());
    table.rows[0].push(json!({"x":1}));
    assert!(equipment_list_text(&table, false).is_err());
    assert!(equipment_list_dxf(&project(), &table, false).is_err());
    let mut fields = vec![""; 18];
    fields[0] = "001";
    fields[1] = "V-09";
    fields[2] = "\u{0}";
    assert!(read_equipment_list(&Input::new("csv", fields.join(",").as_bytes()), false).is_err());
}

#[test]
fn headerless_csv_repeated_numbers_and_quoted_multiline_data_stay_in_their_fields() {
    let mut input = equipment(false, 2);
    input.rows[0][2] = "卧式罐 \"A,B\"\r\n附件".into();
    let csv_data = csv(&input);
    let text = std::str::from_utf8(&csv_data)
        .unwrap()
        .split_once("\r\n")
        .unwrap()
        .1;
    let parsed = read_equipment_list(&Input::new("csv", text.as_bytes()), false).unwrap();
    assert_eq!(parsed.rows, input.rows);
    assert!(parsed.subtitle.contains("无表头"));
}

#[test]
fn directory_and_equipment_drawings_have_project_information_and_page_boundaries() {
    let mut p = project();
    let entries = vec![("设备绝热表".into(), 0), ("管道特性表".into(), 347)];
    let content = String::from_utf8(directory_dxf(&p, &entries).unwrap()).unwrap();
    for expected in [
        "图纸目录",
        "首页",
        "序号",
        "标题",
        "条目数",
        "设备绝热表",
        "管道特性表",
        "\r\n347\r\n",
        "示例",
        "演示工程甲",
        "P-002",
        "设计甲",
        "版次",
        "B2",
    ] {
        assert!(content.contains(expected), "{expected}");
    }
    assert!(
        String::from_utf8(directory_dxf(&p, &[]).unwrap())
            .unwrap()
            .contains("首页")
    );
    p["sample"] = false.into();
    for flavor in [false, true] {
        for (n, pages) in [(1, 1), (28, 1), (29, 2), (60, 2), (61, 3)] {
            let table = equipment(flavor, n);
            let data = String::from_utf8(equipment_list_dxf(&p, &table, flavor).unwrap()).unwrap();
            assert!(data.contains("核对稿") && data.contains("版次"));
            assert_eq!(data.matches("P-002").count(), pages);
            for page in 1..=pages {
                assert_eq!(data.matches(&format!("第 {page} / {pages} 页")).count(), 1);
            }
            for i in 1..=n {
                assert_eq!(data.matches(&format!("\r\nV-{i:03}\r\n")).count(), 1);
            }
        }
    }
}
