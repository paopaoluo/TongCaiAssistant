use std::{
    io::{Read, Write},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub(super) struct Response {
    pub status: u16,
    pub location: Option<String>,
    pub length: Option<u64>,
    pub body: Box<dyn Read>,
}

pub(super) trait Transport {
    fn get(&self, url: &str, timeout: Duration) -> Result<Response, String>;
}

pub(super) struct Native;

#[cfg(windows)]
#[path = "winhttp.rs"]
mod winhttp;

#[cfg(not(windows))]
impl Transport for Native {
    fn get(&self, _: &str, _: Duration) -> Result<Response, String> {
        Err("在线更新需要 Windows。".into())
    }
}

const CDN: [&str; 3] = [
    "release-assets.githubusercontent.com",
    "objects.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

// Only literal ASCII hosts with standard HTTPS and an absolute path. Never parse a
// server-provided authority a second time in the OS URL loader.
fn endpoint(url: &str) -> Result<(&str, &str), String> {
    let bad = "已拒绝不可信的 GitHub 下载地址。";
    let rest = url.strip_prefix("https://").ok_or(bad)?;
    let (host, _) = rest.split_once('/').ok_or(bad)?;
    if !matches!(host, "api.github.com" | "github.com") && !CDN.contains(&host) {
        return Err(bad.into());
    }
    let path = &rest[host.len()..];
    if path.len() > 16384
        || path.starts_with("//")
        || path
            .bytes()
            .any(|b| !b.is_ascii_graphic() || matches!(b, b'\\' | b'#'))
    {
        return Err(bad.into());
    }
    Ok((host, path))
}

pub(super) struct Budget<'a> {
    pub cancel: &'a AtomicBool,
    pub deadline: Instant,
}

impl Budget<'_> {
    pub fn remaining(&self) -> Result<Duration, String> {
        if self.cancel.load(Ordering::Acquire) {
            return Err("更新已取消。".into());
        }
        self.deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(|| "更新请求超时，请稍后重试。".into())
    }

    pub fn get(&self, http: &impl Transport, url: &str) -> Result<Response, String> {
        endpoint(url)?;
        let response = http.get(url, self.remaining()?);
        self.remaining()?;
        response
    }

    pub fn metadata(&self, response: Response) -> Result<String, String> {
        let mut bytes = Vec::new();
        self.copy(response, &mut bytes, 1024 * 1024, None)?;
        String::from_utf8(bytes).map_err(|_| "GitHub 的发布信息编码无效。".into())
    }

    pub fn asset(&self, http: &impl Transport, mut url: String) -> Result<Response, String> {
        for redirects in 0..=3 {
            let response = self.get(http, &url)?;
            if !matches!(response.status, 301 | 302 | 303 | 307 | 308) {
                return Ok(response);
            }
            let next = response.location.ok_or("下载重定向缺少目标地址。")?;
            if redirects == 3 || !CDN.contains(&endpoint(&next)?.0) {
                return Err("已拒绝不可信或过多的更新下载重定向。".into());
            }
            url = next;
        }
        unreachable!()
    }

    pub fn copy(
        &self,
        mut response: Response,
        out: &mut impl Write,
        limit: u64,
        expected: Option<u64>,
    ) -> Result<(), String> {
        if response.status != 200 {
            return Err(format!(
                "无法获取发布信息或附件，HTTP {}。",
                response.status
            ));
        }
        let bound = expected.unwrap_or(limit).min(limit);
        if response
            .length
            .is_some_and(|n| n == 0 || n > bound || expected.is_some_and(|e| e != n))
        {
            return Err("下载大小超限或与发布信息不符。".into());
        }
        let mut buf = vec![0; 64 * 1024];
        let mut count = 0;
        loop {
            self.remaining()?;
            let result = response.body.read(&mut buf);
            self.remaining()?;
            let n = result.map_err(|e| match e.kind() {
                std::io::ErrorKind::TimedOut => "下载数据超时，请重试。",
                _ => "读取更新数据失败，请检查所选来源。",
            })?;
            if n == 0 {
                break;
            }
            count += n as u64;
            if count > bound || response.length.is_some_and(|n| count > n) {
                return Err("下载内容超过大小限制。".into());
            }
            out.write_all(&buf[..n])
                .map_err(|_| "写入更新文件失败，请检查磁盘空间和缓存目录权限。")?;
        }
        if count == 0 || expected.or(response.length).is_some_and(|n| n != count) {
            return Err("下载内容为空或不完整。".into());
        }
        Ok(())
    }
}

pub(super) fn private_feed(host: &str, path: &str, timeout: Duration) -> Result<Response, String> {
    #[cfg(windows)]
    {
        winhttp::fetch(host, path, timeout)
    }
    #[cfg(not(windows))]
    {
        let _ = (host, path, timeout);
        Err("在线检查需要 Windows".into())
    }
}
