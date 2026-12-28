use super::{Result, Value};
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const INVALID: &str = "工作台响应格式异常。";
const IO_ERROR: &str = "与本机工作台的连接中断，请重新打开。";
const LIMIT: usize = 2 * 1024 * 1024;
pub(crate) const CANCELLED: &str = "操作已取消。";

fn check(cancel: &AtomicBool, deadline: Instant) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    if Instant::now() >= deadline {
        return Err("工作台响应超时，请稍后再试。".into());
    }
    Ok(())
}

fn transient(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
    )
}

pub(crate) fn post(
    mut stream: TcpStream,
    port: u16,
    ui: &[u8; 64],
    body: &[u8],
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<Value> {
    let deadline = Instant::now() + timeout;
    let mut request=format!("POST /api HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\nAuthorization: Bearer ",body.len()).into_bytes();
    request.extend_from_slice(ui);
    request.extend_from_slice(b"\r\n\r\n");
    request.extend_from_slice(body);
    let mut remaining = &request[..];
    while !remaining.is_empty() {
        check(cancel, deadline)?;
        match stream.write(remaining) {
            Ok(0) => return Err(IO_ERROR.into()),
            Ok(n) => remaining = &remaining[n..],
            Err(e) if transient(&e) => {}
            Err(_) => return Err(IO_ERROR.into()),
        }
    }
    request.fill(0);
    // Connection: close makes EOF the response boundary, including for chunked JSON.
    let mut response = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        check(cancel, deadline)?;
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) if response.len() + n <= LIMIT => response.extend_from_slice(&buf[..n]),
            Ok(_) => return Err("工作台响应过大，请缩小查询范围。".into()),
            Err(e) if transient(&e) => {}
            Err(_) => return Err(IO_ERROR.into()),
        }
    }
    check(cancel, deadline)?;
    let reply = decode(&response)?;
    if contains_secret(&reply, std::str::from_utf8(ui).map_err(|_| INVALID)?) {
        return Err("已拦截含会话授权的工作台响应。".into());
    }
    Ok(reply)
}

fn contains_secret(data: &Value, secret: &str) -> bool {
    match data {
        Value::String(s) => s.contains(secret),
        Value::Array(items) => items.iter().any(|v| contains_secret(v, secret)),
        Value::Object(obj) => obj
            .iter()
            .any(|(k, v)| k.contains(secret) || contains_secret(v, secret)),
        _ => false,
    }
}

fn chunks(mut raw: &[u8]) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    loop {
        let end = raw.windows(2).position(|p| p == b"\r\n").ok_or(INVALID)?;
        let size = &raw[..end];
        if size.is_empty() || size.len() > 8 || !size.iter().all(u8::is_ascii_hexdigit) {
            return Err(INVALID.into());
        }
        let n = usize::from_str_radix(std::str::from_utf8(size).map_err(|_| INVALID)?, 16)
            .map_err(|_| INVALID)?;
        raw = &raw[end + 2..];
        let (data, rest) = raw.split_at_checked(n).ok_or(INVALID)?;
        raw = rest.strip_prefix(b"\r\n").ok_or(INVALID)?;
        if n == 0 {
            return if raw.is_empty() {
                Ok(bytes)
            } else {
                Err(INVALID.into())
            };
        }
        bytes.extend_from_slice(data);
    }
}

