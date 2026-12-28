//! All requests use in-memory responses. Never start a browser or executable.
use super::*;
use http::{Response, Transport};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    io::{Cursor, Read},
};

const BASE: &str = "https://github.com/paopaoluo/TongCaiAssistant/releases/download/v2.10.0";
const CDN: &str = "https://release-assets.githubusercontent.com/asset/test?temporary=sample";
const DIGEST: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

impl<F: Fn(&str) -> Response> Transport for F {
    fn get(&self, url: &str, _: Duration) -> Result<Response, String> {
        Ok(self(url))
    }
}

fn budget() -> Budget<'static> {
    static CANCEL: AtomicBool = AtomicBool::new(false);
    Budget {
        cancel: &CANCEL,
        deadline: Instant::now() + Duration::from_secs(10),
    }
}

fn bytes(data: impl Into<Vec<u8>>) -> Response {
    let data = data.into();
    Response {
        status: 200,
        location: None,
        length: Some(data.len() as u64),
        body: Box::new(Cursor::new(data)),
    }
}

fn redirect(to: &str) -> Response {
    Response {
        status: 302,
        location: Some(to.into()),
        ..bytes([])
    }
}

fn manifest() -> Value {
    json!({
        "draft":false, "prerelease":false, "tag_name":"v2.10.0",
        "published_at":"2026-12-01T13:00:00Z",
        "body":"修复导出 https://example.invalid/setup.exe javascript:alert() <script>",
        "assets":[
            {"name":INSTALLER,"size":3,"state":"uploaded","browser_download_url":format!("{BASE}/{INSTALLER}")},
            {"name":format!("{INSTALLER}.sig"),"size":384,"state":"uploaded","browser_download_url":format!("{BASE}/{INSTALLER}.sig")}
        ]
    })
}

fn check(data: &Value, current: &str) -> Result<Release, String> {
    metadata::check(
        &|url: &str| {
            assert_eq!(
                url,
                "https://api.github.com/repos/paopaoluo/TongCaiAssistant/releases/latest"
            );
            bytes(data.to_string())
        },
        &budget(),
        current,
    )
}

#[test]
fn version_order_is_numeric_and_only_newer_versions_can_install() {
    for (current, newer) in [
        ("2.2.0", true),
        ("2.9.99", true),
        ("2.10.0", false),
        ("2.10.1", false),
        ("3.0.0", false),
    ] {
        let info = check(&manifest(), current).unwrap();
        assert_eq!(info.version, "2.10.0");
        assert_eq!((info.available, info.can_install), (newer, newer));
        assert_eq!(info.eligible().is_ok(), newer);
    }
}

#[test]
fn invalid_local_version_causes_no_request() {
    for value in [
        "2.2",
        "v2.2.0",
        "2.2.0.1",
        "02.2.0",
        "2.-2.0",
        "2.2.0-beta",
        "2.2.0/../",
    ] {
        let result = metadata::check(&|_: &str| panic!("不应联网"), &budget(), value);
        assert!(result.is_err(), "{value}");
    }
}

#[test]
fn drafts_and_prereleases_are_ignored_and_malformed_flags_are_rejected() {
    for data in [
        json!({"draft":true}),
        json!({"prerelease":true,"tag_name":"v3.0.0-beta"}),
    ] {
        assert!(!check(&data, "2.0.0").unwrap().available);
    }
    for data in [
        json!({}),
        json!({"draft":"false","prerelease":false}),
        json!({"draft":false,"prerelease":false,"tag_name":"v2.1.0.0"}),
    ] {
        assert!(check(&data, "2.0.0").is_err());
    }
}

#[test]
fn ui_contains_only_release_text_and_flags() {
    let info = check(&manifest(), "2.2.0").unwrap();
    let view = serde_json::to_value(&info).unwrap();
    assert_eq!(view.as_object().unwrap().len(), 5);
    assert_eq!(view["canInstall"], true);
    assert_eq!(view["published"], "2026-12-01T13:00:00Z");
    assert!(info.notes.contains("修复导出"));
    for bad in ["://", "javascript:", "candidate", "<script>"] {
        assert!(!view.to_string().contains(bad));
    }
}

