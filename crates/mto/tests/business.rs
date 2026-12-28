//! 仅使用虚构量和虚构表。测试不读取外部库、工程、时间或网络。
use serde_json::{Value, json};
use tc_mto::*;

fn project() -> Value {
    let mut p = json!({
        "format":"tongcai-project","version":2,"id":uid(),"name":"示例","no":"","designer":"","revision":"A",
        "order":ORDER,"takeoff":"observed","grouping":"strict","formatting":"original",
        "lines":[],"extra":[],"manual":[],"factors":{},"media":[],"conditions":[],"valves":[],
        "db":{"name":"演算表","grades":[],"pipes":[],"bolts":[],"gaskets":[],"tracing":[]}
    });
    for (table, records) in [
        (
            "grades",
            json!([{
                "管道等级":"GX","管子名称":"示例管","管子材料":"甲材","管子标准号":"管标甲","管子壁厚表":"管表甲",
                "弯头名称":"示例弯头","弯头代号":"45%%D","弯头材料":"乙材","弯头标准号":"弯标甲",
                "法兰名称":"示例法兰","法兰类型":"WN","法兰系列号":"A","PN":"PN16","法兰面":"RF",
                "法兰材料":"丙材","法兰标准号":"法标甲","螺栓螺母表":"配套甲",
                "垫片名称":"示例垫片","垫片材料":"丁材","垫片标准号":"垫标甲"
            }]),
        ),
        (
            "pipes",
            json!([{"表名":"管表甲","DN":"40","壁厚":"%%C48X3"},{"表名":"管表甲","DN":"60","壁厚":"Φ68×4"}]),
        ),
        (
            "bolts",
            json!([{
                "表名":"配套甲","DN":"40","螺栓名称":"示例螺柱","螺栓规格":"M8×40","螺栓数量":"4","螺栓材料":"戊材",
                "螺栓等级":"甲级","螺栓标准":"栓标甲","螺母名称":"示例螺母","螺母规格":"M8","螺母数量":"8",
                "螺母材料":"己材","螺母等级":"乙级","螺母标准":"母标甲"
            }]),
        ),
        ("gaskets", json!([{"表名":"示例垫片","DN":"40","厚度":"2"}])),
        (
            "valves",
            json!([{"物料代号":"QZ","管道等级":"GX","阀门名称":"示例阀","阀门型号":"阀甲","材料":"庚材","标准号":"阀标甲"}]),
        ),
    ] {
        merge_table(&mut p, table, records.as_array().unwrap()).unwrap();
    }
    p
}

fn order() -> [String; 5] {
    ORDER.map(String::from)
}
fn add(p: &mut Value, seq: &str, qty: &[(&str, &str)]) {
    let rows = preview(p, &format!("QZ-{seq}-40-GX-H,甲端,乙端"), &order()).unwrap();
    let mut added = insert(p, &rows).unwrap();
    assert_eq!(added.len(), 1);
    let l = added.pop().unwrap();
    for (j, it) in l["items"].as_array().unwrap().iter().enumerate() {
        let n = qty
            .iter()
            .find(|(cat, _)| it["cat"] == *cat)
            .map_or("0", |(_, q)| *q);
        p["lines"].as_array_mut().unwrap().last_mut().unwrap()["items"][j]["qty"] = n.into();
    }
}
fn one<'r>(rows: &'r Value, cat: &str) -> &'r Value {
    let mut found = rows.as_array().unwrap().iter().filter(|x| x["cat"] == cat);
    let first = found.next().unwrap_or_else(|| panic!("缺少 {cat} 行"));
    assert!(found.next().is_none(), "存在多行 {cat}");
    first
}
fn it<'p>(p: &'p mut Value, i: usize, cat: &str) -> &'p mut Value {
    p["lines"][i]["items"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|v| v["cat"] == cat)
        .unwrap()
}
fn issue(r: &Value, code: &str) -> bool {
    r["issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["code"] == code)
}
fn total<'r>(r: &'r Value, cat: &str) -> &'r Value {
    one(&r["totals"], cat)
}
fn extra(cat: &str, name: &str, qty: &str) -> Value {
    json!({"id":uid(),"cat":cat,"tag":"附甲","name":name,"qty":qty,"unit":"m²"})
}

#[test]
fn parse_optional_insulation_and_custom_order() {
    let order = ["seq", "ins", "grade", "media", "dn"].map(String::from);
    let a = parse_tag(" 01 — gx － qz - dn 0040 ", &order).unwrap();
    assert_eq!(
        a,
        json!({"media":"QZ","seq":"01","dn":"40","grade":"GX","ins":"","tag":"01-GX-QZ-40"})
    );
    assert_eq!(parse_tag("01-C-GX-QZ-40", &order).unwrap()["ins"], "C");
    assert!(parse_tag("01-GX-QZ-40", &["seq".into()]).is_err());
    for text in [
        "01-GX-QZ-000",
        "01-GX-QZ-1.2",
        "01-GX-QZ-123456",
        "A#-GX-QZ-40",
        "01-GX--40",
    ] {
        assert!(parse_tag(text, &order).is_err(), "{text}");
    }
}

#[test]
fn repeated_preview_insert_and_amend_are_consistent() {
    let mut p = project();
    let list = preview(
        &p,
        "\u{feff}qz-01-DN040-gx-h\t甲\t乙\r\nQZ-01-40-GX-H\nQZ-02-40-GY\nQZ-03-0-GX",
        &order(),
    )
    .unwrap();
    let states: Vec<_> = list.iter().map(|r| r["state"].as_str().unwrap()).collect();
    assert_eq!(states, ["ok", "duplicate", "unknown", "invalid"]);
    let added = insert(&mut p, &list).unwrap();
    assert_eq!(added.len(), 2);
    assert_eq!(added[0]["start"], "甲");
    assert_eq!(added[0]["items"][0]["cat"], "BFM");
    assert!(insert(&mut p, &list).unwrap().is_empty());
    let id = added[1]["id"].as_str().unwrap();
    assert!(amend(&mut p, id, "QZ-01-40-GX-H").is_err());
    amend(&mut p, id, "QZ-03-40-GX").unwrap();
    assert_eq!(p["lines"][1]["seq"], "03");
    validate(&p).unwrap();
}

#[test]
fn table_batch_rejects_duplicates_without_writing_first_row() {
    let mut p = project();
    let before = p.clone();
    let input = [
        json!({"表名":"管表甲","DN":"40","壁厚":"%%C48X3"}),
        json!({"表名":"New","DN":"40","壁厚":"Φ48×5"}),
        json!({"表名":" new ","DN":"40","壁厚":"Φ48×5"}),
    ];
    assert!(
        merge_table(&mut p, "pipes", &input)
            .unwrap_err()
            .contains("重复")
    );
    assert_eq!(p, before);
    assert_eq!(
        merge_table(&mut p, "pipes", &input[..2]).unwrap(),
        json!({"updated":1,"added":1})
    );
    let mut bad = p["db"]["bolts"][0].clone();
    bad["螺母数量"] = "0".into();
    assert!(merge_table(&mut p, "bolts", &[bad]).is_err());
}