fn decode(raw: &[u8]) -> Result<Value> {
    let end = raw
        .windows(4)
        .take(16384)
        .position(|v| v == b"\r\n\r\n")
        .ok_or(INVALID)?;
    let mut headers = std::str::from_utf8(&raw[..end])
        .map_err(|_| INVALID)?
        .split("\r\n");
    let mut start = headers.next().ok_or(INVALID)?.split_ascii_whitespace();
    if !matches!(start.next(), Some("HTTP/1.1" | "HTTP/1.0")) {
        return Err(INVALID.into());
    }
    let status = start
        .next()
        .ok_or(INVALID)?
        .parse::<u16>()
        .map_err(|_| INVALID)?;
    if (300..400).contains(&status) {
        return Err("工作台不允许重定向。".into());
    }
    let mut json = false;
    let mut chunked = false;
    let mut size = None;
    for line in headers {
        let (key, value) = line.split_once(':').ok_or(INVALID)?;
        let value = value.trim();
        match key.to_ascii_lowercase().as_str() {
            "content-type"
                if !json
                    && value
                        .split(';')
                        .next()
                        .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/json")) =>
            {
                json = true
            }
            "content-length" if size.is_none() => {
                size = Some(value.parse::<usize>().map_err(|_| INVALID)?)
            }
            "transfer-encoding" if !chunked && value.eq_ignore_ascii_case("chunked") => {
                chunked = true
            }
            "content-length" | "content-type" | "transfer-encoding" | "location"
            | "content-encoding" => return Err(INVALID.into()),
            _ => {}
        }
    }
    let body = &raw[end + 4..];
    if !json || size.is_some_and(|n| n != body.len() || chunked) {
        return Err(INVALID.into());
    }
    let plain;
    let data = if chunked {
        plain = chunks(body)?;
        &plain[..]
    } else {
        body
    };
    let value: Value = serde_json::from_slice(data).map_err(|_| INVALID)?;
    if status != 200 {
        // Never forward a raw header, server error message, adapter output or authorization.
        return Err(match value["code"].as_str() {
            Some("STALE") => "数据已变化，请刷新选区后重试。",
            Some("BUSY") => "工作台正在处理其他请求，请稍后再试。",
            Some("OFFLINE" | "HOST_OFFLINE" | "PROCESS_EXIT") => {
                "工作台或所选入口已离线，请重新连接。"
            }
            Some("UNKNOWN_MODEL" | "UNKNOWN_ROUTE" | "NOT_MAGPIE") => {
                "所选模型或软件入口已失效，请重新检测。"
            }
            Some("FORBIDDEN") => "当前会话无法执行此操作，请重新打开工作台。",
            Some("CANCELLED") => CANCELLED,
            Some("TOO_LARGE") => "请求或结果过大，请缩小范围。",
            Some("TIMEOUT" | "ADAPTER_TIMEOUT") => "工作台操作超时，请稍后再试。",
            Some("BAD_ARGUMENTS") => "操作参数无效，请检查输入。",
            _ => "工作台未完成此次请求，请检查软件入口和当前选区。",
        }
        .into());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, TcpListener};

    #[test]
    fn chunked_and_fixed_json_match_and_truncated_responses_fail() {
        let prefix = "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\n";
        let chunked = format!("{prefix}Transfer-Encoding: chunked\r\n\r\n2\r\n{{}}\r\n0\r\n\r\n");
        let fixed = format!("{prefix}Content-Length: 2\r\n\r\n{{}}");
        assert_eq!(decode(chunked.as_bytes()).unwrap(), serde_json::json!({}));
        assert_eq!(decode(fixed.as_bytes()).unwrap(), serde_json::json!({}));
        for invalid in [
            fixed.replace("Length: 2", "Length: 3"),
            fixed.replace("Length: 2", "Length: 2\r\nContent-Length: 2"),
            chunked.replace("2\r\n", "3\r\n"),
            chunked.replace("chunked", "chunked\r\nContent-Length: 12"),
            chunked.trim_end().to_owned(),
            fixed.replace("application/json", "text/html"),
        ] {
            assert!(decode(invalid.as_bytes()).is_err());
        }
    }

    #[test]
    fn redirects_and_provider_errors_never_return_untrusted_text() {
        let redirect = b"HTTP/1.1 302 Found\r\nLocation: http://invalid.invalid/\r\n\r\n";
        let error = decode(redirect).unwrap_err();
        assert!(error.contains("重定向") && !error.contains("invalid"));
        let body = "HTTP/1.1 400 Error\r\nContent-Type: application/json\r\n\r\n{\"code\":\"STALE\",\"message\":\"private error\"}";
        let error = decode(body.as_bytes()).unwrap_err();
        assert!(error.contains("变化") && !error.contains("private"));
        assert!(contains_secret(
            &serde_json::json!({"x":[{"y":"prefix hidden suffix"}]}),
            "hidden"
        ));
        assert!(contains_secret(&serde_json::json!({"hidden":1}), "hidden"));
    }

    #[test]
    fn blocked_read_can_time_out_or_be_cancelled_mid_request() {
        for cancel_in_flight in [true, false] {
            let stopped = AtomicBool::new(false);
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let endpoint = listener.local_addr().unwrap();
            let client = TcpStream::connect(endpoint).unwrap();
            client
                .set_read_timeout(Some(Duration::from_millis(40)))
                .unwrap();
            let (mut server, _) = listener.accept().unwrap();
            server
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            std::thread::scope(|s| {
                let flag = &stopped;
                let worker = s.spawn(move || {
                    let mut buf = [0u8; 1024];
                    let n = server.read(&mut buf).unwrap();
                    assert!(n > 0);
                    if cancel_in_flight {
                        flag.store(true, Ordering::Release);
                    }
                    // Wait for the request socket to close, without ever recording its headers.
                    loop {
                        match server.read(&mut buf) {
                            Ok(0) => break,
                            Ok(_) => {}
                            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => break,
                            Err(_) => panic!("请求未按时断开"),
                        }
                    }
                });
                let timeout = if cancel_in_flight {
                    Duration::from_secs(4)
                } else {
                    Duration::from_millis(130)
                };
                let err = post(
                    client,
                    endpoint.port(),
                    &[b'a'; 64],
                    b"{}",
                    &stopped,
                    timeout,
                )
                .unwrap_err();
                assert!(err.contains(if cancel_in_flight { "取消" } else { "超时" }));
                worker.join().unwrap();
            });
        }
    }
}
