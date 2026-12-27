//! Asynchronous page networking for headless runs (SURF_HOST_LIVE=1).
//!
//! Requests run on threads and settle on the document loop, as in Surf.
//! The optional log (SURF_HOST_NETLOG=file) records only sizes and names,
//! never cookie, header or parameter values.
use super::{parse_host_url, script_request, HostCookieJar};
use libwebview::js::{FirstPartyCookies, ScriptRequest, ScriptResponse, XhrJob};
use std::collections::HashSet;
use std::io::Write;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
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
    fn same_site(&self, address: &str) -> bool {
        match (parse_host_url(address), parse_host_url(&self.document)) {
            (Some(a), Some(b)) => a.scheme == b.scheme && libpublicsuffix::same_site(&a.host, &b.host),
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
        if !self.same_site(address) {
            return None;
        }
        self.jar.lock().unwrap().cookie_header_for_url(address)
    }

    fn response(&self, address: &str, headers: &str) {
        if !self.same_site(address) {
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
    // Pages can exercise MediaSource. No decoder is attached. `Clock` only
    // reports the events of a player that never misses a frame.
    wv.enable_video_playback(true);
    let runtime = wv.js_runtime();
    runtime.set_script_transport(document, request);
    runtime.set_first_party_cookies(Arc::new(Session {
        jar: Mutex::new(HostCookieJar { cookies: cookies.cookies.clone() }),
        document: document.into(),
    }));
    runtime.set_xhr_worker(|job: XhrJob| {
        // The parser needs the deep stack.
        let worker = std::thread::Builder::new().stack_size(8 << 20);
        worker.spawn(move || {
            if let Some(mut loaded) = job.load() {
                if loaded.is_large_script() {
                    loaded.prepare();
                }
                loaded.deliver();
            }
        }).unwrap();
    });
}

/// Stand-in for Surf's decoder on MediaSource videos: it advances with real
/// time through the buffered range and reports events, without any picture.
#[derive(Default)]
pub(crate) struct Clock {
    playing: Option<(usize, bool)>,
    position: f64,
    frames: u64,
    reported: f64,
}

impl Clock {
    pub(crate) fn tick(&mut self, wv: &mut libwebview::WebView, step_ms: u64) {
        use libwebview::js::media::{source::MediaInput, VideoEvent, VideoFrames, VideoUpdate};
        for id in wv.take_video_resets() {
            if self.playing.is_some_and(|(node, _)| node == id) {
                *self = Self::default();
            }
        }
        let mut events = Vec::new();
        for (id, play) in wv.take_video_commands() {
            let known = self.playing.filter(|(node, _)| *node == id);
            if play {
                if known.is_none() {
                    *self = Self::default();
                }
                self.playing = Some((id, true));
                self.reported = -1.;
            } else if known.is_some() {
                self.playing = Some((id, false));
                events.push(VideoEvent::Paused);
            }
        }
        let Some((id, running)) = self.playing else { return };
        let Some(url) = wv.video_source(id).map(String::from) else { return };
        let MediaInput::Ready { growing, .. } = wv.media_input(id, &url) else { return };
        let until = growing.map(|g| g.buffered_ms);
        if running && until.is_none_or(|end| self.position + 450. < end as f64) {
            self.position += step_ms as f64;
            self.frames = 1 + (self.position / 33.3) as u64;
            if self.reported < 0. {
                events.push(VideoEvent::Playing);
                self.reported = self.position;
            } else if self.position >= self.reported + 250. {
                events.push(VideoEvent::TimeUpdate);
                self.reported = self.position;
            }
        }
        for event in events {
            wv.queue_video_update(VideoUpdate {
                id,
                event,
                position_ms: self.position as u64,
                duration_ms: 0,
                frames: VideoFrames {
                    width: 640,
                    height: 360,
                    displayed: self.frames,
                    dropped: 0,
                    growing_until_ms: until,
                },
            });
        }
    }
}

/// Style sheets of `link` elements that scripts insert. The page waits for
/// their events, so they load beside it as in Surf.
pub(crate) struct Sheets {
    known: HashSet<(usize, String)>,
    done: mpsc::Receiver<Sheet>,
    send: mpsc::Sender<Sheet>,
}

/// Link node, its `href` text, and its sheets with their place, or None.
type Sheet = (usize, String, Option<Vec<(Vec<usize>, String)>>);

impl Sheets {
    /// `known` are the links that were loaded with the page.
    pub(crate) fn new(known: HashSet<(usize, String)>) -> Self {
        let (send, done) = mpsc::channel();
        Self { known, done, send }
    }

    pub(crate) fn poll(&mut self, wv: &mut libwebview::WebView, page: &str) {
        let mut base = None;
        for (link, href) in wv.dom().map(super::stylesheet_links).unwrap_or_default() {
            if !self.known.insert((link, href.clone())) {
                continue;
            }
            let (send, address) = (self.send.clone(), super::resolve_url(base.get_or_insert_with(|| super::document_base(wv, page)), &href));
            std::thread::spawn(move || {
                let _ = send.send((link, href, load_sheet(&address, vec![link])));
            });
        }
        let mut changed = false;
        while let Ok((link, href, sheets)) = self.done.try_recv() {
            let loaded = sheets.is_some();
            for (order, text) in sheets.into_iter().flatten() {
                let mut sheet = libwebview::css::parse_stylesheet(&text);
                let whole = super::resolve_url(&super::document_base(wv, page), &href);
                if order == [link, usize::MAX] && wv.sheet_is_readable(link, &whole, Some("*")) {
                    sheet.text = Some(text.as_str().into());
                }
                sheet.source_order = order;
                wv.add_parsed_stylesheet(sheet);
                changed = true;
            }
            wv.queue_stylesheet_event(link, &href, loaded);
        }
        if changed {
            wv.relayout();
        }
    }
}

fn load_sheet(address: &str, order: Vec<usize>) -> Option<Vec<(Vec<usize>, String)>> {
    let text = String::from_utf8(super::fetch_resource(address)?).ok()?;
    let text = super::resolve_css_resource_urls(&text, address);
    let imports = if order.len() < 5 { libwebview::css::parse_stylesheet(&text).imports } else { Vec::new() };
    let place = |at| order.iter().copied().chain([at]).collect::<Vec<_>>();
    let mut sheets = vec![(place(usize::MAX), text)];
    for (at, import) in imports.iter().enumerate() {
        sheets.extend(load_sheet(&super::resolve_url(address, import), place(at)).unwrap_or_default());
    }
    Some(sheets)
}
