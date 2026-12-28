use serde_json::{Value, json};
use tc_catalog::{Catalog, compare};

fn history() -> Value {
    let mut p = Catalog::public().demo();
    p["lines"].as_array_mut().unwrap().truncate(1);
    let pipe = &mut p["lines"][0]["items"][1];
    pipe["qty"] = "3".into();
    pipe["sourceRow"] = 11.into();
    pipe["sourceStage"] = "formal".into();
    p["lines"][0]["items"] = json!([pipe.clone()]);
    let r = tc_mto::build(&p).unwrap();
    let row = &r["usable"][0];
    let mut formal = json!({"cat":"AGZ","tag":row["tag"],"grade":row["grade"],"dn":row["dn"],
        "name":row["name"],"spec":row["spec"],"unit":"m","qty":"3","material":row["material"],"remark":row["standard"],"row":11});
    let mut old = formal.clone();
    old["row"] = 21.into();
    old["spec"] = row["spec"]
        .as_str()
        .unwrap()
        .replace('Φ', "%%c")
        .replace('×', "X")
        .into();
    let mut draft = formal.clone();
    draft["row"] = 7.into();
    draft["qty"] = "2".into();
    formal["unit"] = "m".into();
    p["legacy"] = json!({"version":1,"stage":"formal","title":"教学对账","profiles":{},"warnings":[],"features":[],
        "stages":{"draft":[draft],"formal":[formal]},"oldTotal":[old]});
    p
}

fn calculate(p: &Value) -> Value {
    let mut result = tc_mto::build(p).unwrap();
    compare(p, &mut result);
    result
}

fn first<'a>(p: &Value, r: &'a Value) -> &'a Value {
    &r["archive"]["trace"][p["lines"][0]["tag"].as_str().unwrap()][0]
}

fn count(v: &Value, key: &str) -> usize {
    v[key].as_array().unwrap().len()
}

