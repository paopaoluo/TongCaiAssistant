use encoding_rs::GBK;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tc_catalog::{
    Catalog, compare, coverage, fields, map_old_row, merge_table, open_business, read_dbf,
    read_library, read_table,
};
use tempfile::tempdir;

fn gbk(s: &str) -> Vec<u8> {
    let (bytes, _, errors) = GBK.encode(s);
    assert!(!errors);
    bytes.into_owned()
}

fn dbf(cols: &[(&str, u8, u8)], rows: &[Vec<Vec<u8>>]) -> Vec<u8> {
    let start = 33 + 32 * cols.len();
    let width = 1 + cols.iter().map(|f| f.2 as usize).sum::<usize>();
    let mut out = vec![0; start];
    out[0] = 0x30;
    out[4..8].copy_from_slice(&(rows.len() as u32).to_le_bytes());
    out[8..10].copy_from_slice(&(start as u16).to_le_bytes());
    out[10..12].copy_from_slice(&(width as u16).to_le_bytes());
    out[start - 1] = 13;
    for (j, &(name, kind, len)) in cols.iter().enumerate() {
        let pos = 32 + 32 * j;
        let name = gbk(name);
        assert!(name.len() <= 11);
        out[pos..pos + name.len()].copy_from_slice(&name);
        out[pos + 11] = kind;
        out[pos + 16] = len;
    }
    for row in rows {
        assert_eq!(cols.len(), row.len());
        out.push(b' ');
        for (data, &(_, _, size)) in row.iter().zip(cols) {
            assert!(data.len() <= size as usize);
            out.extend_from_slice(data);
            out.resize(out.len() + size as usize - data.len(), b' ');
        }
    }
    out.push(0x1a);
    out
}

fn write_rows(dir: &Path, name: &str, cols: &[&str], rows: &[Value]) -> PathBuf {
    let file = dir.join(format!("{name}.dbf"));
    let format = cols.iter().map(|&k| (k, b'C', 50)).collect::<Vec<_>>();
    let data = rows
        .iter()
        .map(|row| {
            cols.iter()
                .map(|&k| gbk(row[k].as_str().unwrap_or("")))
                .collect()
        })
        .collect::<Vec<_>>();
    fs::write(&file, dbf(&format, &data)).unwrap();
    file
}

fn size(v: &Value, k: &str) -> usize {
    v[k].as_array().unwrap().len()
}

#[test]
fn record_numbers_are_physical_and_binary_integers_are_signed() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("教学.DBF");
    let fields = [
        ("名称", b'C', 8),
        ("数量", b'N', 5),
        ("编号", b'I', 4),
        ("设定", b'L', 1),
        ("日期", b'D', 8),
        ("系数", b'F', 5),
    ];
    let row = vec![
        gbk("阀门"),
        gbk("2.00"),
        (-12_i32).to_le_bytes().to_vec(),
        vec![b'T'],
        gbk("20010101"),
        gbk("1.0"),
    ];
    let mut data = dbf(&fields, &[row.clone(), row.clone(), row]);
    let start = u16::from_le_bytes(data[8..10].try_into().unwrap()) as usize;
    let width = u16::from_le_bytes(data[10..12].try_into().unwrap()) as usize;
    data[start + width] = b'*';
    data[start + width + 1] = 0xff;
    fs::write(&path, &data).unwrap();
    let rows = read_dbf(&path).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        json!({"名称":"阀门","数量":"2.00","编号":"-12","设定":"T","日期":"20010101","系数":"1.0","#":"1"})
    );
    assert_eq!(rows[1]["#"], "3");
    assert_eq!(fs::read(&path).unwrap(), data);
}

#[test]
fn strict_header_and_gbk_checks_fail_closed() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("测试.dbf");
    let base = dbf(&[("X", b'C', 3)], &[vec![gbk("ok")]]);
    for (pos, b) in [
        (0, 0u8),
        (8, 1),
        (10, 1),
        (43, b'M'),
        (48, 0),
        (48, 4),
        (64, 0),
        (65, 1),
        (68, 0x81),
    ] {
        let mut bytes = base.clone();
        bytes[pos] = b;
        fs::write(&path, bytes).unwrap();
        assert!(read_dbf(&path).is_err(), "offset={pos}");
    }
    for invalid in [
        dbf(&[("X", b'C', 1), ("X", b'C', 1)], &[]),
        dbf(&[("constructor", b'C', 2)], &[]),
        dbf(&[("#", b'C', 1)], &[]),
        base[..67].to_vec(),
        vec![],
    ] {
        fs::write(&path, invalid).unwrap();
        assert!(read_dbf(&path).is_err());
    }
    let mut huge = base;
    huge[4..8].copy_from_slice(&50_001u32.to_le_bytes());
    fs::write(&path, huge).unwrap();
    assert!(read_dbf(&path).is_err());
}

#[test]
fn damaged_legacy_heading_skipped_only_for_the_expected_equipment_table() {
    let dir = tempdir().unwrap();
    let bytes = dbf(
        &[("设备位号", b'C', 10), ("名称", b'C', 2)],
        &[
            vec![gbk("设备位号"), vec![0x20, 0x81]],
            vec![gbk("DM-A"), gbk("台")],
        ],
    );
    let path = dir.path().join("设备隔热材料表.dbf");
    fs::write(&path, &bytes).unwrap();
    assert_eq!(
        read_dbf(&path).unwrap(),
        vec![json!({"#":"2","设备位号":"DM-A","名称":"台"})]
    );
    let other = dir.path().join("其他.dbf");
    fs::write(&other, &bytes).unwrap();
    assert!(read_dbf(&other).is_err());
}

