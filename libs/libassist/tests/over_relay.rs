//! A visit over HTTP and the test relay `tests/assist/relay.py`. Started by
//! `tests/assist/protocol.sh`, which names the relay in ASSIST_RELAY.
use libassist::{
    link::Link,
    message::{Answer, Request},
    pairing::{Developer, Fresh, Paired, Tester},
    relay::{decode, encode, Event, Events, Inbox, Outbox},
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
    let mut child = Command::new("python3").args([&path, "--secret", "desk", "--alive", "1"]).stdout(Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    Relay(child, line.trim().parse().unwrap())
}

fn open(port: u16, method: &str, path: &str, desk: bool, accept: &str, body: &str) -> BufReader<TcpStream> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let auth = if desk { "?auth=desk" } else { "" };
    write!(s, "{method} /{path}.json{auth} HTTP/1.1\r\nHost: x\r\nAccept: {accept}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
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
fn call(port: u16, method: &str, path: &str, desk: bool, body: &str) -> (u16, String) {
    let mut s = open(port, method, path, desk, "*/*", body);
    let code = head(&mut s);
    let mut text = String::new();
    s.read_to_string(&mut text).unwrap();
    (code, text)
}

/// Listens to one path.
struct Ear(BufReader<TcpStream>, Events, VecDeque<(String, String)>);
impl Ear {
    fn new(port: u16, path: &str, desk: bool) -> Self {
        let mut s = open(port, "GET", path, desk, "text/event-stream", "");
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

/// One end of a connection below `base`.
struct End {
    port: u16,
    desk: bool,
    out: String,
    into: String,
    ear: Ear,
    outbox: Outbox,
    inbox: Inbox,
    link: Link,
    messages: VecDeque<Vec<u8>>,
}
impl End {
    fn new(port: u16, desk: bool, run: &str, own: [u8; 32], once: [u8; 32], paired: &Paired) -> Self {
        let place: String = paired.place.iter().map(|b| format!("{b:02x}")).collect();
        let path = |up: bool| format!("links/{place}/{}/{run}", if up { "up" } else { "down" });
        let ear = Ear::new(port, &path(desk), desk);
        let link = Link::new(!desk, own, once, paired.theirs);
        Self { port, desk, out: path(!desk), into: path(desk), ear, outbox: Outbox::default(), inbox: Inbox::default(), link, messages: VecDeque::new() }
    }
    fn flush(&mut self) {
        for (name, text) in self.outbox.pieces(&self.link.take()) {
            assert_eq!(call(self.port, "PUT", &format!("{}/{name}", self.out), self.desk, &format!("\"{text}\"")).0, 204);
        }
    }
    /// Takes one piece from the relay.
    fn step(&mut self) {
        let (path, text) = self.ear.next();
        let bytes = self.inbox.take(path.trim_start_matches('/'), &text).unwrap();
        self.messages.extend(self.link.receive(&bytes).unwrap());
        call(self.port, "DELETE", &format!("{}{path}", self.into), self.desk, "");
        self.flush();
    }
    fn send(&mut self, message: &[u8]) {
        self.link.send(message).unwrap();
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
fn ends(port: u16, run: &str, n: u8, tester: &Paired, desk: &Paired) -> (End, End) {
    let mut a = End::new(port, false, run, [10; 32], [n; 32], tester);
    let mut b = End::new(port, true, run, [20; 32], [n + 1; 32], desk);
    a.flush();
    b.flush();
    while !b.link.ready() {
        b.step();
        if !b.link.ready() {
            a.step();
        }
    }
    while !a.link.ready() {
        a.step();
    }
    (a, b)
}

fn fresh(n: u8) -> Fresh {
    Fresh { own: [n; 32], once: [n + 1; 32], scalar: [n + 2; 64] }
}
fn later() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() + 60_000
}

#[test]
fn a_visit_with_an_interruption() {
    let relay = relay();
    let port = relay.1;
    let ticket = Ticket::read("4827 1930 6652").unwrap();
    let run = encode(b"sixteen bytes :)");
    let opened = format!("{{\"id\":\"{run}\",\"until\":{}}}", later());
    assert_eq!(call(port, "PUT", "places/4827/run", true, &opened).0, 204);

    // Pairing.
    let id = decode(&run).unwrap();
    let (up, down) = ("places/4827/up/00000000000000aa", "places/4827/down/00000000000000aa");
    let put = |path: &str, desk, n: u32, m: &[u8]| {
        let path = format!("{path}/{}", libassist::relay::piece(n));
        assert_eq!(call(port, "PUT", &path, desk, &format!("\"{}\"", encode(m))).0, 204);
    };
    let (mut tester, first) = Tester::new(&ticket, &id, fresh(10));
    put(up, false, 1, &first);
    let mut at_desk = Ear::new(port, up, true);
    let mut at_tester = Ear::new(port, down, false);
    let (developer, m) = Developer::new(&ticket, &id, &decode(&at_desk.next().1).unwrap(), fresh(20)).unwrap();
    put(down, true, 1, &m);
    put(up, false, 2, &tester.answer(&decode(&at_tester.next().1).unwrap()).unwrap());
    let (at_b, m) = developer.finish(&decode(&at_desk.next().1).unwrap(), [0xc5; 16]).unwrap();
    // The new place has to be there before the tester learns its name.
    let place = "links/c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5";
    assert_eq!(call(port, "PUT", &format!("{place}/run"), true, &opened).0, 204);
    put(down, true, 2, &m);
    let at_a = tester.finish(&decode(&at_tester.next().1).unwrap()).unwrap();

    // Several pieces.
    let (mut a, mut b) = ends(port, "00000000000000b1", 40, &at_a, &at_b);
    let load = Request::Load { permit: vec![1; 200], signature: vec![2; 384], driver: (0..400_000).map(|i| (i % 251) as u8).collect() };
    b.send(&load.write());
    assert_eq!(Request::read(&a.message()), Ok(load.clone()));
    a.send(&Answer::Done.write());
    assert_eq!(Answer::read(&b.message()), Ok(Answer::Done));

    // The tester's computer stops in the middle of the next driver.
    b.send(&load.write());
    a.step();
    drop((a, b));
    let (mut a, mut b) = ends(port, "00000000000000b2", 50, &at_a, &at_b);
    a.send(&Answer::Refused("the computer restarted".into()).write());
    assert_eq!(Answer::read(&b.message()), Ok(Answer::Refused("the computer restarted".into())));
    b.send(&Request::End.write());
    assert_eq!(Request::read(&a.message()), Ok(Request::End));

    // Afterwards nothing is left, and nobody gets in.
    for path in [place, "places/4827"] {
        assert_eq!(call(port, "DELETE", path, true, "").0, 204);
        assert_eq!(call(port, "GET", path, true, "").1, "null");
        assert_eq!(call(port, "GET", &format!("{path}/run"), false, "").0, 401);
    }
}

#[test]
fn the_relay_keeps_its_rules() {
    let relay = relay();
    let port = relay.1;
    let piece = "places/4827/up/00000000000000aa/p00000001";
    let code = |method, path: &str, desk, body: &str| call(port, method, path, desk, body).0;
    // Nothing without a ticket, and only the desk makes one.
    assert_eq!(code("PUT", piece, false, "\"AA\""), 401);
    let opened = |until: u128| format!("{{\"id\":\"AA\",\"until\":{until}}}");
    assert_eq!(code("PUT", "places/4827/run", false, &opened(later())), 401);
    assert_eq!(code("PUT", "places/4827/run", true, &opened(later())), 204);
    assert_eq!(code("GET", "places/4827/run", false, ""), 200);
    assert_eq!(code("PUT", piece, false, "\"AA\""), 204);
    // What waits cannot be replaced, and nothing can be listed or removed as a whole.
    assert_eq!(code("PUT", piece, false, "\"BB\""), 401);
    for path in ["", "places", "places/4827", "links", "places/4827/up"] {
        assert_eq!(code("GET", path, false, ""), 401, "{path}");
        assert_eq!(code("DELETE", path, false, ""), 401, "{path}");
    }
    for body in ["5", "{\"a\":\"b\"}", "x", &format!("\"{}\"", "A".repeat(300 << 10))] {
        assert_eq!(code("PUT", "places/4827/up/00000000000000aa/p00000002", false, body), 401);
    }
    let full = (2..80).filter(|n| code("PUT", &format!("places/4827/up/00000000000000aa/p{n:08}"), false, "\"AA\"") == 204);
    assert_eq!(full.count(), 63);
    // Its time is over.
    assert_eq!(code("PUT", "places/4827/run", true, &opened(1)), 204);
    assert_eq!(code("GET", "places/4827/run", false, ""), 401);
}
