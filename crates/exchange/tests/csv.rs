mod support;
use encoding_rs::{GB18030, GBK};
use support::Input;
use tc_exchange::{Sheet, csv, decode, read_equipment, read_rows};

#[test]
fn encoding_detection_handles_both_utf16_orders_and_legacy_codepages() {
    let value = "演示资料 Φ25×3";
    let mut le = vec![0xff, 0xfe];
    let mut be = vec![0xfe, 0xff];
    for u in value.encode_utf16() {
        le.extend(u.to_le_bytes());
        be.extend(u.to_be_bytes());
    }
    assert_eq!(decode(&le), value);
    assert_eq!(decode(&be), value);
    assert_eq!(decode(format!("\u{feff}{value}").as_bytes()), value);
    assert_eq!(decode(value.as_bytes()), value);
    assert_eq!(decode(&GBK.encode(value).0), value);
    assert_eq!(decode(&GB18030.encode("示例𠀀").0), "示例𠀀");
}

#[test]
fn csv_bom_quotes_multiline_and_excel_literal_prefixes() {
    let header = [
        "名称",
        "表达式",
        "邮件",
        "规格",
        "符号",
        "负数",
        "负号",
        "空值",
    ];
    let row = vec![
        "弯头,\"A\"\n第二行".into(),
        "  =1+2".into(),
        "@项".into(),
        "Φ25×3".into(),
        "+abc".into(),
        (-2.75).into(),
        "-1".into(),
        serde_json::Value::Null,
    ];
    let sheet = Sheet::new(
        "测试",
        header.iter().map(|s| (*s).into()).collect(),
        vec![row],
    );
    let bytes = csv(&sheet);
    assert!(bytes.starts_with(b"\xef\xbb\xbf"));
    let raw = std::str::from_utf8(&bytes).unwrap();
    assert!(raw.contains("\"弯头,\"\"A\"\"\n第二行\""));
    assert!(raw.contains("\"\r\n\""));
    assert!(!raw.ends_with('\n'));
    let input = Input::new("CSV", &bytes);
    let rows = read_rows(&input, &[]).unwrap();
    assert_eq!(rows[0], header);
    assert_eq!(
        rows[1],
        [
            "弯头,\"A\"\n第二行",
            "'  =1+2",
            "'@项",
            "Φ25×3",
            "'+abc",
            "-2.75",
            "'-1",
            ""
        ]
    );
}

#[test]
fn csv_skips_empty_records_and_rejects_unclosed_quotes_and_unsafe_cells() {
    let input = Input::new("csv", b"Name,Note\r\n,,\rA,\"B\r\nC\"\n\n");
    assert_eq!(
        read_rows(&input, &[]).unwrap(),
        vec![vec!["Name", "Note"], vec!["A", "B\r\nC"]]
    );
    for (data, problem) in [
        ("A,B\n1,\"2", "引号未闭合"),
        ("A,B\n1,\"2\"x", "无效字符"),
        ("A,A\n1,2", "表头重复"),
        ("A,B\n1,=1+3", "B2"),
        ("A,B\n1,#VALUE!", "错误"),
    ] {
        let input = Input::new("csv", data.as_bytes());
        let err = read_rows(&input, &[]).unwrap_err();
        assert!(err.contains(problem), "{err}");
    }
    let long = Input::new("csv", "x".repeat(8193).as_bytes());
    assert!(read_rows(&long, &[]).unwrap_err().contains("8192"));
}

#[test]
fn gbk_legacy_equipment_aliases_and_repeated_header() {
    let title = "设备位号,设备名称,直径（mm）,直筒高度 mm,保温封头个数,保温平盖个数,设备台数,保温代号,保温厚度MM,介质温度℃";
    let raw = format!(
        "演示资料\r\n{title}\r\n V-1 , 演示罐 ,800,3000,2,0,1,H,40,25\r\n{title}\r\nV-2,换热器,400,2000,0,2,1,C,20,-5"
    );
    let file = Input::new("csv", &GBK.encode(&raw).0);
    let eq = read_equipment(&file).unwrap();
    assert_eq!(eq.len(), 2);
    assert_eq!(eq[0]["设备位号"], "V-1");
    assert_eq!(eq[0]["设备名称"], "演示罐");
    assert_eq!(eq[0]["椭圆封头"], "2");
    assert_eq!(eq[1]["平封头"], "2");
    assert_eq!(eq[1]["介质温度"], "-5");
    assert_eq!(eq[0]["直径"], "800");
}

#[test]
fn duplicate_missing_tags_and_ambiguous_equipment_aliases_are_rejected() {
    let title =
        "设备位号,设备名称,直径,直筒高度,椭圆封头,平封头,设备台数,保温代号,保温厚度,介质温度";
    let row = "V-1,罐,1000,2000,2,0,1,H,30,25";
    for (raw, problem) in [
        (format!("{title}\n{row}\nv-1,泵,1,2,0,0,1,H,10,60"), "重复"),
        (format!("{title}\n{row}\n,泵,1,2,0,0,1,H,10,60"), "缺少位号"),
        (format!("{title},台数\n{row},2"), "多个表头"),
        (format!("{title},设备位号\n{row},V-2"), "重复"),
        (format!("{title}\n{row},多余数据"), "超出表头"),
        (
            format!("{title}\nV-1,设备\"甲,1000,2000,2,0,1,H,30,25"),
            "引号位置",
        ),
        (title.to_owned(), "没有设备记录"),
        ("设备位号,设备名称\nV-1,罐".into(), "设备保温表"),
    ] {
        let f = Input::new("csv", raw.as_bytes());
        let err = read_equipment(&f).unwrap_err();
        assert!(err.contains(problem), "{err}");
    }
}