#[test]
fn dbf_aliases_preserve_blank_fields_and_named_tables_get_their_stem() {
    let dir = tempdir().unwrap();
    let file = write_rows(
        dir.path(),
        "试用表",
        &["DN", "壁厚"],
        &[json!({"DN":"25","壁厚":"演示值"})],
    );
    assert_eq!(
        read_table(&file, "pipes").unwrap()[0],
        json!({"表名":"试用表","DN":"25","壁厚":"演示值"})
    );
    assert!(read_table(&file, "bolts").is_err());
    let old = json!({"物料名称":"DM","状态":"液","工作表压":"3","压力代号":"候选","YLGDDH":"","管道等级":"TC1","试压介质":"演示介质"});
    let file = write_rows(
        dir.path(),
        "旧工况",
        &[
            "物料名称",
            "状态",
            "工作表压",
            "压力代号",
            "YLGDDH",
            "管道等级",
            "试压介质",
        ],
        std::slice::from_ref(&old),
    );
    let rows = read_table(&file, "conditions").unwrap();
    assert_eq!(rows[0]["物料代号"], "DM");
    assert_eq!(rows[0]["压力管道代号"], "");
    assert_eq!(rows[0]["工作压力"], "3");
    assert_eq!(rows[0]["试验介质"], "演示介质");
    assert_eq!(map_old_row("media", &old)["介质状态"], "液");
}

#[test]
fn sparse_legacy_tables_preserve_unsupplied_fields_but_apply_explicit_blanks() {
    let dir = tempdir().unwrap();
    let mut p = Catalog::public().demo();
    p["conditions"] = json!([{"物料代号":"DEMO","管道等级":"TC1","压力管道代号":"演示旧值",
        "设计压力":"1.3","工作压力":"0.8","工作温度":"70","设计温度":"90",
        "试验压力":"2","试验介质":"水","备注":"保留这条手填说明"}]);
    let file = write_rows(
        dir.path(),
        "旧工况",
        &["物料名称", "管道等级", "YLGDDH", "试压介质"],
        &[
            json!({"物料名称":"demo","管道等级":"tc1","YLGDDH":"演示新值","试压介质":""}),
            json!({"物料名称":"NEW","管道等级":"TC1","YLGDDH":"演示新增","试压介质":"水"}),
        ],
    );
    let rows = read_table(&file, "conditions").unwrap();
    assert!(rows[0].get("工作压力").is_none());
    assert_eq!(rows[0]["试验介质"], "");
    assert_eq!(merge_table(&mut p, "conditions", &rows).unwrap(), (1, 1));
    let prior = &p["conditions"][0];
    assert_eq!(prior["备注"], "保留这条手填说明");
    assert_eq!(prior["压力管道代号"], "演示新值");
    assert_eq!(prior["试验介质"], "");
    assert_eq!(p["conditions"][1]["设计压力"], "");
    let report = tc_mto::build(&p).unwrap();
    for (k, v) in [
        ("设计压力", "1.3"),
        ("工作压力", "0.8"),
        ("工作温度", "70"),
        ("设计温度", "90"),
        ("试验压力", "2"),
    ] {
        assert_eq!(report["features"][0][k], v, "{k}");
    }
    for (kind, cols, row, keep, change) in [
        (
            "media",
            vec!["物料名称", "状态"],
            json!({"物料名称":"DEMO","状态":"演示状态"}),
            "介质名称",
            "介质状态",
        ),
        (
            "valves",
            vec!["物料名称", "管道等级", "材料"],
            json!({"物料名称":"DEMO","管道等级":"TC1","材料":"演示新材料"}),
            "阀门型号",
            "材料",
        ),
    ] {
        let before = p[kind][0].clone();
        let f = write_rows(dir.path(), kind, &cols, &[row]);
        let update = read_table(&f, kind).unwrap();
        assert_eq!(merge_table(&mut p, kind, &update).unwrap(), (0, 1));
        assert_eq!(p[kind][0][keep], before[keep]);
        assert_eq!(p[kind][0][change], update[0][change]);
    }
    let without_key = write_rows(
        dir.path(),
        "缺等级",
        &["物料代号", "工作表压"],
        &[json!({"物料代号":"DEMO","工作表压":"2"})],
    );
    assert!(
        read_table(&without_key, "conditions")
            .unwrap_err()
            .contains("管道等级")
    );
    let before = p.clone();
    let mut invalid = rows;
    invalid[0]["压力管道代号"] = "不应应用".into();
    invalid[1]["管道等级"] = "".into();
    assert!(merge_table(&mut p, "conditions", &invalid).is_err());
    assert_eq!(p, before);
    let csv = dir.path().join("不完整.csv");
    fs::write(&csv, "物料代号,管道等级,YLGDDH\nDEMO,TC1,演示值").unwrap();
    assert!(read_table(&csv, "conditions").is_err());
}

#[test]
fn project_csv_handles_quotes_and_bom_but_rejects_ambiguous_headers() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("材料.csv");
    let text = "表名,DN,壁厚\r\n\"练习,\"\"甲\"\"\",25,\"演示\n多行\"\n";
    let mut utf16 = vec![0xff, 0xfe];
    for c in text.encode_utf16() {
        utf16.extend(c.to_le_bytes())
    }
    for bytes in [gbk(text), format!("\u{feff}{text}").into_bytes(), utf16] {
        fs::write(&file, bytes).unwrap();
        let rows = read_table(&file, "pipes").unwrap();
        assert_eq!(rows[0]["表名"], "练习,\"甲\"");
        assert_eq!(rows[0]["壁厚"], "演示\n多行");
    }
    for malformed in [
        "表名,DN,DN\n练习,1,2",
        "表名,DN,壁厚\n单列",
        "表名,DN,壁厚\n\"错,2,3",
        "DN,壁厚\n1,2",
    ] {
        fs::write(&file, malformed).unwrap();
        assert!(read_table(&file, "pipes").is_err());
    }
}

