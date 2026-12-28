use super::{
    Budget, Candidate, INSTALLER, LATEST, LIMIT, REPO, Release, SIGNATURE_SIZE, asset_url,
    http::{Response, Transport},
};
use serde_json::Value;

pub(super) fn version(input: &str) -> Result<[u32; 3], String> {
    let error = "版本号无效，应为三段数字。";
    let mut parts = input.split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let part = parts.next().ok_or(error)?;
        *n = part.parse::<u32>().map_err(|_| error)?;
        if *n > i32::MAX as u32 || part != n.to_string() {
            return Err(error.into());
        }
    }
    if parts.next().is_some() {
        return Err(error.into());
    }
    Ok(result)
}

fn notes(text: &str) -> String {
    let text: String = text
        .chars()
        .take(4096)
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        .collect();
    let mut result = String::new();
    for word in text.split_inclusive(char::is_whitespace) {
        let token = word.trim_end();
        let has_scheme = token.match_indices(':').any(|(end, _)| {
            token[..end]
                .bytes()
                .rev()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
                .any(|b| b.is_ascii_alphabetic())
        });
        if token.contains("//") || token.contains(r"\\") || has_scheme {
            result.push_str("[链接已省略]");
            result.push_str(&word[token.len()..]);
        } else {
            result.push_str(word);
        }
    }
    result
        .trim()
        .replace('<', "＜")
        .replace('>', "＞")
        .chars()
        .take(4096)
        .collect()
}

fn published(raw: &str) -> String {
    let valid = raw.len() == 20
        && raw
            .bytes()
            .zip(b"0000-00-00T00:00:00Z")
            .all(|(b, &expected)| {
                if expected == b'0' {
                    b.is_ascii_digit()
                } else {
                    b == expected
                }
            });
    if valid { raw.to_owned() } else { String::new() }
}

fn release(
    current: [u32; 3],
    tag: &str,
    text: &str,
    date: &str,
    asset: Option<Candidate>,
) -> Result<Release, String> {
    let number = tag.strip_prefix('v').ok_or("正式版本标签应为 vX.Y.Z。")?;
    let available = version(number)? > current;
    let candidate = asset.filter(|a| available && a.version == number);
    Ok(Release {
        version: number.into(),
        notes: notes(text),
        published: published(date),
        available,
        can_install: candidate.is_some(),
        candidate,
    })
}

fn valid_digest(raw: &str) -> Option<String> {
    let hex = raw.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| hex.to_ascii_lowercase())
}

fn api_asset<'a>(items: &'a [Value], version: &str, name: &str) -> Option<&'a Value> {
    let mut matching = items.iter().filter(|item| item["name"] == name);
    let item = matching.next()?;
    if matching.next().is_some()
        || item["browser_download_url"] != asset_url(version, name)
        || item.get("state").is_some_and(|state| state != "uploaded")
    {
        return None;
    }
    Some(item)
}

fn api_candidate(data: &Value, number: &str) -> Option<Candidate> {
    let items = data["assets"].as_array()?;
    let exe = api_asset(items, number, INSTALLER)?;
    let sig = api_asset(items, number, &format!("{INSTALLER}.sig"))?;
    let size = exe["size"].as_u64()?;
    if !(1..=LIMIT).contains(&size) || sig["size"].as_u64()? != SIGNATURE_SIZE as u64 {
        return None;
    }
    let digest = match exe.get("digest") {
        None | Some(Value::Null) => None,
        Some(raw) => Some(valid_digest(raw.as_str()?)?),
    };
    Some(Candidate {
        version: number.into(),
        size: Some(size),
        digest,
    })
}

