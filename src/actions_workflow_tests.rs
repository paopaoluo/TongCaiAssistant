//! Non-visual integration tests. Each project and exported file lives in a
//! temporary store. No system dialogs, printer, or real user data are opened.
use super::*;
use std::time::Duration;
use tempfile::{TempDir, tempdir};

fn open(root: &TempDir) -> App {
    App::new(root.path(), None, true, Default::default()).unwrap()
}

#[test]
fn clearing_a_selected_table_keeps_its_name_and_does_not_clear_other_tables() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.dispatch("pipes").unwrap();
    let original = app.document()["db"]["pipes"].clone();
    let mut clear = form(&mut app, "clear-table");
    assert!(
        app.submit(&mut clear, "apply")
            .unwrap_err()
            .contains("引用")
    );
    let mut create = form(&mut app, "manage-table");
    create.set("name", "未引用表");
    app.submit(&mut create, "apply").unwrap();
    let mut add = form(&mut app, "add-record");
    add.set("DN", "15");
    add.set("壁厚", "22×2");
    app.submit(&mut add, "apply").unwrap();
    let mut clear = form(&mut app, "clear-table");
    app.submit(&mut clear, "apply").unwrap();
    assert_eq!(app.document()["db"]["pipes"], original);
    assert_eq!(app.browser.table_name, "未引用表");
    assert!(app.browser.shown.is_empty());
    let mut delete = form(&mut app, "manage-table");
    delete.set("mode", "delete");
    app.submit(&mut delete, "apply").unwrap();
    assert!(app.browser.table_name.is_empty());
    let mut choose = form(&mut app, "select-table");
    choose.set("table", "未引用表");
    assert!(app.submit(&mut choose, "apply").is_err());
    app.dispatch("undo").unwrap();
    let mut choose = form(&mut app, "select-table");
    choose.set("table", "未引用表");
    app.submit(&mut choose, "apply").unwrap();
    assert!(app.browser.shown.is_empty());
}

#[test]
fn explicit_whole_project_insert_is_undoable_and_does_not_accept_ambiguous_filters() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    let before = app.document()["lines"].clone();
    let mut f = form(&mut app, "bulk");
    assert!(
        f.fields
            .iter()
            .any(|field| field.key == "grade" && field.suggestions.iter().any(|v| v == "TC1"))
    );
    f.set("cat", "EQT");
    f.set("name", "合成补项");
    f.set("entire", true);
    f.set("grade", "TC1");
    assert!(app.submit(&mut f, "apply").is_err());
    f.set("grade", "");
    assert!(app.submit(&mut f, "apply").unwrap());
    assert_eq!(app.document()["lines"], before);
    assert!(!app.submit(&mut f, "apply").unwrap());
    assert!(
        arr(&app.document()["lines"])
            .iter()
            .all(|l| arr(&l["items"]).len() == 5 && l["items"][4]["name"] == "合成补项")
    );
    app.dispatch("undo").unwrap();
    assert_eq!(app.document()["lines"], before);
}

#[test]
fn formal_rule_distinguishes_fasteners_with_the_same_source_and_ignores_hidden_rows() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.dispatch("parts").unwrap();
    app.browser.query = "A001".into();
    let mut f = form(&mut app, "formal-rule");
    f.text = r#"REPLACE ALL 备注 WITH "单独核实" FOR 排序号=="NUT""#.into();
    app.submit(&mut f, "apply").unwrap();
    assert_eq!(f.records.len(), 1);
    app.submit(&mut f, "apply").unwrap();
    let changed: Vec<_> = arr(&app.report()["usable"])
        .iter()
        .filter(|r| r["note"] == "单独核实")
        .collect();
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0]["cat"], "NUT");
    app.dispatch("hide-bolts").unwrap();
    let mut hidden = form(&mut app, "formal-rule");
    hidden.text = r#"REPLACE ALL 备注 WITH "不可达" FOR 排序号=="NUT""#.into();
    assert!(app.submit(&mut hidden, "apply").is_err());
}

#[test]
fn nonvisual_cad_handoff_routes_forms_without_opening_a_drawing() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    let initial = app.document().clone();
    let mut hub = form(&mut app, "cad-center");
    assert!(!app.submit(&mut hub, "cad-import").unwrap());
    let mut import = app.modal.take().unwrap();
    assert_eq!(import.id, "import");
    import.text = "DEMO-X008-25-TC1-H".into();
    assert!(app.submit(&mut import, "preview-tags").unwrap());
    app.job_done(LoadResult::Cad(Box::new(import))).unwrap();
    let mut ready = app.modal.take().unwrap();
    assert_eq!(ready.grid.as_ref().unwrap().shown.len(), 1);
    assert!(!app.submit(&mut ready, "cad-output").unwrap());
    assert_eq!(app.modal.take().unwrap().get("format"), "cad");
    assert!(app.job.is_none());
    assert_eq!(app.document(), &initial);
}

