mod common;
use serde_json::{Value, json};
use std::{fs, path::Path};
use tc_workbench::{Share, dispatch, from_report};
use tempfile::tempdir;

fn context(root: &Path) -> Value {
    dispatch(root, &json!({"op":"context"})).unwrap()
}
fn read_request(revision: &str, name: &str) -> Value {
    json!({"op":"read","name":name,"args":{},"revision":revision})
}
#[test]
fn refuses_extra_scope_and_keeps_only_approved_statistics() {
    let (p, mut report) = common::project();
    let summary = from_report(&p, &report, "selected").unwrap();
    assert_eq!(
        summary["selection"]["materials"],
        json!([{"category":"AGZ","unit":"m","quantity":6.25,"rows":2}])
    );
    assert_eq!(summary["selection"]["usableRows"], 3);
    assert_eq!(summary["selection"]["excludedRows"], 1);
    assert_eq!(summary["selection"]["blankRows"], 1);
    assert_eq!(summary["selection"]["heldRows"], 1);
    assert_eq!(
        summary["comparison"],
        json!({"available":true,"groups":1,"quantityDifferences":1,"missingGroups":1,"ambiguousGroups":0})
    );
    assert_eq!(
        summary["fittings"],
        json!({"groups":2,"automatic":1,"pending":1,"errors":1,"manualOverrides":1})
    );
    for word in [
        "保密标记",
        "SAMPLE",
        "selected",
        "私有意见",
        "98765",
        "手工名称",
        "秘密",
    ] {
        assert!(!summary.to_string().contains(word));
    }
    assert!(from_report(&p, &report, "").is_err());
    assert!(from_report(&p, &report, "not-a-line").is_err());
    report["allFeatures"][0]["tag"] = "已切换管段".into();
    assert!(from_report(&p, &report, "selected").is_err());
}

#[test]
fn one_lease_is_required_and_version_is_opaque_and_revoked_on_drop() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let off = context(root);
    assert_eq!(off["data"], json!({"shared":false}));
    assert!(!root.join("Workbench").exists());
    let initial = off["revision"].as_str().unwrap();
    assert_eq!(
        dispatch(root, &read_request(initial, "selection_summary")).unwrap_err(),
        "NOT_SHARED"
    );
    let smoke = dispatch(root, &read_request(initial, "verify_engine")).unwrap();
    let manifest: Value = serde_json::from_str(include_str!("../workbench.json")).unwrap();
    assert_eq!(smoke, manifest["smoke"]["expect"]);
    let summary = common::summary();
    let share = Share::start(root, "原始标识不得公开", &summary).unwrap();
    let revision = share.revision().to_string();
    assert_eq!(revision.len(), 64);
    let ctx = context(root);
    assert_eq!(ctx["revision"], revision);
    assert_eq!(ctx["data"], json!({"shared":true,"summary":summary}));
    assert!(!ctx.to_string().contains("原始标识"));
    assert!(Share::start(root, "冲突窗口", &summary).is_err());
    for (name, key) in [
        ("selection_summary", "selection"),
        ("compare_quantities", "comparison"),
        ("check_fittings", "fittings"),
    ] {
        let req = read_request(&revision, name);
        assert_eq!(dispatch(root, &req).unwrap(), summary[key]);
    }
    let preview = dispatch(
        root,
        &json!({"op":"preview","name":"preview_review","args":{},"revision":revision}),
    )
    .unwrap();
    assert!(preview["plan"].is_object() && !preview["changes"].as_array().unwrap().is_empty());
    let req = read_request(&revision, "selection_summary");
    drop(share);
    assert_eq!(context(root), off);
    assert_eq!(fs::read_dir(root.join("Workbench")).unwrap().count(), 0);
    assert_eq!(dispatch(root, &req).unwrap_err(), "STALE");
    let second = Share::start(root, "原始标识不得公开", &summary).unwrap();
    assert_ne!(second.revision(), revision);
    assert_eq!(dispatch(root, &req).unwrap_err(), "STALE");
}

#[test]
fn no_untrusted_text_files_or_mutation_requests() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut summary = common::summary();
    for pointer in [
        "/scopeDescription",
        "/selection/materials/0/category",
        "/selection/materials/0/unit",
        "/selection/materials/0/quantity",
        "/selection/errors",
        "/comparison/available",
        "/fittings/groups",
    ] {
        let mut unsafe_text = summary.clone();
        *unsafe_text.pointer_mut(pointer).unwrap() = "禁止公开的说明".into();
        assert!(Share::start(root, "v", &unsafe_text).is_err(), "{pointer}");
    }
    summary["selection"]["materials"][0]["note"] = "不公开".into();
    assert!(Share::start(root, "v", &summary).is_err());
    let summary = common::summary();
    let share = Share::start(root, "v", &summary).unwrap();
    let rev = share.revision();
    for req in [
        json!({"op":"context","path":"another"}),
        json!({"op":"read","name":"selection_summary","args":{"line":"other"},"revision":rev}),
        json!({"op":"read","name":"selection_summary","args":[],"revision":rev}),
        json!({"op":"read","name":"selection_summary","args":{},"path":"other","revision":rev}),
        json!({"op":"read","name":"selection_summary","args":{}}),
        json!({"op":"preview","name":"selection_summary","args":{},"revision":rev}),
        json!({"op":"apply","name":"preview_review","args":{},"revision":rev}),
        json!({"op":"undo","name":"preview_review","args":{},"revision":rev}),
        read_request(rev, "confirm"),
        read_request(rev, "preview_review"),
        read_request(rev, "delete"),
    ] {
        assert!(dispatch(root, &req).is_err(), "{req}");
    }
    assert_eq!(context(root)["data"]["summary"], summary);
}

#[test]
fn old_snapshot_with_no_owner_cannot_restore_access_or_be_overwritten() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let summary = common::summary();
    assert!(Share::start(root, "  ", &summary).is_err());
    assert!(Share::start(&root.join("..").join("outside"), "v", &summary).is_err());
    let lease = Share::start(root, "v", &summary).unwrap();
    let path = fs::read_dir(root.join("Workbench"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let packet = fs::read(&path).unwrap();
    let revision = lease.revision().to_owned();
    drop(lease);
    fs::write(&path, &packet).unwrap();
    assert_eq!(context(root)["data"], json!({"shared":false}));
    assert_eq!(
        dispatch(root, &read_request(&revision, "selection_summary")).unwrap_err(),
        "STALE"
    );
    assert!(Share::start(root, "new", &summary).is_err());
    assert_eq!(fs::read(path).unwrap(), packet);
}

#[test]
fn history_counts_include_new_quantities_but_not_unrelated_registers() {
    let (mut p, mut r) = common::project();
    let tag = p["lines"][0]["tag"].as_str().unwrap();
    r["archive"]["trace"][tag]
        .as_array_mut()
        .unwrap()
        .push(json!({"tag":tag}));
    r["issues"]
        .as_array_mut()
        .unwrap()
        .push(json!({"lineId":"selected","level":"review","code":"REPLAY_ADDED"}));
    let summary = from_report(&p, &r, "selected").unwrap();
    assert_eq!(summary["comparison"]["groups"], 2);
    assert_eq!(summary["comparison"]["quantityDifferences"], 2);
    p["legacy"]["stages"]["formal"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    let no_history = from_report(&p, &r, "selected").unwrap();
    assert_eq!(no_history["comparison"]["available"], false);
    assert_eq!(no_history["comparison"]["groups"], 0);
    assert_eq!(no_history["comparison"]["quantityDifferences"], 0);
}