fn from_api(current: [u32; 3], json: &str) -> Result<Release, String> {
    let data: Value = serde_json::from_str(json).map_err(|_| "GitHub 的版本信息格式无效。")?;
    if data["draft"] == true || data["prerelease"] == true {
        return Ok(Release::default());
    }
    if data["draft"] != false || data["prerelease"] != false {
        return Err("GitHub 未提供有效的发布状态。".into());
    }
    let tag = data["tag_name"].as_str().ok_or("GitHub 未提供版本标签。")?;
    let candidate = tag.strip_prefix('v').and_then(|v| api_candidate(&data, v));
    release(
        current,
        tag,
        data["body"].as_str().unwrap_or_default(),
        data["published_at"].as_str().unwrap_or_default(),
        candidate,
    )
}

// GitHub's public fragment contains relative links and rounded display sizes.
// Match both links literally. Never treat a human-readable size or a URL as trusted input.
fn web_candidate(html: &str, number: &str) -> Option<Candidate> {
    let path = format!("/paopaoluo/TongCaiAssistant/releases/download/v{number}/{INSTALLER}");
    let exe = format!(r#"href="{path}""#);
    let sig = format!(r#"href="{path}.sig""#);
    if html.matches(&exe).count() != 1 || html.matches(&sig).count() != 1 {
        return None;
    }
    let section = html.split_once(&exe)?.1.split("</li>").next()?;
    let digest = match section.split_once(">sha256:") {
        Some((_, value)) => Some(valid_digest(&format!(
            "sha256:{}",
            value.split('<').next()?
        ))?),
        None => None,
    };
    Some(Candidate {
        version: number.into(),
        size: None,
        digest,
    })
}

fn web_notes(html: &str) -> (String, String) {
    let date = html
        .split_once("<relative-time")
        .and_then(|(_, tail)| tail.split_once("datetime=\""))
        .and_then(|(_, tail)| tail.split('"').next())
        .unwrap_or_default();
    let body = html
        .split_once("data-test-selector=\"body-content\"")
        .and_then(|(_, rest)| rest.split_once('>'))
        .and_then(|(_, rest)| rest.split_once("</div>"))
        .map(|(s, _)| s)
        .unwrap_or_default();
    let mut text = String::new();
    let mut in_tag = false;
    for ch in body.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(ch),
            _ => (),
        }
        if text.len() > 16_384 {
            break;
        }
    }
    (
        text.replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&amp;", "&"),
        date.into(),
    )
}

fn fallback(http: &impl Transport, budget: &Budget, current: [u32; 3]) -> Result<Release, String> {
    let Response {
        status, location, ..
    } = budget.get(http, &format!("{REPO}/latest"))?;
    if !matches!(status, 301 | 302 | 303 | 307 | 308) {
        return Err(format!("GitHub 未能返回最新正式版，HTTP {status}。"));
    }
    let tag = location
        .as_deref()
        .and_then(|s| s.strip_prefix(&format!("{REPO}/tag/")))
        .ok_or("已拒绝非本仓库的发布页重定向。")?;
    let number = tag.strip_prefix('v').ok_or("正式版本标签应为 vX.Y.Z。")?;
    version(number)?;
    let candidate = budget
        .get(http, &format!("{REPO}/expanded_assets/{tag}"))
        .and_then(|response| budget.metadata(response))
        .ok()
        .and_then(|html| web_candidate(&html, number));
    // Descriptive text is optional. It cannot enable a download or supply an address.
    let (mut body, date) = budget
        .get(http, &format!("{REPO}/tag/{tag}"))
        .and_then(|page| budget.metadata(page))
        .map(|s| web_notes(&s))
        .unwrap_or_default();
    budget.remaining()?;
    if candidate.is_none() {
        body.insert_str(0, "未能核实此版本的轻量安装包及签名，暂不可下载。\n");
    }
    release(current, tag, &body, &date, candidate)
}

pub(super) fn check(
    http: &impl Transport,
    budget: &Budget,
    current: &str,
) -> Result<Release, String> {
    let current = version(current)?;
    match budget.get(http, LATEST) {
        Ok(response) if !matches!(response.status, 403 | 429 | 500..=599) => {
            from_api(current, &budget.metadata(response)?)
        }
        // Use the same repository's official latest release page, never another API token or host.
        _ => fallback(http, budget, current),
    }
}
