//! Translate one engine request into one launcher decision. Redirects and
//! cross-origin checks stay with the engine. There is no shared cookie jar.
use crate::{ScriptRequest, ScriptResponse};
use libwebwire::{broker::{Request, Response}, LONGEST};

pub fn exchange(
    request: &ScriptRequest,
    send: impl FnOnce(Request) -> Option<Response>,
) -> Option<ScriptResponse> {
    // Four length words, then two per header. Bound the copy before framing.
    let mut left = LONGEST.checked_sub(16 + request.method.len() + request.url.len())?
        .checked_sub(request.body.len())?;
    let mut headers = alloc::vec::Vec::new();
    let mut add = |name: &str, value: &str| {
        left = left.checked_sub(8 + name.len() + value.len())?;
        headers.push((name.into(), value.into()));
        Some(())
    };
    for (name, value) in &request.headers {
        if !["Cookie", "Cookie2", "Origin", "Referer"].iter().any(|key| name.eq_ignore_ascii_case(key)) {
            add(name, value)?;
        }
    }
    if let Some(origin) = &request.origin {
        add("Origin", origin)?;
    }
    if let Some(source) = request.referrer.header(&request.url) {
        add("Referer", &source)?;
    }
    let mut reply = send(Request {
        method: request.method.clone(),
        url: request.url.clone(),
        headers,
        body: request.body.clone(),
    })?;
    if !(200..=599).contains(&reply.status) {
        return None;
    }
    reply.headers.retain(|(name, _)| {
        !name.eq_ignore_ascii_case("Set-Cookie") && !name.eq_ignore_ascii_case("Set-Cookie2")
    });
    Some(ScriptResponse {
        status: reply.status as u16,
        headers: reply.headers,
        body: reply.body,
        ..Default::default()
    })
}