#[test]
fn init_conditions_deduplicates_and_keeps_existing_rows() {
    let mut p = project();
    add(&mut p, "01", &[]);
    add(&mut p, "02", &[]);
    p["media"] = json!([{"物料代号":"QZ","工作压力":"0.45"}]);
    assert_eq!(init_library(&mut p, "conditions").unwrap(), 1);
    assert_eq!(p["conditions"][0]["工作压力"], "0.45");
    p["conditions"][0]["工作压力"] = "0.25".into();
    assert_eq!(init_library(&mut p, "conditions").unwrap(), 0);
    assert_eq!(p["conditions"][0]["工作压力"], "0.25");
}

#[test]
fn lookup_is_case_insensitive_and_detects_duplicate_keys() {
    let mut p = project();
    assert_eq!(Lookup::new(&p).unwrap().grade(" gx ")["管道等级"], "GX");
    let mut duplicate = p["db"]["grades"][0].clone();
    duplicate["管道等级"] = " gx ".into();
    p["db"]["grades"].as_array_mut().unwrap().push(duplicate);
    assert!(build(&p).unwrap_err().contains("重复主键"));
}

#[test]
fn resolved_is_pre_edit_even_for_invalid_blank_and_zero() {
    let mut p = project();
    add(
        &mut p,
        "01",
        &[("AGZ", "1.125"), ("BFM", ""), ("CWT", "1.5")],
    );
    let r = build(&p).unwrap();
    for (cat, status) in [
        ("AGZ", "ok"),
        ("BFM", "blank"),
        ("CWT", "held"),
        ("FFL", "zero"),
    ] {
        let d = one(&r["draft"], cat);
        assert_eq!(d["status"], status);
        let id = d["id"].as_str().unwrap();
        assert_eq!(r["resolved"][id]["cat"], cat);
    }
    assert_eq!(one(&r["held"], "CWT")["qty"], "1.5");
    assert_eq!(total(&r, "AGZ")["qty"], 1.125);
    assert_eq!(r["usable"].as_array().unwrap().len(), 1);
    assert!(issue(&r, "MISSING_QTY") && issue(&r, "QUANTITY"));
    let id = p["lines"][0]["id"].as_str().unwrap();
    assert_eq!(r["byLine"][id]["count"], 1);
    assert_eq!(r["byLine"][id]["issues"], r["issues"]);
}

#[test]
fn quantities_and_factors_reject_signs_exponents_and_excess_precision() {
    for t in [
        "", "-1", "+1", "1e3", "1,000", "1.", "0.1234", "10000000", "１",
    ] {
        assert!(!valid_length(t), "{t}");
    }
    assert!(valid_length("9999999.999"));
    assert!(valid_output_qty("0.0001", "kg", "COAT"));
    assert!(!valid_output_qty("0.0001", "m", "AGZ"));
    for unit in [
        "根", "套", "个", "片", "只", "台", "件", "组", "支", "对", "副", "块",
    ] {
        assert!(!valid_output_qty("1.1", unit, "EQT"));
    }
    for x in ["1", "1.0", "1.000", "1.100"] {
        assert!(valid_factor(x));
    }
    for x in ["0.999", "1.101", "1.0000", "01", "1e0"] {
        assert!(!valid_factor(x));
    }
}

#[test]
fn negative_and_non_numeric_pipe_drafts_do_not_reach_totals() {
    let mut p = project();
    add(&mut p, "01", &[]);
    for v in ["-1", "2.1234", "abc", "99999999"] {
        it(&mut p, 0, "AGZ")["qty"] = v.into();
        let r = build(&p).unwrap();
        assert_eq!(r["totals"], json!([]));
        assert_eq!(one(&r["held"], "AGZ")["qty"], v);
        assert_eq!(one(&r["draft"], "AGZ")["status"], "held");
    }
}

#[test]
fn pipe_ambiguity_and_known_diameter_conflict_are_held() {
    let mut p = project();
    add(&mut p, "01", &[("AGZ", "2")]);
    merge_table(
        &mut p,
        "pipes",
        &[json!({"表名":"管表甲","DN":"40","壁厚":"Φ48×5"})],
    )
    .unwrap();
    let first = build(&p).unwrap();
    assert!(issue(&first, "PIPE_CHOICE"));
    assert_eq!(first["totals"], json!([]));
    it(&mut p, 0, "AGZ")["spec"] = "Ø48.0*5.0".into();
    assert_eq!(total(&build(&p).unwrap(), "AGZ")["spec"], "Φ48×5");
    it(&mut p, 0, "AGZ")["spec"] = "%%C68X4".into();
    let conflict = build(&p).unwrap();
    assert!(issue(&conflict, "PIPE_SPEC_DN"));
    assert_eq!(conflict["totals"], json!([]));
    it(&mut p, 0, "AGZ")["spec"] = "Φ49×2".into();
    let custom = build(&p).unwrap();
    assert!(issue(&custom, "PIPE_MANUAL"));
    assert_eq!(total(&custom, "AGZ")["spec"], "Φ49×2");
}

#[test]
fn valve_fallback_is_distinct_from_exact_and_legacy_rules() {
    let mut p = project();
    add(&mut p, "01", &[("BFM", "1")]);
    p["media"] = json!([{"物料代号":"QZ","阀门名称":"初选阀","阀门型号":"初选型号"}]);
    assert_eq!(total(&build(&p).unwrap(), "BFM")["spec"], "阀甲,DN40");
    p["valves"] = json!([]);
    let r = build(&p).unwrap();
    assert!(issue(&r, "VALVE_FALLBACK"));
    assert_eq!(total(&r, "BFM")["spec"], "初选型号,DN40");
    p["formatting"] = "legacy".into();
    assert!(issue(&build(&p).unwrap(), "NAME"));
    let valve = it(&mut p, 0, "BFM");
    valve["name"] = "自定义阀".into();
    valve["spec"] = "手填 DN40".into();
    assert_eq!(total(&build(&p).unwrap(), "BFM")["spec"], "手填 DN40");
}

#[test]
fn nominal_diameter_alone_is_not_an_elbow() {
    let mut p = project();
    add(&mut p, "01", &[("CWT", "1")]);
    let r = build(&p).unwrap();
    assert_eq!(total(&r, "CWT")["spec"], "DN40,45°");
    p["db"]["grades"][0]["弯头代号"] = "".into();
    let bad = build(&p).unwrap();
    assert!(issue(&bad, "ELBOW"));
    assert_eq!(bad["totals"], json!([]));
}