fn material_files(path: &Path) {
    let mut db = Catalog::public().edition("patched").unwrap();
    db["grades"][0]["管子壁厚表"] = "练习管表".into();
    db["grades"][0]["螺栓螺母表"] = "练习紧固件".into();
    db["grades"][0]["管子材料"] = "演示新材料".into();
    write_rows(
        path,
        "管件定义表",
        fields("grades"),
        &[json!({}), db["grades"][0].clone()],
    );
    write_rows(
        path,
        "练习管表",
        &fields("pipes")[1..],
        &[db["pipes"][1].clone()],
    );
    write_rows(
        path,
        "练习紧固件",
        &fields("bolts")[1..],
        &[db["bolts"][1].clone()],
    );
    write_rows(
        path,
        "伴热管径对应表",
        &["DN1", "DN2"],
        &[json!({"DN1":"0","DN2":"0"}), json!({"DN1":"25","DN2":"43"})],
    );
}

#[test]
fn a_custom_library_contains_no_project_rows_and_never_uses_demo_fallbacks() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    material_files(dir);
    write_rows(
        dir,
        "正式材料表",
        &["管段编号", "排序号"],
        &[json!({"管段编号":"HIDDEN-X-25-TC1","排序号":"AGZ"})],
    );
    fs::write(dir.join("未知.dbf"), [0; 40]).unwrap();
    for name in [
        "LSB1",
        "LSBA9",
        "FOXUSER",
        "11",
        "TEMP",
        "TMP88",
        "临时管段表",
    ] {
        fs::write(dir.join(format!("{name}.DBF")), [0; 40]).unwrap();
    }
    let sub = dir.join("其他工程");
    fs::create_dir(&sub).unwrap();
    material_files(&sub);
    let pack = read_library(&[dir.to_owned()]).unwrap();
    let db = &pack["db"];
    assert_eq!(db["id"], "custom");
    assert!(!pack.to_string().contains("HIDDEN-X"));
    assert_eq!(
        ["grades", "pipes", "bolts", "tracing"].map(|k| size(db, k)),
        [1, 1, 1, 1]
    );
    assert_eq!(db["grades"][0]["记录号"], "2");
    assert_eq!(db["tracing"][0]["记录号"], "2");
    assert_eq!(size(&pack, "notes"), 1);
    assert_eq!(size(&coverage(db), "issues"), 0);
    let only = read_library(&[dir.join("管件定义表.dbf")]).unwrap();
    assert_eq!(size(&only["db"], "pipes"), 0);
    assert_eq!(size(&coverage(&only["db"]), "issues"), 2);
    let files = [dir.join("管件定义表.dbf"), sub.join("练习管表.dbf")];
    assert!(read_library(&files).unwrap_err().contains("同一目录"));
    let repeated = [files[0].clone(), files[0].clone()];
    assert!(read_library(&repeated).unwrap_err().contains("同名"));
    assert!(read_library(&[files[1].clone()]).is_err());
    fs::write(&files[0], [0; 32]).unwrap();
    assert!(read_library(&[dir.to_owned()]).is_err());
}

