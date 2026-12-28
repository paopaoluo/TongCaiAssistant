use encoding_rs::GBK;
use serde_json::{Value, json};
use std::collections::HashSet;
use tc_exchange::{dxf, dxf_tags, legacy_text};

fn fixed(p: &Value, r: &Value, key: &str, width: usize) -> Vec<Vec<String>> {
    let data = legacy_text(p, r, key).unwrap();
    assert!(!data.starts_with(&[0xef, 0xbb, 0xbf]));
    assert!(data.ends_with(b"\r\n"));
    let body = GBK
        .decode_without_bom_handling_and_without_replacement(&data)
        .unwrap();
    body.strip_suffix("\r\n")
        .unwrap()
        .split("\r\n")
        .map(|line| {
            let cells: Vec<String> = line.split(';').map(str::to_string).collect();
            assert_eq!(cells.len(), width, "{key} {line}");
            cells
        })
        .collect()
}

fn draw(p: &Value, r: &Value, name: &str) -> String {
    String::from_utf8(dxf(p, r, name).unwrap()).unwrap()
}

#[test]
fn all_five_interfaces_have_fixed_columns_and_preserve_independent_quantities() {
    let p = json!({"lines":[{"id":"L","tag":"P-001-25-X"}],"auxAudit":{
        "PINS":[{"tag":"P-001-25-X-H","ins":"H","area":"0.2890","volume":"0.0130","length":"0","spec":"φ40×2"}],
        "EINS":[{"tag":"V-01","description":"演示罐","spec":"Ø800","count":2,"temp":"-5","ins":"C","layers":"2","thickness":"60"}]
    }});
    let item = json!({"cat":"AGZ","name":"演示管","spec":"Φ48×3","qty":2.5,"adjusted":2.75,
        "weight":"2","unit":"m","standard":"标甲","material":"甲材","strength":"甲级","note":"甲;乙!\n丙45° m² m³","lineId":"L"});
    let r = json!({"usable":[item],"totals":[item],"features":[{"tag":"P-001-25-X","管道规格":"Φ48×3","grade":"X","压力管道代号":"演示","流程尾号":"001","备注":"校核"}]});
    for (key, heading, n, kg) in [
        ("ZCL", "管子", "2.75", "5.5"),
        ("FCL", "P-001-25-X", "2.5", "5"),
    ] {
        let rows = fixed(&p, &r, key, 9);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][1], heading);
        assert_eq!(
            rows[1],
            [
                "",
                "演示管",
                "%%C48X3",
                "甲材",
                n,
                "m",
                "2",
                kg,
                "标甲 甲；乙！ 丙45%%D m2 m3 甲级"
            ]
        );
    }
    let features = fixed(&p, &r, "GDTXB", 24);
    assert_eq!(
        &features[0][..5],
        ["1", "P-001-25-X", "%%C48X3", "X", "演示"]
    );
    assert_eq!(&features[0][22..], ["001", "校核"]);
    let pipe = fixed(&p, &r, "GDGRCL", 12);
    assert_eq!(&pipe[0][..4], ["1", "P-001-25-X", "%%C40X2", "0"]);
    assert_eq!(&pipe[0][9..11], ["0.2890", "0.0130"]);
    let eq = fixed(&p, &r, "SBGRCL", 13);
    assert_eq!(
        &eq[0][..7],
        ["1", "V-01", "演示罐", "%%C800", "2", "-5", "C"]
    );
}