#[test]
fn explicit_joint_count_drives_three_traceable_accessories() {
    let mut p = project();
    add(&mut p, "01", &[("FFL", "5")]);
    it(&mut p, 0, "FFL")["joints"] = "2".into();
    let id = it(&mut p, 0, "FFL")["id"].as_str().unwrap().to_owned();
    let r = build(&p).unwrap();
    assert_eq!(r["fits"][0]["basis"], 2);
    assert_eq!(r["fits"][0]["auto"], false);
    assert_eq!(total(&r, "GSK")["spec"], "PN16,DN40,厚度=2,RF");
    for (cat, n) in [("FFL", 5), ("GSK", 2), ("BLT", 8), ("NUT", 16)] {
        let q = total(&r, cat);
        assert_eq!(q["qty"], n);
        assert_eq!(q["sources"][0]["id"], id);
        assert_eq!(q["sources"][0]["lineId"], p["lines"][0]["id"]);
        assert_eq!(source_total(&r, &id, cat), Some(q));
        assert_eq!(r["sourceTotals"][format!("{id}:{cat}")]["sourceCount"], 1);
    }
    p["hideDetailedBolts"] = true.into();
    assert_eq!(r["totals"], build(&p).unwrap()["totals"]);
}

#[test]
fn draft_accessories_replace_only_their_own_auto_category_even_at_zero() {
    for (raw, quantity, expected, manual) in [
        ("5.00", "5", 5, true),
        ("0", "0", 0, true),
        ("待核", "待核", 0, true),
        ("", "", 8, false),
        ("  ", "", 8, false),
        ("", "3", 3, true),
        ("", "0", 0, true),
        ("8", "", 0, true),
    ] {
        let mut p = project();
        add(&mut p, "01", &[("FFL", "2")]);
        let mut bolt = item("BLT");
        bolt["sourceStage"] = "draft".into();
        bolt["originalQty"] = raw.into();
        bolt["qty"] = quantity.into();
        bolt["name"] = "底稿栓".into();
        bolt["spec"] = "M8×40".into();
        bolt["grade"] = "gx".into();
        bolt["dn"] = "40".into();
        let id = bolt["id"].clone();
        p["lines"][0]["items"].as_array_mut().unwrap().push(bolt);
        let saved = restore(&project_text(&p).unwrap()).unwrap();
        let r = build(&saved).unwrap();
        let fit = &r["fits"][0];
        assert_eq!(fit["basis"], 2);
        assert_eq!(fit["auto"], true);
        assert!(!issue(&r, "NO_FIT"));
        assert_eq!(total(&r, "GSK")["qty"], 2);
        assert_eq!(total(&r, "NUT")["qty"], 16);
        assert_eq!(issue(&r, "DRAFT_FIT"), manual, "{raw}");
        let bolts: Vec<_> = r["usable"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["cat"] == "BLT")
            .collect();
        assert_eq!(
            bolts
                .iter()
                .map(|v| v["qty"].as_u64().unwrap())
                .sum::<u64>(),
            expected
        );
        if manual {
            assert!(bolts.iter().all(|v| v["id"] == id));
            assert!(fit["note"].as_str().unwrap().contains("螺栓"));
            assert!(fit["bolt"].is_null());
            assert_ne!(fit["state"], "吻合");
        } else {
            assert_eq!(fit["bolt"], 8);
            assert_eq!(fit["state"], "吻合");
            assert!(issue(&r, "MISSING_QTY"));
        }
    }
}

#[test]
fn all_explicit_draft_categories_leave_no_synthetic_rates_or_joint_edits() {
    let mut p = project();
    add(&mut p, "01", &[("FFL", "2")]);
    for (cat, qty) in [("GSK", 1), ("BLT", 0), ("NUT", 3)] {
        let mut part = item(cat);
        part["sourceStage"] = "draft".into();
        part["originalQty"] = qty.into();
        part["qty"] = qty.into();
        part["name"] = cat.into();
        part["spec"] = "DN40".into();
        p["lines"][0]["items"]
            .as_array_mut()
            .unwrap()
            .insert(0, part);
    }
    let r = build(&p).unwrap();
    assert_eq!(r["fits"][0]["basis"], 2);
    assert!(issue(&r, "DRAFT_FIT"));
    assert!(!issue(&r, "NO_FIT"));
    for key in ["gasket", "bolt", "nut", "rateB", "rateN"] {
        assert!(r["fits"][0][key].is_null(), "{key}");
    }
    assert_eq!(total(&r, "NUT")["qty"], 3);
    assert_eq!(total(&r, "GSK")["qty"], 1);
    assert!(
        !r["usable"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["auto"] == true)
    );
    assert_eq!(it(&mut p, 0, "FFL")["joints"], "");
}

#[test]
fn observed_explicit_and_zero_joint_modes_differ() {
    let mut p = project();
    add(&mut p, "01", &[("FFL", "3")]);
    let auto = build(&p).unwrap();
    assert!(issue(&auto, "FIT_ASSUMPTION"));
    assert_eq!(total(&auto, "BLT")["qty"], 12);
    p["takeoff"] = "explicit".into();
    for invalid in ["", "-1", "1.5"] {
        it(&mut p, 0, "FFL")["joints"] = invalid.into();
        let r = build(&p).unwrap();
        assert!(issue(&r, "JOINTS"));
        assert!(r["fits"][0]["basis"].is_null());
        assert_eq!(r["totals"].as_array().unwrap().len(), 1);
    }
    it(&mut p, 0, "FFL")["joints"] = "0".into();
    let none = build(&p).unwrap();
    assert!(issue(&none, "NO_FIT"));
    assert_eq!(none["fits"][0]["basis"], 0);
    it(&mut p, 0, "FFL")["joints"] = "4".into();
    assert!(issue(&build(&p).unwrap(), "MANY_JOINTS"));
}

#[test]
fn confirmed_flange_cannot_override_a_known_dn_or_pn_conflict() {
    let mut p = project();
    add(&mut p, "01", &[("FFL", "2")]);
    for (spec, problem) in [
        ("WN60A,PN16,RF", "SPEC_DN"),
        ("DN60 PN16", "SPEC_DN"),
        ("WN40-PN25 RF", "SPEC_PN"),
        ("WN40A,PN25,RF", "SPEC_PN"),
        ("WN40—PN 25.0；RF", "SPEC_PN"),
    ] {
        let f = it(&mut p, 0, "FFL");
        f["spec"] = spec.into();
        f["fitChecked"] = true.into();
        let key = fit_key(
            &p["lines"][0],
            one(&p["lines"][0]["items"], "FFL"),
            &p["db"]["grades"][0],
        );
        it(&mut p, 0, "FFL")["checkedKey"] = key.into();
        let r = build(&p).unwrap();
        assert!(issue(&r, problem), "{spec}");
        assert_eq!(r["totals"], json!([]));
        assert_eq!(r["fits"], json!([]));
        assert_eq!(one(&r["held"], "FFL")["spec"], spec);
    }
}

