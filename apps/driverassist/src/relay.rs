//! The relay over HTTPS. Only outgoing connections.
use alloc::{collections::VecDeque, format, string::String, vec, vec::Vec};
use anyos_std::{json::Value, process::Thread, sys};
use libassist::{
    end::Call,
    http::Response,
    relay::{Event, Events},
    service::{token, Service},
};
use libhttps::{exchange_with_timeouts, Timeouts};

use crate::lock::Lock;

/// Tests build the app for a relay on the computer with the virtual machine.
const ADDRESS: &str = match option_env!("ASSIST_RELAY") {
    Some(address) => address,
    None => "firebase",
};

/// Whether this is such a build.
pub const TEST: bool = ADDRESS.as_bytes()[0] == b'h';

/// A new stream begins after this time.
const STREAM: u32 = 300_000;
/// Without a sign of life for this time the connection counts as interrupted.
const QUIET: u32 = 75_000;

pub enum Failed {
    /// The relay does not allow it: the visit is over, or the number is wrong.
    No,
    /// It cannot be reached at present.
    Away,
}

fn service() -> Option<Service> {
    Service::new(ADDRESS)
}

/// Name, port, encryption, and the request itself.
fn request(method: &str, address: &str, accept: &str, body: &str) -> Option<(String, u16, bool, Vec<u8>)> {
    let secure = address.starts_with("https://");
    let rest = address.split_once("://")?.1;
    let (name, path) = rest.split_once('/')?;
    let (host, port) = match name.split_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (name, if secure { 443 } else { 80 }),
    };
    let head = format!(
        "{method} /{path} HTTP/1.1\r\nHost: {name}\r\nAccept: {accept}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    Some((host.into(), port, secure, [head.as_bytes(), body.as_bytes()].concat()))
}

fn exchange(method: &str, address: &str, body: &str) -> Result<Vec<u8>, Failed> {
    let (host, port, secure, request) = request(method, address, "*/*", body).ok_or(Failed::Away)?;
    let timeouts = Timeouts { resolve: 10_000, connect: 10_000, send: 60_000, receive: 90_000, total: 90_000 };
    let done = exchange_with_timeouts(&host, port, secure, &request, timeouts, |read| {
        let (mut response, mut out, mut buf) = (Response::default(), Vec::new(), [0; 4096]);
        while !response.done() {
            let n = read(&mut buf);
            if n <= 0 {
                break;
            }
            out.extend(response.feed(&buf[..n as usize]).ok_or("nonsense")?);
            if out.len() > 1 << 20 {
                return Err("too long");
            }
        }
        Ok((response.status, out))
    });
    match done {
        Ok((200..=299, body)) => Ok(body),
        // Too many requests are no refusal.
        Ok((400..=499, _)) if !matches!(done, Ok((408 | 429, _))) => Err(Failed::No),
        _ => Err(Failed::Away),
    }
}
fn post(address: &str, body: &str) -> Result<Value, Failed> {
    let answer = exchange("POST", address, body)?;
    core::str::from_utf8(&answer).ok().and_then(|t| Value::parse(t).ok()).ok_or(Failed::Away)
}

/// Lets this computer into one visit, for an hour at a time.
#[derive(Default)]
pub struct Pass {
    now: String,
    refresh: String,
}
impl Pass {
    fn new(custom: &str) -> Result<Self, Failed> {
        let (address, body) = service().ok_or(Failed::Away)?.sign_in(token(custom).ok_or(Failed::No)?);
        let answer = post(&address, &body)?;
        let text = |name: &str| answer[name].as_str().and_then(token).map(String::from).ok_or(Failed::Away);
        Ok(Self { now: text("idToken")?, refresh: text("refreshToken")? })
    }
    /// The part that is good for the whole visit.
    pub fn lasting(&self) -> &str {
        &self.refresh
    }
    /// From the lasting part. The first use renews the other one.
    pub fn again(lasting: &str) -> Option<Self> {
        Some(Self { now: String::new(), refresh: token(lasting)?.into() })
    }
    fn renew(&mut self) -> Result<(), Failed> {
        let (address, body) = service().ok_or(Failed::Away)?.renew(&self.refresh);
        let answer = post(&address, &body)?;
        self.now = answer["id_token"].as_str().and_then(token).ok_or(Failed::Away)?.into();
        Ok(())
    }
}

/// Tries again for a while, since networks come and go.
pub fn call(call: &Call, pass: &mut Pass) -> Result<(), Failed> {
    let service = service().ok_or(Failed::Away)?;
    let (mut pause, mut renewed) = (500, false);
    loop {
        match exchange(call.method, &service.place(&call.path, &pass.now, true), &call.body) {
            Ok(_) => return Ok(()),
            // The pass may have run out. A visit that is over stays closed.
            Err(Failed::No) if !renewed => {
                renewed = true;
                pass.renew()?;
                continue;
            }
            Err(Failed::Away) if pause < 8000 && !crate::state::ending() => anyos_std::process::sleep(pause),
            Err(why) => return Err(why),
        }
        pause *= 2;
    }
}

