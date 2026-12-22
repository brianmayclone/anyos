//! Fetch/XHR bridge. The host supplies transport, never origin policy.
//! Only opt-in same-origin requests may access the host cookie store.
//! Preflight and scripted redirects fail closed.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};
use libjs::{JsValue, Vm};

use super::element::live_frame::{origin, same_origin};
use super::{get_bridge, PendingHttpRequest, ScriptRequest, ScriptResponse};

static NEXT_HTTP_REQ_ID: AtomicU64 = AtomicU64::new(1);

/// A snapshot of a Fetch BodyInit, taken before dispatching script callbacks.
/// ArrayBufferViews include only the selected bytes, without text encoding.
#[derive(Default)]
pub(super) struct Body {
    pub bytes: Vec<u8>,
    pub content_type: Option<String>,
}

/// Snapshot only the bytes visible through the supplied BufferSource.
pub(super) fn buffer_bytes(value: &JsValue) -> Option<Vec<u8>> {
    use libjs::vm::native_typed_array::{data_view_info, get_buffer, get_typed_array_info};
    let view = get_typed_array_info(value)
        .map(|(buf, offset, length, _)| (buf, offset, length))
        .or_else(|| data_view_info(value));
    if let Some((buf, offset, length)) = view {
        return Some(buf.borrow().get(offset..offset.checked_add(length)?)?.to_vec());
    }
    get_buffer(value).map(|buf| buf.borrow().clone())
}

impl Body {
    pub fn from_js(value: &JsValue) -> Self {
        if value.is_nullish() {
            return Self::default();
        }
        if let Some(bytes) = buffer_bytes(value) {
            return Self { bytes, content_type: None };
        }
        if let Some(text) = super::window::serialize_search_params(value) {
            return Self {
                bytes: text.into_bytes(),
                content_type: Some("application/x-www-form-urlencoded;charset=UTF-8".into()),
            };
        }
        if let Some(data) = super::window::blob_data(value) {
            let mime = value.get_property("type").to_js_string();
            return Self {
                bytes: data.borrow().clone(),
                content_type: (!mime.is_empty()).then_some(mime),
            };
        }
        Self {
            bytes: value.to_js_string().into_bytes(),
            content_type: Some("text/plain;charset=UTF-8".into()),
        }
    }
}

pub(super) struct RequestOptions<'a> {
    pub method: String,
    pub url: String,
    pub body: Body,
    pub headers: &'a JsValue,
    pub mode: &'a str,
    pub include_credentials: bool,
    pub omit_credentials: bool,
    pub allow_cache: bool,
    pub needs_response_headers: bool,
}

pub(super) struct Reply {
    pub url: String,
    pub kind: &'static str,
    pub response: ScriptResponse,
}

fn has_url_scheme(url: &str) -> bool {
    let Some(colon_pos) = url.find(':') else {
        return false;
    };
    if colon_pos == 0 {
        return false;
    }
    url[..colon_pos]
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'-' || b == b'.')
}

fn split_base_url(url: &str) -> (String, String) {
    let path_start = url.find("://").map(|pos| {
        let after_scheme = pos + 3;
        url[after_scheme..]
            .find(['/', '?', '#'])
            .map(|inner| after_scheme + inner)
            .unwrap_or(url.len())
    });
    let path_start = path_start.unwrap_or_else(|| url.find('/').unwrap_or(url.len()));
    let origin = String::from(&url[..path_start]);
    let path = if path_start < url.len() {
        &url[path_start..]
    } else {
        "/"
    };
    let path_end = path.find(['?', '#']).unwrap_or(path.len());
    let path_only = &path[..path_end];
    let base_dir = if let Some(last_slash) = path_only.rfind('/') {
        &path_only[..last_slash + 1]
    } else {
        "/"
    };
    (origin, String::from(base_dir))
}

fn normalize_path(input: &str) -> String {
    // The query may itself contain URLs, dot segments, or repeated slashes.
    // Normalize only the path and keep empty segments in it.
    let (path, suffix) = input.split_at(input.find(['?', '#']).unwrap_or(input.len()));
    let mut parts = Vec::new();
    let mut segments = path.strip_prefix('/').unwrap_or(path).split('/').peekable();
    while let Some(segment) = segments.next() {
        match segment {
            "." | ".." => {
                if segment == ".." {
                    parts.pop();
                }
                if segments.peek().is_none() {
                    parts.push("");
                }
            }
            _ => parts.push(segment),
        }
    }
    alloc::format!("/{}{}", parts.join("/"), suffix)
}

pub(super) fn resolve_request_url(vm: &mut Vm, url: &str) -> String {
    // Strip surrounding ASCII spaces before resolving a URL reference.
    // Escaped spaces in the path remain part of the request target.
    let url = url.trim_matches(' ');
    if has_url_scheme(url) {
        return String::from(url);
    }

    let location = vm.get_global("location");
    let base_href = location.get_property("href").to_js_string();
    resolve_from_base(&base_href, url)
}

