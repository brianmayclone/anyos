use libhttpwire::request::{base64, header, method_after, multipart, Field, Request};
use libhttpwire::response::{head_end, Head};
use libhttpwire::url::{Bad, Url};

fn url(text: &str) -> Url {
    Url::parse(text).unwrap()
}

#[test]
fn addresses() {
    let u = url("HTTPS://me%40home:a%3Ab@Example.org:8443/a/./b/../c?x=/../y#part");
    assert_eq!((u.https, u.host.as_str(), u.port), (true, "example.org", 8443));
    assert_eq!(u.target, "/a/c?x=/../y");
    assert_eq!(u.user.as_deref(), Some("me@home:a:b"));
    assert_eq!(u.text(), "https://example.org:8443/a/c?x=/../y");
    assert_eq!(url("example.org").text(), "http://example.org/");
    assert_eq!(url("example.org?q").target, "/?q");
    assert_eq!(url("http://[::1]:80/").authority(), "[::1]");
    assert_eq!(url("http://a/ä").target, "/%C3%A4");
    assert_eq!(url("http://a/../../x/..").target, "/");
    // The last @ separates, so nobody is led to another server.
    assert_eq!(url("http://good.org@evil.org/").host, "evil.org");
}

#[test]
fn addresses_that_are_none() {
    for bad in ["", "http://", "http:///x", "http://a:b/", "http://a:0/", "http://a:70000/", "http://a:+1/", "http://[::1", "http://[x]/", "http://[::1]x/", "http://a b/", "http://a/ HTTP/1.1", "http://a/\r\nX: y", "http://a\\b/"] {
        assert_eq!(Url::parse(bad), Err(Bad::Malformed), "{bad:?}");
    }
    assert_eq!(Url::parse("ftp://a/"), Err(Bad::Scheme("ftp".into())));
}

#[test]
fn redirects() {
    let u = url("https://a.org/x/y?q=1");
    for (to, at) in [
        ("z", "https://a.org/x/z"), ("/z", "https://a.org/z"), ("?r", "https://a.org/x/y?r"), ("../z z", "https://a.org/z%20z"),
        ("//b.org/", "https://b.org/"), ("http://b.org", "http://b.org/"), ("z#w", "https://a.org/x/z"),
    ] {
        assert_eq!(u.follow(to).unwrap().text(), at);
    }
    assert!(u.follow("/a\r\nb").is_err());
    assert_eq!(u.follow("file:///etc/passwd"), Err(Bad::Scheme("file".into())));
    assert!(u.same_server(&url("https://A.org:443/")));
    assert!(!u.same_server(&url("http://a.org/")) && !u.same_server(&url("https://a.org:1/")));
    assert_eq!([(301, "POST"), (303, "PUT"), (307, "POST"), (302, "HEAD"), (308, "PUT")].map(|(s, m)| method_after(s, m)), ["GET", "GET", "POST", "HEAD", "PUT"]);
}

#[test]
fn names_of_files() {
    assert_eq!(url("http://a/b/c.zip?x=/d").file_name(), Some("c.zip"));
    for none in ["http://a/", "http://a/b/", "http://a", "http://a/b\\..\\c"] {
        assert_eq!(url(none).file_name(), None);
    }
}

#[test]
fn heads_of_requests() {
    let u = url("http://a.org:81/x");
    let given = ["accept: text/html".to_string(), "User-Agent:".into(), "X-Empty;".into(), "Cookie: a=b".into()];
    let defaults = vec![("Authorization", "Basic x".to_string()), ("User-Agent", "u".into()), ("Accept", "*/*".into())];
    let mut r = Request { method: "GET", url: &u, headers: &given, defaults, foreign: false };
    assert_eq!(r.head(), "GET /x HTTP/1.1\r\nHost: a.org:81\r\nAuthorization: Basic x\r\naccept: text/html\r\nX-Empty:\r\nCookie: a=b\r\n\r\n");
    // Another server gets no secrets.
    r.foreign = true;
    assert_eq!(r.head(), "GET /x HTTP/1.1\r\nHost: a.org:81\r\naccept: text/html\r\nX-Empty:\r\n\r\n");
    let given = ["Host: other".to_string()];
    let mut r = Request { method: "GET", url: &u, headers: &given, defaults: vec![], foreign: false };
    assert_eq!(r.head(), "GET /x HTTP/1.1\r\nHost: other\r\n\r\n");
    r.foreign = true;
    assert_eq!(r.head(), "GET /x HTTP/1.1\r\nHost: a.org:81\r\n\r\n");
    for bad in ["", "x", ": y", "a b: c", "a: b\r\nc: d", "a\n: b"] {
        assert!(header(bad).is_none(), "{bad:?}");
    }
}

