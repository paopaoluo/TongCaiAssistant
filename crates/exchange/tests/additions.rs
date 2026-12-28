use serde_json::json;
use tc_exchange::{Sheet, dxf, legacy_text, read_equipment, xlsx};
#[test]
fn manual_and_geometry_do_not_silently_lose_a_row() {
    for (cat, key, name) in [
        ("PINS", "GDGRCL", "管道绝热表"),
        ("EINS", "SBGRCL", "设备绝热表"),
    ] {
        let mut p = json!({"name":"测试工程","auxAudit":{}});
        p["auxAudit"][cat] = json!([{"tag":"A-1","spec":"X","name":"几何项","area":"4","volume":"0.35","length":"2"}]);
        let r = json!({"usable":[{"source":"a","cat":cat,"tag":"A-1","name":"几何项","qty":0.35,"unit":"m³"},{"cat":cat,"tag":"A-2","name":"手工补项","qty":3.2,"unit":"m³"}],"stale":[]});
        assert!(legacy_text(&p, &r, key).unwrap_err().contains("1 条"));
        let drawing = String::from_utf8(dxf(&p, &r, name).unwrap()).unwrap();
        for expected in ["几何项", "手工补项", "3.2"] {
            assert!(drawing.contains(expected), "{name} {expected}")
        }
    }
}
#[test]
fn reject_moved_columns_in_a_repeated_header() {
    let fields = "设备位号 设备名称 直径 直筒高度 椭圆封头 平封头 台数 保温代号 保温厚度 介质温度"
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut header = fields.clone();
    header.swap(4, 6);
    let data = vec![
        json!("V-1"),
        json!("样品"),
        json!(200),
        json!(500),
        json!(1),
        json!(0),
        json!(2),
        json!("H"),
        json!(44),
        json!(45),
    ];
    let doc = Sheet::new(
        "设备保温条件",
        fields,
        vec![
            header.into_iter().map(serde_json::Value::from).collect(),
            data,
        ],
    );
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("equipment.xlsx");
    std::fs::write(&file, xlsx(&[doc]).unwrap()).unwrap();
    assert!(read_equipment(&file).unwrap_err().contains("表头"));
}
