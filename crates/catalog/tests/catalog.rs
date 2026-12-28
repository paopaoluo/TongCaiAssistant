use serde_json::{Value, json};
use std::fs;
use tc_catalog::{
    Catalog, compare_editions, coverage, init_library, merge_table, reset_fit, swap_copy,
};
use tempfile::tempdir;

fn pair() -> Value {
    let a: Value = serde_json::from_str(include_str!("../../../data/installed.json")).unwrap();
    let b: Value = serde_json::from_str(include_str!("../../../data/library.json")).unwrap();
    json!({"primary":a,"revision":b})
}

fn decode(pair: &Value) -> Result<Catalog, String> {
    Catalog::from_bytes(&serde_json::to_vec(pair).unwrap())
}

fn rows<'a>(x: &'a Value, k: &str) -> &'a [Value] {
    x[k].as_array().unwrap()
}

#[test]
fn public_starts_empty_and_examples_are_independent() {
    let c = Catalog::public();
    assert!(c.is_public());
    assert_eq!(c.default_policy(), "explicit");
    assert_eq!(
        c.editions(),
        json!({"installed":"空白自建库","patched":"示例A","patch":"示例B"})
    );
    let p = c.new_project("  练习  ", "installed", "").unwrap();
    assert_eq!(p["name"], "练习");
    assert_eq!(p["format"], "tongcai-project");
    assert_eq!(p["version"], 2);
    assert_eq!(p["takeoff"], "explicit");
    assert_eq!(p["formatting"], "original");
    assert_eq!(p["id"].as_str().unwrap().len(), 24);
    for k in ["grades", "pipes", "bolts", "gaskets", "tracing"] {
        assert!(rows(&p["db"], k).is_empty())
    }
    assert_eq!(tc_mto::restore(&p.to_string()).unwrap(), p);
    for id in ["patched", "patch"] {
        let mut demo = c.edition(id).unwrap();
        assert_eq!(demo["publicDemo"], true);
        assert!(rows(&coverage(&demo), "issues").is_empty());
        assert_eq!(
            c.new_project("测试", id, "").unwrap()["takeoff"],
            "explicit"
        );
        for grade in rows(&demo, "grades") {
            for field in ["弯头材料", "管子材料", "垫片材料", "法兰材料"] {
                assert!(grade[field].as_str().unwrap().contains("演示"))
            }
        }
        demo["grades"][0]["PN"] = "改动".into();
        assert_ne!(c.edition(id).unwrap()["grades"][0]["PN"], "改动");
    }
    assert!(c.edition("other").is_err());
    assert!(c.new_project("示例", "installed", "unknown").is_err());
}

#[test]
fn demo_runs_with_the_calculation_engine() {
    let c = Catalog::public();
    let p = c.demo();
    assert_eq!(p["db"]["id"], "patched");
    assert_eq!(p["sample"], true);
    assert_eq!(p["takeoff"], "observed");
    assert_eq!(rows(&p, "lines").len(), 5);
    assert_eq!(rows(&p, "conditions").len(), 5);
    assert_eq!(p["lines"][0]["tag"], "DEMO-A001-25-TC1-H");
    assert_eq!(p["lines"][3]["ins"], "C");
    assert_eq!(p["thermal"]["cname"], "演示保冷层");
    let r = tc_mto::build(&p).unwrap();
    assert_eq!(rows(&r, "draft").len(), 20);
    assert!(rows(&r, "held").is_empty());
    assert!(!rows(&r, "issues").iter().any(|v| v["level"] == "error"));
    assert!(
        rows(&r, "usable")
            .iter()
            .all(|v| v["material"].as_str().unwrap().contains("演示"))
    );
    let total = |cat: &str| {
        rows(&r, "totals")
            .iter()
            .find(|v| v["cat"] == cat && v["grade"] == "TC1" && v["dn"] == "25")
            .unwrap()["qty"]
            .clone()
    };
    assert_eq!(total("AGZ"), 20.7);
    assert_eq!(total("BLT"), 48);
    assert_eq!(total("NUT"), 48);
    let fits = rows(&r, "fits")
        .iter()
        .map(|f| json!([f["bolt"], f["nut"], f["gasket"]]))
        .collect::<Vec<_>>();
    assert_eq!(json!(fits), json!([[44, 44, 11], [4, 4, 1], [0, 0, 3]]));
    assert_eq!(tc_mto::restore(&p.to_string()).unwrap(), p);
}