#[test]
fn last_row_of_an_imported_spec_table_remains_available_as_an_empty_table() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    let mut import = Form::new("table-import", "导入管径与壁厚", "确认导入");
    import.set("page", "pipes");
    import
        .records
        .push(json!({"表名":"临时规格表","DN":"25","壁厚":"32×3"}));
    app.submit(&mut import, "apply").unwrap();
    let mut choose = form(&mut app, "select-table");
    choose.set("table", "临时规格表");
    app.submit(&mut choose, "apply").unwrap();
    let mut remove = form(&mut app, "drop-record");
    app.submit(&mut remove, "apply").unwrap();
    assert!(app.browser.shown.is_empty());
    app.dispatch("save").unwrap();
    let id = txt(&app.document()["id"]);
    drop(app);
    let mut reopened = open(&tmp);
    assert_eq!(reopened.document()["id"], id);
    reopened.dispatch("grades").unwrap();
    let grade = form(&mut reopened, "edit-record");
    let name = grade
        .fields
        .iter()
        .find(|field| field.key == "管子壁厚表")
        .unwrap();
    assert!(name.suggestions.iter().any(|v| v == "临时规格表"));
    reopened.dispatch("pipes").unwrap();
    let mut choose = form(&mut reopened, "select-table");
    choose.set("table", "临时规格表");
    reopened.submit(&mut choose, "apply").unwrap();
    assert_eq!(form(&mut reopened, "add-record").get("表名"), "临时规格表");
}

#[test]
fn formal_rule_uses_media_and_category_on_visible_rows_only_with_one_undo() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.dispatch("parts").unwrap();
    assert_eq!(app.browser.row().unwrap().data["cat"], "AGZ");
    app.dispatch("copy-record").unwrap();
    app.dispatch("paste-record").unwrap();
    let before = app.document().clone();
    let rule = r#"REPLACE ALL 备注 WITH "复核" FOR (ALLTRIM(物料代号)=="DEMO" OR 物料名称=="DEMO2") AND 排序号=="AGZ""#;
    app.browser.query = "A001".into();
    let mut f = form(&mut app, "formal-rule");
    f.text = rule.to_string();
    assert!(app.submit(&mut f, "apply").unwrap());
    assert_eq!(f.records.len(), 2);
    assert_eq!(app.document(), &before);
    assert!(!app.submit(&mut f, "apply").unwrap());
    assert_eq!(app.document()["manual"][0]["note"], "复核");
    assert_eq!(app.document()["lines"], before["lines"]);
    assert_eq!(app.document()["adjust"], before["adjust"]);
    let edits: Vec<_> = arr(&app.report()["usable"])
        .iter()
        .filter(|r| r["note"] == "复核")
        .collect();
    assert_eq!(edits.len(), 2);
    assert!(
        edits
            .iter()
            .all(|x| x["cat"] == "AGZ" && x["tag"] == "DEMO-A001-25-TC1-H")
    );
    app.dispatch("undo").unwrap();
    for key in ["lines", "manual", "formal", "adjust"] {
        assert_eq!(app.document()[key], before[key]);
    }
}

#[test]
fn formal_rule_rejects_regrading_bad_dn_code_and_stale_preview() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.dispatch("parts").unwrap();
    let saved = app.document().clone();
    for expr in [
        r#"REPLACE ALL 管道等级 WITH "TC2" FOR 排序号=="AGZ""#,
        r#"REPLACE ALL 公称直径 WITH "0" FOR 排序号=="AGZ""#,
        r#"REPLACE ALL 备注 WITH "撤销" FOR 排序号=="AGZ" ; INVALID"#,
        r#"REPLACE ALL 数量 WITH "0" FOR 排序号=="AGZ""#,
    ] {
        let mut f = form(&mut app, "formal-rule");
        f.text = expr.to_owned();
        assert!(app.submit(&mut f, "apply").is_err());
        assert_eq!(app.document(), &saved);
    }
    let mut f = form(&mut app, "formal-rule");
    f.text = r#"REPLACE ALL 备注 WITH "复核" FOR 排序号=="AGZ""#.into();
    assert!(app.submit(&mut f, "apply").unwrap());
    app.dispatch("hide-bolts").unwrap();
    assert!(app.submit(&mut f, "apply").is_err());
    assert_eq!(app.document()["formal"], saved["formal"]);
}

#[test]
fn combined_search_intersects_entry_fields_wraps_and_respects_visible_part_rows() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    let original = app.document().clone();
    let mut f = form(&mut app, "find-fields");
    assert!(app.submit(&mut f, "apply").is_err());
    assert!(
        f.fields
            .iter()
            .any(|field| field.key == "grade" && field.suggestions.contains(&"TC1".into()))
    );
    f.set("grade", "tc1");
    f.set("dn", "DN25");
    f.set("cat", "BFM");
    app.submit(&mut f, "apply").unwrap();
    assert_eq!(app.editor.tag, "DEMO2-A002-25-TC1-H");
    let mut repeat = form(&mut app, "find-fields");
    assert_eq!(repeat.get("grade"), "tc1");
    app.submit(&mut repeat, "apply").unwrap();
    assert_eq!(app.editor.tag, "DEMO-A001-25-TC1-H");
    let mut prev = form(&mut app, "find-fields");
    prev.set("backward", true);
    app.submit(&mut prev, "apply").unwrap();
    assert_eq!(app.editor.tag, "DEMO2-A002-25-TC1-H");
    app.dispatch("parts").unwrap();
    app.browser.query = "A001".into();
    let mut find = form(&mut app, "find-fields");
    assert_eq!(find.get("grade"), "");
    find.set("tag", "A002");
    find.set("cat", "AGZ");
    assert!(app.submit(&mut find, "apply").is_err());
    find.set("tag", "A001");
    find.set("name", "演示管");
    find.set("grade", "TC1");
    app.submit(&mut find, "apply").unwrap();
    let selected = &app.browser.row().unwrap().data;
    assert_eq!(selected["tag"], "DEMO-A001-25-TC1-H");
    assert_eq!(selected["cat"], "AGZ");
    assert_eq!(app.browser.query, "A001");
    assert_eq!(app.document(), &original);
}

