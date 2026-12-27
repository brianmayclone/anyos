//! The lasting cookies as text for a file.
//!
//! One line for each: end, domain, path, marks, name and value, separated by
//! tabs, which no cookie contains. Several windows of Surf may use the file.
//! So each one only passes on its own changes and takes over those of others.

use super::{Cookie, CookieJar, SameSite, MAX_ALL};
use alloc::{string::String, vec::Vec};
use core::fmt::Write;

const HEAD: &str = "surf cookies 1";

impl CookieJar {
    /// Start with the cookies of a file.
    pub(crate) fn restore(&self, text: &str) {
        let known = read(text);
        self.with_entries(|entries, _| entries.list = known);
    }

    pub(crate) fn is_changed(&self) -> bool {
        self.with_entries(|entries, _| !entries.changed.is_empty())
    }

    /// The new content of a file that contains `text`.
    pub(crate) fn update(&self, text: &str) -> String {
        let mut known = read(text);
        self.with_entries(|entries, now| {
            let changed = core::mem::take(&mut entries.changed);
            let own = |cookie: &Cookie| changed.iter().any(|c| c.replaces(cookie));
            known.retain(|c| !own(c) && c.expires.is_some_and(|end| end > now));
            // What another window deleted or renewed.
            entries.list.retain(|c| c.expires.is_none() || own(c) || known.iter().any(|k| k.replaces(c)));
            for cookie in &known {
                match entries.list.iter().position(|c| c.replaces(cookie)) {
                    Some(i) if entries.list[i].expires.is_some() => entries.list[i] = cookie.clone(),
                    None if entries.list.len() < MAX_ALL => entries.list.push(cookie.clone()),
                    _ => {}
                }
            }
            known.extend(entries.list.iter().filter(|c| c.expires.is_some() && own(c)).cloned());
        });
        let mut out = String::from(HEAD);
        out.push('\n');
        for c in &known {
            let marks = [
                if c.host_only { 'h' } else { '-' },
                if c.secure { 's' } else { '-' },
                if c.http_only { 'n' } else { '-' },
                match c.same_site {
                    SameSite::None => 'n',
                    SameSite::Lax => 'l',
                    SameSite::Strict => 's',
                },
            ];
            let marks: String = marks.iter().collect();
            let _ = writeln!(out, "{}\t{}\t{}\t{marks}\t{}\t{}", c.expires.unwrap_or(0), c.host, c.path, c.name, c.value);
        }
        out
    }

    /// Forget everything. The file is up to the caller.
    pub(crate) fn clear(&self) {
        self.with_entries(|entries, _| {
            entries.changed.clear();
            entries.list.clear();
        });
    }
}

fn read(text: &str) -> Vec<Cookie> {
    let mut lines = text.lines();
    if lines.next() != Some(HEAD) {
        return Vec::new();
    }
    lines.filter_map(cookie).take(MAX_ALL).collect()
}

fn cookie(line: &str) -> Option<Cookie> {
    let mut parts = line.splitn(6, '\t');
    let mut next = || parts.next();
    let (end, host, path, marks, name, value) = (next()?, next()?, next()?, next()?, next()?, next()?);
    let marks: [u8; 4] = marks.as_bytes().try_into().ok()?;
    if host.is_empty() || !path.starts_with('/') || name.is_empty() {
        return None;
    }
    Some(Cookie {
        same_site: match marks[3] {
            b'n' => SameSite::None,
            b's' => SameSite::Strict,
            _ => SameSite::Lax,
        },
        host: host.into(),
        host_only: marks[0] == b'h',
        path: path.into(),
        name: name.into(),
        value: value.into(),
        secure: marks[1] == b's',
        http_only: marks[2] == b'n',
        expires: Some(end.parse().ok()?),
    })
}

#[cfg(test)]
mod tests {
    use super::super::*;

    fn window(text: &str) -> (CookieJar, Url) {
        let jar = CookieJar::new();
        jar.restore(text);
        (jar, parse_url("https://www.example.test/").ok().unwrap())
    }

    #[test]
    fn lasting_cookies_survive_with_all_their_limits() {
        let (jar, url) = window("");
        jar.store_from_headers(
            "Set-Cookie: login=a=b c; Domain=example.test; Path=/; Max-Age=99999999999; Secure; HttpOnly; SameSite=Strict\r\n\
             Set-Cookie: seen=1; Expires=Fri, 31 Dec 9999 23:59:59 GMT\r\nSet-Cookie: session=1\r\nSet-Cookie: old=1; Max-Age=0", &url);
        assert!(jar.is_changed());
        let text = jar.update("");
        assert!(!jar.is_changed());
        assert_eq!(text.lines().count(), 3, "{text}");
        let (again, _) = window(&text);
        let lasting = jar.with_entries(|e, _| e.list.iter().filter(|c| c.expires.is_some()).cloned().collect::<Vec<_>>());
        assert_eq!(again.with_entries(|e, _| e.list.clone()), lasting);
        assert_eq!(again.for_document(&url).document(None), "seen=1");
        assert_eq!(again.cookie_header("api.example.test", "/", true).as_deref(), Some("login=a=b c"));
    }

    #[test]
    fn two_windows_do_not_undo_each_others_changes() {
        let (one, url) = window("");
        one.store_from_headers("Set-Cookie: a=1; Max-Age=900\r\nSet-Cookie: b=1; Max-Age=900", &url);
        let file = one.update("");
        let (two, _) = window(&file);
        two.store_from_headers("Set-Cookie: a=2; Max-Age=900\r\nSet-Cookie: b=0; Max-Age=0", &url);
        let file = two.update(&file);
        one.store_from_headers("Set-Cookie: c=1; Max-Age=900\r\nSet-Cookie: s=1", &url);
        let file = one.update(&file);
        assert_eq!(one.for_document(&url).document(None), "a=2; c=1; s=1");
        assert_eq!(window(&file).0.for_document(&url).document(None), "a=2; c=1");
        one.clear();
        assert_eq!(one.for_document(&url).document(None), "");
    }

    #[test]
    fn damaged_files_do_no_harm() {
        for text in ["", "x", "surf cookies 1\nabc\n\n1\t2\t3\n4000000000\t\t/\th--l\ta\t1\n4000000000\te.test\t/\t\ta\t1\nx\te.test\t/\th--l\ta\t1"] {
            assert_eq!(window(text).0.with_entries(|e, _| e.list.len()), 0, "{text}");
        }
        assert_eq!(window("surf cookies 1\n4000000000\te.test\t/\th--l\ta\t1").0.with_entries(|e, _| e.list.len()), 1);
    }
}
