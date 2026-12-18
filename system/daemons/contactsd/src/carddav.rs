//! CardDAV client (RFC 6352) on top of libhttp: discovery, ETag listing,
//! multiget, PUT and DELETE. Only HTTPS URLs are accepted.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use libvcard::escape::base64_encode;
use libvcard::xml::{elements, has_element, href_in, inner, text_of, text_opt, xml_escape};

pub struct Client {
    auth: String,
}

pub struct Resp {
    pub status: u32,
    pub body: String,
    pub etag: String,
}

#[derive(Clone)]
pub struct Book {
    pub url: String,
    pub name: String,
}

pub struct Entry {
    pub href: String,
    pub etag: String,
}

pub struct Card {
    pub href: String,
    pub etag: String,
    pub text: String,
}

impl Client {
    pub fn new(user: &str, password: &str) -> Self {
        Self { auth: format!("Authorization: Basic {}\r\n", base64_encode(format!("{}:{}", user, password).as_bytes())) }
    }

    pub fn request(&self, method: &str, url: &str, body: &str, ctype: &str, headers: &str) -> Result<Resp, String> {
        if !url.starts_with("https://") {
            return Err(String::from("only https:// URLs are allowed"));
        }
        let h = format!("{}{}", self.auth, headers);
        let data = libhttp_client::request_with_headers(url, method, body.as_bytes(), ctype, &h);
        let status = libhttp_client::last_status();
        let etag = header(&libhttp_client::last_headers(), "etag");
        match data {
            Some(d) => Ok(Resp { status, body: String::from_utf8_lossy(&d).into_owned(), etag }),
            None if status != 0 => Ok(Resp { status, body: String::new(), etag }),
            None => Err(String::from("connection failed")),
        }
    }