#[test]
fn empty_spec_table_is_selectable_prefills_new_rows_and_exports_only_its_own_records() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.dispatch("pipes").unwrap();
    for name in ["试验管", "试验管乙"] {
        let mut create = form(&mut app, "manage-table");
        create.set("name", name);
        app.submit(&mut create, "apply").unwrap();
        assert_eq!(app.browser.table_name, name);
        assert!(app.browser.shown.is_empty());
        let mut add = form(&mut app, "add-record");
        assert_eq!(add.get("表名"), name);
        add.set("DN", "25");
        add.set("壁厚", "32×3");
        app.submit(&mut add, "apply").unwrap();
        assert_eq!(app.browser.shown.len(), 1);
    }
    app.dispatch("grades").unwrap();
    app.dispatch("pipes").unwrap();
    let mut choose = form(&mut app, "select-table");
    choose.set("table", "试验管");
    app.submit(&mut choose, "apply").unwrap();
    assert_eq!(app.browser.shown.len(), 1);
    let mut export = form(&mut app, "single-export");
    let sheet = export.output_sheet().unwrap();
    assert_eq!(sheet.rows.len(), 1);
    assert_eq!(sheet.rows[0][0], "试验管");
    app.browser.query = "不匹配".into();
    assert!(app.dispatch("single-export").is_err());
    app.browser.query.clear();
    let mut drop_row = form(&mut app, "drop-record");
    app.submit(&mut drop_row, "apply").unwrap();
    assert!(app.browser.shown.is_empty());
    let mut rename = form(&mut app, "manage-table");
    assert_eq!(rename.get("old"), "试验管");
    rename.set("mode", "rename");
    rename.set("name", "空管表");
    app.submit(&mut rename, "apply").unwrap();
    assert_eq!(app.browser.table_name, "空管表");
    app.dispatch("grades").unwrap();
    app.dispatch("pipes").unwrap();
    let select = form(&mut app, "select-table");
    assert!(
        select
            .fields
            .iter()
            .any(|field| field.values.iter().any(|(k, _)| k == "空管表"))
    );
}

#[test]
fn references_block_table_deletion_and_follow_rename_in_all_three_managers() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    for (k, reference) in [
        ("pipes", "管子壁厚表"),
        ("gaskets", "垫片名称"),
        ("bolts", "螺栓螺母表"),
    ] {
        app.dispatch(k).unwrap();
        let old = txt(&app.document()["db"]["grades"][0][reference]);
        if k == "gaskets" {
            let mut add = form(&mut app, "add-record");
            add.set("表名", old.clone());
            add.set("DN", "25");
            add.set("厚度", "3");
            app.submit(&mut add, "apply").unwrap();
        }
        let original = app.document()["db"].clone();
        let mut manage = form(&mut app, "manage-table");
        manage.set("mode", "delete");
        manage.set("old", old.clone());
        assert!(
            app.submit(&mut manage, "apply")
                .unwrap_err()
                .contains("引用")
        );
        assert_eq!(app.document()["db"], original);
        manage.set("mode", "rename");
        manage.set("name", "改名后");
        app.submit(&mut manage, "apply").unwrap();
        assert_eq!(app.document()["db"]["grades"][0][reference], "改名后");
        assert!(
            app.browser
                .visible_rows()
                .all(|r| r.data["表名"] == "改名后")
        );
        assert!(!app.browser.shown.is_empty());
        app.dispatch("undo").unwrap();
        assert_eq!(app.document()["db"], original);
    }
}

#[test]
fn pair_navigation_uses_both_keys_after_filtering_and_never_falls_back_to_an_unrelated_pipe() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    let mut new_line = form(&mut app, "new-line");
    new_line.set("tag", "DEMO-A008-25-TC2");
    app.submit(&mut new_line, "apply").unwrap();
    for command in ["pair-lines", "trace", "track"] {
        app.dispatch("pairs").unwrap();
        app.browser.query = "TC2".into();
        app.browser.refilter();
        let pos = app
            .browser
            .visible_rows()
            .position(|r| r.data["media"] == "DEMO")
            .unwrap();
        app.browser.go(pos);
        app.dispatch(command).unwrap();
        if command == "track" {
            let trace = app.modal.take().unwrap();
            assert_eq!(trace.values["line"], app.document()["lines"][5]["id"]);
        } else {
            assert_eq!(app.current_view(), "lines");
            assert_eq!(app.browser.row().unwrap().data["tag"], "DEMO-A008-25-TC2");
        }
    }
    app.dispatch("pairs").unwrap();
    app.browser.query = "无匹配".into();
    assert!(app.dispatch("trace").is_err());
    assert!(app.modal.is_none());
    assert_eq!(app.current_view(), "pairs");
}