/// One step of the pairing. The last one gives a pass as well.
pub fn knock(place: &str, run: &str, step: u32, message: &[u8]) -> Result<(Vec<u8>, Option<Pass>), Failed> {
    let message = libassist::relay::encode(message);
    let body = format!("{{\"place\":\"{place}\",\"run\":\"{run}\",\"n\":{step},\"message\":\"{message}\"}}");
    let answer = post(&service().ok_or(Failed::Away)?.function("knock"), &body)?;
    let message = answer["message"].as_str().and_then(libassist::relay::decode).ok_or(Failed::Away)?;
    Ok((message, answer["token"].as_str().map(Pass::new).transpose()?))
}

/// What the streams have heard.
struct Heard {
    /// The stream that counts. Older ones end by themselves.
    current: u32,
    address: String,
    texts: VecDeque<(String, String)>,
    alive: u32,
    ended: bool,
    over: bool,
}
static HEARD: Lock<Heard> =
    Lock::new(Heard { current: 0, address: String::new(), texts: VecDeque::new(), alive: 0, ended: true, over: false });

/// Listens from now on to this path, and to nothing else.
pub fn listen(path: &str, pass: &mut Pass) {
    let Some(service) = service() else { return };
    if pass.now.is_empty() && pass.renew().is_err() {
        // `heard` says why.
        pass.now.clear();
    }
    HEARD.with(|h| {
        h.address = service.place(path, &pass.now, false);
        h.texts.clear();
        h.over = false;
        h.alive = sys::uptime_ms();
    });
    again();
}
/// The stream was refused. Goes on with a new pass if there is one.
pub fn listen_again(path: &str, pass: &mut Pass) -> Result<(), Failed> {
    pass.renew()?;
    let address = service().ok_or(Failed::Away)?.place(path, &pass.now, false);
    HEARD.with(|h| {
        h.address = address;
        h.over = false;
        h.alive = sys::uptime_ms();
    });
    again();
    Ok(())
}
fn again() {
    HEARD.with(|h| {
        h.current += 1;
        h.ended = false;
    });
    match Thread::spawn_with_stack(stream, 256 << 10, "assist-stream") {
        Ok(thread) => thread.detach(),
        Err(_) => HEARD.with(|h| h.ended = true),
    }
}

/// The next text with its path, if there is one. Keeps the stream going.
pub fn heard() -> Result<Option<(String, String)>, Failed> {
    let (text, over, ended, quiet) = HEARD.with(|h| {
        let quiet = sys::uptime_ms().wrapping_sub(h.alive) > QUIET;
        (h.texts.pop_front(), h.over, h.ended, quiet)
    });
    if text.is_some() {
        return Ok(text);
    }
    if over {
        return Err(Failed::No);
    }
    if quiet {
        return Err(Failed::Away);
    }
    if ended {
        anyos_std::process::sleep(1000);
        again();
    }
    Ok(None)
}

fn stream() {
    let (own, address) = HEARD.with(|h| (h.current, h.address.clone()));
    let status = follow(own, &address);
    HEARD.with(|h| {
        if h.current == own {
            h.ended = true;
            h.over |= matches!(status, Some(400..=499));
        }
    });
}
fn follow(own: u32, address: &str) -> Option<u16> {
    let (host, port, secure, request) = request("GET", address, "text/event-stream", "")?;
    let timeouts = Timeouts { resolve: 10_000, connect: 10_000, send: 30_000, receive: STREAM, total: STREAM };
    exchange_with_timeouts(&host, port, secure, &request, timeouts, |read| {
        let (mut response, mut events, mut buf) = (Response::default(), Events::default(), vec![0; 16 << 10]);
        loop {
            let n = read(&mut buf);
            if n <= 0 || response.done() {
                return Ok(response.status);
            }
            let body = response.feed(&buf[..n as usize]).ok_or("nonsense")?;
            if response.status >= 300 {
                return Ok(response.status);
            }
            let events = events.feed(&body).ok_or("nonsense")?;
            let goes_on = HEARD.with(|h| {
                if h.current != own {
                    return false;
                }
                h.alive = sys::uptime_ms();
                for event in events {
                    match event {
                        Event::Texts(texts) => h.texts.extend(texts),
                        Event::Alive => {}
                        Event::Over => h.over = true,
                    }
                }
                true
            });
            if !goes_on {
                return Ok(0);
            }
        }
    })
    .ok()
}
