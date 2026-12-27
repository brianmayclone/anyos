//! A visit over HTTP and the test relay `tests/assist/relay.py`. Started by
//! `tests/assist/protocol.sh`, which names the relay in ASSIST_RELAY.
use libassist::{
    end::{hex, place, End},
    message::{Answer, Request},
    pairing::{Developer, Fresh, Paired, Tester},
    relay::{decode, encode, Event, Events},
    ticket::Ticket,
};
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::{Child, Command, Stdio},
    time::Duration,
};

struct Relay(Child, u16);
impl Drop for Relay {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn relay() -> Relay {
    let path = std::env::var("ASSIST_RELAY").expect("run tests/assist/protocol.sh");
    let mut child = Command::new("python3").args([&path, "--secret", "desk", "--alive", "1", "--wait", "3"]).stdout(Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    Relay(child, line.trim().parse().unwrap())
}

fn open(port: u16, method: &str, path: &str, token: &str, accept: &str, body: &str) -> BufReader<TcpStream> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let path = if method == "POST" { path.into() } else { format!("{path}.json?auth={token}") };
    write!(s, "{method} /{path} HTTP/1.1\r\nHost: x\r\nAccept: {accept}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    BufReader::new(s)
}
fn head(s: &mut BufReader<TcpStream>) -> u16 {
    let mut first = String::new();
    s.read_line(&mut first).unwrap();
    let mut line = String::from("x");
    while !line.trim().is_empty() {
        line.clear();
        s.read_line(&mut line).unwrap();
    }
    first.split(' ').nth(1).unwrap().parse().unwrap()
}
fn call(port: u16, method: &str, path: &str, token: &str, body: &str) -> (u16, String) {
    let mut s = open(port, method, path, token, "*/*", body);
    let code = head(&mut s);
    let mut text = String::new();
    s.read_to_string(&mut text).unwrap();
    (code, text)
}

/// Listens to one path.
struct Ear(BufReader<TcpStream>, Events, VecDeque<(String, String)>);
impl Ear {
    fn new(port: u16, path: &str, token: &str) -> Self {
        let mut s = open(port, "GET", path, token, "text/event-stream", "");
        assert_eq!(head(&mut s), 200);
        Self(s, Events::default(), VecDeque::new())
    }
    fn next(&mut self) -> (String, String) {
        loop {
            if let Some(text) = self.2.pop_front() {
                return text;
            }
            let mut buf = [0; 4096];
            let n = self.0.read(&mut buf).unwrap();
            assert_ne!(n, 0);
            for event in self.1.feed(&buf[..n]).unwrap() {
                if let Event::Texts(texts) = event {
                    self.2.extend(texts);
                }
            }
        }
    }
}

/// One end with its network.
struct Side {
    port: u16,
    token: String,
    ear: Ear,
    end: End,
    messages: VecDeque<Vec<u8>>,
}
impl Side {
    fn new(port: u16, desk: bool, token: &str, run: &str, own: [u8; 32], once: [u8; 32], paired: &Paired) -> Self {
        let end = End::new(desk, run, own, once, paired);
        Self { port, token: token.into(), ear: Ear::new(port, end.listens(), token), end, messages: VecDeque::new() }
    }
    fn flush(&mut self) {
        for c in self.end.calls() {
            assert_eq!(call(self.port, c.method, &c.path, &self.token, &c.body).0, 204);
        }
    }
    /// Takes one piece from the relay.
    fn step(&mut self) {
        let (path, text) = self.ear.next();
        self.messages.extend(self.end.take(path.trim_start_matches('/'), &text).unwrap());
        self.flush();
    }
    fn send(&mut self, message: &[u8]) {
        self.end.send(message).unwrap();
        self.flush();
    }
    fn message(&mut self) -> Vec<u8> {
        while self.messages.is_empty() {
            self.step();
        }
        self.messages.pop_front().unwrap()
    }
}
/// Both ends of a new connection.
fn ends(port: u16, tokens: [&str; 2], run: &str, n: u8, tester: &Paired, desk: &Paired) -> (Side, Side) {
    let mut a = Side::new(port, false, tokens[0], run, [10; 32], [n; 32], tester);
    let mut b = Side::new(port, true, tokens[1], run, [20; 32], [n + 1; 32], desk);
    a.flush();
    b.flush();
    while !b.end.ready() {
        b.step();
        if !b.end.ready() {
            a.step();
        }
    }
    while !a.end.ready() {
        a.step();
    }
    (a, b)
}

fn fresh(n: u8) -> Fresh {
    Fresh { own: [n; 32], once: [n + 1; 32], scalar: [n + 2; 64] }
}
fn opened(ms: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    format!("{{\"until\":{}}}", now + ms)
}
fn field(json: &str, name: &str) -> String {
    json.split(&format!("\"{name}\": \"")).nth(1).unwrap().split('"').next().unwrap().into()
}
/// The token of a function becomes a pass for the database.
fn pass(port: u16, answer: &str) -> String {
    let body = format!("{{\"token\":\"{}\",\"returnSecureToken\":true}}", field(answer, "token"));
    field(&call(port, "POST", "v1/accounts:signInWithCustomToken", "", &body).1, "idToken")
}
fn desk(port: u16) -> String {
    pass(port, &call(port, "POST", "desk", "", "{\"secret\":\"desk\"}").1)
}
fn knock(port: u16, run: &str, n: u8, message: &[u8]) -> (u16, String) {
    let body = format!("{{\"place\":\"4827\",\"run\":\"{run}\",\"n\":{n},\"message\":\"{}\"}}", encode(message));
    call(port, "POST", "knock", "", &body)
}

/// Both sides from the number to a token. The desk answers from a thread.
fn pair(port: u16, desk: &str, typed: &str, link: [u8; 16]) -> Option<(Paired, Paired, String)> {
    let run = "a".repeat(32);
    let ticket = Ticket::read("4827 1930 6652").unwrap();
    assert_eq!(call(port, "PUT", "pair/4827/run", desk, &opened(60_000)).0, 204);
    let mut ear = Ear::new(port, "pair/4827/up", desk);
    let (token, name) = (desk.to_string(), run.clone());
    let at_desk = std::thread::spawn(move || {
        let put = |path: String, body: String| assert_eq!(call(port, "PUT", &path, &token, &body).0, 204);
        let first = decode(&ear.next().1).unwrap();
        let (developer, m) = Developer::new(&ticket, name.as_bytes(), &first, fresh(20)).unwrap();
        put(format!("pair/4827/down/{name}/p00000001"), format!("\"{}\"", encode(&m)));
        let (paired, m) = developer.finish(&decode(&ear.next().1).unwrap(), link).ok()?;
        // The new place has to be there before the tester learns its name.
        put(format!("{}/run", place(&link)), opened(60_000));
        put(format!("pair/4827/grant/{name}"), format!("{{\"link\":\"{}\"}}", hex(&link)));
        put(format!("pair/4827/down/{name}/p00000002"), format!("\"{}\"", encode(&m)));
        Some(paired)
    });
    let typed = Ticket::read(typed).unwrap();
    let (mut tester, first) = Tester::new(&typed, run.as_bytes(), fresh(10));
    let (_, answer) = knock(port, &run, 1, &first);
    let proof = tester.answer(&decode(&field(&answer, "message")).unwrap()).unwrap();
    let (code, answer) = knock(port, &run, 2, &proof);
    let at_desk = at_desk.join().unwrap();
    if code != 200 {
        assert!(at_desk.is_none());
        return None;
    }
    let paired = tester.finish(&decode(&field(&answer, "message")).unwrap()).unwrap();
    Some((paired, at_desk.unwrap(), pass(port, &answer)))
}

#[test]
fn a_visit_with_an_interruption() {
    let relay = relay();
    let port = relay.1;
    let desk = desk(port);
    let (at_a, at_b, guest) = pair(port, &desk, "4827 1930 6652", [0xc5; 16]).unwrap();
    let tokens = [&guest[..], &desk];

    // Several pieces.
    let (mut a, mut b) = ends(port, tokens, &"b1".repeat(16), 40, &at_a, &at_b);
    let load = Request::Load { permit: vec![1; 200], signature: vec![2; 384], driver: (0..400_000).map(|i| (i % 251) as u8).collect() };
    b.send(&load.write());
    assert_eq!(Request::read(&a.message()), Ok(load.clone()));
    a.send(&Answer::Done.write());
    assert_eq!(Answer::read(&b.message()), Ok(Answer::Done));

    // The tester's computer stops in the middle of the next driver.
    b.send(&load.write());
    a.step();
    drop((a, b));
    let (mut a, mut b) = ends(port, tokens, &"b2".repeat(16), 50, &at_a, &at_b);
    a.send(&Answer::Refused("the computer restarted".into()).write());
    assert_eq!(Answer::read(&b.message()), Ok(Answer::Refused("the computer restarted".into())));
    b.send(&Request::End.write());
    assert_eq!(Request::read(&a.message()), Ok(Request::End));

    // Afterwards nothing is left, and nobody gets in.
    let link = place(&[0xc5; 16]);
    for path in [&link[..], "pair/4827"] {
        assert_eq!(call(port, "DELETE", path, &desk, "").0, 204);
        assert_eq!(call(port, "GET", path, &desk, "").1, "null");
    }
    assert_eq!(call(port, "GET", &format!("{link}/down/{}", "b2".repeat(16)), &guest, "").0, 401);
}

#[test]
fn a_wrong_number_gives_no_token() {
    let relay = relay();
    let desk = desk(relay.1);
    assert!(pair(relay.1, &desk, "4827 1930 6653", [1; 16]).is_none());
}

#[test]
fn nothing_is_open_without_the_right_token() {
    let relay = relay();
    let port = relay.1;
    let desk = desk(port);
    let run = "a".repeat(32);
    assert_eq!(call(port, "POST", "desk", "", "{\"secret\":\"guess\"}").0, 403);
    // A place that is not open answers like a wrong number.
    assert_eq!(knock(port, &run, 1, b"x"), (403, "{\"error\": \"no\"}".into()));

    let (.., guest) = pair(port, &desk, "4827 1930 6652", [0xc5; 16]).unwrap();
    let (own, other) = (place(&[0xc5; 16]), place(&[0xd6; 16]));
    assert_eq!(call(port, "PUT", &format!("{other}/run"), &desk, &opened(60_000)).0, 204);
    let code = |method, path: &str, token: &str, body: &str| call(port, method, path, token, body).0;
    let up = format!("{own}/up/{run}/p00000001");
    let down = format!("{own}/down/{run}/p00000001");
    assert_eq!(code("PUT", &up, &guest, "\"AA\""), 204);
    assert_eq!(code("PUT", &down, &desk, "\"AA\""), 204);

    // Nobody without a token, wherever it is.
    let paths = ["", "pair", "pair/4827", "pair/4827/run", "links", &own[..], &up, &down];
    for token in ["", "desk", "null"] {
        for path in paths {
            for (method, body) in [("GET", ""), ("DELETE", ""), ("PUT", "\"AA\"")] {
                assert_eq!(code(method, path, token, body), 401, "{method} {path}");
            }
        }
    }
    // A guest only reads what is for it and only adds what is from it.
    for path in &paths[..7] {
        assert_eq!(code("GET", path, &guest, ""), 401, "{path}");
        assert_eq!(code("DELETE", path, &guest, ""), 401, "{path}");
    }
    assert_eq!(code("PUT", &up, &guest, "\"BB\""), 401, "it is there already");
    assert_eq!(code("PUT", &down, &guest, "\"BB\""), 401);
    for path in [&up, &down] {
        let foreign = path.replace(&own, &other);
        assert_eq!(code("GET", &foreign, &guest, ""), 401);
        assert_eq!(code("PUT", &foreign, &guest, "\"AA\""), 401);
    }
    let next = |n: u32| format!("{own}/up/{run}/p{n:08}");
    for body in ["5", "{\"a\":\"b\"}", "x", &format!("\"{}\"", "A".repeat(300 << 10))] {
        assert_eq!(code("PUT", &next(2), &guest, body), 401);
    }
    assert_eq!((2..80).filter(|&n| code("PUT", &next(n), &guest, "\"AA\"") == 204).count(), 63);
    assert_eq!(code("GET", &down, &guest, ""), 200);
    assert_eq!(code("DELETE", &down, &guest, ""), 204);

    // Its time is over.
    assert_eq!(code("PUT", &format!("{own}/run"), &desk, &opened(-1)), 204);
    assert_eq!(code("GET", &down, &guest, ""), 401);
    assert_eq!(code("PUT", &next(90), &guest, "\"AA\""), 401);
}