#[test]
fn forms() {
    assert_eq!(["", "a", "ab", "abc", "user:pass"].map(|t| base64(t.as_bytes())), ["", "YQ==", "YWI=", "YWJj", "dXNlcjpwYXNz"]);
    let fields = [
        Field { name: "a\"b".into(), data: b"1".to_vec(), file: None, kind: None },
        Field { name: "f".into(), data: b"\0".to_vec(), file: Some("x\r\ny".into()), kind: Some("image/png".into()) },
    ];
    let expected = "--B\r\nContent-Disposition: form-data; name=\"a%22b\"\r\n\r\n1\r\n--B\r\nContent-Disposition: form-data; name=\"f\"; filename=\"x%0D%0Ay\"\r\nContent-Type: image/png\r\n\r\n\0\r\n--B--\r\n";
    assert_eq!(multipart(&fields, "B"), expected.as_bytes());
}

fn head(text: &str) -> Head {
    assert_eq!(head_end(text.as_bytes()), Some(text.len()));
    Head::parse(text.as_bytes()).unwrap()
}

/// The content, however the network cuts the answer.
fn read(head: &Head, data: &[u8]) -> Option<(Vec<u8>, bool)> {
    let mut all = Vec::new();
    for size in 1..=data.len().max(1) {
        let mut body = head.body("GET")?;
        let mut out = Vec::new();
        for part in data.chunks(size) {
            body.feed(part, &mut out)?;
        }
        all.push((out, body.done()));
    }
    assert!(all.windows(2).all(|w| w[0] == w[1]));
    all.pop()
}

#[test]
fn answers() {
    let h = head("HTTP/1.1 200 OK\r\ncontent-length : 3\r\nX: a\r\nx:b\r\n\r\n");
    assert_eq!((h.version.as_str(), h.status), ("1.1", 200));
    assert_eq!(h.values("X").collect::<Vec<_>>(), ["a", "b"]);
    assert_eq!(read(&h, b"abcd"), Some((b"abc".to_vec(), true)));
    assert_eq!(read(&h, b"ab"), Some((b"ab".to_vec(), false)));
    assert!(h.body("HEAD").unwrap().done());
    assert!(head("HTTP/1.1 304 x\nContent-Length: 9\n\n").body("GET").unwrap().done());
    assert!(head("HTTP/1.0 200\r\n\r\n").body("GET").unwrap().may_end());
    assert_eq!(head_end(b"HTTP/1.1 200 OK\r\nA: b\r\n"), None);
    for bad in ["HTTP/2\r\n\r\n", "SSH-2.0-x\r\n\r\n", "HTTP/1.1 20 x\r\n\r\n", "\r\n\r\n"] {
        assert!(Head::parse(bad.as_bytes()).is_none(), "{bad:?}");
    }
    assert_eq!(head("HTTP/1.1 302 x\r\nLocation: /a\r\n\r\n").redirect(), Some("/a"));
    assert_eq!(head("HTTP/1.1 200 x\r\nLocation: /a\r\n\r\n").redirect(), None);
}

#[test]
fn chunks() {
    let h = head("HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip, Chunked\r\nContent-Length: 1\r\n\r\n");
    assert_eq!(read(&h, b"3\r\nabc\r\nA;x=y\r\n0123456789\r\n0\r\nT: x\r\n\r\nrest"), Some((b"abc0123456789".to_vec(), true)));
    assert_eq!(read(&h, b"3\r\nabc\r\n"), Some((b"abc".to_vec(), false)));
    for bad in [&b"\r\nabc"[..], b"x\r\n", b"3\r\nabcd\r\n", b"-1\r\n", b"11111111111111111\r\n"] {
        let mut body = h.body("GET").unwrap();
        assert!(body.feed(bad, &mut Vec::new()).is_none(), "{bad:?}");
    }
}

#[test]
fn lengths_that_contradict() {
    for bad in ["1\r\nContent-Length: 2", "1, 2", "-1", "+1", "x", ""] {
        assert!(head(&format!("HTTP/1.1 200 OK\r\nContent-Length: {bad}\r\n\r\n")).body("GET").is_none(), "{bad:?}");
    }
    assert!(head("HTTP/1.1 200 OK\r\nContent-Length: 1, 1\r\n\r\n").body("GET").is_some());
}