#[test]
fn paste_grade_preserves_the_filtered_target_and_can_still_create_a_new_grade() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.dispatch("grades").unwrap();
    let original = app.document()["db"]["grades"].clone();
    let source = app.browser.row().unwrap().data.clone();
    app.dispatch("copy-record").unwrap();
    app.browser.query = "TC2".into();
    let mut confirm = form(&mut app, "paste-record");
    assert_eq!(confirm.get("管道等级"), "TC2");
    assert_eq!(confirm.get("管子名称"), source["管子名称"]);
    assert_eq!(app.document()["db"]["grades"], original);
    assert!(!app.submit(&mut confirm, "apply").unwrap());
    let result = &app.document()["db"]["grades"];
    assert_eq!(arr(result).len(), arr(&original).len());
    assert_eq!(result[0], original[0]);
    assert_eq!(result[1]["管道等级"], "TC2");
    assert_eq!(result[1]["管子名称"], source["管子名称"]);
    assert_eq!(result[1]["管子壁厚表"], source["管子壁厚表"]);
    app.dispatch("undo").unwrap();
    assert_eq!(app.document()["db"]["grades"], original);
    let mut add = form(&mut app, "paste-record");
    assert!(app.submit(&mut add, "paste-as-new").unwrap());
    add.set("管道等级", "TST4");
    app.submit(&mut add, "apply").unwrap();
    let rows = arr(&app.document()["db"]["grades"]);
    assert_eq!(rows.len(), arr(&original).len() + 1);
    assert_eq!(rows.last().unwrap()["管道等级"], "TST4");
    assert_eq!(rows[1], original[1]);
}

#[test]
fn initialization_uses_character_prefix_only_for_missing_endpoints() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    new_project(&mut app);
    let mut tags = form(&mut app, "import");
    tags.text = "A-设备01A-25-TC1-H\t已核起点\t\nB-R2221Z-25-TC1-H\t\t已核终点".into();
    app.submit(&mut tags, "preview-tags").unwrap();
    app.submit(&mut tags, "apply").unwrap();
    let before = app.document()["lines"].clone();
    let mut init = form(&mut app, "init-entry");
    init.set("length", "100");
    assert!(app.submit(&mut init, "apply").is_err());
    init.set("length", "4");
    app.submit(&mut init, "apply").unwrap();
    let lines = arr(&app.document()["lines"]);
    let a = lines.iter().find(|l| l["media"] == "A").unwrap();
    let b = lines.iter().find(|l| l["media"] == "B").unwrap();
    assert_eq!(a["start"], "已核起点");
    assert_eq!(a["end"], "设备01");
    assert_eq!(b["start"], "R222");
    assert_eq!(b["end"], "已核终点");
    assert_eq!(a["items"], before[0]["items"]);
    app.dispatch("undo").unwrap();
    assert_eq!(app.document()["lines"], before);
}

#[test]
fn initialize_conditions_adds_only_missing_combinations_without_pressure_guesses() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.store
        .edit(|p| {
            p["conditions"].as_array_mut().unwrap().truncate(1);
            p["conditions"][0]["设计压力"] = json!("1.234");
            p["media"][1]["工作压力"] = json!("0.123");
            Ok(())
        })
        .unwrap();
    app.dispatch("conditions").unwrap();
    let first = app.document()["conditions"][0].clone();
    let mut f = form(&mut app, "init-conditions");
    assert!(f.note.contains("4 条"));
    app.submit(&mut f, "apply").unwrap();
    let rows = arr(&app.document()["conditions"]);
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0], first);
    assert_eq!(rows[1]["工作压力"], "0.123");
    assert_eq!(rows[1]["设计压力"], "");
    assert_eq!(rows[1]["试验压力"], "");
    let mut again = form(&mut app, "init-conditions");
    app.submit(&mut again, "apply").unwrap();
    assert_eq!(arr(&app.document()["conditions"]).len(), 5);
    app.dispatch("undo").unwrap();
    assert_eq!(app.document()["conditions"], json!([first]));
}

#[test]
fn bulk_insert_requires_explicit_scope_preview_and_uses_both_conditions() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    let before = app.document()["lines"].clone();
    let mut bulk = form(&mut app, "bulk");
    bulk.set("cat", "EQT");
    bulk.set("name", "试验管件");
    assert!(app.submit(&mut bulk, "apply").is_err());
    assert_eq!(app.document()["lines"], before);
    bulk.set("grade", "tc1");
    bulk.set("media", "demo2");
    assert!(app.submit(&mut bulk, "apply").unwrap());
    assert!(bulk.note.contains("1 个管段"));
    assert!(bulk.note.contains("DEMO2-A002"));
    assert_eq!(app.document()["lines"], before);
    assert!(!app.submit(&mut bulk, "apply").unwrap());
    for (n, l) in arr(&app.document()["lines"]).iter().enumerate() {
        if n == 1 {
            assert_eq!(l["items"][4]["name"], "试验管件");
            assert_eq!(l["items"][4]["grade"], "");
        } else {
            assert_eq!(l, &before[n]);
        }
    }
    app.dispatch("undo").unwrap();
    assert_eq!(app.document()["lines"], before);
    let mut all = form(&mut app, "bulk");
    all.set("entire", true);
    all.set("name", "全线补项");
    assert!(app.submit(&mut all, "apply").unwrap());
    assert!(all.note.contains("5 个管段"));
    assert_eq!(app.document()["lines"], before);
    app.dispatch("duplicate").unwrap();
    let changed = app.document().clone();
    assert!(app.submit(&mut all, "apply").is_err());
    assert_eq!(app.document(), &changed);
}

#[test]
fn quick_insert_uses_pn_for_flanges_and_material_for_pipe_only() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    for (cat, value, target) in [
        ("FFL", "PN25", "pn"),
        ("AGZ", "试验材质", "material"),
        ("BFM", "型号甲", "spec"),
    ] {
        app.editor.quick_kind = CATEGORIES.iter().position(|(key, _)| *key == cat).unwrap();
        app.editor.quick_spec = value.to_owned();
        app.editor.quick_qty = "1".into();
        app.dispatch("quick").unwrap();
        let (i, j) = app.selected().unwrap();
        let item = &app.document()["lines"][i]["items"][j];
        assert_eq!(item["cat"], cat);
        assert_eq!(item[target], value);
        if target != "spec" {
            assert!(s(&item["spec"]).is_empty());
        }
        assert!(app.editor.quick_qty.is_empty());
    }
}

