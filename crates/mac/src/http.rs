use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use magic_island_update::{HttpReply, require_https};
use objc2::rc::Retained;
use objc2_foundation::{
    NSData, NSError, NSHTTPURLResponse, NSMutableURLRequest, NSString, NSURL, NSURLResponse,
    NSURLSession,
};

pub fn http_get(
    url: &str,
    headers: &[(&str, &str)],
    timeout: Duration,
) -> Result<HttpReply, String> {
    let request = request_to(url, headers, timeout)?;
    answer_to(&request, url, timeout)
}

pub fn http_post(
    url: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout: Duration,
) -> Result<HttpReply, String> {
    let request = request_to(url, headers, timeout)?;
    request.setHTTPMethod(&NSString::from_str("POST"));
    request.setHTTPBody(Some(&NSData::with_bytes(body)));
    request.setHTTPShouldHandleCookies(false);
    answer_to(&request, url, timeout)
}

fn request_to(
    url: &str,
    headers: &[(&str, &str)],
    timeout: Duration,
) -> Result<Retained<NSMutableURLRequest>, String> {
    require_https(url)?;
    let target = NSURL::URLWithString(&NSString::from_str(url))
        .ok_or_else(|| format!("not a URL: {url}"))?;
    let request = NSMutableURLRequest::requestWithURL(&target);
    request.setTimeoutInterval(timeout.as_secs_f64());
    for (field, value) in headers {
        request.setValue_forHTTPHeaderField(
            Some(&NSString::from_str(value)),
            &NSString::from_str(field),
        );
    }
    Ok(request)
}

fn answer_to(
    request: &NSMutableURLRequest,
    url: &str,
    timeout: Duration,
) -> Result<HttpReply, String> {
    let (sender, receiver) = mpsc::sync_channel(1);
    let completion = RcBlock::new(
        move |data: *mut NSData, response: *mut NSURLResponse, error: *mut NSError| {
            let _ = sender.send(reply(data, response, error));
        },
    );
    let task = unsafe {
        NSURLSession::sharedSession().dataTaskWithRequest_completionHandler(request, &completion)
    };
    task.resume();
    match receiver.recv_timeout(timeout) {
        Ok(outcome) => outcome,
        Err(_) => {
            task.cancel();
            Err(format!("no answer from {url} within {timeout:?}"))
        }
    }
}

fn reply(
    data: *mut NSData,
    response: *mut NSURLResponse,
    error: *mut NSError,
) -> Result<HttpReply, String> {
    if let Some(error) = unsafe { error.as_ref() } {
        return Err(error.localizedDescription().to_string());
    }
    let http = unsafe { response.as_ref() }
        .and_then(|response| response.downcast_ref::<NSHTTPURLResponse>())
        .ok_or("the answer is not an HTTP response")?;
    let status = http.statusCode();
    let status =
        u16::try_from(status).map_err(|_| format!("HTTP status {status} is out of range"))?;
    let body = unsafe { data.as_ref() }
        .ok_or("the answer has no body")?
        .to_vec();
    Ok(HttpReply { status, body })
}
