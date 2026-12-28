//! One plain https request through the system, so its proxy and certificates apply. Keeps no cookies and no cache.

use ol_core::{AppError, AppResult, ErrorCode};
use std::ffi::c_void;
use std::time::Duration;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

const LARGEST: usize = 1 << 20;

pub fn fetch(url: &str) -> AppResult<Vec<u8>> {
    fetch_within(url, LARGEST, Duration::from_secs(8))
}
pub fn fetch_long(url: &str, largest: usize) -> AppResult<Vec<u8>> {
    fetch_within(url, largest, Duration::from_secs(20))
}
fn fetch_within(url: &str, largest: usize, wait: Duration) -> AppResult<Vec<u8>> {
    match send(url, None, wait, largest)? {
        (200, body) => Ok(body),
        _ => Err(offline()),
    }
}
/// Headers and body.
type Payload<'a> = (&'a [(&'a str, &'a str)], &'a [u8]);
pub fn post(url: &str, headers: &[(&str, &str)], body: &[u8], wait: Duration) -> AppResult<(u16, Vec<u8>)> {
    send(url, Some((headers, body)), wait, LARGEST)
}

fn offline() -> AppError {
    AppError::new(ErrorCode::Timeout, "인터넷에 연결하지 못했습니다. 연결을 확인하세요.")
}
struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle of ours, closed once.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}
fn open(h: *mut c_void) -> AppResult<Handle> {
    if h.is_null() {
        Err(offline())
    } else {
        Ok(Handle(h))
    }
}

/// Host, port and the rest of an https address.
fn parts(url: &str) -> Option<(&str, u16, &str)> {
    let rest = url.strip_prefix("https://")?;
    let at = rest.find(['/', '?']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(at);
    let (host, port) = match host.rsplit_once(':') {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (host, 443),
    };
    let fine = |c: char| c.is_ascii_graphic() && !matches!(c, '@' | '\\');
    (!host.is_empty() && host.chars().all(fine) && path.is_ascii()).then_some((host, port, path))
}

fn send(url: &str, payload: Option<Payload>, wait: Duration, largest: usize) -> AppResult<(u16, Vec<u8>)> {
    if !url.starts_with("https://") {
        return Err(AppError::invalid("https://로 시작하는 주소만 사용할 수 있습니다."));
    }
    let (host, port, path) = parts(url).ok_or_else(|| AppError::invalid("주소가 올바르지 않습니다."))?;
    let path = if path.starts_with('/') { path.to_owned() } else { format!("/{path}") };
    let mut lines = String::new();
    for (k, v) in payload.map(|p| p.0).unwrap_or_default() {
        if [k, v].iter().any(|t| t.contains(['\r', '\n'])) {
            return Err(AppError::invalid("요청이 올바르지 않습니다."));
        }
        lines += &format!("{k}: {v}\r\n");
    }
    let lines: Vec<u16> = lines.encode_utf16().collect();
    let body = payload.map(|p| p.1).unwrap_or_default();
    let size = u32::try_from(body.len()).map_err(|_| AppError::invalid("보낼 내용이 너무 깁니다."))?;
    let ms = i32::try_from(wait.as_millis()).unwrap_or(i32::MAX);
    let until = std::time::Instant::now() + wait + Duration::from_secs(2);
    // SAFETY: every text and buffer outlives the call it is given to, and all handles are closed in reverse order.
    unsafe {
        let session =
            open(WinHttpOpen(w!("Chak"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, ms, ms, ms, ms).map_err(|_| offline())?;
        let server = open(WinHttpConnect(session.0, &HSTRING::from(host), port, 0))?;
        let verb = if payload.is_some() { w!("POST") } else { w!("GET") };
        let request = open(WinHttpOpenRequest(
            server.0,
            verb,
            &HSTRING::from(path.as_str()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let none = WINHTTP_DISABLE_COOKIES.to_ne_bytes();
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&none)).map_err(|_| offline())?;
        let sent = (size > 0).then_some(body.as_ptr().cast::<c_void>());
        WinHttpSendRequest(request.0, (!lines.is_empty()).then_some(&lines[..]), sent, size, size, 0)
            .and_then(|()| WinHttpReceiveResponse(request.0, std::ptr::null_mut()))
            .map_err(|_| offline())?;
        let (mut status, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut n,
            std::ptr::null_mut(),
        )
        .map_err(|_| offline())?;
        let mut answer = Vec::new();
        loop {
            let mut piece = [0u8; 16 * 1024];
            let mut got = 0;
            WinHttpReadData(request.0, piece.as_mut_ptr().cast(), piece.len() as u32, &mut got)
                .map_err(|_| offline())?;
            if got == 0 {
                return Ok((u16::try_from(status).map_err(|_| offline())?, answer));
            }
            answer.extend_from_slice(&piece[..got as usize]);
            if answer.len() > largest || std::time::Instant::now() > until {
                return Err(offline());
            }
        }
    }
}

#[test]
fn addresses_are_taken_apart() {
    assert_eq!(parts("https://api.example.com/v1?q=1"), Some(("api.example.com", 443, "/v1?q=1")));
    assert_eq!(parts("https://localhost:8443"), Some(("localhost", 8443, "")));
    for bad in ["http://a.b/", "https:///x", "https://a@b/", "https://a:b/", "ftp://a"] {
        assert_eq!(parts(bad), None, "{bad}");
    }
}