fn form(app: &mut App, command: &str) -> Form {
    app.dispatch(command).unwrap();
    app.modal.take().unwrap()
}

fn new_project(app: &mut App) {
    let mut f = form(app, "new");
    f.set("name", "导入测试");
    assert!(!app.submit(&mut f, "apply").unwrap());
}

#[test]
fn cut_leaves_project_unchanged_even_if_saved_and_closed_without_pasting() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.save().unwrap();
    app.dispatch("lines").unwrap();
    let saved = app.document().clone();
    let revision = app.store.rev;
    app.dispatch("cut-line").unwrap();
    app.browser.go(1);
    app.dispatch("cut-line").unwrap();
    assert_eq!(app.store.rev, revision);
    assert_eq!(app.document(), &saved);
    app.save().unwrap();
    drop(app);
    let mut reopened = open(&tmp);
    assert_eq!(reopened.document()["id"], saved["id"]);
    assert_eq!(reopened.document()["lines"], saved["lines"]);
    reopened.dispatch("lines").unwrap();
    assert!(reopened.dispatch("paste-line").is_err());
}

#[test]
fn cut_uses_latest_source_and_stable_selection_after_sort_and_one_undo() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.dispatch("parts").unwrap();
    app.dispatch("copy-record").unwrap();
    app.dispatch("paste-record").unwrap();
    let manual = app.document()["manual"].clone();
    app.dispatch("lines").unwrap();
    let id = app.browser.row().unwrap().data["id"].clone();
    app.dispatch("cut-line").unwrap();
    assert!(app.dispatch("paste-line").is_err());
    let mut renamed = form(&mut app, "edit-record");
    renamed.set("tag", "ZZZ-Z009-25-TC1-H");
    renamed.set("start", "移动前修改");
    app.submit(&mut renamed, "apply").unwrap();
    app.dispatch("sort-media").unwrap();
    assert_eq!(app.browser.row().unwrap().data["id"], id);
    assert_ne!(app.browser.row().unwrap().source, 0);
    let sorted = app.document()["lines"].clone();
    app.browser.go(0);
    let target = app.browser.row().unwrap().data["id"].clone();
    app.dispatch("paste-line").unwrap();
    assert_eq!(app.document()["lines"][0]["id"], id);
    assert_eq!(app.document()["lines"][0]["start"], "移动前修改");
    assert_eq!(app.document()["lines"][1]["id"], target);
    assert_eq!(app.document()["manual"], manual);
    assert!(app.editor.cut_line.is_none());
    app.dispatch("undo").unwrap();
    assert_eq!(app.document()["lines"], sorted);
    assert_eq!(app.document()["manual"], manual);
}

#[test]
fn deleting_without_a_coating_scope_preserves_its_absence_and_clears_selection() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.store
        .edit(|p| {
            remove_key(&mut p["paint"], "lines");
            Ok(())
        })
        .unwrap();
    app.dispatch("lines").unwrap();
    let count = app.browser.shown.len();
    let paint = app.document()["paint"].clone();
    assert!(paint.get("lines").is_none());
    let mut delete = form(&mut app, "drop-record");
    app.submit(&mut delete, "apply").unwrap();
    assert_eq!(app.browser.shown.len(), count - 1);
    assert_eq!(app.document()["paint"], paint);
    assert!(app.browser.row().is_err());
}

#[test]
fn a_deleted_selection_and_a_disappearing_cut_source_do_not_retarget_the_next_line() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    // Include an explicit coating selection to check that marking the line
    // leaves its references intact, and a later deletion removes them.
    let source = app.document()["lines"][0]["id"].clone();
    app.store
        .edit(|p| {
            p["paint"]["lines"] = json!([source]);
            Ok(())
        })
        .unwrap();
    app.dispatch("lines").unwrap();
    app.dispatch("cut-line").unwrap();
    assert_eq!(app.document()["paint"]["lines"][0], source);
    let mut delete = form(&mut app, "drop-record");
    app.submit(&mut delete, "apply").unwrap();
    assert!(arr(&app.document()["paint"]["lines"]).is_empty());
    assert!(app.browser.row().is_err());
    assert!(app.dispatch("edit-record").is_err());
    let after = app.document().clone();
    app.browser.step(1);
    assert_eq!(app.browser.row().unwrap().source, 0);
    assert!(app.dispatch("paste-line").is_err());
    assert_eq!(app.document(), &after);
}

#[test]
fn filtered_replacement_changes_only_the_previewed_manual_and_computed_rows() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.dispatch("parts").unwrap();
    let first = app.browser.row().unwrap().data.clone();
    let from = txt(&first["name"]);
    let tag = txt(&first["tag"]);
    app.dispatch("copy-record").unwrap();
    app.dispatch("paste-record").unwrap();
    app.browser.query = tag.clone();
    let mut replace = form(&mut app, "formal-replace");
    replace.set("from", from.clone());
    replace.set("to", "筛选内新名称");
    assert!(app.submit(&mut replace, "apply").unwrap());
    assert_eq!(replace.records.len(), 2);
    assert!(replace.records.iter().all(|pair| pair[0]["tag"] == tag));
    assert!(replace.note.contains(&tag));
    assert!(!app.submit(&mut replace, "apply").unwrap());
    assert_eq!(app.document()["formal"].as_object().unwrap().len(), 1);
    assert_eq!(app.document()["manual"][0]["name"], "筛选内新名称");
    assert_eq!(
        arr(&app.report()["usable"])
            .iter()
            .filter(|row| row["tag"] != tag && row["name"] == from)
            .count(),
        2
    );
    app.browser.query = "没有匹配的管号".into();
    let mut empty = form(&mut app, "formal-replace");
    empty.set("from", from);
    empty.set("to", "不应生效");
    assert!(app.submit(&mut empty, "apply").is_err());
}

