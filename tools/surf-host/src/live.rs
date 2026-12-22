//! Asynchronous page networking for headless runs (SURF_HOST_LIVE=1).
//!
//! Requests run on threads and settle on the document loop, as in Surf.
//! The optional log (SURF_HOST_NETLOG=file) records only sizes and names,
//! never cookie, header or parameter values.
use super::{parse_host_url, script_request, HostCookieJar};
use libwebview::js::{FirstPartyCookies, ScriptRequest, ScriptResponse, XhrJob};
use std::io::Write;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

static LOG: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();

pub(crate) fn enabled() -> bool {
    std::env::var_os("SURF_HOST_LIVE").is_some()
}

struct Session {
    jar: Mutex<HostCookieJar>,
    document: String,
}

impl Session {
    fn same_host(&self, address: &str) -> bool {
        match (parse_host_url(address), parse_host_url(&self.document)) {
            (Some(a), Some(b)) => a.scheme == b.scheme && a.host == b.host,
            _ => false,
        }
    }
}

impl FirstPartyCookies for Session {
    fn document(&self, set: Option<&str>) -> String {
        let mut jar = self.jar.lock().unwrap();
        if let Some(value) = set {
            jar.store_from_document_cookie(value, &self.document);
        }
        jar.header(&self.document, false).unwrap_or_default()
    }

    fn request(&self, address: &str) -> Option<String> {
        if !self.same_host(address) {
            return None;
        }
        self.jar.lock().unwrap().cookie_header_for_url(address)
    }

    fn response(&self, address: &str, headers: &str) {
        if !self.same_host(address) {
            return;
        }
        let Some(parts) = parse_host_url(address) else { return };
        let mut jar = self.jar.lock().unwrap();
        for line in headers.lines() {
            if let Some((name, value)) = line.split_once(':') {
                if name.trim().eq_ignore_ascii_case("set-cookie") {
                    jar.store(value.trim(), &parts.host, &parts.path);
                }
            }
        }
    }
}

fn shape(request: &ScriptRequest, response: Option<&ScriptResponse>, begun: u128, bytes: usize) {
    let log = LOG.get_or_init(|| {
        let path = std::env::var_os("SURF_HOST_NETLOG")?;
        std::fs::File::create(path).ok().map(Mutex::new)
    });
    let Some(log) = log else { return };
    // Explicit opt-in for named diagnostic parameters, such as error codes.
    let shown = std::env::var("SURF_HOST_NETLOG_VALUES").unwrap_or_default();
    let shown: Vec<&str> = shown.split(',').collect();
    let (address, query) = request.url.split_once('?').unwrap_or((&request.url, ""));
    let query: Vec<String> = query
        .split('&')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (name, value) = part.split_once('=').unwrap_or((part, ""));
            if shown.iter().any(|item| *item == name) {
                format!("{name}={value}")
            } else {
                format!("{name}:{}", value.len())
            }
        })
        .collect();
    let headers: Vec<String> =
        request.headers.iter().map(|(name, value)| format!("{name}:{}", value.len())).collect();
    let now = START.get_or_init(Instant::now).elapsed().as_millis();
    let _ = writeln!(
        log.lock().unwrap(),
        "{begun}-{now}ms {} {} {address} q=[{}] h=[{}] sent={} got={bytes}",
        request.method,
        response.map_or(0, |r| r.status),
        query.join(" "),
        headers.join(" "),
        request.body.len(),
    );
}

fn request(request: &ScriptRequest) -> Option<ScriptResponse> {
    let begun = START.get_or_init(Instant::now).elapsed().as_millis();
    let response = script_request(request);
    shape(request, response.as_ref(), begun, response.as_ref().map_or(0, |r| r.body.len()));
    response
}

pub(crate) fn install(wv: &mut libwebview::WebView, document: &str, cookies: &HostCookieJar) {
    START.get_or_init(Instant::now);
    // Pages can exercise MediaSource. No decoder is attached, so tracks
    // buffer and report ranges but the playback clock does not advance.
    wv.enable_video_playback(true);
    let runtime = wv.js_runtime();
    runtime.set_script_transport(document, request);
    runtime.set_first_party_cookies(Arc::new(Session {
        jar: Mutex::new(HostCookieJar { cookies: cookies.cookies.clone() }),
        document: document.into(),
    }));
    runtime.set_xhr_worker(|job: XhrJob| {
        std::thread::spawn(move || job.run());
    });
}