pub(super) fn resolve_from_base(base_href: &str, url: &str) -> String {
    if has_url_scheme(url) || base_href.is_empty() || base_href == "undefined" {
        return String::from(url);
    }

    if url.is_empty() {
        return String::from(base_href.split('#').next().unwrap_or(&base_href));
    }
    let (origin, base_dir) = split_base_url(&base_href);
    if url.starts_with("//") {
        let scheme = base_href.split(':').next().unwrap_or("");
        return alloc::format!("{scheme}:{url}");
    }
    if url.starts_with('/') {
        return alloc::format!("{}{}", origin, normalize_path(url));
    }
    if url.starts_with('?') {
        let base_without_hash = base_href.split('#').next().unwrap_or(&base_href);
        let base_without_query = base_without_hash
            .split('?')
            .next()
            .unwrap_or(base_without_hash);
        return alloc::format!("{}{}", base_without_query, url);
    }
    if url.starts_with('#') {
        let base_without_hash = base_href.split('#').next().unwrap_or(&base_href);
        return alloc::format!("{}{}", base_without_hash, url);
    }

    let joined_path = normalize_path(&alloc::format!("{}{}", base_dir, url));
    alloc::format!("{}{}", origin, joined_path)
}

pub(super) fn serialized_origin(url: &str) -> Option<String> {
    let (scheme, host, port) = origin(url)?;
    let mut result = alloc::format!("{scheme}://{}", host.to_ascii_lowercase());
    if !matches!((scheme, port), ("http", 80) | ("https", 443)) {
        result.push_str(&alloc::format!(":{port}"));
    }
    Some(result)
}

// Fetch §2.2.2 permits a single range with an explicit start. Compare
// decimal strings without truncating large, otherwise valid offsets.
fn simple_range(value: &str) -> bool {
    let Some((start, end)) = value.strip_prefix("bytes=").and_then(|v| v.split_once('-')) else {
        return false;
    };
    if start.is_empty() || !start.bytes().chain(end.bytes()).all(|b| b.is_ascii_digit()) {
        return false;
    }
    if end.is_empty() {
        return true;
    }
    let start = start.trim_start_matches('0');
    let end = end.trim_start_matches('0');
    (start.len(), start) <= (end.len(), end)
}

fn simple_header(name: &str, value: &str) -> bool {
    if value.len() > 128 {
        return false;
    }
    match name {
        "range" => simple_range(value),
        "accept-language" | "content-language" => value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" *,-.;=".contains(&b)),
        "accept" | "content-type" => {
            if value.bytes().any(|b| b"\"():<>?@[\\]{}".contains(&b)) {
                return false;
            }
            name == "accept"
                || matches!(
                    value
                        .split(';')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase()
                        .as_str(),
                    "text/plain" | "application/x-www-form-urlencoded" | "multipart/form-data"
                )
        }
        _ => false,
    }
}

fn request_headers(
    value: &JsValue,
    simple_only: bool,
    inferred: Option<String>,
) -> Option<Vec<(String, String)>> {
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut pairs = super::fetch::header_pairs(value);
    if let Some(content_type) =
        inferred.filter(|_| !pairs.iter().any(|(name, _)| name == "content-type"))
    {
        pairs.push(("content-type".into(), content_type));
    }
    if pairs.len() > 128 {
        return None;
    }
    for (name, value) in pairs {
        let value = value.trim_matches([' ', '\t']);
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
            || value.bytes().any(|b| b.is_ascii_control() || !b.is_ascii())
            || value.len() > 8192
        {
            return None;
        }
        // Keep framing, credentials, origin and browser-controlled fields
        // out of script-provided headers even for same-origin requests.
        if name.starts_with("sec-")
            || name.starts_with("proxy-")
            || matches!(
                name.as_str(),
                "accept-charset"
                    | "accept-encoding"
                    | "access-control-request-headers"
                    | "access-control-request-method"
                    | "authorization"
                    | "connection"
                    | "content-length"
                    | "cookie"
                    | "cookie2"
                    | "date"
                    | "dnt"
                    | "expect"
                    | "host"
                    | "keep-alive"
                    | "origin"
                    | "referer"
                    | "te"
                    | "trailer"
                    | "transfer-encoding"
                    | "upgrade"
                    | "user-agent"
                    | "via"
                    | "x-http-method"
                    | "x-http-method-override"
                    | "x-method-override"
            )
        {
            return None;
        }
        if let Some((_, combined)) = headers.iter_mut().find(|(k, _)| *k == name) {
            if name == "content-type" || combined.len() + 2 + value.len() > 8192 {
                return None;
            }
            combined.push_str(", ");
            combined.push_str(value);
        } else {
            headers.push((name, String::from(value)));
        }
    }
    if simple_only
        && headers
            .iter()
            .any(|(name, value)| !simple_header(name, value))
    {
        return None;
    }
    Some(headers)
}

// Fetch §3.3.5. Even when the isolated transport has no credentials, the
// request mode determines whether the server may share its response.
fn cors_allows(headers: &[(String, String)], expected: &str, include: bool) -> bool {
    let single = |key: &str| {
        let mut values = headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case(key));
        let (_, value) = values.next()?;
        values.next().is_none().then_some(value.trim_matches([' ', '\t']))
    };
    let Some(origin) = single("access-control-allow-origin") else {
        return false;
    };
    if include {
        origin == expected && single("access-control-allow-credentials") == Some("true")
    } else {
        origin == "*" || origin == expected
    }
}