#[test]
fn file_import_preserves_mapping_and_only_commits_the_last_reviewed_input() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    new_project(&mut app);
    let mut f = form(&mut app, "import");
    app.submit(&mut f, "tag-order").unwrap();
    f.set("grade", "0");
    f.set("media", "3");
    let path = tmp.path().join("tags.txt");
    std::fs::write(&path, "TC1-101-100-CW-H\t甲\t乙").unwrap();
    app.read_tag_file(&mut f, path).unwrap();
    let result = app
        .job
        .take()
        .unwrap()
        .receiver
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap();
    app.job_done(result).unwrap();
    let mut f = app.modal.take().unwrap();
    assert_eq!(f.get("grade"), "0");
    assert_eq!(f.get("media"), "3");
    assert_eq!(f.grid.as_ref().unwrap().table.rows[0].cells[6], "TC1");
    assert!(!app.submit(&mut f, "apply").unwrap());
    let line = &app.document()["lines"][0];
    assert_eq!(line["grade"], "TC1");
    assert_eq!(line["media"], "CW");
    assert_eq!(line["start"], "甲");
    assert_eq!(line["end"], "乙");
}

#[test]
fn changed_mapping_or_changed_text_requires_an_updated_preview() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    new_project(&mut app);
    let mut f = form(&mut app, "import");
    f.text = "TC1-101-100-CW-H".into();
    app.submit(&mut f, "preview-tags").unwrap();
    assert_eq!(f.grid.as_ref().unwrap().table.rows[0].cells[6], "CW");
    app.submit(&mut f, "tag-order").unwrap();
    f.set("grade", "0");
    f.set("media", "3");
    assert!(app.submit(&mut f, "apply").unwrap());
    assert!(arr(&app.document()["lines"]).is_empty());
    assert_eq!(f.grid.as_ref().unwrap().table.rows[0].cells[6], "TC1");
    f.text = "TC2-102-100-CW-H".into();
    assert!(app.submit(&mut f, "apply").unwrap());
    assert!(arr(&app.document()["lines"]).is_empty());
    assert_eq!(f.grid.as_ref().unwrap().table.rows[0].cells[6], "TC2");
    assert!(!app.submit(&mut f, "apply").unwrap());
    assert_eq!(app.document()["lines"][0]["grade"], "TC2");
}

#[test]
fn restore_commits_the_old_projects_pending_endpoints_before_switching() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.save().unwrap();
    let old_id = txt(&app.document()["id"]);
    let backup = app.document().clone();
    app.job_done(LoadResult::Old("restore".into(), backup.clone()))
        .unwrap();
    let mut f = app.modal.take().unwrap();
    app.editor.start = "只属于旧工程".into();
    app.submit(&mut f, "apply").unwrap();
    assert_ne!(app.document()["id"], old_id);
    assert_eq!(
        app.document()["lines"][0]["start"],
        backup["lines"][0]["start"]
    );
    app.store.open(&old_id, false).unwrap();
    assert_eq!(app.document()["lines"][0]["start"], "只属于旧工程");
}

#[test]
fn invalid_pending_input_stops_both_restore_and_table_import() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    let saved = app.document().clone();
    app.job_done(LoadResult::Old("restore".into(), saved.clone()))
        .unwrap();
    let mut restore = app.modal.take().unwrap();
    app.editor.tag = txt(&saved["lines"][1]["tag"]);
    assert!(app.submit(&mut restore, "apply").is_err());
    assert_eq!(app.document(), &saved);
    let mut import = Form::new("table-import", "管道等级", "确认导入");
    import.set("page", "grades");
    import.records.push(saved["db"]["grades"][0].clone());
    assert!(app.submit(&mut import, "apply").is_err());
    assert_eq!(app.document(), &saved);
    assert_eq!(app.editor.tag, txt(&saved["lines"][1]["tag"]));
}

#[test]
fn failed_read_keeps_the_original_import_form_for_retry() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    let mut f = form(&mut app, "import");
    app.submit(&mut f, "tag-order").unwrap();
    f.set("grade", "0");
    f.set("media", "3");
    f.text = "TC1-123-25-CW-H".into();
    app.read_tag_file(&mut f, tmp.path().join("missing.txt"))
        .unwrap();
    let failed = app
        .job
        .take()
        .unwrap()
        .receiver
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
    assert!(failed.is_err());
    let retry = form(&mut app, "import");
    assert_eq!(retry.text, "TC1-123-25-CW-H");
    assert_eq!(retry.tag_order().unwrap()[0], "grade");
    assert!(app.tag_import.is_none());
}

