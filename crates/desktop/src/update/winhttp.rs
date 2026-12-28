use super::{Native, Response, Transport, endpoint};
use std::{
    ffi::c_void,
    io::{self, Read},
    ptr::{null, null_mut},
    time::Duration,
};
use windows_sys::{Win32::Networking::WinHttp::*, core::w};

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: each handle comes from a successful WinHTTP call and has a single owner.
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn network_error() -> String {
    if io::Error::last_os_error().raw_os_error() == Some(ERROR_WINHTTP_TIMEOUT as i32) {
        "连接更新服务 超时，请稍后重试。".into()
    } else {
        "无法连接更新服务，请检查网络或系统代理设置。".into()
    }
}

fn handle(raw: *mut c_void) -> Result<Handle, String> {
    if raw.is_null() {
        Err(network_error())
    } else {
        Ok(Handle(raw))
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

// Drop the request before its parent connection, followed by the session.
struct Body {
    request: Handle,
    _connection: Handle,
    _session: Handle,
}

impl Body {
    fn header(&self, id: u32) -> Result<Option<String>, String> {
        let mut buf = vec![0u16; 16_385];
        let mut bytes = size_of_val(&buf[..]) as u32;
        // SAFETY: the byte capacity is passed in and WinHTTP reports the returned size
        // excluding the terminator. Never allocate based on a remote header.
        let ok = unsafe {
            WinHttpQueryHeaders(
                self.request.0,
                id,
                null(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
                null_mut(),
            )
        };
        if ok == 0 {
            if io::Error::last_os_error().raw_os_error()
                == Some(ERROR_WINHTTP_HEADER_NOT_FOUND as i32)
            {
                return Ok(None);
            }
            return Err("更新服务响应头过长或格式无效。".into());
        }
        String::from_utf16(&buf[..bytes as usize / 2])
            .map(Some)
            .map_err(|_| "更新服务响应头编码无效。".into())
    }
}

impl Read for Body {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut n = 0;
        let capacity = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: this is a synchronous request. WinHTTP cannot retain the slice after returning.
        if unsafe { WinHttpReadData(self.request.0, buf.as_mut_ptr().cast(), capacity, &mut n) }
            == 0
        {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_WINHTTP_TIMEOUT as i32) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            return Err(error);
        }
        Ok(n as usize)
    }
}

impl Transport for Native {
    fn get(&self, url: &str, timeout: Duration) -> Result<Response, String> {
        let (host, path) = endpoint(url)?;
        fetch(host, path, timeout)
    }
}
pub(super) fn fetch(host: &str, path: &str, timeout: Duration) -> Result<Response, String> {
    let host = wide(host);
    let path = wide(path);
    let ms = timeout.as_millis().clamp(1, 8000) as i32;
    // SAFETY: all strings are NUL terminated and live for these synchronous calls.
    // Use the system's proxy and certificate checks. No cookies, auth or automatic redirects.
    let body = unsafe {
        let session = handle(WinHttpOpen(
            w!("TongCaiAssistant/3.0"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, ms, ms, ms, ms) == 0 {
            return Err(network_error());
        }
        let connection = handle(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
        let request = handle(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE_QUERY,
        ))?;
        let disabled =
            WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION;
        if WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            std::ptr::from_ref(&disabled).cast(),
            size_of_val(&disabled) as u32,
        ) == 0
            || WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, null_mut()) == 0
        {
            return Err(network_error());
        }
        Body {
            request,
            _connection: connection,
            _session: session,
        }
    };
    let status = body
        .header(WINHTTP_QUERY_STATUS_CODE)?
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("更新服务未返回有效状态码。")?;
    let length = body
        .header(WINHTTP_QUERY_CONTENT_LENGTH)?
        .map(|s| s.parse::<u64>())
        .transpose()
        .map_err(|_| "更新服务响应长度无效。")?;
    let location = body.header(WINHTTP_QUERY_LOCATION)?;
    Ok(Response {
        status,
        location,
        length,
        body: Box::new(body),
    })
}
