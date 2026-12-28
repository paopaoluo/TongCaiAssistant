use std::fs;
use tc_desktop::{Preferences, load_preferences, open_link, save_preferences};

#[test]
fn defaults_and_roundtrip_are_isolated() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("sandbox");
    let first = load_preferences(&root, true);
    assert_eq!(first, Preferences::default());
    assert!(!first.startup && !first.auto_update);
    assert_eq!(first.density, "comfortable");
    assert_eq!(first.appearance, "modern");
    assert!(!root.exists());
    let prefs = Preferences {
        startup: true,
        auto_update: true,
        appearance: "classic".into(),
        density: "compact".into(),
        last_check: "2026-12-20T00:00:00.0000000Z".into(),
    };
    save_preferences(&root, &prefs, true).unwrap();
    assert_eq!(load_preferences(&root, true), prefs);
    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("preferences.json")).unwrap()).unwrap();
    assert_eq!(json["autoUpdate"], true);
    assert_eq!(json["lastCheck"], prefs.last_check);
    assert_eq!(json.as_object().unwrap().len(), 5);
    save_preferences(&root, &first, true).unwrap();
    assert_eq!(load_preferences(&root, true), first);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
}

#[test]
fn reads_v2_and_resets_corrupt_or_oversized_preferences() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("preferences.json");
    fs::write(
        &path,
        "\u{feff}{\"autoUpdate\":true,\"appearance\":\"other\",\"density\":\"compact\"}",
    )
    .unwrap();
    let prefs = load_preferences(tmp.path(), true);
    assert!(prefs.auto_update && !prefs.startup);
    assert_eq!(prefs.appearance, "modern");
    assert_eq!(prefs.density, "compact");
    for bad in [
        "{".to_owned(),
        r#"{"startup":"true","autoUpdate":true}"#.into(),
        format!(
            r#"{{"autoUpdate":true,"lastCheck":"{}"}}"#,
            "a".repeat(4096)
        ),
    ] {
        fs::write(&path, &bad).unwrap();
        assert_eq!(load_preferences(tmp.path(), true), Preferences::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), bad);
    }
}

#[test]
fn invalid_preferences_do_not_replace_a_valid_file() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let first = Preferences::default();
    save_preferences(root, &first, true).unwrap();
    for invalid in [
        Preferences {
            density: "unknown".into(),
            ..first.clone()
        },
        Preferences {
            appearance: "unknown".into(),
            ..first.clone()
        },
        Preferences {
            last_check: "a".repeat(4096),
            ..first.clone()
        },
    ] {
        assert!(save_preferences(root, &invalid, true).is_err());
        assert_eq!(load_preferences(root, true), first);
    }
}

#[test]
fn untrusted_keys_never_open_a_browser() {
    for input in [
        "",
        "source ",
        "community/other",
        "https://example.invalid/",
        "cmd",
    ] {
        assert!(open_link(input).is_err());
    }
}

#[test]
#[cfg(windows)]
fn reports_current_process_working_set() {
    let mib = tc_desktop::memory_mib();
    assert!(mib.is_finite() && mib > 0.);
}