#[test]
fn swap_keeps_source_untouched_and_removes_derived_rows() {
    let c = Catalog::public();
    let mut p = c.demo();
    p["formal"] = json!({"a":{"qty":"3"}});
    p["factorDraft"] = json!({"AGZ":"1.1"});
    p["factors"] = json!({"AGZ":"1.05"});
    p["manual"] = json!([{"id":tc_mto::uid(),"cat":"EQT","name":"手工","qty":"1","unit":"件"}]);
    let manual = json!({"id":tc_mto::uid(),"cat":"PINS","name":"手填","qty":"3","unit":"m"});
    p["extra"] = json!([manual,{"id":tc_mto::uid(),"cat":"PINS","source":"计算","name":"计算量","qty":"5","unit":"m"}]);
    p["lines"][0]["items"][3]["fitChecked"] = true.into();
    let saved = p.clone();
    let q = swap_copy(&p, &c.edition("patch").unwrap(), "observed", "");
    assert_eq!(p, saved);
    assert_ne!(p["id"], q["id"]);
    assert_eq!(q["rebasedFrom"]["library"], "示例A");
    assert_eq!(q["extra"], json!([manual]));
    assert_eq!(tc_mto::restore(&q.to_string()).unwrap(), q);
    assert_eq!(q["conditions"], p["conditions"]);
    assert_eq!(q["lines"][0]["items"][3]["fitChecked"], false);
    assert_eq!(q["manual"], json!([]));
    assert!(q.get("factorDraft").is_none());
    for k in [
        "formal",
        "adjust",
        "catalog",
        "factors",
        "auxAudit",
        "specTrace",
        "auxSources",
    ] {
        assert_eq!(q[k], json!({}))
    }
    let r = tc_mto::build(&q).unwrap();
    assert_eq!(
        rows(&r, "totals")
            .iter()
            .find(|v| v["cat"] == "NUT")
            .unwrap()["qty"],
        72
    );
}

#[test]
fn catalog_rejects_mixed_truncated_or_ambiguous_data() {
    let fixture = pair();
    assert!(decode(&fixture).unwrap().is_public());
    let corruptions: [fn(&mut Value); 13] = [
        |p| {
            p["revision"].as_object_mut().unwrap().remove("publicDemo");
        },
        |p| p["revision"]["publicDemo"] = false.into(),
        |p| p["primary"]["source"] = "invalid".into(),
        |p| p["primary"]["grades"][0][0] = "__proto__".into(),
        |p| {
            p["primary"]["grades"][1][0].as_array_mut().unwrap().pop();
        },
        |p| p["primary"]["tracing"][1][1][2] = "1".into(),
        |p| {
            for row in p["primary"]["pipes"][1].as_array_mut().unwrap() {
                row[1] = "不存在".into();
            }
        },
        |p| p["revision"]["bolts"][0]["螺母数量"] = "-2".into(),
        |p| p["revision"]["grades"][0]["管道等级"] = "TC2".into(),
        |p| p["revision"]["pipes"][0]["DN"] = json!({"bad":true}),
        |p| p["revision"]["grades"][0]["管子名称"] = "<script>".into(),
        |p| p["revision"]["gaskets"] = Value::Null,
        |p| p["other"] = "ignored?".into(),
    ];
    for (i, mutate) in corruptions.into_iter().enumerate() {
        let mut bad = fixture.clone();
        mutate(&mut bad);
        assert!(decode(&bad).is_err(), "bad input {i}");
    }
    let duplicate = fixture.to_string().replacen(
        "\"publicDemo\":true",
        "\"publicDemo\":false,\"publicDemo\":true",
        1,
    );
    assert!(
        Catalog::from_bytes(duplicate.as_bytes())
            .unwrap_err()
            .contains("重复")
    );
    assert!(Catalog::from_bytes(&vec![b' '; 6_000_001]).is_err());
    let temp = tempdir().unwrap();
    let file = temp.path().join("materials.json");
    let bom = format!("\u{feff}{fixture}");
    fs::write(&file, &bom).unwrap();
    let c = Catalog::load(&file).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), bom);
    fs::write(&file, "{}").unwrap();
    assert!(Catalog::load(&file).is_err());
    assert_eq!(c.edition("patched").unwrap()["name"], "示例A");
}