fn business_files(dir: &Path) {
    let source = "A001-DM-TC1-25-H";
    let keys = [
        "管段编号",
        "排序号",
        "名称",
        "数量",
        "公称直径",
        "管道等级",
        "起始点",
        "终点",
        "单位",
        "PN",
        "单重",
    ];
    write_rows(
        dir,
        "管段划分表",
        &["物料代号", "管道编号", "公称直径", "管道等级", "隔热代号"],
        &[json!({"物料代号":"2","管道编号":"1","公称直径":"4","管道等级":"3","隔热代号":"5"})],
    );
    let pipe = json!({"管段编号":source,"排序号":"AGZ","数量":"12.5","公称直径":"25","管道等级":"TC1","起始点":"教学模型","终点":"演示出口","单重":"1.7"});
    let flange =
        json!({"管段编号":source,"排序号":"FFL","数量":"2.00","公称直径":"25","管道等级":"TC1"});
    let bolt =
        json!({"管段编号":source,"排序号":"HLS","数量":"8","公称直径":"25","管道等级":"TC1"});
    let nut = json!({"管段编号":source,"排序号":"ILM","数量":"8","公称直径":"25","管道等级":"TC1"});
    let gasket =
        json!({"管段编号":source,"排序号":"GDP","数量":"2","公称直径":"25","管道等级":"TC1"});
    let mut draft = pipe.clone();
    draft["数量"] = "2.5".into();
    write_rows(dir, "管段材料表", &keys, &[draft, flange.clone()]);
    write_rows(
        dir,
        "正式材料表",
        &keys,
        &[
            json!({}),
            flange.clone(),
            pipe.clone(),
            bolt,
            nut,
            gasket,
            json!({"管段编号":source,"排序号":"UNKNOWN"}),
            json!({"管段编号":"bad","排序号":"AGZ"}),
        ],
    );
    write_rows(
        dir,
        "最终材料表",
        &keys,
        &[
            json!({"排序号":"AGZ","数量":"1"}),
            json!({"排序号":"1A","名称":source}),
            pipe,
            flange,
            json!({"管段编号":"其他","排序号":"GDP","数量":"2","公称直径":"25","管道等级":"TC1"}),
        ],
    );
    write_rows(
        dir,
        "管段表",
        &["管段编号"],
        &[
            json!({"管段编号":source}),
            json!({"管段编号":"a001-dm-tc1-dn025-h"}),
            json!({"管段编号":"A002-DM-TC1-32"}),
        ],
    );
    write_rows(
        dir,
        "管段明细表",
        &["管段编号"],
        &[json!({"管段编号":"A003-DM-TC1-40"})],
    );
    write_rows(
        dir,
        "管道特性表",
        &[
            "管段号",
            "起点",
            "终点",
            "YLGDDH",
            "备注",
            "试压介质",
            "工作表压",
        ],
        &[
            json!({"管段号":source,"起点":"旧端点","终点":"演示出口","备注":"演示","试压介质":"演示介质","工作表压":"1.5"}),
        ],
    );
    write_rows(
        dir,
        "压力等级表",
        &["物料名称", "管道等级", "YLGDDH"],
        &[json!({"物料名称":"DM","管道等级":"TC1","YLGDDH":"演示候选"})],
    );
    write_rows(
        dir,
        "保温厚度表",
        &["BWCLMC", "BLCLMC", "保温厚度1", "保冷厚度2"],
        &[json!({"BWCLMC":"演示保温","BLCLMC":"演示保冷","保温厚度1":"21","保冷厚度2":"32"})],
    );
    write_rows(
        dir,
        "管道防腐表",
        &["FXDQMC", "面漆名称", "底漆单耗", "底漆层数"],
        &[json!({"FXDQMC":"演示底层","面漆名称":"演示表层","底漆单耗":"220","底漆层数":"3"})],
    );
    write_rows(
        dir,
        "管道防腐面积表",
        &["管道代号"],
        &[json!({"管道代号":source})],
    );
    write_rows(
        dir,
        "设备保温条件",
        &[
            "设备位号",
            "设备名称",
            "设备台数",
            "直径MM",
            "直筒高度MM",
            "BWFTGS",
            "BWPGGS",
        ],
        &[
            json!({"设备位号":"设备位号"}),
            json!({"设备位号":"TEST-A","设备名称":"模型","设备台数":"2","直径MM":"300","直筒高度MM":"500","BWFTGS":"1","BWPGGS":"0"}),
        ],
    );
    fs::write(dir.join("TEMP1.DBF"), [1, 2, 3]).unwrap();
}