#[test]
fn proof_routes_exit_through_the_application_queue_once() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.dispatch("proof").unwrap();
    let pos = app
        .browser
        .table
        .rows
        .iter()
        .position(|r| r.data["id"] == "exit")
        .unwrap();
    app.browser.go(pos);
    app.dispatch("goto-command").unwrap();
    assert_eq!(app.commands, ["exit"]);
    assert!(!app.safe_close);
    // Run only egui's in-memory command loop, without eframe or a native window.
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.show(ctx));
    assert!(app.commands.is_empty());
    assert!(app.safe_close);
}

#[test]
fn preview_print_and_xlsx_share_the_intersection_including_real_numeric_cells() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.dispatch("parts").unwrap();
    let tag = txt(&app.browser.row().unwrap().data["tag"]);
    app.browser.query = tag.clone();
    let mut preview = form(&mut app, "preview");
    let primary = preview.output_sheet().unwrap();
    assert_eq!(primary.rows.len(), app.browser.shown.len());
    assert!(primary.rows.len() > 1);
    assert!(primary.rows.iter().all(|row| row[0] == tag));
    let mut direct = form(&mut app, "single-export");
    assert_eq!(primary, direct.output_sheet().unwrap());
    preview.grid.as_mut().unwrap().query = "循环演示管".into();
    let narrowed = preview.output_sheet().unwrap();
    assert_eq!(narrowed.rows.len(), 1);
    assert!(narrowed.subtitle.starts_with("筛选结果 1 行"));
    let qty = narrowed
        .header
        .iter()
        .position(|key| key == "数量")
        .unwrap();
    assert_eq!(narrowed.rows[0][qty], 12.5);
    let path = tmp.path().join("filtered.xlsx");
    files::output(
        app.document(),
        app.report(),
        "excel",
        0,
        &path,
        tmp.path(),
        Some(narrowed),
    )
    .unwrap();
    let read = tc_exchange::read_rows(&path, &["管段材料表"]).unwrap();
    let exported: Vec<_> = read
        .iter()
        .filter(|row| row.first() == Some(&tag))
        .collect();
    assert_eq!(exported.len(), 1);
    assert_eq!(exported[0][qty], "12.5");
    assert_eq!(read.len(), 4);
    preview.grid.as_mut().unwrap().query = "不存在的二次筛选".into();
    preview.set("allow", true);
    for action in ["print", "preview-xlsx"] {
        assert!(
            app.submit(&mut preview, action)
                .unwrap_err()
                .contains("没有匹配行")
        );
    }
    preview.grid.as_mut().unwrap().query.clear();
    assert_eq!(preview.output_sheet().unwrap(), primary);
    app.browser.query = "不存在的一次筛选".into();
    assert!(app.dispatch("single-export").is_err());
    assert!(app.dispatch("preview").is_err());
}

#[test]
fn filtered_parts_distinguish_hardware_categories_sharing_one_flange_id() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.dispatch("parts").unwrap();
    app.browser.query = "螺母".into();
    let mut f = form(&mut app, "preview");
    let sheet = f.output_sheet().unwrap();
    assert!(!sheet.rows.is_empty());
    assert_eq!(sheet.rows.len(), app.browser.shown.len());
    assert!(sheet.rows.iter().all(|row| row[1] == "螺母"));
    app.dispatch("hide-bolts").unwrap();
    assert!(app.dispatch("preview").is_err());
}

#[test]
fn filtered_auxiliary_output_excludes_stale_computed_rows_and_keeps_manual_rows() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.store.edit(|p| {
        p["paint"] = json!({"allPaint":true,"primer":"试验底漆","primerRate":"100","rateUnit":"g","primerLayers":"2"});
        let batch = thermal::preview(p,&thermal::calculate(p)?,"COAT");
        assert!(!batch.rows.is_empty());
        thermal::apply(p,"COAT",batch)?;
        let tag = txt(&p["lines"][0]["tag"]);
        table_mut(p,"extra")?.push(json!({"id":tc_mto::uid(),"cat":"COAT","tag":tag,"name":"手工补量","qty":"2.5","unit":"kg"}));
        p["lines"][0]["items"][1]["qty"] = json!("7.5");
        Ok(())
    }).unwrap();
    assert!(arr(&app.report()["stale"]).contains(&json!("COAT")));
    app.dispatch("COAT").unwrap();
    app.browser.query = txt(&app.document()["lines"][0]["tag"]);
    let mut f = form(&mut app, "preview");
    assert!(f.require_draft);
    assert!(app.browser.shown.len() > 1);
    let sheet = f.output_sheet().unwrap();
    assert_eq!(sheet.rows.len(), 1);
    assert_eq!(sheet.rows[0][1], "手工补量");
    assert_eq!(sheet.rows[0][5], 2.5);
    assert!(app.submit(&mut f, "print").unwrap_err().contains("核对稿"));
    app.browser.query = "已失效".into();
    assert!(app.dispatch("preview").is_err());
    app.browser.query.clear();
    let mut all = form(&mut app, "single-export");
    assert_eq!(all.output_sheet().unwrap().rows, sheet.rows);
}

#[test]
fn report_subset_and_text_filter_apply_to_the_native_sheet_together() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.dispatch("issues").unwrap();
    app.browser.query = txt(&app.document()["lines"][0]["tag"]);
    app.browser.subset("review");
    let mut f = form(&mut app, "single-export");
    let sheet = f.output_sheet().unwrap();
    assert!(!sheet.rows.is_empty());
    assert_eq!(sheet.rows.len(), app.browser.shown.len());
    assert!(
        sheet
            .rows
            .iter()
            .all(|row| row[0] == app.browser.query && row[2] == "待核")
    );
    app.browser.subset("error");
    assert!(app.dispatch("single-export").is_err());
}