#[test]
fn merges_are_atomic_and_keep_explicit_pipe_choices() {
    let mut p = Catalog::public()
        .new_project("练习", "installed", "")
        .unwrap();
    let pipes = json!([{"表名":"练习","DN":"25","壁厚":"Φ36.27×2.17"},{"表名":"练习","DN":"25","壁厚":"Φ36.27×2.31"}]);
    assert_eq!(
        merge_table(&mut p, "pipes", pipes.as_array().unwrap()).unwrap(),
        (2, 0)
    );
    let saved = p.clone();
    let duplicate = [
        json!({"表名":"新","DN":"32","壁厚":"A"}),
        json!({"表名":"新","DN":"32","壁厚":"a"}),
    ];
    assert!(merge_table(&mut p, "pipes", &duplicate).is_err());
    let invalid = [pipes[1].clone(), json!({"表名":"练习","DN":"0","壁厚":"B"})];
    assert!(merge_table(&mut p, "pipes", &invalid).is_err());
    assert!(
        merge_table(
            &mut p,
            "bolts",
            &[json!({"表名":"练习","DN":"20","螺栓数量":"1.2","螺母数量":"2"})]
        )
        .is_err()
    );
    assert_eq!(p, saved);
    assert_eq!(
        merge_table(&mut p, "pipes", &[pipes[0].clone(), duplicate[0].clone()]).unwrap(),
        (1, 1)
    );
    assert_eq!(
        merge_table(
            &mut p,
            "media",
            &[json!({"物料代号":" dm ","介质名称":"演示"})]
        )
        .unwrap(),
        (1, 0)
    );
    assert_eq!(
        merge_table(
            &mut p,
            "media",
            &[json!({"物料代号":"DM","介质名称":"更新"})]
        )
        .unwrap(),
        (0, 1)
    );
    assert_eq!(p["media"][0]["介质名称"], "更新");
}

#[test]
fn coverage_and_grade_uses_do_not_mutate_the_original() {
    let c = Catalog::public();
    let mut p = c.demo();
    let mut db = c.edition("patch").unwrap();
    db["grades"][0]["螺栓螺母表"] = "测试（表".into();
    db["bolts"][0]["表名"] = "测试（表）".into();
    let diagnostics = coverage(&db);
    assert_eq!(diagnostics["suggestions"][0]["to"], "测试（表）");
    assert_eq!(db["grades"][0]["螺栓螺母表"], "测试（表");
    p["lines"][0]["items"][0]["grade"] = "TC1".into();
    p["lines"][0]["items"][1]["grade"] = "缺失".into();
    let changes = compare_editions(&p["db"], &db, rows(&p, "lines"));
    let find = |name: &str| {
        changes
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["grade"] == name)
            .unwrap()
    };
    assert_eq!(find("TC1")["uses"], 3);
    assert_eq!(find("缺失")["state"], "均未定义");
    assert_eq!(init_library(&mut p, "conditions").unwrap(), 0);
    p["formal"] = json!({"x:BLT":{},"x:GSK":{},"x:NUT":{},"y:GSK":{}});
    reset_fit(&mut p, "x");
    assert_eq!(p["formal"], json!({"y:GSK":{}}));
}