#[test]
fn stage_isolation_normalized_duplicates_and_foreign_keys() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    business_files(dir);
    let batch = open_business(&[dir.to_owned()]).unwrap();
    let summary = batch.summary();
    assert_eq!(
        summary["order"],
        json!(["seq", "media", "grade", "dn", "ins"])
    );
    assert_eq!(summary["ignored"], 1);
    let by = &summary["by"];
    assert_eq!(by["formal"]["segments"], 1);
    assert_eq!(by["formal"]["count"], 5);
    assert_eq!(by["draft"]["count"], 2);
    assert_eq!(by["final"]["count"], 3);
    assert_eq!(size(&by["formal"], "invalid"), 1);
    assert_eq!(size(&by["formal"], "orphans"), 1);
    assert_eq!(size(&by["final"], "invalid"), 1);
    assert_eq!(by["tags"]["duplicates"], 1);
    assert_eq!(by["tags"]["segments"], 2);
    assert_eq!(by["listing"]["segments"], 1);
    let db = Catalog::public().edition("patched").unwrap();
    assert!(
        batch
            .import("bogus", &db, "测试", false, "observed", true)
            .is_err()
    );
    let p = batch
        .import("formal", &db, "测试", true, "observed", true)
        .unwrap();
    assert_eq!(size(&p, "lines"), 1);
    let l = &p["lines"][0];
    assert_eq!(l["tag"], "A001-DM-TC1-25-H");
    assert_eq!(l["start"], "教学模型");
    assert_eq!(l["end"], "演示出口");
    assert_eq!(size(l, "items"), 2);
    assert_eq!(l["items"][0]["sourceRow"], "2");
    assert_eq!(l["items"][0]["qty"], "2");
    assert_eq!(l["items"][0]["originalQty"], "2.00");
    assert_eq!(l["items"][1]["weight"], "1.7");
    assert_eq!(p["legacy"]["stages"]["formal"][2]["cat"], "BLT");
    assert_eq!(p["legacy"]["stages"]["formal"][2]["row"], "4");
    assert_eq!(size(&p["legacy"], "warnings"), 2);
    let id = l["id"].as_str().unwrap();
    assert_eq!(p["features"][id]["压力管道代号"], "");
    assert_eq!(p["features"][id]["试验介质"], "演示介质");
    assert_eq!(p["conditions"][0]["压力管道代号"], "演示候选");
    assert_eq!(p["thermal"]["ct2"], "32");
    assert_eq!(p["paint"]["lines"], json!([id]));
    assert_eq!(p["paint"]["rateUnit"], "g");
    assert_eq!(p["paint"]["primerLayers"], "3");
    assert_eq!(size(&p, "equipment"), 1);
    assert_eq!(p["equipment"][0]["椭圆封头"], "1");
    let mut r = tc_mto::build(&p).unwrap();
    compare(&p, &mut r);
    let archive = &r["archive"];
    assert_eq!(size(archive, "missing"), 2);
    assert_eq!(size(archive, "baseChanges"), 1);
    assert_eq!(size(archive, "incomp"), 0);
    assert_eq!(archive["endpointConflicts"], 1);
    assert_eq!(archive["pressureConflicts"], 1);
    assert_eq!(r["legacyConditions"][0][9], "");
    assert_eq!(r["fits"][0]["bolt"], 8);
    assert_eq!(r["fits"][0]["nut"], 8);
    assert_eq!(tc_mto::restore(&p.to_string()).unwrap(), p);
    let draft = batch
        .import("draft", &db, "分阶段", false, "observed", false)
        .unwrap();
    assert_eq!(draft["lines"][0]["items"][0]["qty"], "2.5");
    assert!(draft.get("equipment").is_none());
    assert!(draft.get("features").is_none());
    assert_eq!(size(&draft, "conditions"), 0);
    let last = batch
        .import("final", &db, "最终", false, "observed", false)
        .unwrap();
    let mut r = tc_mto::build(&last).unwrap();
    compare(&last, &mut r);
    assert!(
        r["archive"]["missing"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["flag"] == "按库补回，原最终缺行")
    );
    assert!(
        !r["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["code"] == "REPLAY_ADDED")
    );
    let manual = batch
        .import("formal", &db, "手填副数", false, "explicit", false)
        .unwrap();
    let mut r = tc_mto::build(&manual).unwrap();
    compare(&manual, &mut r);
    assert_eq!(r["fits"][0]["bolt"], 0);
    assert!(
        r["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["code"] == "JOINTS")
    );
    for (key, n) in [("tags", 2), ("listing", 1)] {
        let q = batch
            .import(key, &db, "台账", false, "explicit", false)
            .unwrap();
        assert_eq!(size(&q, "lines"), n);
        for line in q["lines"].as_array().unwrap() {
            assert_eq!(size(line, "items"), 4);
            assert!(
                line["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|v| v["qty"] == "")
            );
        }
    }
}

#[test]
fn only_selected_business_tables_override_the_project_base() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    material_files(dir);
    write_rows(
        dir,
        "管段表",
        &["管段编号"],
        &[json!({"管段编号":"DM-Z1-25-TC1"})],
    );
    let base = Catalog::public().edition("patched").unwrap();
    let batch = open_business(&[dir.to_owned()]).unwrap();
    assert_eq!(batch.summary()["specCount"], 2);
    let custom = batch
        .import("tags", &base, "自有", true, "explicit", false)
        .unwrap();
    assert_eq!(size(&custom["db"], "grades"), 1);
    assert_eq!(custom["db"]["grades"][0]["管子材料"], "演示新材料");
    assert_eq!(custom["db"]["grades"][0]["记录号"], "2");
    assert_eq!(size(&custom["db"], "pipes"), 4);
    assert_eq!(custom["db"]["pipes"][3]["记录号"], "1");
    let keep = batch
        .import("tags", &base, "保留", false, "explicit", false)
        .unwrap();
    assert_eq!(keep["db"], base);
    let subset = open_business(&[dir.join("管段表.dbf"), dir.join("管件定义表.dbf")]).unwrap();
    assert_eq!(subset.summary()["specCount"], 0);
    let no_specs = subset
        .import("tags", &base, "复核", true, "explicit", false)
        .unwrap();
    assert_eq!(size(&coverage(&no_specs["db"]), "issues"), 2);
    write_rows(
        dir,
        "管件定义表",
        &["管道等级"],
        &[json!({"管道等级":"TC1"})],
    );
    let damaged = open_business(&[dir.to_owned()]).unwrap();
    assert!(
        damaged
            .import("tags", &base, "缺列", true, "explicit", false)
            .is_err()
    );
    assert!(
        damaged
            .import("tags", &base, "忽略", false, "explicit", false)
            .is_ok()
    );
}

#[test]
fn malformed_optional_tables_warn_and_never_create_phantom_stages() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("LSBA08.DBF"), [0; 20]).unwrap();
    assert!(open_business(&[dir.to_owned()]).is_err());
    let f = write_rows(
        dir,
        "管段表",
        &["管段编号"],
        &[json!({"管段编号":"DM-A1-25-TC1"})],
    );
    fs::write(dir.join("最终材料表.DBF"), [0; 20]).unwrap();
    write_rows(dir, "管段划分表", &["管道编号"], &[json!({"管道编号":"1"})]);
    let batch = open_business(&[dir.to_owned()]).unwrap();
    assert_eq!(size(&batch.summary(), "notes"), 2);
    assert!(batch.summary()["by"].get("final").is_none());
    assert!(open_business(&[f.clone(), f.clone()]).is_err());
    let other = tempdir().unwrap();
    let g = write_rows(
        other.path(),
        "管段明细表",
        &["管段编号"],
        &[json!({"管段编号":"DM-B1-25-TC1"})],
    );
    assert!(open_business(&[f, g]).is_err());
    drop(tmp);
    let db = Catalog::public().edition("installed").unwrap();
    assert_eq!(
        batch
            .import("tags", &db, "保留快照", false, "explicit", false)
            .unwrap()["lines"][0]["tag"],
        "DM-A1-25-TC1"
    );
}

const MATERIAL_COLUMNS: &[&str] = &[
    "管段编号",
    "排序号",
    "数量",
    "公称直径",
    "管道等级",
    "名称",
    "技术规格",
    "材料",
    "单位",
];

fn import_sample(dir: &Path, stage: &str, policy: &str, conditions: bool) -> Result<Value, String> {
    let db = Catalog::public().edition("patched")?;
    open_business(&[dir.to_owned()])?.import(stage, &db, "虚构复核工程", false, policy, conditions)
}