fn has_issue(r: &Value, code: &str) -> bool {
    r["issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["code"] == code)
}

#[test]
fn compares_original_amount_not_adjusted_total_and_is_idempotent() {
    let mut p = history();
    p["factors"]["AGZ"] = "1.1".into();
    let p = tc_mto::restore(&p.to_string()).unwrap();
    let mut r = calculate(&p);
    assert_eq!(r["totals"][0]["adjusted"], 3.3);
    let archive = &r["archive"];
    assert_eq!(archive["sameTotals"], 1);
    assert_eq!(archive["totals"][0]["now"], 3);
    assert_eq!(
        archive["versions"],
        json!({"formal":1,"final":null,"draft":1})
    );
    assert_eq!(count(archive, "baseChanges"), 1);
    assert_eq!(count(archive, "missing"), 0);
    let tr = first(&p, &r);
    assert_eq!(tr["rows"], "7 / 11 / —");
    assert_eq!(tr["draft"], "2");
    assert_eq!(tr["formal"], "3");
    assert_eq!(tr["now"], "3");
    assert_eq!(tr["flag"], "底稿与正式量不同");
    let previous = r.clone();
    compare(&p, &mut r);
    assert_eq!(r, previous);
    compare(&json!({}), &mut r);
    assert!(r.get("archive").is_none());
    assert!(!has_issue(&r, "LEGACY_REVIEW"));
}

#[test]
fn shared_historical_total_group_is_never_counted_twice() {
    let mut p = history();
    let mut second = p["legacy"]["oldTotal"][0].clone();
    second["row"] = 22.into();
    p["legacy"]["oldTotal"].as_array_mut().unwrap().push(second);
    for (qty, tail) in [("3", "合计不符"), ("6", "合计相符")] {
        p["lines"][0]["items"][0]["qty"] = qty.into();
        let r = calculate(&p);
        let info = &r["archive"]["totals"];
        assert_eq!(r["archive"]["sameTotals"], 0);
        assert_eq!(info[0]["now"].as_u64(), qty.parse::<u64>().ok());
        assert!(info[0]["reason"].as_str().unwrap().contains(tail));
        assert_eq!(info[1]["reason"], "同组参见第 21 行");
        assert!(info[1]["now"].is_null());
        assert!(has_issue(&r, "LEGACY_DUPLICATE_TOTAL"));
    }
}

#[test]
fn blank_zero_and_new_quantities_have_distinct_history() {
    let mut p = history();
    p["legacy"]["stages"]["draft"] = json!([]);
    for (before, after, flag, now) in [
        ("", "0", "原空白改为零", "明确为零"),
        ("0", "", "原零量改为空白", "待确认"),
        ("", "1", "原空白改为正量", "1"),
        ("0", "2", "原零量改为正量", "2"),
    ] {
        p["legacy"]["stages"]["formal"][0]["qty"] = before.into();
        p["lines"][0]["items"][0]["qty"] = after.into();
        let r = calculate(&p);
        let tr = first(&p, &r);
        assert_eq!(tr["flag"], flag);
        assert_eq!(tr["now"], now);
        assert_eq!(has_issue(&r, "REPLAY_ADDED"), matches!(after, "1" | "2"));
    }
    p["legacy"]["stages"]["formal"] = json!([]);
    let r = calculate(&p);
    assert_eq!(first(&p, &r)["flag"], "本次新增正量");
    assert!(has_issue(&r, "REPLAY_ADDED"));
}

#[test]
fn same_origin_row_on_a_second_line_prevents_unreliable_direct_matching() {
    let mut p = history();
    p["legacy"]["stages"]["draft"] = json!([]);
    p["legacy"]["stages"]["formal"][0]["qty"] = "".into();
    p["lines"][0]["items"][0]["qty"] = "0".into();
    let mut second = p["lines"][0]["items"][0].clone();
    second["id"] = tc_mto::uid().into();
    p["lines"][0]["items"].as_array_mut().unwrap().push(second);
    let r = calculate(&p);
    assert_eq!(first(&p, &r)["flag"], "");
    assert_eq!(first(&p, &r)["now"], "无此行");
}

#[test]
fn missing_amounts_and_spec_changes_are_traced_to_the_originating_line() {
    let mut p = history();
    let mut it = p["lines"][0]["items"][0].clone();
    it["qty"] = "0".into();
    p["lines"][0]["items"][0] = it.clone();
    let mut r = calculate(&p);
    let id = p["lines"][0]["id"].as_str().unwrap();
    assert!(has_issue(&r, "REPLAY_QTY"));
    assert!(has_issue(&r["byLine"][id], "REPLAY_QTY"));
    let issue = r["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["code"] == "REPLAY_QTY")
        .unwrap();
    assert_eq!(issue["id"], it["id"]);
    assert_eq!(issue["level"], "error");
    let a = r.clone();
    compare(&p, &mut r);
    assert_eq!(r, a);
    for (field, change, flag) in [
        ("material", "调整材质", "材质或等级"),
        ("unit", "kg", "单位"),
        ("standard", "演示新规", "标准或备注"),
        ("name", "改名", "名称"),
    ] {
        let item = &mut p["lines"][0]["items"][0];
        *item = it.clone();
        item["qty"] = "3".into();
        item[field] = change.into();
        let r = calculate(&p);
        assert_eq!(count(&r["archive"], "diffs"), 1);
        assert!(first(&p, &r)["flag"].as_str().unwrap().contains(flag));
    }
}

#[test]
fn multirow_groups_compare_as_a_unit_and_preserve_all_three_line_numbers() {
    let mut p = history();
    let mut more = p["legacy"]["stages"]["formal"][0].clone();
    more["qty"] = "1".into();
    more["row"] = 13.into();
    p["legacy"]["stages"]["formal"]
        .as_array_mut()
        .unwrap()
        .push(more.clone());
    more["row"] = 30.into();
    more["qty"] = "3".into();
    p["legacy"]["stages"]["final"] = json!([more]);
    let r = calculate(&p);
    let tr = first(&p, &r);
    assert_eq!(tr["rows"], "7 / 11,13 / 30");
    assert_eq!(tr["formal"], "3 + 1");
    assert_eq!(count(&r["archive"], "ambiguous"), 1);
    assert_eq!(count(&r["archive"], "incomp"), 1);
    assert_eq!(r["archive"]["incomp"][0], *tr);
    assert!(has_issue(&r, "LEGACY_FINAL_QTY"));
    assert!(has_issue(&r, "REPLAY_QTY"));
    let flag = tr["flag"].as_str().unwrap();
    assert!(flag.contains("同类多行") && flag.contains("重算量有差异"));
}

#[test]
fn only_first_fifty_file_notes_enter_report_all_remain_in_project() {
    let mut p = history();
    p["legacy"]["warnings"] = json!((1..=55).map(|i| format!("提示 {i}")).collect::<Vec<_>>());
    let r = calculate(&p);
    assert_eq!(
        r["issues"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["code"] == "LEGACY_FILE")
            .count(),
        50
    );
    assert!(has_issue(&r, "LEGACY_WARNINGS"));
    assert_eq!(count(&p["legacy"], "warnings"), 55);
}
