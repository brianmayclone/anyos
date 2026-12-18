//! CalDAV (RFC 4791) and ICS-subscription client.
use crate::xml;
use alloc::{format, string::String, vec::Vec};

pub struct Creds<'a> {
    pub user: &'a str,
    pub pass: &'a str,
    /// OAuth access token; wins over user/password when set.
    pub bearer: &'a str,
}

pub struct Found {
    pub url: String,
    pub name: String,
    pub color: u32,
}

pub struct Resource {
    pub href: String,
    pub etag: String,
    pub ics: String,
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for ch in data.chunks(3) {
        let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if ch.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if ch.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// `webcal://` is just `https://` for subscription links.
pub fn normalize_url(url: &str) -> String {
    let u = url.trim();
    if let Some(rest) = u.strip_prefix("webcal://") {
        format!("https://{}", rest)
    } else {
        u.into()
    }
}

fn origin(url: &str) -> &str {
    let after = url.find("://").map(|i| i + 3).unwrap_or(0);
    match url[after..].find('/') {
        Some(i) => &url[..after + i],
        None => url,
    }
}

pub fn resolve(base: &str, href: &str) -> String {
    let href = href.trim();
    if href.starts_with("http://") || href.starts_with("https://") {
        href.into()
    } else if href.starts_with('/') {
        format!("{}{}", origin(base), href)
    } else {
        let dir = base.rfind('/').map(|i| &base[..=i]).unwrap_or(base);
        format!("{}{}", dir, href)
    }
}

fn auth_header(c: &Creds) -> String {
    if !c.bearer.is_empty() {
        format!("Authorization: Bearer {}\n", c.bearer)
    } else if c.user.is_empty() {
        String::new()
    } else {
        format!("Authorization: Basic {}\n", base64(format!("{}:{}", c.user, c.pass).as_bytes()))
    }
}

pub struct Reply {
    pub status: u32,
    pub body: Vec<u8>,
    pub etag: String,
}

/// Join header lines with CRLF and *no* trailing terminator: libhttp appends
/// its own, and a stray extra line break would end the header section early
/// and leak "Connection: close" into the request body.
pub fn header_block(parts: &[&str]) -> String {
    let mut lines: Vec<&str> = Vec::new();
    for p in parts {
        lines.extend(p.split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.is_empty()));
    }
    lines.join("\r\n")
}

fn send(method: &str, url: &str, body: &str, ctype: &str, extra: &str, c: &Creds) -> Result<Reply, String> {
    let headers = header_block(&[&auth_header(c), extra]);
    let data = libhttp_client::request_with_headers(url, method, body.as_bytes(), ctype, &headers);
    let status = libhttp_client::last_status();
    let etag = libhttp_client::last_headers()
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case("etag").then(|| v.trim().into())
        })
        .unwrap_or_default();
    match data {
        Some(body) => Ok(Reply { status, body, etag }),
        None if status != 0 => Ok(Reply { status, body: Vec::new(), etag }),
        None => Err(format!("{} {}: no response (network/TLS error {})", method, url, libhttp_client::last_error())),
    }
}

fn describe(status: u32) -> String {
    match status {
        401 => "Authentication failed (401) – check user name and password".into(),
        403 => "Access denied (403)".into(),
        404 => "Not found (404) – check the URL".into(),
        s => format!("Server replied HTTP {}", s),
    }
}

fn parse_color(s: &str) -> u32 {
    let h = s.trim().trim_start_matches('#');
    if h.len() >= 6 {
        if let Ok(v) = u32::from_str_radix(&h[..6], 16) {
            return 0xFF00_0000 | v;
        }
    }
    0xFF4285F4
}

const PROPFIND_DISCOVER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:a="http://apple.com/ns/ical/">
<d:prop><d:displayname/><d:resourcetype/><d:current-user-principal/><c:calendar-home-set/><a:calendar-color/>
<c:supported-calendar-component-set/></d:prop></d:propfind>"#;

fn propfind(url: &str, depth: &str, c: &Creds) -> Result<Reply, String> {
    let r = send("PROPFIND", url, PROPFIND_DISCOVER, "application/xml; charset=utf-8", &format!("Depth: {}\n", depth), c)?;
    if r.status != 207 {
        return Err(describe(r.status));
    }
    Ok(r)
}

fn href_in(block: &str, outer: &str) -> Option<String> {
    let (a, b, _) = xml::find(block, outer)?;
    xml::text(&block[a..b], "href")
}