// Recreate the legacy *shape* using only the three synthetic teaching records.
fn full_shape() -> Value {
    let mut source = pair();
    for part in ["primary", "revision"] {
        source[part].as_object_mut().unwrap().remove("publicDemo");
    }
    source["revision"]["revision"] = "20190923".into();
    let shared = "演示共享表A";
    for (part, counts) in [
        ("primary", [18, 195, 2468, 22]),
        ("revision", [23, 24, 258, 0]),
    ] {
        let packed = part == "primary";
        for (kind, n) in ["grades", "pipes", "bolts", "tracing"]
            .into_iter()
            .zip(counts)
        {
            if n == 0 {
                continue;
            }
            let table = &mut source[part][kind];
            let base = if packed { &table[1] } else { &*table };
            let seed = base.as_array().unwrap();
            let keys = table[0].as_array();
            let mut rows = Vec::new();
            for i in 0..n {
                let mut r = seed[i % seed.len()].clone();
                let mut set = |name: &str, v: String| {
                    if packed {
                        let pos = keys.unwrap().iter().position(|k| k == name).unwrap();
                        r[pos] = v.into();
                    } else {
                        r[name] = v.into()
                    }
                };
                set("记录号", (i + 1).to_string());
                match kind {
                    "grades" => {
                        let grade = ["L1B", "L2E", "L1E"]
                            .get(i)
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| format!("DM{i}"));
                        set("管道等级", grade);
                        if i % 3 != 1 {
                            set("螺栓螺母表", shared.into())
                        }
                    }
                    "tracing" => {
                        set("DN1", (i + 1).to_string());
                        set("DN2", (i + 10).to_string());
                    }
                    _ => {
                        if i >= seed.len() {
                            set("DN", (100 + i).to_string())
                        }
                        if kind == "bolts" {
                            set(
                                "表名",
                                if packed {
                                    shared.into()
                                } else {
                                    shared.to_lowercase()
                                },
                            )
                        }
                    }
                }
                rows.push(r);
            }
            if packed {
                table[1] = Value::Array(rows)
            } else {
                *table = Value::Array(rows)
            }
        }
    }
    source
}

#[test]
fn complete_external_pair_replaces_entire_named_tables_without_altering_snapshots() {
    let mut demo = Catalog::public();
    let p = demo.demo();
    let snapshot = p.to_string();
    let mut fixture = full_shape();
    demo = decode(&fixture).unwrap();
    assert!(!demo.is_public());
    let base = demo.edition("installed").unwrap();
    let mixed = demo.edition("patched").unwrap();
    let patch = demo.edition("patch").unwrap();
    assert_eq!(
        ["grades", "pipes", "bolts", "tracing"].map(|k| rows(&base, k).len()),
        [18, 195, 2468, 22]
    );
    assert_eq!(rows(&mixed, "pipes").len(), 219);
    assert_eq!(mixed["bolts"], patch["bolts"]);
    assert_eq!(mixed["grades"], patch["grades"]);
    assert_eq!(mixed["tracing"], base["tracing"]);
    assert_eq!(
        demo.new_project("甲", "installed", "").unwrap()["takeoff"],
        "observed"
    );
    assert_eq!(
        demo.new_project("乙", "patch", "").unwrap()["takeoff"],
        "explicit"
    );
    assert_eq!(demo.demo()["db"]["id"], "installed");
    fixture["revision"]["bolts"].as_array_mut().unwrap().pop();
    assert!(decode(&fixture).is_err());
    assert_eq!(demo.edition("patch").unwrap(), patch);
    assert_eq!(p.to_string(), snapshot);
    assert_eq!(tc_mto::restore(&snapshot).unwrap(), p);
}