#[test]
fn draft_manual_fit_prevents_a_second_quantity_only_for_the_matching_category_and_size() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    let tag = "DM-A1-25-TC1";
    let flange = json!({"管段编号":tag,"排序号":"FFL","数量":"2","单位":"个"});
    let mut other = flange.clone();
    other["公称直径"] = "32".into();
    for (child, cat, qty, expected) in [
        ("HLS", "BLT", "8.00", 8),
        ("ILM", "NUT", "5", 5),
        ("GDP", "GSK", "1", 1),
        ("HLS", "BLT", "0", 0),
        ("HLS", "BLT", "", 8),
        ("HLS", "BLT", "待核", 0),
    ] {
        let manual = json!({"管段编号":tag,"排序号":child,"数量":qty,
            "管道等级":"tc1","公称直径":"25","名称":"演示手填件","技术规格":"演示规格","单位":"个","材料":"演示材质"});
        write_rows(
            dir,
            "管段材料表",
            MATERIAL_COLUMNS,
            &[flange.clone(), manual, other.clone()],
        );
        let p = import_sample(dir, "draft", "observed", false).unwrap();
        assert_eq!(p["takeoff"], "observed");
        assert_eq!(size(&p["lines"][0], "items"), 3);
        assert_eq!(p["lines"][0]["items"][0]["joints"], "");
        let source = &p["lines"][0]["items"][1];
        assert_eq!(source["sourceStage"], "draft");
        assert_eq!(source["sourceRow"], "2");
        assert_eq!(source["originalQty"], qty);
        assert_eq!(source["name"], "演示手填件");
        assert_eq!(p["legacy"]["stages"]["draft"][0]["rawDn"], "");
        assert_eq!(p["legacy"]["stages"]["draft"][1]["rawGrade"], "tc1");
        let warnings = p["legacy"]["warnings"].as_array().unwrap();
        assert_eq!(
            warnings.iter().any(|w| w
                .as_str()
                .is_some_and(|s| s.contains(tag) && s.contains("#2") && s.contains("配套"))),
            !qty.is_empty()
        );
        let restored = tc_mto::restore(&p.to_string()).unwrap();
        let mut r = tc_mto::build(&restored).unwrap();
        compare(&restored, &mut r);
        let column = match cat {
            "BLT" => "bolt",
            "NUT" => "nut",
            _ => "gasket",
        };
        assert_eq!(r["fits"][0][column].is_null(), !qty.is_empty());
        assert_eq!(
            r["issues"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["code"] == "DRAFT_FIT"),
            !qty.is_empty()
        );
        let amount = |selected: &str, dn: &str| {
            r["totals"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|v| v["cat"] == selected && v["dn"] == dn)
                .map(|v| v["qty"].as_u64().unwrap())
                .sum::<u64>()
        };
        for (kind, default) in [("GSK", 2), ("BLT", 8), ("NUT", 8)] {
            assert_eq!(
                amount(kind, "25"),
                if kind == cat { expected } else { default },
                "{cat} / {qty} / {kind}"
            );
            assert!(amount(kind, "32") > 0, "其他口径的配套量不受影响");
        }
        if !qty.is_empty() {
            assert!(
                !r["usable"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v["cat"] == cat && v["dn"] == "25" && v["auto"] == true)
            );
            assert_eq!(size(&r["archive"], "incomp"), 0);
        }
        if qty == "待核" {
            assert!(
                r["held"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v["id"] == source["id"] && v["qty"] == qty)
            );
        }
    }
}

#[test]
fn filling_a_blank_imported_draft_part_stops_the_automatic_quantity_without_changing_history() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    let tag = "DM-A1-25-TC1";
    write_rows(
        dir,
        "管段材料表",
        MATERIAL_COLUMNS,
        &[
            json!({"管段编号":tag,"排序号":"FFL","数量":"2"}),
            json!({"管段编号":tag,"排序号":"HLS","数量":"","名称":"手填螺栓","技术规格":"试用规格","单位":"个"}),
        ],
    );
    let mut p = import_sample(dir, "draft", "observed", false).unwrap();
    for (current, expected) in [("", 8), ("3", 3), ("0", 0)] {
        p["lines"][0]["items"][1]["qty"] = current.into();
        let saved = tc_mto::restore(&p.to_string()).unwrap();
        let mut r = tc_mto::build(&saved).unwrap();
        compare(&saved, &mut r);
        assert_eq!(saved["lines"][0]["items"][1]["originalQty"], "");
        assert_eq!(saved["legacy"]["stages"]["draft"][1]["qty"], "");
        let qty = r["totals"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["cat"] == "BLT")
            .map(|v| v["qty"].as_u64().unwrap())
            .sum::<u64>();
        assert_eq!(qty, expected, "补填数量 {current}");
        assert_eq!(r["fits"][0]["nut"], 8);
        let row = &r["archive"]["trace"][tag][1];
        assert_eq!(row["draft"], "空白");
        if current == "0" {
            assert_eq!(row["now"], "明确为零");
        }
    }
}

