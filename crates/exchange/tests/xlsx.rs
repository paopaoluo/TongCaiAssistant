mod support;
use calamine::{Data, Reader, Xlsx};
use serde_json::Value;
use std::io::{Cursor, Read, Write};
use support::Input;
use tc_exchange::{Sheet, read_equipment, read_rows, xlsx};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

fn book(sheets: &[Sheet]) -> Input {
    Input::new("xlsx", &xlsx(sheets).unwrap())
}

fn equipment(name: &str, tag: &str) -> Sheet {
    let header = [
        "设备位号",
        "设备名称",
        "直径mm",
        "直筒高度mm",
        "椭圆封头个数",
        "平封头个数",
        "设备台数",
        "保温代号",
        "保温厚度mm",
        "介质温度℃",
        "封头面积m²/台",
        "核定总面积m²",
        "核定总体积m³",
        "核定保护面积m²",
        "隔热层数",
    ];
    let row = vec![
        tag.into(),
        "演示罐".into(),
        1000.into(),
        3000.into(),
        2.into(),
        0.into(),
        1.into(),
        "H".into(),
        40.into(),
        35.into(),
        "1.20".into(),
        "12.0001".into(),
        "1.2345".into(),
        "13.0002".into(),
        2.into(),
    ];
    Sheet::new(
        name,
        header.iter().map(|s| (*s).into()).collect(),
        vec![row],
    )
}