    fn propfind(&self, url: &str, depth: u8, props: &str) -> Result<Vec<String>, String> {
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><d:propfind xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:carddav\"><d:prop>{}</d:prop></d:propfind>",
            props
        );
        let r = self.request("PROPFIND", url, &body, "application/xml; charset=utf-8", &format!("Depth: {}\r\n", depth))?;
        match r.status {
            200 | 207 => Ok(elements(&r.body, "response")),
            401 | 403 => Err(String::from("login failed (check user name and password)")),
            404 => Err(String::from("address book not found")),
            s => Err(format!("server answered HTTP {}", s)),
        }
    }

    /// Find all address books reachable from `url` (a book, a principal or a server root).
    pub fn discover(&self, url: &str) -> Result<Vec<Book>, String> {
        let origin = origin(url);
        let props = "<d:resourcetype/><d:displayname/><d:current-user-principal/><c:addressbook-home-set/>";
        let mut start = url.to_string();
        let mut resp = self.propfind(&start, 0, props);
        if resp.is_err() && url.trim_end_matches('/') == origin {
            // Bare host: use the well-known URI (RFC 6764).
            start = format!("{}/.well-known/carddav", origin);
            resp = self.propfind(&start, 0, props);
        }
        let resp = resp?;
        let first = resp.first().ok_or_else(|| String::from("empty answer"))?;
        if has_element(&inner(first, "resourcetype"), "addressbook") {
            return Ok(alloc::vec![Book { url: url.to_string(), name: text_of(first, "displayname") }]);
        }
        // principal -> home set -> books
        let mut home = href_in(first, "addressbook-home-set");
        if home.is_none() {
            let principal = href_in(first, "current-user-principal").ok_or_else(|| String::from("no address book found at this URL"))?;
            let r = self.propfind(&abs(&origin, &principal), 0, props)?;
            home = r.first().and_then(|x| href_in(x, "addressbook-home-set"));
        }
        let home = home.ok_or_else(|| String::from("server offers no address book home"))?;
        let r = self.propfind(&abs(&origin, &home), 1, "<d:resourcetype/><d:displayname/>")?;
        let mut books = Vec::new();
        for item in r {
            if has_element(&inner(&item, "resourcetype"), "addressbook") {
                if let Some(h) = text_opt(&item, "href") {
                    books.push(Book { url: abs(&origin, &h), name: text_of(&item, "displayname") });
                }
            }
        }
        if books.is_empty() {
            return Err(String::from("no address book found"));
        }
        Ok(books)
    }

    pub fn list(&self, book: &Book) -> Result<Vec<Entry>, String> {
        let r = self.propfind(&book.url, 1, "<d:getetag/><d:resourcetype/>")?;
        let mut out = Vec::new();
        for item in r {
            if has_element(&inner(&item, "resourcetype"), "collection") {
                continue;
            }
            if inner(&item, "status").contains(" 404") {
                continue;
            }
            let (Some(h), etag) = (text_opt(&item, "href"), text_of(&item, "getetag")) else { continue };
            if h.ends_with('/') {
                continue;
            }
            out.push(Entry { href: abs(&origin(&book.url), &h), etag });
        }
        Ok(out)
    }

    pub fn multiget(&self, book: &Book, hrefs: &[String]) -> Result<Vec<Card>, String> {
        let origin = origin(&book.url);
        let mut out = Vec::new();
        for chunk in hrefs.chunks(40) {
            let mut body = String::from(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?><c:addressbook-multiget xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:carddav\"><d:prop><d:getetag/><c:address-data/></d:prop>",
            );
            for h in chunk {
                body.push_str(&format!("<d:href>{}</d:href>", xml_escape(path_of(&origin, h))));
            }
            body.push_str("</c:addressbook-multiget>");
            let r = self.request("REPORT", &book.url, &body, "application/xml; charset=utf-8", "Depth: 1\r\n")?;
            if r.status != 207 && r.status != 200 {
                return Err(format!("multiget failed (HTTP {})", r.status));
            }
            for item in elements(&r.body, "response") {
                let text = text_of(&item, "address-data");
                let Some(h) = text_opt(&item, "href") else { continue };
                if text.is_empty() {
                    continue;
                }
                out.push(Card { href: abs(&origin, &h), etag: text_of(&item, "getetag"), text });
            }
        }
        Ok(out)
    }

    /// `etag = None` creates (fails if the resource exists); `Some` replaces that version.
    pub fn put(&self, url: &str, vcard: &str, etag: Option<&str>) -> Result<String, PushError> {
        let cond = match etag {
            Some(e) if !e.is_empty() => format!("If-Match: {}\r\n", e),
            Some(_) => String::new(),
            None => String::from("If-None-Match: *\r\n"),
        };
        let r = self.request("PUT", url, vcard, "text/vcard; charset=utf-8", &cond).map_err(PushError::Other)?;
        match r.status {
            200 | 201 | 204 => Ok(r.etag),
            412 | 409 => Err(PushError::Conflict),
            401 | 403 => Err(PushError::Other(String::from("write access denied"))),
            s => Err(PushError::Other(format!("PUT failed (HTTP {})", s))),
        }
    }

    pub fn delete(&self, url: &str, etag: &str) -> Result<(), PushError> {
        let cond = if etag.is_empty() { String::new() } else { format!("If-Match: {}\r\n", etag) };
        let r = self.request("DELETE", url, "", "", &cond).map_err(PushError::Other)?;
        match r.status {
            200 | 204 | 404 | 410 => Ok(()),
            412 => Err(PushError::Conflict),
            s => Err(PushError::Other(format!("DELETE failed (HTTP {})", s))),
        }
    }
}

pub enum PushError {
    Conflict,
    Other(String),
}

// ───────────────────────────── helpers ─────────────────────────────

fn header(headers: &str, name: &str) -> String {
    for l in headers.lines() {
        if let Some((k, v)) = l.split_once(':') {
            if k.trim().eq_ignore_ascii_case(name) {
                return v.trim().into();
            }
        }
    }
    String::new()
}

/// `https://host:port` of a URL.
pub fn origin(url: &str) -> String {
    let rest = url.strip_prefix("https://").unwrap_or(url);
    let host = rest.split('/').next().unwrap_or(rest);
    format!("https://{}", host)
}

fn abs(origin: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        href.into()
    } else if href.starts_with('/') {
        format!("{}{}", origin, href)
    } else {
        format!("{}/{}", origin, href)
    }
}

fn path_of<'a>(origin: &str, href: &'a str) -> &'a str {
    href.strip_prefix(origin).unwrap_or(href)
}

