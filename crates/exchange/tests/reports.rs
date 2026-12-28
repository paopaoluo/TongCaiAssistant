//! V2 reporting semantics. All line IDs, grades and project data here are fictional.
use serde_json::{Value, json};
use tc_exchange::{Sheet, schedules};

fn fixture() -> (Value, Value) {
    let p = json!({
        "name":"示例工程","no":"P0","revision":"B","sample":true,"designer":"示例",
        "db":{"publicDemo":true,"name":"示例库"},"hideZeros":true,
        "lines":[
            {"id":"second","tag":"B-1-40-X","start":"左","end":"右","items":[
                {"id":"a","cat":"AGZ","qty":"002.500","unit":"m"},
                {"id":"b","cat":"BFM","qty":"0"},
                {"id":"c","cat":"CWT","qty":""},
                {"id":"d","cat":"FFL","qty":"-2"}
            ]},
            {"id":"first","tag":"A-2-80-Y","start":"甲","end":"乙","items":[]}
        ]
    });
    let r = json!({
        "issues":[{"tag":"B-1-40-X","cat":"CWT","level":"error","msg":"数量空白"},{"level":"review","msg":"核对"}],
        "totals":[
            {"cat":"AGZ","qty":3,"adjusted":0,"sources":[{"tag":"隐藏来源"}]},
            {"cat":"BFM","name":"演示阀","qty":5,"adjusted":6,"factor":1.1,"note":"手动","weight":"2.25","changed":true,"unit":"个",
             "sources":[{"tag":"B-1-40-X","qty":2,"ref":"表一"},{"tag":"A-2-80-Y","qty":3,"ref":"表二"}]},
            {"cat":"PINS","qty":0.0385,"adjusted":0.0385,"unit":"m³","sources":[{"tag":"示例保温","qty":0.0385}]}
        ],
        "usable":[
            {"lineId":"first","tag":"A-2-80-Y","cat":"AGZ","dn":"80","qty":3},
            {"lineId":"second","tag":"B-1-40-X","cat":"NUT","dn":"20","qty":8},
            {"lineId":"second","tag":"B-1-40-X","cat":"AGZ","dn":"100","qty":7},
            {"lineId":"second","tag":"B-1-40-X","cat":"BLT","dn":"20","qty":4},
            {"lineId":"second","tag":"B-1-40-X","cat":"AGZ","dn":"20","qty":2.5,"weight":"2.125","ref":"示例库"},
            {"cat":"PINS","tag":"示例保温","qty":0.0385,"unit":"m³","name":"演示层"}
        ],
        "features":[{"tag":"A-2-80-Y","start":"甲","end":"乙","工作压力":"0.3","试验压力":"0.4","备注":"试算"}],
        "held":[{"tag":"B-1-40-X","cat":"FFL","qty":"-2","id":"d","name":"不应汇总","hold":"数量无效"}],
        "fits":[{"auto":true,"basis":1,"bolt":4,"nut":8,"state":"示例"}],
        "draft":[{"cat":"AGZ","status":"ok","raw":"002.500","id":"a"},
            {"cat":"BFM","status":"zero","raw":"0","id":"b"},{"cat":"CWT","status":"blank","raw":"","id":"c"},
            {"cat":"FFL","status":"held","raw":"-2","id":"d"},{"cat":"GSK","status":"removed","raw":"3","id":"e"}]
    });
    (p, r)
}
fn sheet<'a>(sheets: &'a [Sheet], name: &str) -> &'a Sheet {
    sheets.iter().find(|s| s.name == name).unwrap()
}

#[test]
fn a_thousand_lines_keep_distinct_ids_and_the_same_origin_after_xlsx_roundtrip() {
    use calamine::{Data, Reader, Xlsx};
    use std::io::Cursor;
    let mut lines = Vec::new();
    let mut details = Vec::new();
    let mut sources = Vec::new();
    for i in 1..=1000 {
        let tag = format!("A-{i:04}-25-X");
        let id = if i % 2 == 0 {
            Value::from(i)
        } else {
            Value::from(i.to_string())
        };
        lines.push(json!({"id":id,"tag":tag,"start":format!("L{i}"),"items":[{"cat":"AGZ","qty":"2.125","id":format!("D{i}")}]}));
        details.push(json!({"lineId":id,"tag":tag,"cat":"AGZ","dn":"25","name":"演示管","qty":2.125,"unit":"m"}));
        sources.push(json!({"tag":tag,"qty":2.125}));
    }
    details.reverse();
    let p = json!({"name":"批量演示","revision":"A","lines":lines});
    let r = json!({"usable":details,"totals":[{"cat":"AGZ","name":"演示管","qty":2125,"adjusted":2125,"sources":sources}]});
    let pages = schedules(&p, &r);
    assert_eq!(pages[1].rows.len(), 1000);
    let file = tc_exchange::xlsx(&pages).unwrap();
    let mut book = Xlsx::new(Cursor::new(file)).unwrap();
    let parts = book.worksheet_range("管段材料表").unwrap();
    let origin = book.worksheet_range("汇总追溯").unwrap();
    assert_eq!(parts.height(), 1003);
    assert_eq!(origin.height(), 1003);
    for i in 1..=1000 {
        let pos = i + 2;
        let tag = Data::String(format!("A-{i:04}-25-X"));
        assert_eq!(parts.get_value((pos, 0)), Some(&tag));
        assert_eq!(
            parts.get_value((pos, 14)),
            Some(&Data::String(format!("L{i}")))
        );
        assert_eq!(origin.get_value((pos, 4)), Some(&tag));
        assert_eq!(origin.get_value((pos, 5)), Some(&Data::Float(2.125)));
    }
}