/// Deliberately exercise both valid and malformed XML not produced by the writer.
fn raw_workbook(worksheets: &[(&str, &str)], shared: Option<&str>) -> Input {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut add = |path: &str, content: &str| {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    };
    let mut wb = String::from(
        r#"<workbook xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>"#,
    );
    let mut rels = String::from("<Relationships>");
    for (i, (name, xml)) in worksheets.iter().enumerate() {
        wb.push_str(&format!(r#"<sheet name="{name}" r:id="r{i}"/>"#));
        rels.push_str(&format!(
            r#"<Relationship Id="r{i}" Target="/xl/worksheets/s{i}.xml"/>"#
        ));
        add(&format!("xl/worksheets/s{i}.xml"), xml);
    }
    wb.push_str("</sheets></workbook>");
    rels.push_str("</Relationships>");
    add("xl/workbook.xml", &wb);
    add("xl/_rels/workbook.xml.rels", &rels);
    if let Some(s) = shared {
        add("xl/sharedStrings.xml", s);
    }
    Input::new("xlsx", &zip.finish().unwrap().into_inner())
}

#[test]
fn workbook_keeps_numeric_cells_literal_text_and_all_print_metadata() {
    let mut s = Sheet::new(
        "示例&核对",
        ["位号", "数量", "备注", "内容", "保留文字", "地址"]
            .map(String::from)
            .to_vec(),
        vec![
            vec![
                "0003".into(),
                12.5.into(),
                "=2+3".into(),
                "<阀门>&\"甲\"".into(),
                "_x0041_".into(),
                "https://example.org".into(),
            ],
            vec![
                "A".into(),
                0.0385.into(),
                "甲\r\n乙\u{1}".into(),
                "空 格".into(),
                "  余量  ".into(),
                Value::Null,
            ],
        ],
    );
    s.subtitle = "功能核对".into();
    let bytes = xlsx(&[s]).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let mut xml = String::new();
    archive
        .by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    for marker in [
        "state=\"frozen\"",
        "topLeftCell=\"B4\"",
        "autoFilter ref=\"A3:F5\"",
        "A1:F1",
        "A2:F2",
        "landscape",
        "paperSize=\"9\"",
    ] {
        assert!(xml.contains(marker), "{marker}");
    }
    assert!(!xml.contains("<f>") && !xml.contains("<hyperlink"));
    assert!(
        !archive
            .file_names()
            .flatten()
            .any(|n| n.contains("vbaProject") || n.contains("externalLinks"))
    );
    let mut independent = Xlsx::new(Cursor::new(&bytes)).unwrap();
    let range = independent.worksheet_range("示例&核对").unwrap();
    assert_eq!(range.get_value((3, 1)), Some(&Data::Float(12.5)));
    assert_eq!(range.get_value((3, 2)), Some(&Data::String("=2+3".into())));
    assert!(
        independent
            .worksheet_formula("示例&核对")
            .unwrap()
            .is_empty()
    );
    let f = Input::new("XLSX", &bytes);
    let rows = read_rows(&f, &[]).unwrap();
    assert_eq!(rows[0][0], "示例&核对");
    assert_eq!(rows[1][0], "功能核对");
    assert_eq!(
        rows[3],
        [
            "0003",
            "12.5",
            "=2+3",
            "<阀门>&\"甲\"",
            "_x0041_",
            "https://example.org"
        ]
    );
    assert_eq!(rows[4], ["A", "0.0385", "甲\n乙", "空 格", "  余量  ", ""]);
}

#[test]
fn single_column_and_beyond_z_tables_work_and_invalid_structures_fail() {
    let single = Sheet::new("单列", vec!["列".into()], vec![]);
    let f = book(std::slice::from_ref(&single));
    assert_eq!(read_rows(&f, &["未指定"]).unwrap()[2], ["列"]);
    let wide = Sheet::new(
        "宽表",
        (0..32).map(|i| format!("列{i}")).collect(),
        vec![(0..32).map(Value::from).collect()],
    );
    let rows = read_rows(&book(&[wide]), &[]).unwrap();
    assert_eq!(rows[3][26], "26");
    assert_eq!(rows[3][31], "31");
    assert!(xlsx(&[]).is_err());
    assert!(xlsx(&[Sheet::default()]).is_err());
    assert!(xlsx(&[single.clone(), single.clone()]).is_err());
    let mut broken = single;
    broken.rows.push(vec![1.into(), 2.into()]);
    assert!(xlsx(&[broken]).unwrap_err().contains("数据列"));
}

#[test]
fn exact_names_win_then_unique_type_specific_header_candidates() {
    let other = Sheet::new(
        "设备一览",
        vec!["设备位号".into(), "设备名称".into(), "技术规格".into()],
        vec![vec!["X".into(), "其他".into(), "小".into()]],
    );
    let target = equipment("设计条件", "V-1");
    let named = equipment("设备保温条件", "V-2");
    let f = book(&[other.clone(), target.clone(), named.clone()]);
    let rows = read_equipment(&f).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["设备位号"], "V-2");
    assert_eq!(rows[0]["直径"], "1000");
    assert_eq!(rows[0]["椭圆封头"], "2");
    assert_eq!(rows[0]["核定面积"], "12.0001");
    assert_eq!(rows[0]["核定体积"], "1.2345");
    assert_eq!(rows[0]["保护面积"], "13.0002");
    assert_eq!(rows[0]["封头保温面积"], "1.20");
    assert_eq!(rows[0]["层数"], "2");
    let f = book(&[other, target.clone()]);
    assert_eq!(read_equipment(&f).unwrap()[0]["设备位号"], "V-1");
    let f = book(&[target.clone(), equipment("设计条件二", "V-3")]);
    assert!(read_equipment(&f).unwrap_err().contains("多张"));
    assert!(read_rows(&f, &[]).unwrap_err().contains("多张"));
    assert!(read_rows(&f, &["未知"]).unwrap_err().contains("未找到"));
    let f = book(&[named, equipment("设备保温表", "V-3")]);
    assert!(read_equipment(&f).unwrap_err().contains("多张"));
    let mut conflict = target;
    conflict.header.push("设备位号".into());
    let f = book(&[conflict]);
    assert!(read_equipment(&f).unwrap_err().contains("重复"));
}

#[test]
fn distinguish_database_templates_and_sheet_aliases() {
    let tab = |title: &str, last: &str| {
        Sheet::new(title, vec!["表名".into(), "DN".into(), last.into()], vec![])
    };
    let f = book(&[
        tab("自建甲", "壁厚"),
        tab("自建乙", "厚度"),
        tab("自建丙", "螺栓规格"),
    ]);
    for (wanted, title) in [
        ("管子壁厚管理器", "自建甲"),
        ("垫片厚度", "自建乙"),
        ("螺栓螺母管理器", "自建丙"),
    ] {
        assert_eq!(read_rows(&f, &[wanted]).unwrap()[0][0], title);
    }
}

#[test]
fn xml_supports_sparse_columns_rich_text_entities_and_raw_decimal_strings() {
    let sst = r#"<sst><si><r><t>管</t></r><r><t>号</t></r><rPh><t>annotation</t></rPh></si><si><t>甲&amp;乙</t></si></sst>"#;
    let xml = r#"<x:worksheet xmlns:x="urn:example"><x:sheetData>
        <x:row r="2"><x:c r="A2" t="s"><x:v>0</x:v></x:c><x:c r="C2" t="inlineStr"><x:is><x:t>计&#x5165;量</x:t></x:is></x:c></x:row>
        <x:row r="3"><x:c r="A3" t="s"><x:v>1</x:v></x:c><x:c r="C3"><x:v>0.2890</x:v></x:c>
        <x:c t="inlineStr"><x:is><x:r><x:t><![CDATA[<M>]]></x:t></x:r><x:r><x:t> &amp; 2</x:t></x:r></x:is></x:c></x:row>
        </x:sheetData></x:worksheet>"#;
    let file = raw_workbook(&[("试算", xml)], Some(sst));
    assert_eq!(
        read_rows(&file, &[]).unwrap(),
        vec![
            vec!["管号", "", "计入量"],
            vec!["甲&乙", "", "0.2890", "<M> & 2"]
        ]
    );
}

#[test]
fn reject_cached_and_empty_formulas_error_cells_bad_indices_and_duplicate_references() {
    for (cell, reason) in [
        (r#"<c r="C4"><f>500+500</f><v>1000</v></c>"#, "公式"),
        (r#"<c r="C4"><f t="shared" si="0"/><v>0</v></c>"#, "公式"),
        (r#"<c r="C4" t="e"><v>#VALUE!</v></c>"#, "错误"),
        (r#"<c r="C4" t="s"><v>12345</v></c>"#, "索引"),
        (r#"<c r="C4"/><c r="C4"><v>1</v></c>"#, "重复"),
        (r#"<c r="C4"><v>1</v><v>2</v></c>"#, "重复"),
        (
            r#"<c r="C4" t="inlineStr"><is><t>甲</t></is><v>3</v></c>"#,
            "冲突",
        ),
        (r#"<c r="C4"><v>NaN</v></c>"#, "数值"),
    ] {
        let xml =
            format!(r#"<worksheet><sheetData><row r="4">{cell}</row></sheetData></worksheet>"#);
        let file = raw_workbook(&[("目标", &xml)], None);
        let err = read_rows(&file, &[]).unwrap_err();
        assert!(
            err.contains("目标") && err.contains("C4") && err.contains(reason),
            "{err}"
        );
    }
}

#[test]
fn unrelated_formula_sheet_does_not_poison_a_valid_import() {
    let formula = r#"<worksheet><sheetData><row><c r="A1"><f>1+2</f><v>3</v></c></row></sheetData></worksheet>"#;
    let body = r#"<worksheet><sheetData><row><c t="inlineStr"><is><t>DN</t></is></c><c t="inlineStr"><is><t>壁厚</t></is></c></row></sheetData></worksheet>"#;
    let file = raw_workbook(&[("试算", formula), ("管材", body)], None);
    assert_eq!(read_rows(&file, &["管材"]).unwrap()[0], ["DN", "壁厚"]);
    assert_eq!(
        read_rows(&file, &["管子壁厚表"]).unwrap()[0],
        ["DN", "壁厚"]
    );
    assert!(read_rows(&file, &["试算"]).unwrap_err().contains("公式"));
}

#[test]
fn xml_bounds_and_unsupported_structures_fail_without_allocating_empty_columns() {
    let long = format!(
        "<worksheet><sheetData><row><c t=\"inlineStr\"><is><t>{}</t></is></c></row></sheetData></worksheet>",
        "甲".repeat(8193)
    );
    for (xml, problem) in [
        (long.as_str(), "8192"),
        ("<!DOCTYPE worksheet><worksheet/>", "DOCTYPE"),
        ("<worksheet><sheetData>", "XML"),
        (
            r#"<worksheet><sheetData><row><c r="XFD1"/></row></sheetData></worksheet>"#,
            "列数过多",
        ),
        (
            r#"<worksheet><sheetData><row r="2"/><row r="2"/></sheetData></worksheet>"#,
            "重复",
        ),
        (
            r#"<worksheet><sheetData><row><c r="C2"/></row><row><c r="C2"/></row></sheetData></worksheet>"#,
            "重复",
        ),
        (
            r#"<worksheet><sheetData><row r="2"><c r="A4"/></row></sheetData></worksheet>"#,
            "行号不一致",
        ),
    ] {
        let f = raw_workbook(&[("工作表", xml)], None);
        let err = read_rows(&f, &[]).unwrap_err();
        assert!(err.contains(problem), "{err}");
    }
    assert!(read_rows(&Input::new("xlsx", b"not a workbook"), &[]).is_err());
    assert!(read_rows(&Input::new("unknown", b"hi"), &[]).is_err());
}
