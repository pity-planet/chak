//! One plain https request through the system, so its proxy, certificates and privacy settings apply.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_foundation::{
    NSData, NSError, NSHTTPURLResponse, NSMutableURLRequest, NSString, NSURLResponse, NSURLSession,
    NSURLSessionConfiguration, NSURL,
};
use ol_core::{AppError, AppResult, ErrorCode};
use std::sync::mpsc::channel;
use std::time::Duration;

const LARGEST: usize = 1 << 20;

fn long_limit(requested: usize) -> usize {
    requested.min(8 << 20)
}

#[test]
fn calendar_limit_is_bounded() {
    assert_eq!(long_limit(2 << 20), 2 << 20);
    assert_eq!(long_limit(usize::MAX), 8 << 20);
    assert_eq!(long_limit(1024), 1024);
}

pub fn fetch(url: &str) -> AppResult<Vec<u8>> {
    fetch_long(url, LARGEST)
}

pub fn fetch_long(url: &str, largest: usize) -> AppResult<Vec<u8>> {
    match send(url, None, Duration::from_secs(8), long_limit(largest))? {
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

fn send(url: &str, payload: Option<Payload>, wait: Duration, largest: usize) -> AppResult<(u16, Vec<u8>)> {
    if !url.starts_with("https://") {
        return Err(AppError::invalid("https://로 시작하는 주소만 사용할 수 있습니다."));
    }
    let url =
        NSURL::URLWithString(&NSString::from_str(url)).ok_or_else(|| AppError::invalid("주소가 올바르지 않습니다."))?;
    let request: Retained<NSMutableURLRequest> = NSMutableURLRequest::requestWithURL(&url);
    if let Some((headers, body)) = payload {
        request.setHTTPMethod(&NSString::from_str("POST"));
        for (k, v) in headers {
            request.setValue_forHTTPHeaderField(Some(&NSString::from_str(v)), &NSString::from_str(k));
        }
        request.setHTTPBody(Some(&NSData::with_bytes(body)));
    }
    // Keeps no cookies, no cache and no history.
    let how = NSURLSessionConfiguration::ephemeralSessionConfiguration();
    how.setTimeoutIntervalForRequest(wait.as_secs_f64());
    let session = NSURLSession::sessionWithConfiguration(&how);
    let (tx, rx) = channel();
    let done = RcBlock::new(move |data: *mut NSData, response: *mut NSURLResponse, _e: *mut NSError| {
        // SAFETY: both are valid for the duration of the block, or null.
        let (data, response) = unsafe { (data.as_ref(), response.as_ref()) };
        let status = response.and_then(|r| r.downcast_ref::<NSHTTPURLResponse>()).map(|r| r.statusCode());
        let status = status.and_then(|s| u16::try_from(s).ok());
        let answer = match data {
            Some(d) if d.length() > largest => Err(AppError::invalid("응답이 너무 큽니다.")),
            _ => status.zip(data.map(NSData::to_vec)).ok_or_else(offline),
        };
        let _ = tx.send(answer);
    });
    // SAFETY: the block only copies the answer and sends it on a channel.
    let task = unsafe { session.dataTaskWithRequest_completionHandler(&request, &done) };
    task.resume();
    let answer = rx.recv_timeout(wait + Duration::from_secs(2)).ok();
    if answer.is_none() {
        task.cancel();
    }
    session.finishTasksAndInvalidate();
    answer.unwrap_or_else(|| Err(offline()))
}