#[test]
fn untrusted_release_text_is_bounded_and_does_not_carry_commands() {
    let mut data = manifest();
    data["body"] = json!(format!(
        "说明 app2:payload [站点](custom+1:open) \u{1b}[31m {}",
        "测".repeat(5000)
    ));
    data["published_at"] = json!("https://example.invalid");
    let release = check(&data, "2.2.0").unwrap();
    assert!(release.published.is_empty());
    assert!(release.notes.chars().count() <= 4096);
    assert!(release.notes.starts_with("说明"));
    assert!(!release.notes.contains([':', '\u{1b}']));
}

#[test]
fn mismatched_version_repo_filename_or_size_never_enables_installation() {
    for (idx, key, value) in [
        (
            0,
            "browser_download_url",
            json!(format!("{BASE}/{INSTALLER}?extra")),
        ),
        (
            0,
            "browser_download_url",
            json!(format!("{BASE}/{INSTALLER}").replace("paopaoluo", "other")),
        ),
        (
            1,
            "browser_download_url",
            json!(format!("{BASE}/{INSTALLER}.sig").replace("2.10.0", "2.9.0")),
        ),
        (0, "name", json!("TongCaiAssistant-Offline-x64.exe")),
        (0, "size", json!(64 * 1024 * 1024)),
        (0, "size", json!(0)),
        (0, "state", json!("starter")),
        (1, "size", json!(383)),
        (0, "digest", json!("sha256:bad")),
    ] {
        let mut json = manifest();
        json["assets"][idx][key] = value;
        let mut info = check(&json, "2.2.0").unwrap();
        assert!(info.available && !info.can_install);
        info.can_install = true;
        assert!(info.eligible().is_err());
    }
}

#[test]
fn pair_must_be_unique_and_present() {
    let mut data = manifest();
    let sig = data["assets"][1].clone();
    data["assets"].as_array_mut().unwrap().push(sig);
    assert!(!check(&data, "2.2.0").unwrap().can_install);
    data["assets"].as_array_mut().unwrap().truncate(1);
    assert!(!check(&data, "2.2.0").unwrap().can_install);
}

fn fragment() -> String {
    let relative = format!("/paopaoluo/TongCaiAssistant/releases/download/v2.10.0/{INSTALLER}");
    format!(
        r#"<li><a href="{relative}">Setup</a><span>sha256:{DIGEST}</span></li>
        <li><a href="{relative}.sig">Sig</a></li>"#
    )
}

fn fallback(url: &str, status: u16, html: &str) -> Response {
    if url == LATEST {
        Response {
            status,
            ..bytes([])
        }
    } else if url == format!("{REPO}/latest") {
        redirect(&format!("{REPO}/tag/v2.10.0"))
    } else if url == format!("{REPO}/expanded_assets/v2.10.0") {
        bytes(html)
    } else if url == format!("{REPO}/tag/v2.10.0") {
        bytes(
            r#"<relative-time datetime="2026-12-01T13:00:00Z"></relative-time>
              <div data-test-selector="body-content"><p>说明 <a href="https://other.invalid/">站点</a></p></div>"#,
        )
    } else {
        panic!("检查元数据不应下载附件：{url}")
    }
}

#[test]
fn rate_limit_fallback_only_uses_public_official_metadata() {
    for status in [403, 429, 503] {
        let info = metadata::check(
            &|url: &str| fallback(url, status, &fragment()),
            &budget(),
            "2.2.0",
        )
        .unwrap();
        assert!(info.available && info.can_install);
        assert_eq!(info.notes, "说明 站点");
        assert_eq!(info.published, "2026-12-01T13:00:00Z");
        assert_eq!(info.eligible().unwrap().digest.as_deref(), Some(DIGEST));
    }
    let html = fragment().replace("exe.sig", "exe.zip");
    let info = metadata::check(&|url: &str| fallback(url, 429, &html), &budget(), "2.2.0").unwrap();
    assert!(info.available && !info.can_install);
}