#[test]
fn expired_flange_confirmation_is_not_carried_to_the_form() {
    let tmp = tempdir().unwrap();
    let app = open(&tmp);
    let mut p = app.document().clone();
    let item = arr(&p["lines"][0]["items"])
        .iter()
        .position(|it| it["cat"] == "FFL")
        .unwrap();
    let flange = &mut p["lines"][0]["items"][item];
    let id = txt(&flange["id"]);
    flange["fitChecked"] = json!(true);
    flange["checkedKey"] = json!("expired");
    let f = Form::item(&p, app.report(), &id).unwrap();
    assert!(!f.yes("fitChecked"));
    assert!(f.hint.contains("重新核实"));
    assert_eq!(p["lines"][0]["items"][item]["fitChecked"], true);
    let line = &p["lines"][0];
    let key = tc_mto::confirmation_key(&p, line, &line["items"][item]);
    assert!(!key.is_empty());
    p["lines"][0]["items"][item]["checkedKey"] = json!(key);
    assert!(Form::item(&p, app.report(), &id).unwrap().yes("fitChecked"));
    p["db"]["grades"][0]["法兰材料"] = json!("另一种法兰材料");
    let changed = Form::item(&p, app.report(), &id).unwrap();
    assert!(!changed.yes("fitChecked"));
    assert!(changed.hint.contains("重新核实"));
}

#[test]
fn moving_forward_resolves_the_target_after_an_intervening_filter() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.dispatch("lines").unwrap();
    let ids: Vec<_> = arr(&app.document()["lines"])
        .iter()
        .map(|l| l["id"].clone())
        .collect();
    app.dispatch("cut-line").unwrap();
    app.browser.query = txt(&app.document()["lines"][3]["tag"]);
    app.dispatch("paste-line").unwrap();
    assert_eq!(app.document()["lines"][2]["id"], ids[0]);
    assert_eq!(app.document()["lines"][3]["id"], ids[3]);
    assert_eq!(app.browser.row().unwrap().data["id"], ids[3]);
    assert_eq!(app.browser.shown.len(), 1);
}

#[test]
fn copy_line_defaults_to_the_committed_selected_line() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    // The browser page is active, so a hidden sidebar buffer is not an edit.
    app.dispatch("lines").unwrap();
    app.editor.tag = txt(&app.document()["lines"][1]["tag"]);
    let f = form(&mut app, "copy-line");
    let (i, _) = app.selected().unwrap();
    assert_eq!(f.values["source"], app.document()["lines"][i]["tag"]);
    assert_ne!(f.values["source"], app.editor.tag);
}

#[test]
fn totals_keep_their_native_quantity_and_filter_after_hiding_zeroes() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    app.dispatch("total").unwrap();
    let mut drop_row = form(&mut app, "drop-record");
    app.submit(&mut drop_row, "apply").unwrap();
    app.dispatch("hide-zero").unwrap();
    assert!(app.browser.selected.is_none());
    app.browser.query = "循环演示管".into();
    let mut f = form(&mut app, "preview");
    let displayed = app.browser.row().unwrap().data.clone();
    let sheet = f.output_sheet().unwrap();
    let col = sheet.header.iter().position(|h| h == "计入量").unwrap();
    assert_eq!(sheet.rows.len(), app.browser.shown.len());
    assert_eq!(sheet.rows[0][1], displayed["name"]);
    assert_eq!(sheet.rows[0][col], displayed["adjusted"]);
    assert!(sheet.rows[0][col].is_number());
}

#[test]
fn importing_twice_appends_until_one_explicit_replacement_without_saving() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    new_project(&mut app);
    let mut f = form(&mut app, "import");
    f.text = "Q-1-25-TC1".into();
    for (tag, replace, expected) in [
        ("Q-2-25-TC1", false, "Q-1-25-TC1\nQ-2-25-TC1"),
        ("Q-3-25-TC1", true, "Q-3-25-TC1"),
        ("Q-4-25-TC1", false, "Q-3-25-TC1\nQ-4-25-TC1"),
    ] {
        if replace {
            f.set("replace-next", true);
        }
        app.tag_import = Some(f);
        app.job_done(LoadResult::Tags(tag.into(), "图纸".into()))
            .unwrap();
        f = app.modal.take().unwrap();
        assert_eq!(f.text, expected);
        assert!(!f.yes("replace-next"));
        assert!(f.tag_preview.is_some());
        assert!(arr(&app.document()["lines"]).is_empty());
    }
}

#[test]
fn single_drawing_read_also_skips_delimited_notes_instead_of_inventing_endpoints() {
    let tmp = tempdir().unwrap();
    let mut app = open(&tmp);
    let mut f = form(&mut app, "import");
    let path = tmp.path().join("demo.dxf");
    std::fs::write(&path,"0\nSECTION\n2\nENTITIES\n0\nTEXT\n1\nQ-002-25-TC1,备注,无效终点\n0\nTEXT\n1\nQ-003-40-TC1\n0\nENDSEC\n0\nEOF\n").unwrap();
    app.read_tag_file(&mut f, path).unwrap();
    let result = app
        .job
        .take()
        .unwrap()
        .receiver
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .unwrap();
    app.job_done(result).unwrap();
    let f = app.modal.take().unwrap();
    assert_eq!(f.text, "Q-003-40-TC1");
    assert!(f.tag_notice.contains("跳过 1 条"));
}