/// Find the calendars an account offers, starting from a server, principal or collection URL.
pub fn discover(url: &str, c: &Creds) -> Result<Vec<Found>, String> {
    let url = normalize_url(url);
    let first = propfind(&url, "0", c)?;
    let text = String::from_utf8_lossy(&first.body).into_owned();
    let resp = xml::all(&text, "response");
    if let Some(r) = resp.first() {
        // The URL itself is a calendar collection.
        if let Some((a, b, _)) = xml::find(r, "resourcetype") {
            if xml::has(&r[a..b], "calendar") {
                return Ok(alloc::vec![Found {
                    url: url.clone(),
                    name: xml::text(r, "displayname").filter(|n| !n.is_empty()).unwrap_or_else(|| "Calendar".into()),
                    color: xml::text(r, "calendar-color").map(|s| parse_color(&s)).unwrap_or(0xFF4285F4),
                }]);
            }
        }
    }
    let mut home = resp.iter().find_map(|r| href_in(r, "calendar-home-set"));
    if home.is_none() {
        let principal = resp
            .iter()
            .find_map(|r| href_in(r, "current-user-principal"))
            .ok_or_else(|| String::from("The server does not advertise a calendar home (is this a CalDAV URL?)"))?;
        let p = propfind(&resolve(&url, &principal), "0", c)?;
        let t = String::from_utf8_lossy(&p.body).into_owned();
        home = xml::all(&t, "response").iter().find_map(|r| href_in(r, "calendar-home-set"));
    }
    let home = resolve(&url, &home.ok_or_else(|| String::from("No calendar-home-set found"))?);
    let list = propfind(&home, "1", c)?;
    let t = String::from_utf8_lossy(&list.body).into_owned();
    let mut out = Vec::new();
    for r in xml::all(&t, "response") {
        let Some((a, b, _)) = xml::find(r, "resourcetype") else { continue };
        if !xml::has(&r[a..b], "calendar") {
            continue;
        }
        // Skip task-only / inbox collections when the component set is advertised.
        if let Some((sa, sb, _)) = xml::find(r, "supported-calendar-component-set") {
            if !r[sa..sb].to_ascii_uppercase().contains("VEVENT") {
                continue;
            }
        }
        let href = xml::text(r, "href").unwrap_or_default();
        out.push(Found {
            url: resolve(&home, &href),
            name: xml::text(r, "displayname").filter(|n| !n.is_empty()).unwrap_or_else(|| "Calendar".into()),
            color: xml::text(r, "calendar-color").map(|s| parse_color(&s)).unwrap_or(0xFF4285F4),
        });
    }
    if out.is_empty() {
        return Err("No event calendars found on this account".into());
    }
    Ok(out)
}

/// Collection tag; changes whenever anything in the calendar changes.
pub fn ctag(url: &str, c: &Creds) -> Option<String> {
    let body = r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:" xmlns:cs="http://calendarserver.org/ns/"><d:prop><cs:getctag/><d:sync-token/></d:prop></d:propfind>"#;
    let r = send("PROPFIND", url, body, "application/xml", "Depth: 0\n", c).ok()?;
    if r.status != 207 {
        return None;
    }
    let t = String::from_utf8_lossy(&r.body).into_owned();
    xml::text(&t, "getctag").or_else(|| xml::text(&t, "sync-token"))
}

pub fn fetch_all(url: &str, c: &Creds) -> Result<Vec<Resource>, String> {
    let body = r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
<d:prop><d:getetag/><c:calendar-data/></d:prop>
<c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"/></c:comp-filter></c:filter>
</c:calendar-query>"#;
    let r = send("REPORT", url, body, "application/xml; charset=utf-8", "Depth: 1\n", c)?;
    if r.status != 207 {
        return Err(describe(r.status));
    }
    let text = String::from_utf8_lossy(&r.body).into_owned();
    let mut out = Vec::new();
    for resp in xml::all(&text, "response") {
        let (Some(href), Some(ics)) = (xml::text(resp, "href"), xml::text(resp, "calendar-data")) else { continue };
        out.push(Resource {
            href: resolve(url, &href),
            etag: xml::text(resp, "getetag").unwrap_or_default(),
            ics,
        });
    }
    Ok(out)
}

/// Download an ICS subscription feed.
pub fn fetch_ics(url: &str, c: &Creds) -> Result<String, String> {
    let r = send("GET", &normalize_url(url), "", "", "Accept: text/calendar\n", c)?;
    if r.status / 100 != 2 {
        return Err(describe(r.status));
    }
    Ok(String::from_utf8_lossy(&r.body).into_owned())
}

/// Create or update a resource. Returns the new ETag (may be empty if the server omits it).
pub fn put(url: &str, ics: &str, etag: &str, c: &Creds) -> Result<String, String> {
    let cond = if etag.is_empty() { "If-None-Match: *\n".into() } else { format!("If-Match: {}\n", etag) };
    let r = send("PUT", url, ics, "text/calendar; charset=utf-8", &cond, c)?;
    match r.status {
        200 | 201 | 204 => Ok(r.etag),
        412 => Err("Conflict: the event was changed on the server".into()),
        s => Err(describe(s)),
    }
}

pub fn delete(url: &str, etag: &str, c: &Creds) -> Result<(), String> {
    let cond = if etag.is_empty() { String::new() } else { format!("If-Match: {}\n", etag) };
    let r = send("DELETE", url, "", "", &cond, c)?;
    match r.status {
        200 | 204 | 404 | 410 => Ok(()),
        s => Err(describe(s)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn b64() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"user:pw"), "dXNlcjpwdw==");
    }
    #[test]
    fn urls() {
        assert_eq!(resolve("https://h.example/dav/cal/", "/x/y.ics"), "https://h.example/x/y.ics");
        assert_eq!(resolve("https://h.example/dav/cal/", "y.ics"), "https://h.example/dav/cal/y.ics");
        assert_eq!(normalize_url("webcal://a/b.ics"), "https://a/b.ics");
        assert_eq!(parse_color("#FF8800FF"), 0xFFFF8800);
    }

    #[test]
    fn header_block_has_no_trailing_break() {
        let c = Creds { user: "u", pass: "p", bearer: "" };
        let h = header_block(&[&auth_header(&c), "If-Match: \"x\"\nDepth: 1\n"]);
        assert_eq!(h, "Authorization: Basic dTpw\r\nIf-Match: \"x\"\r\nDepth: 1");
        let b = Creds { user: "", pass: "", bearer: "tok" };
        assert_eq!(header_block(&[&auth_header(&b), ""]), "Authorization: Bearer tok");
    }
}