#[test]
fn unavailable_asset_fragment_preserves_version_without_enabling_download() {
    let http = |url: &str| {
        if url.contains("/expanded_assets/") {
            Response {
                status: 503,
                ..bytes("unavailable")
            }
        } else {
            fallback(url, 403, &fragment())
        }
    };
    let info = metadata::check(&http, &budget(), "2.2.0").unwrap();
    assert_eq!(info.version, "2.10.0");
    assert!(info.available && !info.can_install);
    assert!(info.notes.contains("核实"));
}

#[test]
fn fallback_rejects_user_supplied_or_nonrelease_tags() {
    for bad in [
        "https://other.invalid/v2.10.0",
        "https://github.com/other/repo/releases/tag/v2.10.0",
        "https://github.com/paopaoluo/TongCaiAssistant/releases/tag/v2.10.0-beta",
        "https://github.com/paopaoluo/TongCaiAssistant/releases/tag/v2.10.0/other",
    ] {
        let reply = |url: &str| match url {
            LATEST => Response {
                status: 403,
                ..bytes([])
            },
            _ => {
                assert_eq!(url, format!("{REPO}/latest"));
                redirect(bad)
            }
        };
        assert!(metadata::check(&reply, &budget(), "2.2.0").is_err());
    }
}

#[test]
fn api_redirects_malformed_metadata_and_oversized_bodies_fail_closed() {
    for scenario in 0..3 {
        let http = |url: &str| {
            assert_eq!(url, LATEST);
            match scenario {
                0 => redirect(CDN),
                1 => bytes("{broken"),
                _ => Response {
                    length: Some(1_048_577),
                    ..bytes(manifest().to_string())
                },
            }
        };
        assert!(metadata::check(&http, &budget(), "2.2.0").is_err());
    }
}

#[test]
fn untrusted_redirects_are_rejected_before_another_request() {
    for bad in [
        "http://release-assets.githubusercontent.com/a",
        "https://release-assets.githubusercontent.com.other.invalid/a",
        "https://user@objects.githubusercontent.com/a",
        "https://objects.githubusercontent.com:444/a",
        "https://github.com/other/repo/releases/download/v2.10.0/setup.exe",
        "https://objects.githubusercontent.com/a#frag",
        "https://objects.githubusercontent.com//other.invalid/path",
        "https://objects.githubusercontent.com/a\\b",
    ] {
        let first = format!("{BASE}/{INSTALLER}");
        let reply = |url: &str| {
            assert_eq!(url, first);
            redirect(bad)
        };
        assert!(budget().asset(&reply, first.clone()).is_err());
    }
}

#[test]
fn too_many_even_trusted_redirects_are_stopped() {
    let count = Cell::new(0);
    let http = |_: &str| {
        count.set(count.get() + 1);
        redirect(CDN)
    };
    assert!(
        budget()
            .asset(&http, format!("{BASE}/{INSTALLER}"))
            .is_err()
    );
    assert_eq!(count.get(), 4);
}

#[test]
fn byte_bounds_apply_with_or_without_content_length() {
    for (length, n) in [
        (None, 0),
        (None, 2),
        (None, 4),
        (Some(2), 3),
        (Some(3), 2),
        (Some(3), 4),
        (Some(4), 3),
    ] {
        let response = Response {
            length,
            ..bytes(vec![0; n])
        };
        let mut written = Vec::new();
        assert!(
            budget()
                .copy(response, &mut written, LIMIT, Some(3))
                .is_err()
        );
        assert!(written.len() <= 3);
    }
    let mut written = Vec::new();
    let too_large = Response {
        length: Some(64 * 1024 * 1024),
        ..bytes([])
    };
    assert!(budget().copy(too_large, &mut written, LIMIT, None).is_err());
    let streamed = Response {
        length: None,
        body: Box::new(std::io::repeat(0).take(LIMIT + 1)),
        ..bytes([])
    };
    assert!(
        budget()
            .copy(streamed, &mut std::io::sink(), LIMIT, None)
            .is_err()
    );
}

