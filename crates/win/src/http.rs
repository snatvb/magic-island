use std::ffi::c_void;
use std::iter::once;
use std::time::Duration;

use magic_island_update::{HttpReply, require_https};
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
    WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpAddRequestHeaders,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::core::{PCWSTR, w};

const HTTPS_PORT: u16 = 443;

pub fn http_get(
    url: &str,
    headers: &[(&str, &str)],
    timeout: Duration,
) -> Result<HttpReply, String> {
    exchange(w!("GET"), url, headers, None, timeout)
}

pub fn http_post(
    url: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout: Duration,
) -> Result<HttpReply, String> {
    exchange(w!("POST"), url, headers, Some(body), timeout)
}

fn exchange(
    method: PCWSTR,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout: Duration,
) -> Result<HttpReply, String> {
    require_https(url)?;
    let (host, path) = split_https_url(url)?;
    let session = Handle::open(
        unsafe {
            WinHttpOpen(
                w!("magic-island"),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        },
        "WinHttpOpen",
    )?;
    let timeout_ms = i32::try_from(timeout.as_millis())
        .map_err(|_| format!("timeout is too long: {timeout:?}"))?;
    unsafe { WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms) }
        .map_err(|error| format!("WinHttpSetTimeouts: {error}"))?;
    let host = wide(host);
    let connection = Handle::open(
        unsafe { WinHttpConnect(session.0, PCWSTR(host.as_ptr()), HTTPS_PORT, 0) },
        "WinHttpConnect",
    )?;
    let path = wide(path);
    let request = Handle::open(
        unsafe {
            WinHttpOpenRequest(
                connection.0,
                method,
                PCWSTR(path.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        },
        "WinHttpOpenRequest",
    )?;
    for (name, value) in headers {
        let line: Vec<u16> = format!("{name}: {value}").encode_utf16().collect();
        unsafe {
            WinHttpAddRequestHeaders(
                request.0,
                &line,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            )
        }
        .map_err(|error| format!("WinHttpAddRequestHeaders: {error}"))?;
    }
    if body.is_some() {
        refuse_redirects(&request)?;
    }
    let body = body.unwrap_or_default();
    let length = u32::try_from(body.len()).map_err(|_| "the request body is too long")?;
    let bytes = (length > 0).then(|| body.as_ptr().cast::<c_void>());
    unsafe { WinHttpSendRequest(request.0, None, bytes, length, length, 0) }
        .map_err(|error| format!("WinHttpSendRequest: {error}"))?;
    unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) }
        .map_err(|error| format!("WinHttpReceiveResponse: {error}"))?;
    let status = status_code(&request)?;
    let body = read_body(&request)?;
    Ok(HttpReply { status, body })
}

// WinHTTP repeats added headers, the Authorization one too, on the host it is redirected to.
fn refuse_redirects(request: &Handle) -> Result<(), String> {
    unsafe {
        WinHttpSetOption(
            Some(request.0.cast_const()),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes()),
        )
    }
    .map_err(|error| format!("WinHttpSetOption: {error}"))
}

fn split_https_url(url: &str) -> Result<(&str, &str), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("only https is allowed: {url}"))?;
    Ok(match rest.find('/') {
        Some(slash) => rest.split_at(slash),
        None => (rest, "/"),
    })
}

fn status_code(request: &Handle) -> Result<u16, String> {
    let mut code: u32 = 0;
    let mut size = u32::try_from(std::mem::size_of::<u32>()).unwrap_or_default();
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(std::ptr::from_mut(&mut code).cast::<c_void>()),
            &mut size,
            std::ptr::null_mut(),
        )
    }
    .map_err(|error| format!("WinHttpQueryHeaders: {error}"))?;
    u16::try_from(code).map_err(|_| format!("HTTP status {code} is out of range"))
}

fn read_body(request: &Handle) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    loop {
        let mut available: u32 = 0;
        unsafe { WinHttpQueryDataAvailable(request.0, &mut available) }
            .map_err(|error| format!("WinHttpQueryDataAvailable: {error}"))?;
        if available == 0 {
            return Ok(body);
        }
        let start = body.len();
        body.resize(start + available as usize, 0);
        let mut read: u32 = 0;
        unsafe {
            WinHttpReadData(
                request.0,
                body[start..].as_mut_ptr().cast::<c_void>(),
                available,
                &mut read,
            )
        }
        .map_err(|error| format!("WinHttpReadData: {error}"))?;
        body.truncate(start + read as usize);
    }
}

struct Handle(*mut c_void);

impl Handle {
    fn open(raw: *mut c_void, call: &str) -> Result<Handle, String> {
        if raw.is_null() {
            return Err(format!("{call}: {}", std::io::Error::last_os_error()));
        }
        Ok(Handle(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(once(0)).collect()
}