#[test]
fn checked_flange_is_bound_to_the_face_and_sealing_definition() {
    let mut p = project();
    add(&mut p, "01", &[("FFL", "2")]);
    it(&mut p, 0, "FFL")["spec"] = "WN40,PN16,RF".into();
    let l = &p["lines"][0];
    let f = one(&l["items"], "FFL");
    let grade = &p["db"]["grades"][0];
    let key = fit_key(l, f, grade);
    for k in [
        "法兰面",
        "法兰类型",
        "法兰系列号",
        "法兰材料",
        "法兰标准号",
        "垫片名称",
        "垫片材料",
        "垫片规格",
        "垫片标准号",
        "螺栓名称",
        "螺母名称",
    ] {
        let mut revised = grade.clone();
        revised[k] = "其他定义".into();
        assert_ne!(key, fit_key(l, f, &revised), "{k}");
    }
}

#[test]
fn checked_flange_does_not_authorize_a_different_table() {
    let mut p = project();
    add(&mut p, "01", &[("FFL", "2")]);
    it(&mut p, 0, "FFL")["name"] = "手工法兰".into();
    assert!(issue(&build(&p).unwrap(), "FLANGE_OVERRIDE"));
    let legacy =
        r#"["GX","40","","","手工法兰","","","","","PN16","示例法兰","配套甲","示例垫片"]"#;
    it(&mut p, 0, "FFL")["fitChecked"] = true.into();
    for incomplete in [Value::Null, json!(legacy), json!("")] {
        it(&mut p, 0, "FFL")["checkedKey"] = incomplete;
        assert!(!current(&p));
        assert!(issue(&build(&p).unwrap(), "FLANGE_OVERRIDE"));
    }
    confirm(&mut p);
    assert_eq!(total(&build(&p).unwrap(), "NUT")["qty"], 16);
    p["db"]["grades"][0]["螺栓螺母表"] = "配套乙".into();
    let changed = build(&p).unwrap();
    assert!(issue(&changed, "FLANGE_OVERRIDE"));
    assert_eq!(changed["totals"].as_array().unwrap().len(), 1);
}

fn current(p: &Value) -> bool {
    let l = &p["lines"][0];
    confirmation_current(p, l, one(&l["items"], "FFL"))
}

fn confirm(p: &mut Value) {
    let l = &p["lines"][0];
    let key = confirmation_key(p, l, one(&l["items"], "FFL"));
    assert!(!key.is_empty());
    let flange = it(p, 0, "FFL");
    flange["fitChecked"] = true.into();
    flange["checkedKey"] = key.into();
    assert!(current(p));
}

#[test]
fn confirmation_follows_the_selected_library_rows_and_not_their_position() {
    let mut p = project();
    add(&mut p, "01", &[("FFL", "2")]);
    it(&mut p, 0, "FFL")["spec"] = "WN40,PN16,RF".into();
    confirm(&mut p);
    let mut other = p["db"]["bolts"][0].clone();
    other["DN"] = "80".into();
    other["螺栓数量"] = "12".into();
    p["db"]["bolts"].as_array_mut().unwrap().insert(0, other);
    p["db"]["grades"][0]["记录号"] = "其他行号".into();
    it(&mut p, 0, "FFL")["note"] = "仅备注".into();
    assert!(current(&p));
    assert_eq!(total(&build(&p).unwrap(), "BLT")["qty"], 8);
    for (table, i, k) in [
        ("grades", 0, "法兰面"),
        ("grades", 0, "法兰类型"),
        ("grades", 0, "法兰系列号"),
        ("grades", 0, "垫片材料"),
        ("grades", 0, "垫片标准号"),
        ("gaskets", 0, "厚度"),
        ("bolts", 1, "螺栓名称"),
        ("bolts", 1, "螺栓规格"),
        ("bolts", 1, "螺栓数量"),
        ("bolts", 1, "螺母材料"),
        ("bolts", 1, "螺母等级"),
        ("bolts", 1, "螺母标准"),
    ] {
        let mut edited = p.clone();
        edited["db"][table][i][k] = "新定义".into();
        assert!(!current(&edited), "{k}");
        let r = build(&edited).unwrap();
        assert!(issue(&r, "FLANGE_OVERRIDE"), "{k}");
        assert_eq!(r["fits"][0]["state"], "异常");
        assert_eq!(r["totals"].as_array().unwrap().len(), 1);
    }
    it(&mut p, 0, "FFL")["gasket"] = "3".into();
    assert!(!current(&p));
    confirm(&mut p);
    assert_eq!(
        total(&build(&p).unwrap(), "GSK")["spec"],
        "PN16,DN40,厚度=3,RF"
    );
    it(&mut p, 0, "FFL")["fitChecked"] = false.into();
    assert!(!current(&p));
}

#[test]
fn missing_fasteners_never_fall_back_to_nearby_table() {
    let mut p = project();
    add(&mut p, "01", &[("FFL", "2")]);
    p["db"]["grades"][0]["螺栓螺母表"] = "配套乙".into();
    let r = build(&p).unwrap();
    assert!(issue(&r, "FASTENER"));
    assert_eq!(total(&r, "GSK")["qty"], 2);
    assert_eq!(r["totals"].as_array().unwrap().len(), 2);
    p["db"]["grades"][0]["螺栓螺母表"] = "配套甲".into();
    p["db"]["bolts"][0]["螺母数量"] = "1.5".into();
    assert!(issue(&build(&p).unwrap(), "BOLT_AMOUNT"));
    p["db"]["grades"][0]["螺栓螺母表"] = "无".into();
    assert!(!issue(&build(&p).unwrap(), "FASTENER"));
}

#[test]
fn stale_formal_quantity_preserves_base_and_other_edits() {
    let mut p = project();
    add(&mut p, "01", &[("AGZ", "3")]);
    let before = build(&p).unwrap();
    let row = one(&before["usable"], "AGZ");
    let id = row["id"].as_str().unwrap();
    edit_formal(&mut p, row, &json!({"qty":"7","note":"已核"})).unwrap();
    let updated = build(&p).unwrap();
    assert_eq!(total(&updated, "AGZ")["qty"], 7);
    assert_eq!(updated["resolved"][id]["qty"], 3);
    it(&mut p, 0, "AGZ")["qty"] = "4".into();
    let r = build(&p).unwrap();
    assert_eq!(total(&r, "AGZ")["qty"], 4);
    assert_eq!(total(&r, "AGZ")["note"], "已核");
    assert!(issue(&r, "FORMAL_STALE"));
}