#[test]
fn regular_report_order_headers_and_subtitles() {
    let (p, r) = fixture();
    let pages = schedules(&p, &r);
    let titles = [
        "总材料表",
        "管段材料表",
        "管道特性表",
        "管道绝热表",
        "设备绝热表",
        "管道防腐表",
        "核对清单",
        "录入底稿",
        "汇总追溯",
        "工程说明",
        "待补材料",
        "法兰配套",
        "数量状态",
        "管道隔热复算",
        "设备隔热复算",
        "防腐复算",
    ];
    assert_eq!(pages.len(), 16);
    for ((s, name), width) in pages
        .iter()
        .zip(titles)
        .zip([18, 18, 25, 8, 8, 8, 4, 17, 8, 2, 9, 16, 7, 13, 13, 13])
    {
        assert_eq!(s.name, name);
        assert_eq!(s.header.len(), width, "{name}");
        assert!(s.rows.iter().all(|row| row.len() == width), "{name}");
        assert_eq!(
            s.subtitle,
            "示例工程 / P0 / 版次 B / 演示数据 / 1 项缺失或错误，1 项待核"
        );
    }
    assert_eq!(pages[2].rows[0][10], "0.3");
    assert_eq!(pages[2].rows[0][16], "0.4");
    assert_eq!(pages[2].rows[0][24], "试算");
    assert_eq!(pages[6].rows[0][2], "缺失或错误");
    assert_eq!(pages[6].rows[1][2], "待核");
    assert_eq!(pages[11].rows[0][5], "法兰栏试算");
    assert_eq!(pages[11].rows[0][10], 4);
    assert_eq!(pages[11].rows[0][11], 8);
    assert_eq!(pages[9].rows.len(), 16);
    assert!(
        pages[9].rows[10][1]
            .as_str()
            .unwrap()
            .contains("虚构教学库")
    );
}

#[test]
fn trace_numbering_follows_visible_totals_and_real_source_amounts() {
    let (mut p, r) = fixture();
    let pages = schedules(&p, &r);
    let total = &pages[0].rows;
    assert_eq!(total.len(), 2);
    assert_eq!(total[0][0], "阀门");
    assert_eq!(total[0][10], 5);
    assert_eq!(total[0][11], 1.1);
    assert_eq!(total[0][12], 6);
    assert_eq!(total[0][14], 2);
    assert_eq!(total[0][15], "2.25");
    assert_eq!(total[0][16], 13.5);
    assert_eq!(total[0][17], "总表手工调整");
    let trace = &pages[8].rows;
    assert_eq!(trace.len(), 3);
    assert_eq!(
        trace[0],
        json!([1, "阀门", "演示阀", null, "B-1-40-X", 2, "个", "表一"])
            .as_array()
            .unwrap()
            .to_owned()
    );
    assert_eq!(trace[1][0], 1);
    assert_eq!(trace[1][5], 3);
    assert_eq!(trace[2][0], 2);
    assert_eq!(trace[2][5], 0.0385);
    p["hideZeros"] = false.into();
    let pages = schedules(&p, &r);
    assert_eq!(pages[0].rows.len(), 3);
    assert_eq!(pages[8].rows[0][4], "隐藏来源");
    assert_eq!(pages[8].rows[1][0], 2);
}