/// Only owned request data and transport functions may leave the JS thread.
pub(super) enum Prepared {
    Simple {
        url: String,
        load: fn(&str) -> Option<(u16, Vec<u8>)>,
    },
    Full {
        request: ScriptRequest,
        load: fn(&ScriptRequest) -> Option<ScriptResponse>,
        stream: Option<super::StreamTransport>,
        source: String,
        include_credentials: bool,
    },
}

pub(super) fn prepare_request(vm: &mut Vm, options: RequestOptions<'_>) -> Option<Prepared> {
    let mut url = resolve_request_url(vm, &options.url);
    if let Some(i) = url.find('#') {
        url.truncate(i);
    }
    let method = options.method.to_ascii_uppercase();
    if !matches!(method.as_str(), "GET" | "POST")
        || !matches!(options.mode, "cors" | "no-cors" | "same-origin")
        || url
            .bytes()
            .any(|b| b.is_ascii_control() || matches!(b, b' ' | b'\\'))
    {
        return None;
    }
    let body = if method == "POST" {
        options.body
    } else {
        Body::default()
    };
    let Some(handler) = get_bridge(vm).and_then(|b| b.http_get.clone()) else {
        let headers = request_headers(options.headers, false, body.content_type)?;
        if let Some(bridge) = get_bridge(vm) {
            bridge.pending_http_requests.push(PendingHttpRequest {
                id: NEXT_HTTP_REQ_ID.fetch_add(1, Ordering::Relaxed),
                method,
                url,
                headers,
                body: if body.bytes.is_empty() {
                    None
                } else {
                    // The legacy queued interface carries only text.
                    Some(String::from_utf8(body.bytes).ok()?)
                },
            });
        }
        return None;
    };
    let source = serialized_origin(&handler.document_url)?;
    let (scheme, _, port) = origin(&url)?;
    let cross_origin = !same_origin(&handler.document_url, &url);
    let no_cors = options.mode == "no-cors";
    if port == 0
        || (source.starts_with("https://") && scheme == "http")
        || (cross_origin && options.mode == "same-origin")
        || (cross_origin && no_cors && options.include_credentials)
    {
        return None;
    }
    let headers = request_headers(options.headers, cross_origin || no_cors, body.content_type)?;
    // Range is a privileged no-CORS header. Do not grant scripts that
    // privilege when they request an opaque response.
    if no_cors && headers.iter().any(|(name, _)| name == "range") {
        return None;
    }
    let first_party = if !cross_origin && !options.omit_credentials {
        handler.first_party.clone()
    } else {
        None
    };
    if method == "GET" && !cross_origin && first_party.is_none() {
        // Preserve the existing same-origin read cache for plain GETs.
        // Never drop custom headers where the full transport is available.
        if let Some(load) = handler
            .load
            .filter(|_| (headers.is_empty() && !options.needs_response_headers) || handler.request.is_none())
        {
            let load = if options.allow_cache && headers.is_empty() {
                handler.cached.unwrap_or(load)
            } else {
                load
            };
            return Some(Prepared::Simple { url, load });
        }
    }
    let request = ScriptRequest {
        first_party,
        origin_referrer: false,
        origin: ((cross_origin && !no_cors) || method == "POST").then(|| source.clone()),
        body: body.bytes,
        method,
        url,
        headers,
        cross_origin,
        classic_script: false,
        no_cors,
    };
    Some(Prepared::Full {
        request,
        load: handler.request?,
        stream: handler.streaming,
        source,
        include_credentials: options.include_credentials,
    })
}

impl Prepared {
    pub(super) fn url(&self) -> &str {
        match self {
            Self::Simple { url, .. } => url,
            Self::Full { request, .. } => &request.url,
        }
    }

    pub(super) fn run(self) -> Option<Reply> {
        self.run_with_progress(None)
    }

    pub(super) fn run_with_progress(self, progress: Option<&mut dyn FnMut(Reply, &[u8]) -> bool>) -> Option<Reply> {
        match self {
            Self::Simple { url, load } => {
                let (status, body) = load(&url)?;
                Some(Reply {
                    url,
                    kind: "basic",
                    response: ScriptResponse {
                        status,
                        body,
                        headers: Vec::new(),
                        status_text: String::from(if status == 200 { "OK" } else { "" }),
                    },
                })
            }
            Self::Full { request, load, source, include_credentials, stream } => {
                let response = if let (Some(load), Some(publish)) = (stream, progress) {
                    load(&request, &mut |head, bytes| {
                        // Never expose partial data from an opaque, denied,
                        // redirected or bodyless response.
                        if matches!(head.status, 200 | 206) && !request.no_cors {
                            if let Some(reply) = filter_response(&request, head, source.clone(), include_credentials) {
                                return publish(reply, bytes);
                            }
                            return false;
                        }
                        true
                    })
                } else {
                    load(&request)
                }?;
                filter_response(&request, response, source, include_credentials)
            }
        }
    }
}