#[test]
fn retired_formal_quantity_does_not_block_a_change_from_mass_to_pieces() {
    let mut p = project();
    add(&mut p, "01", &[]);
    let mut part = item("EQT");
    part["name"] = "支架".into();
    part["spec"] = "DN40".into();
    part["unit"] = "kg".into();
    part["qty"] = "10".into();
    p["lines"][0]["items"].as_array_mut().unwrap().push(part);
    let r = build(&p).unwrap();
    edit_formal(
        &mut p,
        one(&r["usable"], "EQT"),
        &json!({"qty":"10.5","note":"保留"}),
    )
    .unwrap();
    assert_eq!(total(&build(&p).unwrap(), "EQT")["qty"], 10.5);
    it(&mut p, 0, "EQT")["unit"] = "件".into();
    for n in [5, 10] {
        it(&mut p, 0, "EQT")["qty"] = n.to_string().into();
        let saved = restore(&project_text(&p).unwrap()).unwrap();
        let r = build(&saved).unwrap();
        assert!(issue(&r, "FORMAL_STALE"));
        assert_eq!(total(&r, "EQT")["qty"], n);
        assert_eq!(total(&r, "EQT")["unit"], "件");
        assert_eq!(total(&r, "EQT")["note"], "保留");
    }
    // An otherwise valid, integral adjustment must not be carried from kg into 件 either.
    let key = format!("{}:EQT", it(&mut p, 0, "EQT")["id"].as_str().unwrap());
    p["formal"][&key]["qty"] = "11".into();
    assert_eq!(total(&build(&p).unwrap(), "EQT")["qty"], 10);
    // Old files have no baseUnit. A fractional override cannot apply to the new unit.
    p["formal"][&key] = json!({"qty":"10.5","baseQty":10});
    let saved = restore(&project_text(&p).unwrap()).unwrap();
    assert!(issue(&build(&saved).unwrap(), "FORMAL_STALE"));
}

#[test]
fn formal_fit_changes_recompute_basis_and_removed_children_stay_reported() {
    let mut p = project();
    add(&mut p, "01", &[("FFL", "3")]);
    let initial = build(&p).unwrap();
    let f = one(&initial["usable"], "FFL");
    edit_formal(&mut p, f, &json!({"qty":"2"})).unwrap();
    let r = build(&p).unwrap();
    assert!(issue(&r, "FORMAL_FIT"));
    assert_eq!(total(&r, "BLT")["qty"], 8);
    let id = f["id"].as_str().unwrap();
    p["formal"][format!("{id}:BLT")] = json!({"hide":true});
    let changed = build(&p).unwrap();
    assert!(issue(&changed, "FASTENER_LOSS"));
    assert!(source_total(&changed, id, "BLT").is_none());
    assert_eq!(changed["fits"][0]["state"], "异常");
    reset_fit(&mut p, id);
    assert_eq!(build(&p).unwrap()["totals"], r["totals"]);
}

#[test]
fn same_quantity_accessory_edits_require_review_in_parts() {
    let mut p = project();
    add(&mut p, "01", &[("FFL", "2")]);
    let original = build(&p).unwrap();
    for (cat, field, value) in [
        ("BLT", "dn", "80"),
        ("BLT", "spec", "M99"),
        ("BLT", "strength", "异级"),
        ("GSK", "material", "其他垫材"),
        ("GSK", "pn", "PN40"),
        ("NUT", "standard", "其他标准"),
        ("NUT", "unit", "套"),
        ("GSK", "name", "手填密封件"),
    ] {
        let mut changed = p.clone();
        edit_formal(
            &mut changed,
            one(&original["usable"], cat),
            &json!({(field): value}),
        )
        .unwrap();
        let r = build(&changed).unwrap();
        assert_eq!(r["fits"][0]["state"], "异常", "{cat} {field}");
        assert!(issue(&r, "FIT_OVERRIDE"));
        assert_eq!(total(&r, cat)[field], value);
        assert_eq!(total(&r, cat)["qty"], total(&original, cat)["qty"]);
    }
    let mut noted = p.clone();
    edit_formal(
        &mut noted,
        one(&original["usable"], "BLT"),
        &json!({"note":"复核备注"}),
    )
    .unwrap();
    assert_eq!(build(&noted).unwrap()["fits"][0]["state"], "吻合");
}

