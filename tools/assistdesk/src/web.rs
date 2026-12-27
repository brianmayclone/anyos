//! What the internal page of the agents (`scripts/vm-live/remote.py`) and the
//! sessions ask for, on this computer only. A page of somebody else in a
//! browser here must not reach it: the name of the host has to be right, and a
//! change needs a header that such a page cannot send.
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::Arc,
    time::Duration,
};

use serde_json::{json, Value};

use crate::desk::Desk;

const BODY: usize = 3 << 20;

struct Asked {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}
impl Asked {
    fn read(stream: &TcpStream) -> Option<Self> {
        let mut input = BufReader::new(stream).take(16 << 10);
        let mut line = String::new();
        input.read_line(&mut line).ok()?;
        let mut words = line.split_whitespace();
        let (method, path) = (words.next()?.to_string(), words.next()?.to_string());
        let mut headers = Vec::new();
        loop {
            line.clear();
            if input.read_line(&mut line).ok()? == 0 {
                return None;
            }
            if line.trim().is_empty() {
                break;
            }
            let (name, value) = line.split_once(':')?;
            headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
        }
        let mut asked = Self { method, path, headers, body: Vec::new() };
        let size = asked.header("content-length").map_or(Some(0), |n| n.parse().ok()).filter(|&n| n <= BODY)?;
        input.set_limit(size as u64);
        input.read_to_end(&mut asked.body).ok()?;
        (asked.body.len() == size).then_some(asked)
    }
    /// None if it is there twice as well.
    fn header(&self, name: &str) -> Option<&str> {
        let mut all = self.headers.iter().filter(|h| h.0 == name);
        all.next().filter(|_| all.next().is_none()).map(|h| h.1.as_str())
    }
}

fn answer(asked: &Asked, desk: &Arc<Desk>, port: u16) -> (u16, &'static str, Vec<u8>) {
    let json_text = |v: Value| (200, "application/json", v.to_string().into_bytes());
    let no = |code| (code, "text/plain", Vec::new());
    let here = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if !asked.header("host").is_some_and(|h| here.iter().any(|n| n == h)) {
        return no(403);
    }
    let foreign = |h: &str| !here.iter().any(|n| h == format!("http://{n}"));
    if asked.header("origin").is_some_and(foreign) || asked.header("sec-fetch-site") == Some("cross-site") {
        return no(403);
    }
    let body: Value = serde_json::from_slice(&asked.body).unwrap_or_default();
    let result = |r: Result<Value, String>| json_text(r.unwrap_or_else(|e| json!({ "error": e })));
    match (asked.method.as_str(), asked.path.as_str()) {
        // The page shows these fields, so both change together.
        ("GET", "/api/state") => json_text(desk.state()),
        ("POST", "/api/tool") => {
            let done = desk.tool(asked.header("x-assist-key").unwrap_or(""), body["tool"].as_str().unwrap_or(""), &body["arguments"]);
            result(done.map(|text| json!({ "text": text })))
        }
        ("POST", _) if asked.header("x-assist-page") != Some("1") => no(403),
        ("POST", "/api/ticket") => result(desk.create(body["note"].as_str().unwrap_or(""), body["hours"].as_u64().unwrap_or(0))),
        ("POST", "/api/drivers") => result(desk.drivers(body["id"].as_str().unwrap_or(""), body["allowed"] == true)),
        ("POST", "/api/end") => {
            desk.end(body["id"].as_str().unwrap_or(""));
            json_text(json!({}))
        }
        _ => no(404),
    }
}

pub fn serve(listener: TcpListener, desk: Arc<Desk>) {
    let port = listener.local_addr().map_or(0, |a| a.port());
    for stream in listener.incoming().flatten() {
        let desk = desk.clone();
        std::thread::spawn(move || {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
            let (code, kind, body) = Asked::read(&stream).map_or((400, "text/plain", Vec::new()), |a| answer(&a, &desk, port));
            let head = format!(
                "HTTP/1.1 {code} -\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\
                 X-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\nReferrer-Policy: no-referrer\r\n\
                 Content-Security-Policy: default-src 'none'; frame-ancestors 'none'\r\n\r\n",
                body.len()
            );
            let _ = (&stream).write_all(&[head.as_bytes(), &body].concat());
        });
    }
}