fn filter_response(
    request: &ScriptRequest,
    mut response: ScriptResponse,
    source: String,
    include_credentials: bool,
) -> Option<Reply> {
    let cross_origin = request.cross_origin;
    let no_cors = request.no_cors;
    if !(200..600).contains(&response.status)
        || matches!(response.status, 301 | 302 | 303 | 307 | 308)
    {
        return None;
    }
    if cross_origin {
        if no_cors {
            return Some(Reply {
                url: String::new(),
                kind: "opaque",
                response: ScriptResponse::default(),
            });
        }
        if !cors_allows(&response.headers, &source, include_credentials) {
            return None;
        }
    }
    // A media server can explicitly expose range metadata. A wildcard is
    // only a wildcard for credential-free requests. Cookie headers are
    // forbidden even if the server explicitly lists them.
    let mut exposed = alloc::collections::BTreeSet::new();
    if cross_origin {
        'fields: for (_, field) in response.headers.iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case("access-control-expose-headers"))
        {
            for token in field.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if !token.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)) {
                    exposed.clear();
                    break 'fields;
                }
                exposed.insert(token.to_ascii_lowercase());
            }
        }
    }
    let wildcard = !include_credentials && exposed.contains("*");
    response.headers.retain(|(key, _)| {
        let name = key.to_ascii_lowercase();
        !matches!(name.as_str(), "set-cookie" | "set-cookie2")
            && (!cross_origin
                || wildcard
                || exposed.contains(&name)
                || matches!(
                    name.as_str(),
                    "cache-control"
                        | "content-language"
                        | "content-length"
                        | "content-type"
                        | "expires"
                        | "last-modified"
                        | "pragma"
                ))
    });
    Some(Reply {
        url: request.url.clone(),
        kind: if cross_origin { "cors" } else { "basic" },
        response,
    })
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use crate::{html, js::JsRuntime};

    #[test]
    fn detached_anchor_resolves_script_origin_before_dom_commit() {
        let dom = html::parse("<script src='https://CDN.example:443/app.js'></script>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.test/news/", &[String::from(r#"
            const link = document.createElement('a');
            link.href = document.currentScript.src;
            var cdn = link.origin;
            link.href = '../popup';
            var local = link.origin;
            link.href = '//static.example:8443/path?q=1';
            var port = link.origin;
            link.href = 'data:text/plain,abc';
            var opaque = link.origin;
        "#)]);
        for (key, expected) in [("cdn", "https://cdn.example"), ("local", "https://example.test"),
                                ("port", "https://static.example:8443"), ("opaque", "null")] {
            assert_eq!(runtime.engine.vm().get_global(key).to_js_string(), expected, "{key}");
        }
    }

    #[test]
    fn relative_urls_preserve_query_values_and_empty_path_segments() {
        assert_eq!(
            normalize_path("/a/../assets//file?q=https://x.test/a/../b"),
            "/assets//file?q=https://x.test/a/../b"
        );
        assert_eq!(normalize_path("/a/b/.."), "/a/");
        assert_eq!(
            split_base_url("https://x.test?next=/a/"),
            ("https://x.test".into(), "/".into())
        );
    }

    #[test]
    fn buffered_request_streams_keep_media_bytes_and_enforce_one_use() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test/";
        runtime.set_script_transport(base, |req| {
            assert_eq!(req.body, [0, 128, 255]);
            Some(ScriptResponse { status: 201, ..ScriptResponse::default() })
        });
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            const bytes = new Uint8Array([9, 0, 128, 255, 7]);
            const a = new Request('/clip', {method:'POST', body:bytes.subarray(1,4)});
            const b = a.clone();
            const c = new Request(b);
            const reader = a.body.getReader();
            window.locks = [a.body instanceof ReadableStream, a.body.locked, a.bodyUsed,
                b.body.locked, b.bodyUsed, c.bodyUsed].join(',');
            try { a.clone(); } catch(e) { window.lockedError = e.name; }
            reader.releaseLock();
            a.arrayBuffer().then(buf => window.preserved =
                a.bodyUsed && a.body.locked && new Uint8Array(buf)[2] === 255);
            fetch(c).then(r => window.sent = c.bodyUsed && r.status === 201);
            fetch(c).catch(e => window.usedError = e.name);
            window.empty = new Request('/empty').body === null;
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(win.get_property("locks").to_js_string(), "true,true,false,true,true,false");
        for key in ["preserved", "sent", "empty"] {
            assert!(win.get_property(key).to_boolean(), "{key}");
        }
        for key in ["lockedError", "usedError"] {
            assert_eq!(win.get_property(key).to_js_string(), "TypeError", "{key}");
        }
    }

    #[test]
    fn response_byte_streams_preserve_locks_and_clone_isolation() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test/";
        runtime.set_same_origin_get(base, |_| Some((200, alloc::vec![0, 0x80, 0xff, 65])));
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            fetch("/clip").then(r => {
                const clone = r.clone();
                const reader = r.body.getReader();
                window.locked = [r instanceof Response, r.body instanceof ReadableStream,
                    r.body.locked, !r.bodyUsed, clone !== r, clone.body !== r.body].join(",");
                r.text().catch(e => window.rejected = e.name);
                reader.read().then(chunk => {
                    const bytes = chunk.value;
                    window.binary = r.bodyUsed && !chunk.done && bytes instanceof Uint8Array &&
                        bytes.length === 4 && bytes[0] === 0 && bytes[1] === 128 && bytes[2] === 255;
                    bytes[2] = 3;
                    clone.arrayBuffer().then(buffer => {
                        window.copy = clone.bodyUsed && new Uint8Array(buffer)[2] === 255;
                    });
                    reader.read().then(tail => {
                        reader.releaseLock();
                        try { r.clone(); } catch (e) { window.used = e.name; }
                        window.end = tail.done && !r.body.locked && r.bodyUsed;
                    });
                });
            });
            const empty = new Response(null);
            window.empty = empty.body === null && !empty.bodyUsed;
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(win.get_property("locked").to_js_string(), "true,true,true,true,true,true");
        for key in ["binary", "copy", "end", "empty"] {
            assert!(win.get_property(key).to_boolean(), "{key}");
        }
        for key in ["rejected", "used"] {
            assert_eq!(win.get_property(key).to_js_string(), "TypeError", "{key}");
        }
    }

    #[test]
    fn url_objects_and_relative_requests_reach_the_resolved_target() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test/section/list";
        runtime.set_same_origin_get(base, |url| Some((200, url.as_bytes().to_vec())));
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            const root = new URL("https://example.test/section/list");
            const url = new URL("../details?x=1#heading", root);
            const request = new Request(url);
            window.href = url.href;
            window.target = request.url;
            window.relative = new Request("item").url;
            fetch(url).then(r => r.text()).then(s => window.direct = s);
            fetch(request).then(r => r.text()).then(s => window.copied = s);
            fetch(new URL("https://other.test/details"), {mode:"same-origin"})
                .catch(e => window.blocked = e.name);
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        for key in ["href", "target"] {
            assert_eq!(win.get_property(key).to_js_string(), "https://example.test/details?x=1#heading", "{key}");
        }
        for key in ["direct", "copied"] {
            assert_eq!(win.get_property(key).to_js_string(), "https://example.test/details?x=1", "{key}");
        }
        assert_eq!(win.get_property("relative").to_js_string(), "https://example.test/section/item");
        assert_eq!(win.get_property("blocked").to_js_string(), "TypeError");
    }

    #[test]
    fn fetch_and_xhr_preserve_binary_response_bytes() {
        let dom = crate::html::parse("<body></body>");
        let mut runtime = crate::js::JsRuntime::new();
        let base = "https://example.test/";
        runtime.set_same_origin_get(base, |_| Some((200, alloc::vec![0, 0x80, 0xff, 65])));
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            function bytes(buffer) {
                const b = new Uint8Array(buffer);
                return b.length === 4 && b[0] === 0 && b[1] === 128 && b[2] === 255 && b[3] === 65;
            }
            const x = new XMLHttpRequest();
            x.open("GET", "/clip");
            x.responseType = "arraybuffer";
            x.send();
            window.xhrBytes = bytes(x.response);
            fetch("/clip").then(r => r.arrayBuffer()).then(b => window.fetchBytes = bytes(b));
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        assert!(win.get_property("xhrBytes").to_boolean());
        assert!(win.get_property("fetchBytes").to_boolean());
    }

    #[test]
    fn fetched_blob_urls_are_document_local_and_revocable() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test/";
        runtime.set_same_origin_get(base, |_| Some((200, vec![0, 0xff, 0x80, 65])));
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            fetch("/asset.webp").then(r => r.blob()).then(b => {
                window.kept = URL.createObjectURL(b);
                window.revoked = URL.createObjectURL(b);
                URL.revokeObjectURL(window.revoked);
                document.body.style.backgroundImage = "url(" + window.kept + ")";
            });
            window.vector = URL.createObjectURL(new Blob(["<svg/>"], {type:"image/svg+xml;charset=utf-8"}));
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        let kept = win.get_property("kept").to_js_string();
        let revoked = win.get_property("revoked").to_js_string();
        assert_ne!(kept, revoked);
        assert_eq!(runtime.image_blob(&kept), Some((vec![0, 0xff, 0x80, 65], false)));
        assert_eq!(runtime.image_blob(&win.get_property("vector").to_js_string()),
                   Some((b"<svg/>".to_vec(), true)));
        assert_eq!(runtime.image_blob(&revoked), None);
        assert_eq!(JsRuntime::new().image_blob(&kept), None);
        runtime.reset();
        assert_eq!(runtime.image_blob(&kept), None);
    }

    #[test]
    fn xhr_blob_preserves_filtered_mime_and_bytes_in_load_handler() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test/";
        runtime.set_same_origin_get(base, |_| panic!("Blob XHR needs response headers"));
        runtime.set_script_transport(base, |_| Some(ScriptResponse {
            status: 200,
            body: vec![0, 0x80, 0xff, 65],
            headers: vec![("Content-Type".into(), "VIDEO/WEBM".into())],
            ..ScriptResponse::default()
        }));
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            const x = new XMLHttpRequest();
            x.open("GET", "/clip");
            x.responseType = "blob";
            x.onload = () => {
                const b = x.response;
                window.meta = [b instanceof Blob,b.size,b.type].join("/");
                b.arrayBuffer().then(a => window.binary = new Uint8Array(a)[2]);
            };
            x.send();
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(win.get_property("meta").to_js_string(), "true/4/video/webm");
        assert_eq!(win.get_property("binary").to_number(), 255.);
    }

    #[test]
    fn fetch_and_xhr_preserve_post_headers_and_http_errors() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test:8443/path/index.html";
        runtime.set_script_transport(base, |req| {
            assert_eq!(req.url, "https://example.test:8443/submit");
            assert_eq!(req.method, "POST");
            assert_eq!(req.origin.as_deref(), Some("https://example.test:8443"));
            assert_eq!(req.body, b"hello");
            assert_eq!(
                req.headers,
                vec![
                    ("content-type".into(), "text/plain".into()),
                    ("x-test".into(), "a, b".into()),
                ]
            );
            Some(ScriptResponse {
                status: 404,
                status_text: "Not Found".into(),
                body: "gone".into(),
                headers: vec![
                    ("Content-Type".into(), "text/plain".into()),
                    ("Set-Cookie".into(), "opaque".into()),
                ],
            })
        });
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            const h = new Headers([["Content-Type","text/plain"],["X-Test","a"]]);
            h.append("X-Test","b");
            fetch("../submit#section",{method:"POST",body:"hello",headers:new Headers(h)})
                .then(r => window.info = [r.ok,r.status,r.statusText,
                       r.headers.get("content-type"),r.headers.has("Set-Cookie")].join("/"));
            const xhr = new XMLHttpRequest();
            xhr.open("POST","/submit");
            xhr.setRequestHeader("Content-Type", "text/plain");
            xhr.setRequestHeader("X-Test","a");
            xhr.setRequestHeader("X-test","b");
            xhr.onload = () => window.loaded = [xhr.status,xhr.responseText,
                    xhr.getResponseHeader("content-type"),xhr.getResponseHeader("set-cookie")===null].join("/");
            xhr.send("hello");
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(
            win.get_property("info").to_js_string(),
            "false/404/Not Found/text/plain/false"
        );
        assert_eq!(
            win.get_property("loaded").to_js_string(),
            "404/gone/text/plain/true"
        );
    }

    #[test]
    fn fetch_and_xhr_snapshot_binary_views_and_form_bodies() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test/index.html";
        runtime.set_script_transport(base, |req| {
            assert_eq!(req.method, "POST");
            match req.url.as_str() {
                "https://example.test/view" => {
                    assert_eq!(req.body, [0, 0x80, 0xff]);
                    assert!(req.headers.is_empty());
                }
                "https://example.test/bytes" => {
                    assert_eq!(req.body, [0, 0x80, 0xff]);
                    assert_eq!(req.headers, vec![("x-test".into(), "foo, bar".into())]);
                }
                "https://example.test/form" => {
                    assert_eq!(req.body, b"a=1&a=2&b=%26%3D%2B+%C3%A4&x=%7E");
                    assert_eq!(
                        req.headers,
                        vec![(
                            "content-type".into(),
                            "application/x-www-form-urlencoded;charset=UTF-8".into()
                        )]
                    );
                }
                "https://example.test/buffer" => {
                    assert_eq!(req.body, [1, 0, 0x80, 0xff, 5]);
                    assert!(req.headers.is_empty());
                }
                _ => panic!("unexpected request URL {}", req.url),
            }
            Some(ScriptResponse {
                status: 201,
                ..ScriptResponse::default()
            })
        });
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            const bytes = new Uint8Array([1,0,128,255,5]);
            const req = new Request('/bytes', {method:'POST',
                headers:[['X-Test','foo'],['x-test','bar']],body:bytes.subarray(1,4)});
            const xhr = new XMLHttpRequest();
            xhr.open('POST','/buffer');
            xhr.send(bytes.buffer);
            window.statuses = String(xhr.status);
            const view = new DataView(bytes.buffer, 1, 3);
            const viewReq = new Request('/view', {method:'POST', body:view});
            const viewXhr = new XMLHttpRequest();
            viewXhr.open('POST','/view');
            viewXhr.send(view);
            window.statuses += '/' + viewXhr.status;
            bytes[1] = 42;
            fetch(viewReq).then(r => window.statuses += '/' + r.status);
            fetch(req.clone()).then(r => window.statuses += '/' + r.status);
            const params = new URLSearchParams([['b','first'],['a',1],['b','last']]);
            params.append('a','2');
            params.set('b','&=+ ä');
            params.append('a','remove');
            params.delete('a','remove');
            params.append('x','~');
            params.sort();
            window.encoded = params.toString() + '/' + params.size;
            fetch('/form', {method: 'POST',body:params}).then(r => window.statuses += '/' + r.status);
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(win.get_property("statuses").to_js_string(), "201/201/201/201/201");
        assert_eq!(
            win.get_property("encoded").to_js_string(),
            "a=1&a=2&b=%26%3D%2B+%C3%A4&x=%7E/4"
        );
    }

    #[test]
    fn cors_allows_simple_ranges_and_still_requires_response_permission() {
        for value in ["bytes=0-", "bytes=0-0", "bytes=002-10", "bytes=123456789012345678901-"] {
            assert!(super::simple_header("range", value));
        }
        for value in ["bytes=-20", "bytes=4-03", "bytes=1-3,5-9", "bytes =0-1",
                      "bytes=1- 2", "bytes=+1-", "other=0-1", "bytes=-"] {
            assert!(!super::simple_header("range", value));
        }
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test/";
        runtime.set_script_transport(base, |req| {
            assert!(req.cross_origin && !req.no_cors);
            assert_eq!(req.origin.as_deref(), Some("https://example.test"));
            assert_eq!(req.headers, vec![("range".into(), "bytes=1-2".into())]);
            let headers = if req.url.ends_with("/allowed") {
                vec![("Access-Control-Allow-Origin".into(), "https://example.test".into())]
            } else {
                vec![]
            };
            Some(ScriptResponse { status: 206, body: vec![4,5], headers, ..ScriptResponse::default() })
        });
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            window.rejected = 0;
            const url = "https://media.test/allowed";
            const headers = {Range:"bytes=1-2"};
            fetch(url, {headers}).then(r => window.partial = r.status);
            fetch("https://media.test/denied", {headers}).catch(() => window.rejected++);
            fetch(url, {mode:"no-cors",headers}).catch(() => window.rejected++);
            fetch(url, {headers:{Range:"bytes=2-1"}}).catch(() => window.rejected++);
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(win.get_property("partial").to_number(), 206.);
        assert_eq!(win.get_property("rejected").to_number(), 3.);
    }

    #[test]
    fn cors_exposed_range_headers_respect_credentials_and_cookie_exclusions() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test/";
        runtime.set_script_transport(base, |req| {
            let expose = if req.url.ends_with("/invalid") {
                "Content-Range, not valid"
            } else if req.url.ends_with("/explicit") {
                "Set-Cookie2, CoNtent-RaNge, set-cookie"
            } else {
                "*"
            };
            let headers = vec![
                ("Access-Control-Allow-Origin".into(), "https://example.test".into()),
                ("Access-Control-Allow-Credentials".into(), "true".into()),
                ("Access-Control-Expose-Headers".into(), expose.into()),
                ("Content-Range".into(), "bytes 0-1/4".into()),
                ("Set-Cookie".into(), "hidden".into()),
                ("Set-Cookie2".into(), "hidden".into()),
                ("X-Metadata".into(), "hidden".into()),
            ];
            Some(ScriptResponse { status: 206, body: vec![4,5], headers, ..ScriptResponse::default() })
        });
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            for (const mode of ["explicit","public","include","invalid"]) {
                const credentials = mode==="public" ? "omit" : "include";
                fetch("https://media.test/"+mode,{credentials,headers:{Range:"bytes=0-1"}}).then(r=>{
                    const h=r.headers;
                    window[mode]=[h.has("content-range"),h.has("x-metadata"),h.has("set-cookie"),h.has("set-cookie2")].join("/");
                });
            }
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        for (name, flags) in [("explicit", "true/false"), ("public", "true/true"),
                              ("include", "false/false"), ("invalid", "false/false")] {
            assert_eq!(win.get_property(name).to_js_string(), format!("{flags}/false/false"));
        }
    }

    #[test]
    fn credentials_are_scoped_to_the_origin_and_invalid_fetch_rejects() {
        struct Jar;
        impl super::super::FirstPartyCookies for Jar {
            fn document(&self, _: Option<&str>) -> String { "a=1".into() }
            fn request(&self, _: &str) -> Option<String> { None }
            fn response(&self, _: &str, _: &str) {}
        }
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test/index.html";
        runtime.set_script_transport(base, |req| {
            assert_eq!(req.first_party.is_some(), matches!(req.url.as_str(),
                "https://example.test/default" | "https://example.test/clone" | "https://example.test/xhr"));
            Some(ScriptResponse {
                status: 200,
                headers: vec![
                    ("Access-Control-Allow-Origin".into(), "https://example.test".into()),
                    ("Access-Control-Allow-Credentials".into(), "true".into()),
                ],
                ..ScriptResponse::default()
            })
        });
        runtime.set_first_party_cookies(alloc::sync::Arc::new(Jar));
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            window.view = document.cookie;
            fetch('/default').then(r => window.normal = r.ok);
            fetch('/omit', {credentials:'omit'}).then(r => window.omit = r.ok);
            const copy = new Request('/clone', {credentials:'include'}).clone();
            fetch(copy).then(r => window.copyOK = copy.credentials === 'include' && r.ok);
            fetch('https://example.test:444/other', {credentials:'include'}).then(r => window.other = r.ok);
            const xhr = new XMLHttpRequest();
            xhr.open('GET', '/xhr', false); xhr.send();
            window.xhrOK = xhr.status === 200;
            try { new Request('/bad', {credentials:'invalid'}); } catch(e) { window.construct = e.name; }
            fetch('/bad', {credentials:'invalid'}).catch(e => window.rejected = e.name);
            fetch('/bad', {get credentials(){throw new Error('test');}}).catch(e => window.getter = e.message);
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(win.get_property("view").to_js_string(), "a=1");
        for key in ["normal", "omit", "copyOK", "other", "xhrOK"] {
            assert!(win.get_property(key).to_boolean(), "{key}");
        }
        for key in ["construct", "rejected"] {
            assert_eq!(win.get_property(key).to_js_string(), "TypeError", "{key}");
        }
        assert_eq!(win.get_property("getter").to_js_string(), "test");
    }

    #[test]
    fn cors_include_mode_requires_exact_opt_in_for_fetch_and_xhr() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test/index.html";
        runtime.set_script_transport(base, |req| {
            assert!(req.cross_origin);
            assert_eq!(req.origin.as_deref(), Some("https://example.test"));
            assert!(req.headers.is_empty());
            if req.method == "POST" {
                assert_eq!(req.body, [255, 0, 7]);
            }
            let mut headers = vec![
                ("Access-Control-Allow-Origin".into(), "https://example.test".into()),
                ("Access-Control-Allow-Credentials".into(), "true".into()),
                ("Set-Cookie".into(), "hidden".into()),
            ];
            match req.url.as_str() {
                "https://assets.test/allowed" => {}
                "https://assets.test/duplicate" => headers.push(headers[1].clone()),
                "https://assets.test/wildcard" => headers[0].1 = "*".into(),
                "https://assets.test/wrong" => headers[1].1 = "True".into(),
                _ => panic!("unexpected transport URL"),
            }
            Some(ScriptResponse { status: 200, body: vec![0,255], headers, ..ScriptResponse::default() })
        });
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            const root = "https://assets.test/";
            window.rejected = 0;
            fetch(root + "allowed", {method:"POST", credentials:"include",
                body:new Uint8Array([255,0,7])}).then(r => {
                window.visible = r.status + "/" + r.headers.has("Set-Cookie");
            });
            for (const name of ["duplicate", "wildcard", "wrong"])
                fetch(root+name, {credentials:"include"}).catch(() => window.rejected++);
            const xhr = new XMLHttpRequest();
            xhr.open("GET", root + "allowed");
            xhr.withCredentials = true;
            xhr.responseType = "arraybuffer";
            xhr.send();
            window.received = new Uint8Array(xhr.response)[1];
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(win.get_property("visible").to_js_string(), "200/false");
        assert_eq!(win.get_property("received").to_number(), 255.);
        assert_eq!(win.get_property("rejected").to_number(), 3.);
    }

    #[test]
    fn cors_uses_document_origin_filters_headers_and_keeps_opaque_responses_empty() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test/index.html";
        runtime.set_script_transport(base, |req| {
            assert!(req.cross_origin);
            assert_eq!(
                req.origin.as_deref(),
                (!req.no_cors).then_some("https://example.test")
            );
            let mut headers = vec![("X-Metadata".into(), "private".into())];
            let allow = (
                "Access-Control-Allow-Origin".into(),
                "https://example.test".into(),
            );
            match req.url.as_str() {
                "https://assets.test/allowed" | "https://assets.test/credentials" => headers.push(allow),
                "https://assets.test/opaque" | "https://assets.test/denied" => {}
                "https://assets.test/duplicate" => headers.extend([allow.clone(), allow]),
                _ => panic!("unexpected transport URL {}", req.url),
            }
            Some(ScriptResponse {
                status: 200,
                body: "text".into(),
                headers,
                ..ScriptResponse::default()
            })
        });
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            window.rejected = 0;
            const prefix = "https://assets.test/";
            fetch(prefix+"allowed").then(r => window.visible = [r.type,r.status,r.headers.has("X-Metadata")].join("/"));
            fetch(prefix+"opaque",{mode:"no-cors"}).then(r => {
                window.opaque = [r.type,r.status,r.url,r.body === null].join("/");
                return r.text();
            }).then(text => window.opaqueBody = text);
            for (const [url, options] of [
                [prefix+"denied",{}], [prefix+"duplicate",{}],
                [prefix+"credentials",{credentials:"include"}],
                [prefix+"same",{mode:"same-origin"}],
                [prefix+"preflight",{headers:{"X-Other":"a"}}],
                [prefix+"ambiguous",{headers:[["Content-Type","text/plain"],["content-type","text/plain"]]}],
                [prefix+"long",{headers:[["Accept","a".repeat(90)],["accept","b".repeat(60)]]}],
                ["http://assets.test/mixed",{}],
                ["/origin",{headers:{"Origin":"pretend"}}],
                ["/headers",{headers:{"X-Other":"bad\r\nvalue"}}]
            ]) fetch(url,options).catch(() => window.rejected++);
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(win.get_property("visible").to_js_string(), "cors/200/false");
        assert_eq!(win.get_property("opaque").to_js_string(), "opaque/0//true");
        assert_eq!(win.get_property("opaqueBody").to_js_string(), "");
        assert_eq!(win.get_property("rejected").to_number(), 10.);
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn binary_blob_roundtrip_preserves_parts_offsets_slices_and_consumption() {
    let mut page = crate::WebView::new(320, 200);
    page.set_url("https://example.test/");
    page.set_html_no_js("<main>Blob</main>");
    page.execute_js(&[String::from(r#"
        const bytes = new Uint8Array([9, 255, 0, 7, 8]);
        const file = new Blob([bytes.subarray(1,3), new DataView(bytes.buffer,3,1), "Ä"], {type:"Video/WebM"});
        bytes[1] = 77;
        const copy = new Blob([file.slice(0,-1), file.slice(-1)], {type:file.type});
        const resp = new Response(copy);
        resp.blob().then(b => {
            console.log(b instanceof Blob, b.size, b.type, resp.bodyUsed);
            b.arrayBuffer().then(a => {
                const v = new Uint8Array(a);
                console.log(v[0], v[1], v[2], v[3], v[4]);
                v[0] = 99;
                b.arrayBuffer().then(c => console.log("copy", new Uint8Array(c)[0]));
            });
        });
        resp.blob().catch(() => console.log("consumed"));
        file.slice(3,4).text().then(v => console.log("lossy", v));
    "#)]);
    let log = page.js_console().join(" ");
    for expected in ["true 5 video/webm true", "255 0 7 195 132", "copy 255", "consumed", "lossy �"] {
        assert!(log.contains(expected), "{log}");
    }
}