#[cfg(windows)]
mod downloads {
    use super::*;
    use base64::prelude::*;
    use std::{
        fs,
        sync::{Arc, atomic::Ordering},
    };

    fn signed(url: &str) -> Response {
        if url == format!("{BASE}/{INSTALLER}.sig") {
            bytes(BASE64_STANDARD.decode(fixture::SIGNATURE).unwrap())
        } else if url == format!("{BASE}/{INSTALLER}") {
            redirect(CDN)
        } else if url == CDN {
            Response {
                length: None,
                ..bytes("abc")
            }
        } else {
            panic!("非官方附件地址：{url}")
        }
    }

    fn checked() -> Release {
        check(&manifest(), "2.2.0").unwrap()
    }

    fn download(root: &Path) -> PathBuf {
        cache::download(&signed, fixture::KEY, root, &checked(), &budget()).unwrap()
    }

    fn empty(root: &Path) {
        assert_eq!(fs::read_dir(root.join("Updates")).unwrap().count(), 0);
    }

    #[test]
    fn a_valid_signed_pair_is_atomic_and_reusable_without_network() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let path = download(root);
        assert!(path.is_absolute());
        assert_eq!(path, root.join("Updates").join("v2.10.0").join(INSTALLER));
        assert_eq!(fs::read(&path).unwrap(), b"abc");
        assert!(cache::ready(fixture::KEY, root, &checked(), &path));
        assert!(!verify_ready(root, &checked(), &path));
        let again = cache::download(
            &|_: &str| panic!("缓存复用不应联网"),
            fixture::KEY,
            root,
            &checked(),
            &budget(),
        )
        .unwrap();
        assert_eq!(path, again);
    }

    #[test]
    fn rejects_outside_paths_version_changes_and_unchecked_release_flags() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let path = download(root);
        let copy = root.join(INSTALLER);
        fs::copy(&path, &copy).unwrap();
        fs::copy(
            path.with_extension("exe.sig"),
            copy.with_extension("exe.sig"),
        )
        .unwrap();
        assert!(!cache::ready(fixture::KEY, root, &checked(), &copy));
        assert!(!cache::ready(
            fixture::KEY,
            root,
            &checked(),
            &path.parent().unwrap().join(".").join(INSTALLER)
        ));
        let mut changed = checked();
        changed.version = "2.10.1".into();
        assert!(!cache::ready(fixture::KEY, root, &changed, &path));
        assert!(
            cache::download(&|_: &str| panic!(), fixture::KEY, root, &changed, &budget()).is_err()
        );
        let mut stale = check(&manifest(), "3.0.0").unwrap();
        stale.available = true;
        stale.can_install = true;
        assert!(
            cache::download(&|_: &str| panic!(), fixture::KEY, root, &stale, &budget()).is_err()
        );
    }

    #[test]
    fn tampered_cache_is_rejected_and_repaired_from_a_fresh_signed_pair() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let path = download(root);
        for (file, data) in [
            (path.clone(), b"abd".to_vec()),
            (path.with_extension("exe.sig"), vec![0; 384]),
            (path.with_extension("exe.sig"), vec![0; 385]),
        ] {
            fs::write(&file, data).unwrap();
            assert!(!cache::ready(fixture::KEY, root, &checked(), &path));
            assert_eq!(download(root), path);
            assert!(cache::ready(fixture::KEY, root, &checked(), &path));
        }
        fs::remove_file(path.with_extension("exe.sig")).unwrap();
        assert!(!cache::ready(fixture::KEY, root, &checked(), &path));
    }

    #[test]
    fn unexpected_files_are_never_deleted_during_repair() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let path = download(root);
        let other = path.parent().unwrap().join("keep.txt");
        fs::write(&other, "保留").unwrap();
        fs::write(&path, b"bad").unwrap();
        assert!(cache::download(&signed, fixture::KEY, root, &checked(), &budget()).is_err());
        assert_eq!(fs::read_to_string(other).unwrap(), "保留");
        assert_eq!(fs::read(path).unwrap(), b"bad");
        assert_eq!(fs::read_dir(root.join("Updates")).unwrap().count(), 1);
    }

    #[test]
    fn download_rejects_modified_content_or_signatures_without_partial_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for (url, bad) in [
            (CDN.to_string(), b"abd".to_vec()),
            (CDN.to_string(), b"shorter or longer".to_vec()),
            (format!("{BASE}/{INSTALLER}.sig"), vec![1; 384]),
            (format!("{BASE}/{INSTALLER}.sig"), vec![1; 385]),
        ] {
            let http = |s: &str| {
                if s == url {
                    bytes(bad.clone())
                } else {
                    signed(s)
                }
            };
            assert!(cache::download(&http, fixture::KEY, root, &checked(), &budget()).is_err());
            empty(root);
        }
    }

    #[test]
    fn release_digest_and_signature_are_both_required_when_a_digest_is_present() {
        let tmp = tempfile::tempdir().unwrap();
        let mut data = manifest();
        data["assets"][0]["digest"] = json!(format!("sha256:{}", "0".repeat(64)));
        let release = check(&data, "2.2.0").unwrap();
        let error =
            cache::download(&signed, fixture::KEY, tmp.path(), &release, &budget()).unwrap_err();
        assert!(error.contains("摘要"));
        empty(tmp.path());
        let release = metadata::check(
            &|url: &str| fallback(url, 403, &fragment()),
            &budget(),
            "2.2.0",
        )
        .unwrap();
        let path = cache::download(&signed, fixture::KEY, tmp.path(), &release, &budget()).unwrap();
        assert!(cache::ready(fixture::KEY, tmp.path(), &release, &path));
    }

    #[test]
    fn cancelled_or_expired_request_does_no_io() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("unused");
        let cancelled = AtomicBool::new(true);
        let release = checked();
        let time = Budget {
            cancel: &cancelled,
            ..budget()
        };
        let error =
            cache::download(&|_: &str| panic!(), fixture::KEY, &root, &release, &time).unwrap_err();
        assert!(error.contains("取消"));
        let time = Budget {
            deadline: Instant::now() - Duration::from_secs(1),
            ..budget()
        };
        let error =
            cache::download(&|_: &str| panic!(), fixture::KEY, &root, &release, &time).unwrap_err();
        assert!(error.contains("超时"));
        assert!(!root.exists());
    }

    struct Partial {
        cancel: Arc<AtomicBool>,
        timeout: bool,
        started: bool,
    }

    impl Read for Partial {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if !self.started {
                self.started = true;
                buf[0] = b'a';
                return Ok(1);
            }
            if self.timeout {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            self.cancel.store(true, Ordering::Release);
            Ok(0)
        }
    }

    #[test]
    fn cancellation_or_timeout_during_a_partial_write_removes_both_files() {
        let tmp = tempfile::tempdir().unwrap();
        for timeout in [false, true] {
            let cancel = Arc::new(AtomicBool::new(false));
            let time = Budget {
                cancel: &cancel,
                ..budget()
            };
            let http = |url: &str| {
                if url == CDN {
                    Response {
                        body: Box::new(Partial {
                            cancel: cancel.clone(),
                            timeout,
                            started: false,
                        }),
                        length: None,
                        ..bytes([])
                    }
                } else {
                    signed(url)
                }
            };
            let error =
                cache::download(&http, fixture::KEY, tmp.path(), &checked(), &time).unwrap_err();
            assert!(error.contains(if timeout { "超时" } else { "取消" }));
            empty(tmp.path());
        }
    }

    #[test]
    fn concurrent_downloads_publish_one_complete_pair() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::thread::scope(|scope| {
            let a = scope.spawn(|| download(root));
            let b = scope.spawn(|| download(root));
            assert_eq!(a.join().unwrap(), b.join().unwrap());
        });
        assert_eq!(fs::read_dir(root.join("Updates")).unwrap().count(), 1);
        assert!(cache::ready(
            fixture::KEY,
            root,
            &checked(),
            &download(root)
        ));
    }
}