#[test]
fn draft_fit_scope_is_local_and_multiple_manual_rows_are_never_collapsed() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    let a = "DM-A1-25-TC1";
    let b = "DM-B2-25-TC1";
    let bolt = |n: &str| json!({"管段编号":a,"排序号":"HLS","数量":n,"名称":"手填螺栓","技术规格":"试用规格","单位":"个"});
    let flange = |tag: &str, grade: &str| json!({"管段编号":tag,"排序号":"FFL","数量":"2","管道等级":grade,"单位":"个"});
    // 两条手填项分布在法兰之前和之后。另一等级、另一管段、另一阶段都不得影响本组。
    write_rows(
        dir,
        "管段材料表",
        MATERIAL_COLUMNS,
        &[
            bolt("3"),
            flange(a, "TC1"),
            flange(a, "TCX"),
            bolt("4"),
            flange(b, "TC1"),
        ],
    );
    write_rows(dir, "正式材料表", MATERIAL_COLUMNS, &[bolt("91")]);
    let mut db = Catalog::public().edition("patched").unwrap();
    let mut alt = db["grades"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["管道等级"] == "TC1")
        .unwrap()
        .clone();
    alt["管道等级"] = "TCX".into();
    alt["记录号"] = "91".into();
    db["grades"].as_array_mut().unwrap().push(alt);
    let p = open_business(&[dir.to_owned()])
        .unwrap()
        .import("draft", &db, "手填复核", false, "observed", false)
        .unwrap();
    let mut r = tc_mto::build(&p).unwrap();
    compare(&p, &mut r);
    let bolts = |tag: &str, grade: &str| {
        r["usable"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["cat"] == "BLT" && v["tag"] == tag && v["grade"] == grade)
            .map(|v| v["qty"].as_u64().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(bolts(a, "TC1"), [3, 4]);
    assert_eq!(bolts(a, "TCX"), [8]);
    assert_eq!(bolts(b, "TC1"), [8]);
    let tr = r["archive"]["trace"][a]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["cat"] == "BLT" && v["grade"] == "TC1")
        .unwrap();
    assert_eq!(tr["draft"], "3 + 4");
    assert_eq!(tr["formal"], "91");
    assert_eq!(tr["now"], "3 + 4");
    assert_eq!(tr["rows"], "1,4 / 1 / —");
    assert_eq!(size(&r["archive"], "incomp"), 0);
}

#[test]
fn linked_features_and_paint_share_the_material_tag_parser_and_keep_unmatched_row_numbers() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    write_rows(
        dir,
        "管段划分表",
        &["物料代号", "管道编号", "公称直径", "管道等级", "隔热代号"],
        &[json!({"物料代号":"2","管道编号":"1","公称直径":"4","管道等级":"3","隔热代号":"5"})],
    );
    write_rows(
        dir,
        "正式材料表",
        MATERIAL_COLUMNS,
        &[json!({"管段编号":"A1-DM-TC1-DN025","排序号":"AGZ","数量":"4","单位":"m"})],
    );
    write_rows(
        dir,
        "管道特性表",
        &["管段号", "工作表压", "设计表压", "YLGDDH", "试压介质"],
        &[
            json!({"管段号":"a1－dm－tc1－dn025","工作表压":"0.8","设计表压":"1.3","YLGDDH":"演示值","试压介质":"水"}),
            json!({"管段号":"B2-DM-TC1-25","工作表压":"3"}),
        ],
    );
    write_rows(
        dir,
        "管道防腐表",
        &["FXDQMC"],
        &[json!({"FXDQMC":"演示底漆"})],
    );
    write_rows(
        dir,
        "管道防腐面积表",
        &["管道代号"],
        &[
            json!({"管道代号":"A1-DM-TC1-DN025"}),
            json!({"管道代号":"A1-DM-TC1-25"}),
            json!({"管道代号":"无效管号"}),
        ],
    );
    let p = import_sample(dir, "formal", "observed", true).unwrap();
    let id = p["lines"][0]["id"].as_str().unwrap();
    assert_eq!(p["lines"][0]["tag"], "A1-DM-TC1-25");
    assert_eq!(p["features"][id]["工作压力"], "0.8");
    assert_eq!(p["features"][id]["设计压力"], "1.3");
    assert_eq!(p["features"][id]["试验介质"], "水");
    assert_eq!(p["paint"]["lines"], json!([id]));
    assert_eq!(size(&p["legacy"], "features"), 1);
    assert_eq!(p["legacy"]["features"][0]["grade"], "演示值");
    let warnings = p["legacy"]["warnings"].as_array().unwrap();
    for (name, row) in [("管道特性表", "#2"), ("管道防腐面积表", "#3")] {
        assert!(warnings.iter().any(|v| {
            v.as_str()
                .is_some_and(|s| s.contains(name) && s.contains(row))
        }));
    }
    let mut r = tc_mto::build(&p).unwrap();
    compare(&p, &mut r);
    assert_eq!(r["features"][0]["设计压力"], "1.3");
    assert_eq!(r["legacyConditions"][0][0], "A1-DM-TC1-25");
    assert_eq!(size(&r["archive"], "incomp"), 0);
    assert!(
        !r["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["code"] == "REPLAY_ADDED")
    );
    let history_only = import_sample(dir, "formal", "observed", false).unwrap();
    assert!(history_only.get("paint").is_none());
    assert!(history_only.get("features").is_none());
    assert_eq!(size(&history_only["legacy"], "features"), 1);
}

#[test]
fn conflicting_rows_for_the_same_normalized_feature_are_not_silently_overwritten() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    write_rows(
        dir,
        "正式材料表",
        MATERIAL_COLUMNS,
        &[json!({"管段编号":"DM-A1-25-TC1","排序号":"AGZ","数量":"4","单位":"m"})],
    );
    write_rows(
        dir,
        "管道特性表",
        &["管段号", "工作表压"],
        &[
            json!({"管段号":"DM-A1-25-TC1","工作表压":"1"}),
            json!({"管段号":"DM-A1-DN025-TC1","工作表压":"2"}),
        ],
    );
    let msg = import_sample(dir, "formal", "observed", true).unwrap_err();
    assert!(msg.contains("管道特性表") && msg.contains("#1") && msg.contains("#2"));
    let p = import_sample(dir, "formal", "observed", false).unwrap();
    assert_eq!(size(&p["legacy"], "features"), 2);
    assert!(p.get("features").is_none());
}