#[test]
fn all_material_groups_and_insulation_subgroups_keep_their_headings() {
    let p = json!({"hideZeros":true});
    let mut totals = Vec::new();
    for cat in [
        "PINS", "EINS", "NUT", "GSK", "FFL", "AGZ", "CWT", "BFM", "DGJ", "EQT", "BLT", "COAT",
    ] {
        totals.push(json!({"cat":cat,"name":cat,"adjusted":1,"strength":"等级"}));
    }
    totals.push(json!({"cat":"PINS","cold":true,"name":"低温","adjusted":2}));
    totals.push(json!({"cat":"AGZ","name":"不计","adjusted":0}));
    let rows = fixed(&p, &json!({"totals":totals}), "ZCL", 9);
    let heads: Vec<&str> = rows
        .iter()
        .filter(|r| !r[0].is_empty())
        .map(|r| r[1].as_str())
        .collect();
    assert_eq!(
        heads,
        [
            "管子",
            "阀门",
            "管件",
            "法兰",
            "法兰紧固件",
            "保温材料",
            "设备保温材料",
            "管道保温材料",
            "管道保冷材料",
            "防腐材料"
        ]
    );
    assert_eq!(rows.iter().find(|r| r[1] == "BLT").unwrap()[3], "等级");
    assert!(!rows.iter().any(|r| r[1] == "不计"));
}

#[test]
fn stale_empty_unknown_and_unencodable_outputs_never_create_bad_records() {
    let p = json!({});
    let stale = json!({"stale":["PINS","EINS"]});
    for (key, title) in [("GDGRCL", "管道绝热表"), ("SBGRCL", "设备绝热表")] {
        assert!(legacy_text(&p, &stale, key).unwrap_err().contains("刷新"));
        assert!(dxf(&p, &stale, title).unwrap_err().contains("刷新"));
        assert!(legacy_text(&p, &json!({}), key).unwrap().is_empty());
    }
    assert!(legacy_text(&p, &stale, "COAT").is_err());
    assert!(dxf(&p, &stale, "未知").is_err());
    let report = json!({"features":[{"tag":"含😀的位号"}]});
    assert!(
        legacy_text(&p, &report, "GDTXB")
            .unwrap_err()
            .contains("GBK")
    );
    assert!(draw(&p, &report, "管道特性表").contains("含😀的位号"));
}

#[test]
fn insulation_manual_rows_are_drawable_but_not_invented_in_legacy_audits() {
    let p = json!({"name":"项目甲"});
    let r = json!({"usable":[{"cat":"PINS","name":"手填隔热","qty":2},{"cat":"COAT","name":"试算涂料","qty":3}]});
    assert!(legacy_text(&p, &r, "GDGRCL").unwrap().is_empty());
    assert!(draw(&p, &r, "管道绝热表").contains("手填隔热"));
    assert!(draw(&p, &r, "管道防腐表").contains("试算涂料"));
}

#[test]
fn dxf_pages_use_first_and_continuation_capacities_without_lost_rows() {
    for (title, count) in [
        ("总材料表", 120),
        ("管段材料表", 120),
        ("管道特性表", 67),
        ("管道绝热表", 100),
        ("设备绝热表", 100),
        ("管道防腐表", 57),
    ] {
        let items:Vec<_>=(1..=count).map(|i|json!({"name":format!("材料{i}"),"tag":format!("位号{i}"),"cat":"AGZ","lineId":"L","qty":1,"adjusted":1})).collect();
        let p =
            json!({"lines":[{"id":"L","tag":"P-1-25-X"}],"auxAudit":{"PINS":items,"EINS":items}});
        let r = json!({"totals":items,"usable":if title=="管道防腐表"{
            items.iter().map(|x|json!({"cat":"COAT","name":x["name"]})).collect::<Vec<_>>()
        }else{items.clone()},"features":items});
        let content = draw(&p, &r, title);
        for page in 1..=3 {
            assert_eq!(
                content.matches(&format!("第 {page} / 3 页")).count(),
                1,
                "{title}"
            );
        }
        let label = if matches!(title, "总材料表" | "管段材料表" | "管道防腐表") {
            "材料"
        } else {
            "位号"
        };
        for i in 1..=count {
            assert_eq!(
                content.matches(&format!("\r\n{label}{i}\r\n")).count(),
                1,
                "{title} {i}"
            );
        }
    }
}

