//! Collect the licenses of the selected native Cargo target, retaining upstream notices.
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};
fn cargo(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO"))
        .args(args)
        .output()
        .expect("cargo");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}
fn documents(dir: &Path) -> Vec<PathBuf> {
    let mut files = vec![];
    for item in fs::read_dir(dir).unwrap().flatten() {
        let name = item.file_name().to_string_lossy().to_lowercase();
        let p = item.path();
        if !p.is_file() {
            continue;
        }
        if ["licen", "unlicense", "copying", "notice", "copyright"]
            .iter()
            .any(|n| name.starts_with(n))
        {
            files.push(p)
        }
    }
    files.sort();
    files
}
fn main() {
    let list = cargo(&[
        "tree",
        "--locked",
        "--offline",
        "-p",
        "tongcai-assistant",
        "--prefix",
        "none",
        "--target",
        "x86_64-pc-windows-gnu",
        "--edges",
        "normal,build",
    ]);
    let names: BTreeSet<String> = list
        .lines()
        .map(|l| l.split_whitespace().take(2).collect::<Vec<_>>().join(" "))
        .collect();
    let meta: Value = serde_json::from_str(&cargo(&[
        "metadata",
        "--locked",
        "--offline",
        "--filter-platform",
        "x86_64-pc-windows-gnu",
        "--format-version",
        "1",
    ]))
    .unwrap();
    let mut notice = BTreeMap::<String, BTreeSet<String>>::new();
    let mut index = BTreeMap::new();
    let mut extras = Vec::new();
    let mut apache = None;
    let mut boost = None;
    for p in meta["packages"].as_array().unwrap() {
        if p["source"].is_null() {
            continue;
        }
        let name = p["name"].as_str().unwrap();
        let version = p["version"].as_str().unwrap();
        let id = format!("{name} v{version}");
        if !names.contains(&id) {
            continue;
        }
        let dir = Path::new(p["manifest_path"].as_str().unwrap())
            .parent()
            .unwrap();
        let license = p["license"].as_str().expect("license");
        let authors = p["authors"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .map(|s| s.split('<').next().unwrap_or(s).trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        index.insert(
            id.clone(),
            format!("{id} | {license} | {authors}\nhttps://crates.io/crates/{name}/{version}\n"),
        );
        let mut files = documents(dir);
        if files.is_empty() {
            extras.push((id.clone(), license));
        }
        if name == "epaint_default_fonts" {
            for n in [
                "emoji-icon-font-mit-license.txt",
                "Hack-Regular.txt",
                "OFL.txt",
                "UFL.txt",
            ] {
                files.push(dir.join("fonts").join(n))
            }
        }
        for f in files {
            let text = fs::read_to_string(&f)
                .expect("license text")
                .replace("\r\n", "\n")
                .trim()
                .to_owned();
            if text.contains("Apache License")
                && text.contains("TERMS AND CONDITIONS")
                && text.len() > 9000
                && text.len() < 12000
                && apache.is_none()
            {
                apache = Some(text.clone())
            }
            if license == "BSL-1.0" && text.contains("Boost Software License") {
                boost = Some(text.clone())
            }
            if !text.is_empty() {
                notice.entry(text).or_default().insert(id.clone());
            }
        }
    }
    for (id, spec) in extras {
        let text = if spec.contains("Apache-2.0") {
            apache.as_ref().unwrap()
        } else if spec == "BSL-1.0" {
            boost.as_ref().unwrap()
        } else if spec == "CC0-1.0" {
            notice
                .keys()
                .find(|s| s.contains("CC0 1.0 Universal"))
                .expect("CC0 license")
        } else {
            panic!("No license for {id}")
        };
        let text = text.to_owned();
        notice.entry(text).or_default().insert(id);
    }
    let mut output="TongCai Assistant — third-party notices\n\nThe following components and build-time tools are separately licensed by their authors.\nOriginal license and notice texts shared by packages are listed once per identical text.\n\n".to_owned();
    for s in index.values() {
        output.push_str(s)
    }
    for (text, components) in &notice {
        output.push_str("\n\n==========================================\n");
        output.push_str(&components.iter().cloned().collect::<Vec<_>>().join(", "));
        output.push('\n');
        output.push('\n');
        output.push_str(text);
    }
    output.push('\n');
    output = output
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write("THIRD-PARTY-NOTICES.txt", output).unwrap();
    println!(
        "{} packages, {} unique notice texts",
        index.len(),
        notice.len()
    );
}