#[test]
fn detail_order_weight_endpoints_and_visibility_are_independent_of_totals() {
    let (mut p, r) = fixture();
    let pages = schedules(&p, &r);
    let rows = &pages[1].rows;
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0][4], "20");
    assert_eq!(rows[1][4], "100");
    assert_eq!(rows[0][11], 2.5);
    assert_eq!(rows[0][13], "示例库");
    assert_eq!(rows[0][14], "左");
    assert_eq!(rows[0][15], "右");
    assert_eq!(rows[0][17], 5.313); // exact 5.3125, rounded like toFixed(3)
    assert_eq!(rows[2][1], "螺栓及螺柱");
    assert_eq!(rows[3][1], "螺母");
    assert_eq!(rows[4][0], "A-2-80-Y");
    assert_eq!(rows[4][14], "甲");
    assert_eq!(pages[3].rows[0][5], 0.0385);
    p["hideDetailedBolts"] = true.into();
    let hidden = schedules(&p, &r);
    assert_eq!(hidden[1].rows.len(), 3);
    assert_eq!(pages[0], hidden[0]);
    assert_eq!(pages[11], hidden[11]);
}

#[test]
fn raw_blank_zero_invalid_and_held_quantities_are_not_conflated() {
    let (p, r) = fixture();
    let pages = schedules(&p, &r);
    let draft = &pages[7].rows;
    assert_eq!(draft[0][4], 2.5);
    assert_eq!(draft[1][4], 0);
    assert_eq!(draft[2][4], "");
    assert_eq!(draft[3][4], "-2");
    for (i, status) in ["已计入", "明确零量", "空白待确认", "未计入", "正式表已移除"]
        .iter()
        .enumerate()
    {
        assert_eq!(pages[12].rows[i][3], *status);
        if i < 4 {
            assert_eq!(pages[12].rows[i][6], draft[i][16]);
        }
    }
    assert_eq!(pages[12].rows[0][2], "002.500");
    assert_eq!(pages[12].rows[4][1], "GDP");
    assert_eq!(pages[10].rows[0][7], "数量无效");
    assert_eq!(pages[10].rows[0][8], "d");
    assert!(
        pages[..6]
            .iter()
            .all(|s| !s.rows.iter().flatten().any(|v| v == "不应汇总"))
    );
}

#[test]
fn stale_auxiliary_calculations_are_not_exported_as_current() {
    let (mut p, mut r) = fixture();
    p["auxAudit"] = json!({
        "PINS":[{"length":"0","thickness":"50","area":"1.0001","volume":"0.0385"}],
        "EINS":[{"count":"2","thickness":"60","area":"3.5","volume":"2.0000"}],
        "COAT":[{"length":"0","od":"41","area":"0","primed":"0.0385","finished":""}]
    });
    let pages = schedules(&p, &r);
    assert_eq!(pages[13].rows[0][2], 0);
    assert_eq!(pages[13].rows[0][9], 0.0385);
    assert_eq!(pages[14].rows[0][2], 2);
    assert_eq!(pages[14].rows[0][8], 3.5);
    assert_eq!(pages[15].rows[0][8], 0.0385);
    assert_eq!(pages[15].rows[0][11], "");
    r["stale"] = json!(["PINS", "EINS", "COAT"]);
    assert!(schedules(&p, &r)[13..16].iter().all(|s| s.rows.is_empty()));
}

#[test]
fn history_keeps_input_trace_order_old_codes_and_source_rows() {
    let (mut p, mut r) = fixture();
    p["legacy"] = json!({"title":"虚构旧表"});
    r["archive"] = json!({
        "trace":{"B-1":[{"tag":"B-1","cat":"BLT","draft":"空白","formal":"4","now":"4","rows":"7 / 11 / —","flag":"试算"},
                        {"tag":"B-1","cat":"NUT"}],"A-1":[{"tag":"A-1","cat":"GSK"}]},
        "totals":[{"row":9,"cat":"NUT","now":7,"same":true},{"row":10,"cat":"BLT","same":false,"reason":"同组说明"},{"row":11}]
    });
    r["legacyConditions"] = json!([[
        "B-1", 4, "甲", "乙", "丙", "丁", "不同", "候选", "历史", "当前", "不同"
    ]]);
    let pages = schedules(&p, &r);
    assert_eq!(pages.len(), 19);
    let trace = &sheet(&pages, "旧表对账").rows;
    assert_eq!(trace.len(), 3);
    assert_eq!(trace[0][0], "B-1");
    assert_eq!(trace[0][1], "HLS");
    assert_eq!(trace[0][9], "7 / 11 / —");
    assert_eq!(trace[1][1], "ILM");
    assert_eq!(trace[2][1], "GDP");
    assert_eq!(sheet(&pages, "原表工况对照").rows[0][6], "不同");
    let history = &sheet(&pages, "历史总表比对").rows;
    assert_eq!(history[0][0], 9);
    assert_eq!(history[0][7], 7);
    assert_eq!(history[0][8], "相符");
    assert_eq!(history[1][8], "同组说明");
    assert_eq!(history[2][8], "待查");
}