#[test]
fn drawing_uses_valid_group_pairs_unique_handles_and_safe_text() {
    let p = json!({"name":"工程甲","sample":true});
    let r = json!({"features":[{"tag":"Q-1-25-X","管道规格":"%%c25","备注":"试验\r\n0\nENDSEC\\a\u{0}"}]});
    let data = draw(&p, &r, "管道特性表");
    assert!(data.contains("AC1021") && data.contains("示例") && data.contains("Φ25"));
    assert!(data.ends_with("EOF\r\n") && !data.contains("@@"));
    assert!(!data.contains('\0') && !data.contains("\\a"));
    assert!(data.replace("\r\n", "").find(['\n', '\r']).is_none());
    let lines: Vec<_> = data.lines().collect();
    assert_eq!(lines.len() % 2, 0);
    let mut handles = HashSet::new();
    let mut objects = 0;
    let mut in_entities = false;
    for pair in lines.as_chunks::<2>().0 {
        let group = pair[0].trim().parse::<i32>().unwrap();
        match (group, pair[1]) {
            (2, "ENTITIES") => in_entities = true,
            (0, "ENDSEC") => in_entities = false,
            (0, entity) if in_entities => {
                assert!(matches!(entity, "TEXT" | "LINE"));
                objects += 1;
            }
            (5, h) if in_entities => {
                assert!(handles.insert(u64::from_str_radix(h, 16).unwrap()));
            }
            _ => {}
        }
    }
    assert!(objects > 100);
    assert_eq!(objects, handles.len());
    assert_eq!(dxf_tags(&data), ["Q-1-25-X"]);
}

#[test]
fn dxf_tag_extraction_decodes_mtext_and_skips_block_definitions_and_binary_input() {
    let input = "\u{feff}0\nSECTION\n2\nBLOCKS\n0\nTEXT\n1\nX-011-25-A\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nMTEXT\n3\n{\\fArial;Q-10-\n1\n200-X}\\PQ－11－25－Y\n0\nATTRIB\n1\nQ-12-25-\\U+7532\n0\nTEXT\n1\n无关文字\n0\nTEXT\n1\nQ-13-25-Y\n0\nENDSEC\n0\nEOF\n";
    for sep in ["\n", "\r", "\r\n"] {
        assert_eq!(
            dxf_tags(&input.replace('\n', sep)),
            ["Q-10-200-X", "Q－11－25－Y", "Q-12-25-甲", "Q-13-25-Y"]
        );
    }
    for prefix in ["AutoCAD Binary DXF", "AC1027"] {
        assert!(dxf_tags(&format!("{prefix}\n{input}")).is_empty());
    }
}

#[test]
fn long_pipe_identifiers_round_trip_without_losing_the_insulation_field() {
    for tag in [
        "STEAM-123456789012345-80-GXX-H".to_owned(),
        format!(
            "{}-{}-80-{}-{}",
            "A".repeat(70),
            "B".repeat(70),
            "G".repeat(70),
            "H".repeat(70)
        ),
    ] {
        let p = json!({"lines":[{"id":"L","tag":tag}],
            "auxAudit":{"PINS":[{"tag":tag,"ins":tag.rsplit('-').next().unwrap()}]}});
        let r = json!({"usable":[{"lineId":"L","cat":"AGZ","name":"管子","qty":1},
                                    {"cat":"COAT","tag":tag,"name":"底漆","qty":2}],
                       "features":[{"tag":tag}]});
        for title in ["管段材料表", "管道特性表", "管道绝热表", "管道防腐表"] {
            let content = draw(&p, &r, title);
            assert_eq!(dxf_tags(&content), std::slice::from_ref(&tag), "{title}");
        }
        let legacy = fixed(&p, &r, "GDGRCL", 12);
        assert_eq!(legacy[0][1], tag.rsplit_once('-').unwrap().0);
    }
}

#[test]
fn custom_insulation_position_does_not_strip_a_matching_grade_in_legacy_cad() {
    let p = json!({"order":["media","ins","seq","dn","grade"],
        "auxAudit":{"PINS":[{"tag":"P-H-001-25-H","ins":"H"}]}});
    let old = fixed(&p, &json!({}), "GDGRCL", 12);
    assert_eq!(old[0][1], "P-001-25-H");
    assert_eq!(old[0][5], "H");
    assert_eq!(
        dxf_tags(&draw(&p, &json!({}), "管道绝热表")),
        ["P-H-001-25-H"]
    );
}