#[test]
fn changed_total_fit_definitions_mark_all_related_flanges_and_no_others() {
    let mut p = project();
    add(&mut p, "01", &[("FFL", "2")]);
    add(&mut p, "02", &[("FFL", "1")]);
    add(&mut p, "03", &[("FFL", "2")]);
    it(&mut p, 2, "FFL")["note"] = "其他分组".into();
    let original = build(&p).unwrap();
    for (cat, k, value) in [
        ("FFL", "dn", "80"),
        ("FFL", "pn", "PN40"),
        ("FFL", "grade", "GY"),
        ("GSK", "spec", "DN80"),
        ("BLT", "unit", "套"),
        ("NUT", "material", "其他材料"),
    ] {
        let mut edited = p.clone();
        let row = original["totals"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["cat"] == cat && x["note"] == "")
            .unwrap();
        let key = row["key"].as_str().unwrap();
        edited["adjust"][key] = json!({(k):value});
        let r = build(&edited).unwrap();
        assert!(issue(&r, "FIT_TOTAL_OVERRIDE"), "{cat} {k}");
        for i in 0..2 {
            assert_eq!(r["fits"][i]["state"], "异常");
            assert!(r["fits"][i]["note"].as_str().unwrap().contains("总表"));
        }
        assert_eq!(r["fits"][2]["state"], "吻合");
    }
    let key = original["totals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["cat"] == "FFL")
        .unwrap()["key"]
        .as_str()
        .unwrap();
    p["adjust"][key] = json!({"note":"仅备注"});
    p["factors"]["FFL"] = "1.05".into();
    let noted = build(&p).unwrap();
    assert!(!issue(&noted, "FIT_TOTAL_OVERRIDE"));
    assert!(!issue(&noted, "FLANGE_TOTAL"));
    assert_eq!(noted["fits"][0]["state"], "吻合");
}

#[test]
fn total_quantity_override_is_bound_to_base_and_factor() {
    let mut p = project();
    add(&mut p, "01", &[("FFL", "2")]);
    let initial = build(&p).unwrap();
    let bolt = total(&initial, "BLT");
    let key = bolt["key"].as_str().unwrap();
    p["adjust"][key] = json!({"base":8,"factor":1.0,"adjusted":"7"});
    let r = build(&p).unwrap();
    assert_eq!(total(&r, "BLT")["adjusted"], 7);
    assert_eq!(r["fits"][0]["bolt"], 8);
    assert!(issue(&r, "FASTENER_TOTAL"));
    p["factors"][bolt["factorKey"].as_str().unwrap()] = "1.05".into();
    let stale = build(&p).unwrap();
    assert_eq!(total(&stale, "BLT")["adjusted"], 9);
    assert!(issue(&stale, "STALE_TOTAL"));
    p["adjust"][key]["base"] = "8".into();
    p["adjust"][key]["factor"] = json!(1.05);
    assert!(issue(&build(&p).unwrap(), "STALE_TOTAL"));
}

#[test]
fn rounding_is_once_per_group_and_factor_draft_does_not_apply() {
    let mut p = project();
    add(&mut p, "01", &[("AGZ", "0.1"), ("BFM", "1")]);
    add(&mut p, "02", &[("AGZ", "0.2"), ("BFM", "2")]);
    let key = r#"["示例管","甲材"]"#;
    p["factors"] = json!({"AGZ":"1.100","BFM":"1.005",(key):"1.005"});
    p["factorDraft"] = json!({(key):"1.060"});
    let r = build(&restore(&project_text(&p).unwrap()).unwrap()).unwrap();
    let pipe = total(&r, "AGZ");
    assert_eq!(pipe["qty"], 0.3);
    assert_eq!(pipe["factor"], 1.005);
    assert_eq!(pipe["adjusted"], 0.302);
    assert_eq!(pipe["factorKey"], key);
    assert_eq!(
        pipe["key"],
        r#"["AGZ","GX","40","","示例管","Φ48×3","甲材","","管标甲","m","",""]"#
    );
    assert_eq!(total(&r, "BFM")["adjusted"], 4);
    assert_eq!(pipe["sources"].as_array().unwrap().len(), 2);
    assert!(issue(&r, "FACTOR_PENDING"));
    p["factors"][key] = "1.101".into();
    assert!(build(&p).is_err());
}

#[test]
fn hidden_features_keep_conditions_and_explicit_blanks() {
    let mut p = project();
    add(&mut p, "01", &[("AGZ", "2")]);
    let id = p["lines"][0]["id"].as_str().unwrap().to_owned();
    p["media"] = json!([{"物料代号":"QZ","工作温度":"12","介质名称":"示例液","工作压力":"0.2"}]);
    p["conditions"] = json!([{"物料代号":"QZ","管道等级":"GX","工作温度":"27","设计压力":"0.4","压力管道代号":"演甲"}]);
    p["features"][&id] =
        json!({"压力管道代号":"","隔热厚度":"26","grade":"覆盖无效","dn":"99","tag":"错误管号"});
    p["disabledTags"] = json!([id]);
    let r = build(&p).unwrap();
    assert_eq!(r["features"], json!([]));
    let f = &r["allFeatures"][0];
    assert_eq!(f["工作温度"], "27");
    assert_eq!(f["工作压力"], "0.2");
    assert_eq!(f["设计压力"], "0.4");
    assert_eq!(f["压力管道代号"], "");
    assert_eq!(f["隔热厚度"], "26");
    assert_eq!(f["管道规格"], "Φ48×3");
    assert_eq!(f["tag"], "QZ-01-40-GX-H");
    assert_eq!(f["dn"], "40");
    assert_eq!(f["grade"], "GX");
}

#[test]
fn two_main_sizes_need_feature_confirmation_but_a_branch_does_not() {
    let mut p = project();
    add(&mut p, "01", &[("AGZ", "2")]);
    let mut branch = item("AGZ");
    branch["qty"] = "1".into();
    branch["dn"] = "60".into();
    p["lines"][0]["items"].as_array_mut().unwrap().push(branch);
    let r = build(&p).unwrap();
    assert_eq!(r["features"][0]["管道规格"], "Φ48×3");
    assert!(!issue(&r, "FEATURE_PIPE"));
    p["lines"][0]["items"][4]["dn"] = "40".into();
    p["lines"][0]["items"][4]["spec"] = "Φ48×4".into();
    let r = build(&p).unwrap();
    assert_eq!(r["features"][0]["管道规格"], "");
    assert!(issue(&r, "FEATURE_PIPE"));
    let id = p["lines"][0]["id"].as_str().unwrap().to_owned();
    p["features"][&id] = json!({"管道规格":"核定管规格"});
    assert!(!issue(&build(&p).unwrap(), "FEATURE_PIPE"));
}

#[test]
fn strict_key_keeps_grades_visible_key_merges_with_sources() {
    let mut p = project();
    add(&mut p, "01", &[("AGZ", "2")]);
    add(&mut p, "02", &[("AGZ", "3")]);
    let mut grade = p["db"]["grades"][0].clone();
    grade["管道等级"] = "GY".into();
    merge_table(&mut p, "grades", &[grade]).unwrap();
    it(&mut p, 1, "AGZ")["grade"] = "GY".into();
    it(&mut p, 0, "AGZ")["weight"] = "2".into();
    it(&mut p, 1, "AGZ")["weight"] = "3".into();
    let a = build(&p).unwrap();
    assert_eq!(a["totals"].as_array().unwrap().len(), 2);
    p["grouping"] = "visible".into();
    let b = build(&p).unwrap();
    let merged = total(&b, "AGZ");
    assert_eq!(merged["qty"], 5);
    assert_eq!(merged["grade"], "GX/GY");
    assert_eq!(merged["weight"], "");
    assert_eq!(
        merged["key"],
        r#"["view","AGZ","示例管","Φ48×3","甲材","m","管标甲"]"#
    );
    assert_eq!(merged["sources"][0]["qty"], 2);
    assert_eq!(merged["sources"][1]["qty"], 3);
    assert!(issue(&b, "MIXED_KEY"));
}

#[test]
fn stale_suspends_only_automatic_rows_for_the_requested_category() {
    let mut p = project();
    let mut automatic = extra("PINS", "壳甲", "1.1234");
    automatic["source"] = "自动甲".into();
    let manual = extra("PINS", "壳乙", "2");
    let mut paint = extra("COAT", "涂料", "3.5");
    paint["source"] = "自动乙".into();
    p["extra"] = json!([automatic, manual, paint]);
    let r = build_with_stale(&p, &["PINS", "PINS"]).unwrap();
    assert_eq!(r["stale"], json!(["PINS"]));
    assert!(issue(&r, "AUX_STALE"));
    assert_eq!(one(&r["held"], "PINS")["name"], "壳甲");
    assert_eq!(total(&r, "PINS")["name"], "壳乙");
    assert_eq!(total(&r, "COAT")["qty"], 3.5);
    assert_eq!(r["details"][0]["hold"], r["held"][0]["hold"]);
    assert_eq!(build(&p).unwrap()["usable"].as_array().unwrap().len(), 3);
}

#[test]
fn automatic_equipment_conflicts_exclude_all_duplicate_tags_only() {
    let mut p = project();
    p["equipment"] = json!([{"设备位号":"EQ-A"},{"设备位号":" eq-a "},{"设备位号":"EQ-B"}]);
    for tag in ["EQ-A", "eq-a", "EQ-B"] {
        let mut row = extra("EINS", "设备层", "1.2345");
        row["tag"] = tag.into();
        row["source"] = "自动".into();
        p["extra"].as_array_mut().unwrap().push(row);
    }
    let r = build(&p).unwrap();
    assert_eq!(r["held"].as_array().unwrap().len(), 2);
    assert_eq!(total(&r, "EINS")["adjusted"], 1.2345);
    assert_eq!(total(&r, "EINS")["sources"][0]["tag"], "EQ-B");
    assert!(issue(&r, "EQUIPMENT_DUPLICATE"));
}

#[test]
fn cold_rows_never_merge_with_hot_rows_and_aux_precision_depends_on_version() {
    let mut p = project();
    let mut hot = extra("PINS", "同材", "0.0125");
    hot["ins"] = "H".into();
    let mut cold = hot.clone();
    cold["ins"] = "c1".into();
    cold["id"] = uid().into();
    p["extra"] = json!([hot, cold]);
    for (version, amount) in [(1, 0.013), (2, 0.0125)] {
        p["version"] = version.into();
        let r = build(&p).unwrap();
        let totals = r["totals"].as_array().unwrap();
        assert_eq!(totals.len(), 2);
        assert!(totals.iter().all(|q| q["adjusted"] == amount));
        assert_eq!(
            totals
                .iter()
                .filter(|q| q["key"].as_str().unwrap().starts_with("C:"))
                .count(),
            1
        );
    }
}

#[test]
fn missing_extras_fractional_piece_count_and_orphans_have_diagnostics() {
    let mut p = project();
    let mut fractional = extra("COAT", "计件", "1.5");
    fractional["unit"] = "件".into();
    p["extra"] = json!([
        fractional,
        extra("PINS", "空量", ""),
        extra("EINS", "零量", "0")
    ]);
    p["specTrace"] = json!({"PINS":["尚缺材料"]});
    p["manual"] = json!([{"id":uid(),"cat":"AGZ","lineId":uid(),"qty":"3","name":"孤立行","spec":"示例规格","unit":"m"}]);
    p["formal"] = json!({"孤立行:AGZ":{"qty":"1"}});
    p["adjust"] = json!({"孤立组合":{"adjusted":"2"}});
    let r = build(&p).unwrap();
    for code in [
        "EXTRA_COUNT",
        "EXTRA_QTY",
        "AUX_MISSING",
        "ORPHAN",
        "ORPHAN_ADJUST",
        "ORPHAN_TOTAL",
    ] {
        assert!(issue(&r, code), "{code}");
    }
    assert_eq!(r["totals"], json!([]));
    assert_eq!(r["held"].as_array().unwrap().len(), 2);
}

#[test]
fn manual_lines_are_traceable_and_do_not_spawn_fasteners() {
    let mut p = project();
    add(&mut p, "01", &[]);
    let line_id = p["lines"][0]["id"].as_str().unwrap().to_owned();
    p["manual"] = json!([{"id":uid(),"cat":"FFL","lineId":line_id,"qty":"2","name":"补项法兰","spec":"DN40","unit":"片"},
        {"id":uid(),"cat":"EQT","lineId":"","qty":"3","name":"补项材料","unit":"个"},
        {"id":uid(),"cat":"EQT","lineId":"","qty":"1","name":"","unit":"个"}]);
    let r = build(&p).unwrap();
    assert!(issue(&r, "MANUAL_FLANGE") && issue(&r, "MANUAL"));
    assert_eq!(r["fits"], json!([]));
    assert_eq!(r["byLine"][&line_id]["count"], 1);
    assert_eq!(total(&r, "FFL")["sources"][0]["tag"], p["lines"][0]["tag"]);
    assert_eq!(total(&r, "EQT")["sources"][0]["tag"], "总表补项");
    assert_eq!(r["held"].as_array().unwrap().len(), 1);
}

#[test]
fn invalid_projects_and_duplicate_manual_ids_are_rejected_on_read() {
    let mut p = project();
    add(&mut p, "01", &[("AGZ", "3")]);
    let line = p["lines"][0].clone();
    p["manual"] = json!([{"id":line["items"][1]["id"],"cat":"AGZ","lineId":line["id"],
        "name":"补管","spec":"Φ48×3","qty":"1","unit":"m"}]);
    assert!(validate(&p).unwrap_err().contains("标识重复"));
    assert!(build(&p).is_err());
    p["manual"][0]["id"] = uid().into();
    validate(&p).unwrap();
    for (field, bad) in [
        ("extra", json!([{}])),
        ("legacy", json!({"version":1})),
        ("takeoff", json!("wrong")),
        ("auxAudit", json!({"PINS":"bad"})),
        ("thermal", json!("bad")),
        ("paint", json!({"lines":"wrong"})),
        ("factorDraft", json!({"test":2})),
        ("order", json!(["media", "grade", "seq", "dn", "dn"])),
        ("features", json!({"invalid":[] })),
        ("other", json!({"constructor":true})),
    ] {
        let mut invalid = p.clone();
        invalid[field] = bad;
        assert!(validate(&invalid).is_err(), "{field}");
    }
    p["lines"][0]["tag"] = "QZ-02-40-GX".into();
    assert!(validate(&p).unwrap_err().contains("不一致"));
}

#[test]
fn v1_project_round_trips_without_upgrading_or_guessing_joint_count() {
    let mut p = project();
    add(&mut p, "01", &[("FFL", "4")]);
    p["version"] = 1.into();
    for k in ["takeoff", "formatting", "grouping"] {
        p.as_object_mut().unwrap().remove(k);
    }
    let restored = restore(&format!("\u{feff}{}", project_text(&p).unwrap())).unwrap();
    assert_eq!(p, restored);
    let r = build(&restored).unwrap();
    assert!(issue(&r, "JOINTS"));
    assert_eq!(total(&r, "FFL")["spec"], "WN40A PN16 RF");
    assert_eq!(r["totals"].as_array().unwrap().len(), 1);
}

#[test]
fn literal_replacement_uses_resolved_values_and_preview_is_read_only() {
    let mut p = project();
    add(&mut p, "01", &[("AGZ", "1")]);
    it(&mut p, 0, "AGZ")["fitChecked"] = true.into();
    let before = p.clone();
    let op = json!({"from":"示例管","to":"补充管"});
    assert_eq!(replace_items(&mut p, &op, false).unwrap(), 1);
    assert_eq!(p, before);
    assert_eq!(replace_items(&mut p, &op, true).unwrap(), 1);
    assert_eq!(it(&mut p, 0, "AGZ")["fitChecked"], false);
    assert_eq!(it(&mut p, 0, "AGZ")["name"], "补充管");
    assert_eq!(it(&mut p, 0, "AGZ")["qty"], "1");
    assert_eq!(p["db"], before["db"]);
    assert_eq!(replace_items(&mut p, &op, true).unwrap(), 0);
}

#[test]
fn conditional_replacement_supports_parentheses_alltrim_and_precedence() {
    let mut p = project();
    add(&mut p, "01", &[]);
    add(&mut p, "02", &[]);
    let expr = r#"REPLACE ALL 技术规格 WITH "替代型" FOR (ALLTRIM(物料名称)=="QZ" .OR. 物料代号='XX') AND ALLTRIM(排序号)=="BFM""#;
    assert_eq!(
        replace_items(&mut p, &json!({"rule":expr}), true).unwrap(),
        2
    );
    for i in 0..2 {
        assert_eq!(it(&mut p, i, "BFM")["spec"], "替代型");
        assert_eq!(it(&mut p, i, "AGZ")["spec"], "");
    }
    let second = r#"replace all 备注 with “分支” for 排序号='BFM' or 排序号='CWT' and 管段编号='QZ-01-40-GX-H'"#;
    assert_eq!(replace_items(&mut p, &json!(second), true).unwrap(), 3);
    assert_eq!(it(&mut p, 1, "CWT")["note"], "");
}

#[test]
fn invalid_rules_never_change_the_project() {
    let mut p = project();
    add(&mut p, "01", &[]);
    let saved = p.clone();
    for op in [
        json!("REPLACE ALL 数量 WITH '4' FOR 排序号='FFL'"),
        json!("REPLACE ALL 名称 WITH '值' FOR (排序号='CWT'"),
        json!("REPLACE ALL 名称 WITH '值' FOR 其他字段='CWT'"),
        json!("REPLACE ALL 公称直径 WITH '0' FOR 排序号='FFL'"),
        json!("REPLACE ALL 名称 WITH '值' FOR 排序号='AGZ' AND"),
        json!({"key":"qty","value":"3"}),
        json!({"from":"","to":"值"}),
        json!("不支持的指令"),
    ] {
        assert!(replace_items(&mut p, &op, true).is_err(), "{op}");
        assert_eq!(p, saved);
    }
}

#[test]
fn paste_preserves_destination_quantity_and_clears_old_joint_approval() {
    let mut src = item("FFL");
    src["fitChecked"] = true.into();
    src["joints"] = "8".into();
    let pasted = paste_item(
        &src,
        &json!({"dn":"40"}),
        &json!({"qty":"3","grade":"GY","dn":"60"}),
    );
    assert_ne!(pasted["id"], src["id"]);
    assert_eq!(pasted["qty"], "3");
    assert_eq!(pasted["dn"], "60");
    assert_eq!(pasted["grade"], "GY");
    assert_eq!(pasted["joints"], "");
    assert_eq!(pasted["fitChecked"], false);
}

#[test]
fn unusable_total_override_and_invalid_weights_do_not_pollute_outputs() {
    let mut p = project();
    add(&mut p, "01", &[("CWT", "2")]);
    it(&mut p, 0, "CWT")["weight"] = "-2".into();
    let r = build(&p).unwrap();
    assert!(issue(&r, "WEIGHT"));
    assert_eq!(total(&r, "CWT")["weight"], "");
    let key = total(&r, "CWT")["key"].as_str().unwrap();
    p["adjust"][key] = json!({"base":2,"factor":1,"adjusted":"1.5"});
    let result = build(&p).unwrap();
    assert!(issue(&result, "BAD_TOTAL"));
    assert_eq!(total(&result, "CWT")["adjusted"], 2);
    assert_eq!(total(&result, "CWT")["changed"], false);
}

#[test]
fn excessive_fastener_group_is_rejected_before_exceeding_integer_precision() {
    let mut p = project();
    add(&mut p, "01", &[("FFL", "9999999")]);
    p["db"]["bolts"][0]["螺栓数量"] = "9999999".into();
    assert!(build(&p).unwrap_err().contains("超出精度"));
}

#[test]
fn many_sources_share_a_single_total_and_link_to_it_after_sorting() {
    let mut p = project();
    let text = (1..=250)
        .map(|i| format!("QZ-{i}-40-GX,甲,乙"))
        .collect::<Vec<_>>()
        .join("\n");
    let records = preview(&p, &text, &order()).unwrap();
    insert(&mut p, &records).unwrap();
    for line in p["lines"].as_array_mut().unwrap() {
        for it in line["items"].as_array_mut().unwrap() {
            it["qty"] = match it["cat"].as_str().unwrap() {
                "AGZ" => "3.125",
                "FFL" => "2",
                _ => "0",
            }
            .into();
        }
    }
    let r = build(&p).unwrap();
    assert_eq!(r["sourceTotals"].as_object().unwrap().len(), 1250);
    for (cat, expected) in [
        ("AGZ", 781.25),
        ("FFL", 500.0),
        ("GSK", 500.0),
        ("BLT", 2000.0),
        ("NUT", 4000.0),
    ] {
        let t = total(&r, cat);
        assert_eq!(t["qty"].as_f64(), Some(expected));
        let last = t["sources"][249]["id"].as_str().unwrap();
        assert_eq!(source_total(&r, last, cat), Some(t));
        assert_eq!(
            r["sourceTotals"][format!("{last}:{cat}")]["sourceCount"],
            250
        );
    }
}

#[test]
fn factor_edits_across_pages_are_all_or_nothing() {
    let mut p = project();
    for i in 0..180 {
        p["extra"]
            .as_array_mut()
            .unwrap()
            .push(extra("COAT", &format!("材料{i:03}"), "2.5"));
    }
    let r = build(&p).unwrap();
    let first = r["totals"][0]["factorKey"].as_str().unwrap();
    let last = r["totals"][179]["factorKey"].as_str().unwrap();
    p["factorDraft"] = json!({(first):"1.02",(last):"1.101"});
    let snapshot = p.clone();
    assert!(apply_factor_draft(&mut p, &r).is_err());
    assert_eq!(p, snapshot);
    p["factorDraft"][last] = "1.10".into();
    let mut obsolete = r.clone();
    obsolete["totals"].as_array_mut().unwrap().pop();
    assert!(apply_factor_draft(&mut p, &obsolete).is_err());
    assert_eq!(p["factors"], json!({}));
    assert_eq!(apply_factor_draft(&mut p, &r).unwrap(), 2);
    assert!(p.get("factorDraft").is_none());
    let applied = build(&p).unwrap();
    assert_eq!(applied["totals"][0]["adjusted"], 2.55);
    assert_eq!(applied["totals"][179]["adjusted"], 2.75);
    assert!(!issue(&applied, "FACTOR_PENDING"));
}

#[test]
fn legacy_fit_key_preserves_nulls_strings_and_canonical_numbers() {
    let key = fit_key(
        &json!({"grade":"GX","dn":"40"}),
        &json!({"dn":40.0,"grade":"","name":null,"pn":"PN16"}),
        &json!({"PN":16.0}),
    );
    assert_eq!(
        key,
        r#"["GX","40",40,"",null,null,"PN16",null,null,16,null,null,null]"#
    );
    let tag = parse_tag("\u{feff}qz-01-dn40-gx", &order()).unwrap();
    assert_eq!(tag["tag"], "QZ-01-40-GX");
}

#[test]
fn invalid_data_shapes_fail_gracefully_even_before_restore() {
    let mut p = project();
    p["manual"] = json!([false]);
    assert!(build(&p).is_err());
    p["manual"] = json!([]);
    p["lines"] = json!([{"id":uid(),"items":[1]}]);
    assert!(build(&p).is_err());
    assert!(build(&Value::Null).is_err());
}