#[test]
fn historical_only_tags_remain_visible_without_adding_quantities_or_unrelated_registers() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    let (a, b, c, d) = (
        "DM-A1-25-TC1",
        "DM-B2-25-TC1",
        "DM-C3-25-TC1",
        "DM-D4-25-TC1",
    );
    let pipe = |tag: &str, qty: &str| json!({"管段编号":tag,"排序号":"AGZ","数量":qty,"公称直径":"25","管道等级":"TC1","单位":"m"});
    write_rows(
        dir,
        "管段材料表",
        MATERIAL_COLUMNS,
        &[pipe(a, "3"), pipe(c, "10")],
    );
    write_rows(
        dir,
        "正式材料表",
        MATERIAL_COLUMNS,
        &[pipe(a, "4"), pipe(b, "7")],
    );
    write_rows(
        dir,
        "最终材料表",
        MATERIAL_COLUMNS,
        &[json!({"排序号":"1A","名称":a}), pipe(a, "4")],
    );
    write_rows(
        dir,
        "管段表",
        &["管段编号"],
        &[json!({"管段编号":a}), json!({"管段编号":d})],
    );
    write_rows(dir, "管段明细表", &["管段编号"], &[json!({"管段编号":d})]);
    for (stage, amount, n) in [("draft", 13, 2), ("formal", 11, 2), ("final", 4, 1)] {
        let p = import_sample(dir, stage, "observed", false).unwrap();
        assert_eq!(tc_mto::restore(&p.to_string()).unwrap(), p);
        assert_eq!(size(&p, "lines"), n);
        let mut r = tc_mto::build(&p).unwrap();
        compare(&p, &mut r);
        assert_eq!(r["totals"][0]["qty"], amount);
        let audit = &r["archive"];
        assert_eq!(audit["versions"], json!({"draft":2,"formal":2,"final":1}));
        assert_eq!(audit["trace"].as_object().unwrap().len(), 3);
        assert!(audit["trace"].get(d).is_none());
        assert_eq!(size(audit, "missing"), 1);
        assert_eq!(audit["missing"][0]["tag"], b);
        assert_eq!(audit["missing"][0]["formal"], "7");
        assert_eq!(audit["missing"][0]["rows"], "— / 2 / —");
        assert_eq!(size(audit, "incomp"), 0);
        if stage == "final" {
            assert_eq!(audit["missing"][0]["now"], "无此行");
            for (tag, source) in [(b, "正式材料表"), (c, "管段材料表")] {
                let flag = audit["trace"][tag][0]["flag"].as_str().unwrap();
                assert!(
                    flag.contains(source)
                        && flag.contains("仅作对照")
                        && flag.contains("最终材料表"),
                    "{flag}"
                );
            }
            assert!(
                r["issues"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v["code"] == "LEGACY_LOSS" && v["tag"] == b)
            );
        }
        let previous = r.clone();
        compare(&p, &mut r);
        assert_eq!(r, previous);
    }
    for stage in ["tags", "listing"] {
        let p = import_sample(dir, stage, "explicit", false).unwrap();
        let mut r = tc_mto::build(&p).unwrap();
        compare(&p, &mut r);
        assert_eq!(size(&r, "totals"), 0);
        assert_eq!(size(&r["archive"], "missing"), 0);
        let trace = r["archive"]["trace"].as_object().unwrap();
        assert!(!trace.contains_key(b) && !trace.contains_key(c));
        assert_eq!(trace.contains_key(a), stage == "tags");
    }
}

#[test]
fn disjoint_material_stages_keep_their_provenance_after_editing_the_selected_lines() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    let (a, b) = ("DM-A1-25-TC1", "DM-B2-25-TC1");
    write_rows(
        dir,
        "正式材料表",
        MATERIAL_COLUMNS,
        &[json!({"管段编号":b,"排序号":"AGZ","数量":"7"})],
    );
    write_rows(
        dir,
        "最终材料表",
        MATERIAL_COLUMNS,
        &[
            json!({"排序号":"1A","名称":a}),
            json!({"排序号":"AGZ","数量":"4"}),
        ],
    );
    let mut p = import_sample(dir, "final", "observed", false).unwrap();
    let mut r = tc_mto::build(&p).unwrap();
    compare(&p, &mut r);
    assert_eq!(size(&r, "totals"), 1);
    assert_eq!(r["totals"][0]["qty"], 4);
    assert_eq!(size(&r["archive"], "missing"), 1);
    assert_eq!(r["archive"]["missing"][0]["tag"], b);
    assert_eq!(r["archive"]["trace"][a][0]["rows"], "— / — / 2");
    p["lines"] = json!([]);
    let mut edited = tc_mto::build(&p).unwrap();
    compare(&p, &mut edited);
    assert_eq!(size(&edited, "totals"), 0);
    let archive = &edited["archive"];
    assert_eq!(size(archive, "incomp"), 1);
    assert_eq!(archive["incomp"][0]["tag"], a);
    assert!(
        !archive["trace"][a][0]["flag"]
            .as_str()
            .unwrap()
            .contains("仅作对照")
    );
    assert!(
        archive["trace"][b][0]["flag"]
            .as_str()
            .unwrap()
            .contains("仅作对照")
    );
}
