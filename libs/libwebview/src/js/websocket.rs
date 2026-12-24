//! WebSocket objects and the RFC 6455 wire format.
//!
//! `new WebSocket(url[, protocols])` records a request. The host application
//! takes it, owns the connection on a thread of its own and reports what
//! happens as [`Event`]s, which run in the document context. What a page
//! sends is queued here until the host takes it.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use libjs::vm::native_fn;
use libjs::{JsValue, Vm};

use super::{arg_string, event_target, get_bridge, JsRuntime};
use crate::dom::Dom;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
/// Longest message accepted from a server.
const MAX_MESSAGE_BYTES: usize = 64 * 1024 * 1024;

/// A `new WebSocket(url)` call that waits for its connection.
#[derive(Clone)]
pub struct Connect {
    pub id: u64,
    /// Absolute `ws://` or `wss://` URL without a fragment.
    pub url: String,
    pub protocols: Vec<String>,
    /// Origin of the page, for the handshake.
    pub origin: String,
}

/// Something a page asked an existing connection to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Text(Vec<u8>),
    Binary(Vec<u8>),
    Close { code: Option<u16>, reason: String },
}

/// What happened on a connection.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Open { protocol: String },
    Text(String),
    Binary(Vec<u8>),
    /// The end of the connection. `failed` adds an `error` event before it.
    Closed { code: u16, reason: String, clean: bool, failed: bool },
}

impl Event {
    /// The end of a connection that broke or never came about.
    pub fn failure() -> Self {
        Self::Closed { code: 1006, reason: String::new(), clean: false, failed: true }
    }
}

struct Live {
    id: u64,
    target: JsValue,
    origin: String,
}

/// The sockets of one page.
#[derive(Default)]
pub(super) struct Sockets {
    connects: Vec<Connect>,
    commands: Vec<(u64, Command)>,
    live: Vec<Live>,
}

impl Sockets {
    pub(super) fn requests(&self) -> usize {
        self.connects.len() + self.commands.len()
    }
}

pub(super) fn constructor(vm: &mut Vm) -> JsValue {
    let parent = vm.get_global("window").get_property("EventTarget");
    let prototype = |value: &JsValue| match value {
        JsValue::Function(function) => function.borrow().prototype.clone(),
        _ => None,
    };
    let ctor = super::window::make_native_constructor(vm, "WebSocket", construct, prototype(&parent));
    if let Some(proto) = prototype(&ctor) {
        let mut proto = proto.borrow_mut();
        event_target::install(&mut proto);
        proto.set("send".into(), native_fn("send", send));
        proto.set("close".into(), native_fn("close", close));
        for (name, value) in [("CONNECTING", 0.0), ("OPEN", 1.0), ("CLOSING", 2.0), ("CLOSED", 3.0)] {
            proto.set(name.into(), JsValue::Number(value));
            ctor.set_property(name.into(), JsValue::Number(value));
        }
    }
    ctor
}

fn throw(vm: &mut Vm, message: &str, name: &str) -> JsValue {
    let error = super::window::exception::make(vm, message, name);
    vm.throw_native(error);
    JsValue::Undefined
}

/// The absolute WebSocket address for a constructor argument. `http` and
/// `https` stand for their WebSocket counterparts.
fn socket_url(vm: &mut Vm, argument: &str) -> Option<String> {
    let url = super::http::resolve_request_url(vm, argument);
    let url = url.split('#').next().unwrap_or("");
    let (scheme, rest) = url.split_once("://")?;
    let scheme = match scheme.to_ascii_lowercase().as_str() {
        "ws" | "http" => "ws",
        "wss" | "https" => "wss",
        _ => return None,
    };
    let host = rest.split(['/', '?']).next().unwrap_or("");
    if host.is_empty() || rest.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return None;
    }
    // A request target always starts with a slash.
    let slash = if rest[host.len()..].starts_with('/') { "" } else { "/" };
    Some(alloc::format!("{scheme}://{host}{slash}{}", &rest[host.len()..]))
}

fn is_token(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_graphic() && !b"()<>@,;:\\\"/[]?={}".contains(&b))
}

fn construct(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !vm.is_in_constructor_call() || args.is_empty() {
        vm.throw_native(vm.make_type_error("WebSocket requires new and a URL"));
        return JsValue::Undefined;
    }
    let argument = arg_string(vm, args, 0);
    let Some(url) = socket_url(vm, &argument) else {
        return throw(vm, "Invalid WebSocket URL", "SyntaxError");
    };
    let protocols: Vec<String> = match args.get(1) {
        None | Some(JsValue::Undefined) => Vec::new(),
        Some(JsValue::Array(list)) => list.borrow().to_dense_vec().iter().map(|v| v.to_js_string()).collect(),
        Some(_) => alloc::vec![arg_string(vm, args, 1)],
    };
    if protocols.iter().enumerate().any(|(i, p)| !is_token(p) || protocols[..i].contains(p)) {
        return throw(vm, "Invalid WebSocket protocol", "SyntaxError");
    }
    let target = vm.current_this.clone();
    let JsValue::Object(instance) = &target else {
        return JsValue::Undefined;
    };
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let mut obj = instance.borrow_mut();
    obj.internal_tag = Some("WebSocket".into());
    obj.set("url".into(), JsValue::String(url.clone().into()));
    for name in ["readyState", "bufferedAmount"] {
        obj.set(name.into(), JsValue::Number(0.0));
    }
    for name in ["protocol", "extensions"] {
        obj.set(name.into(), JsValue::String("".into()));
    }
    obj.set("binaryType".into(), JsValue::String("blob".into()));
    for name in ["onopen", "onmessage", "onerror", "onclose"] {
        obj.set(name.into(), JsValue::Null);
    }
    drop(obj);
    target.set_hidden_property("__webSocketId".into(), JsValue::Number(id as f64));
    let page = vm.get_global("location").get_property("href").to_js_string();
    let page_origin = match super::element::live_frame::origin(&page) {
        Some(_) => super::extract_origin(&page),
        None => "null".into(),
    };
    if let Some(bridge) = get_bridge(vm) {
        let mut sockets = bridge.sockets.borrow_mut();
        sockets.live.push(Live { id, target: target.clone(), origin: super::extract_origin(&url) });
        sockets.connects.push(Connect { id, url, protocols, origin: page_origin });
    }
    target
}

fn ready_state(target: &JsValue) -> u8 {
    target.get_property("readyState").to_number() as u8
}

fn queue(vm: &mut Vm, command: Command) {
    let id = vm.current_this.get_property("__webSocketId").to_number() as u64;
    if let Some(bridge) = get_bridge(vm) {
        bridge.sockets.borrow_mut().commands.push((id, command));
    }
}

fn send(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let state = ready_state(&vm.current_this);
    if state == 0 {
        return throw(vm, "The connection is not open yet", "InvalidStateError");
    }
    let value = args.first().cloned().unwrap_or(JsValue::Undefined);
    let command = if let Some(bytes) = super::http::buffer_bytes(&value) {
        Command::Binary(bytes)
    } else if let Some(blob) = super::window::blob_data(&value) {
        Command::Binary(blob.borrow().clone())
    } else {
        Command::Text(arg_string(vm, args, 0).into_bytes())
    };
    if state == 1 {
        queue(vm, command);
    }
    JsValue::Undefined
}

fn close(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let code = match args.first() {
        None | Some(JsValue::Undefined) => None,
        Some(value) => Some(value.to_number()),
    };
    if code.is_some_and(|code| code != 1000.0 && !(3000.0..5000.0).contains(&code)) {
        return throw(vm, "The close code must be 1000 or between 3000 and 4999", "InvalidAccessError");
    }
    let reason = match args.get(1) {
        None | Some(JsValue::Undefined) => String::new(),
        Some(_) => arg_string(vm, args, 1),
    };
    if reason.len() > 123 {
        return throw(vm, "The close reason is too long", "SyntaxError");
    }
    if ready_state(&vm.current_this) < 2 {
        vm.current_this.set_property("readyState".into(), JsValue::Number(2.0));
        // A reason needs a status in front of it.
        let code = code.map(|c| c as u16).or((!reason.is_empty()).then_some(1000));
        queue(vm, Command::Close { code, reason });
    }
    JsValue::Undefined
}

impl JsRuntime {
    pub(crate) fn pending_socket_requests(&self) -> usize {
        self.sockets.borrow().requests()
    }

    /// Connections that pages asked for since the last call.
    pub fn take_socket_connects(&mut self) -> Vec<Connect> {
        core::mem::take(&mut self.sockets.borrow_mut().connects)
    }

    /// Messages and closes for existing connections, in the order of the calls.
    pub fn take_socket_commands(&mut self) -> Vec<(u64, Command)> {
        core::mem::take(&mut self.sockets.borrow_mut().commands)
    }

    /// Run the handlers for something that happened on connection `id`.
    pub fn socket_event(&mut self, dom: &Dom, id: u64, event: Event) {
        let (target, origin) = {
            let mut sockets = self.sockets.borrow_mut();
            let Some(index) = sockets.live.iter().position(|s| s.id == id) else {
                return;
            };
            let found = (sockets.live[index].target.clone(), sockets.live[index].origin.clone());
            if matches!(event, Event::Closed { .. }) {
                sockets.live.remove(index);
            }
            found
        };
        // A page that closed its socket hears nothing but the end of it.
        if ready_state(&target) >= 2 && !matches!(event, Event::Closed { .. }) {
            return;
        }
        self.run_with_dom(dom, |engine| {
            let vm = engine.vm();
            let plain = |vm: &mut Vm, name: &str| {
                super::build_event_object(vm, name, &super::EventData::None, target.clone(), false, false)
            };
            let message = |vm: &mut Vm, data: JsValue| {
                let event = super::window::messages::event(vm, target.clone(), data);
                super::window::messages::set_field(&event, "origin", JsValue::String(origin.clone().into()));
                event
            };
            let mut events = Vec::new();
            match event {
                Event::Open { protocol } => {
                    target.set_property("readyState".into(), JsValue::Number(1.0));
                    target.set_property("protocol".into(), JsValue::String(protocol.into()));
                    events.push(("open", plain(vm, "open")));
                }
                Event::Text(text) => events.push(("message", message(vm, JsValue::String(text.into())))),
                Event::Binary(bytes) => {
                    let data = if target.get_property("binaryType").to_js_string() == "arraybuffer" {
                        super::fetch::snapshot_buffer(vm, &bytes)
                    } else {
                        super::window::make_blob_object(vm, bytes, String::new())
                    };
                    events.push(("message", message(vm, data)));
                }
                Event::Closed { code, reason, clean, failed } => {
                    target.set_property("readyState".into(), JsValue::Number(3.0));
                    if failed {
                        events.push(("error", plain(vm, "error")));
                    }
                    let event = plain(vm, "close");
                    event.set_property("code".into(), JsValue::Number(code as f64));
                    event.set_property("reason".into(), JsValue::String(reason.into()));
                    event.set_property("wasClean".into(), JsValue::Bool(clean));
                    events.push(("close", event));
                }
            }
            for (name, event) in events {
                vm.steps = 0;
                let previous = core::mem::replace(&mut vm.current_this, target.clone());
                event_target::dispatch_event(vm, name, event);
                vm.current_this = previous;
                vm.drain_microtasks();
            }
            JsValue::Undefined
        });
    }
}

// ═══════════════════════════════════════════════════════════
// Frames to the server
// ═══════════════════════════════════════════════════════════

/// Masking key counter — XORed with `ws_id` for per-connection uniqueness.
static MASK_COUNTER: AtomicU32 = AtomicU32::new(0x37A5_9C21);

/// Generate a pseudo-random 4-byte masking key.
/// Uses a simple LCG seeded with a global counter + the WS id.
fn next_mask_key(ws_id: u64) -> [u8; 4] {
    let step = |n: u32| n.wrapping_mul(1664525).wrapping_add(1013904223);
    let old = MASK_COUNTER.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| Some(step(n)))
        .unwrap_or_else(|n| n);
    let seed = step(old);
    let combined = seed ^ (ws_id as u32).wrapping_mul(2654435761);
    combined.to_le_bytes()
}

/// Encode a text (opcode 0x1) WebSocket frame, client-side masked (RFC 6455 §6.1).
pub fn encode_text_frame(data: &[u8], ws_id: u64) -> Vec<u8> {
    encode_frame(0x81, data, ws_id) // FIN=1, opcode=text
}

/// Encode a binary (opcode 0x2) WebSocket frame, client-side masked.
pub fn encode_binary_frame(data: &[u8], ws_id: u64) -> Vec<u8> {
    encode_frame(0x82, data, ws_id) // FIN=1, opcode=binary
}

/// Encode a close (opcode 0x8) frame with status code and reason.
/// Without a status the frame carries no payload (RFC 6455 §7.1.5).
pub fn encode_close_frame(code: Option<u16>, reason: &str, ws_id: u64) -> Vec<u8> {
    let mut payload: Vec<u8> = Vec::with_capacity(2 + reason.len());
    if let Some(code) = code {
        payload.extend_from_slice(&code.to_be_bytes());
        payload.extend_from_slice(reason.as_bytes());
    }
    encode_frame(0x88, &payload, ws_id) // FIN=1, opcode=close
}

/// Encode a pong (opcode 0xA) frame, echoing the ping payload.
pub fn encode_pong_frame(payload: &[u8], ws_id: u64) -> Vec<u8> {
    encode_frame(0x8A, payload, ws_id)
}

/// Core frame encoder — applies MASK bit and masking key to the payload.
fn encode_frame(first_byte: u8, payload: &[u8], ws_id: u64) -> Vec<u8> {
    let mask = next_mask_key(ws_id);
    let plen = payload.len();

    // Header size: 2 bytes + 2 or 8 bytes for extended length + 4 mask bytes.
    let header_len = if plen < 126 {
        2
    } else if plen < 65536 {
        4
    } else {
        10
    };
    let mut frame = Vec::with_capacity(header_len + 4 + plen);

    // Byte 0: FIN + opcode.
    frame.push(first_byte);

    // Byte 1: MASK=1 + payload length.
    if plen < 126 {
        frame.push(0x80 | plen as u8);
    } else if plen < 65536 {
        frame.push(0x80 | 126u8);
        frame.push((plen >> 8) as u8);
        frame.push((plen & 0xFF) as u8);
    } else {
        frame.push(0x80 | 127u8);
        for i in (0..8).rev() {
            frame.push(((plen >> (i * 8)) & 0xFF) as u8);
        }
    }

    // 4-byte masking key.
    frame.extend_from_slice(&mask);

    // Masked payload.
    for (i, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask[i % 4]);
    }

    frame
}

// ═══════════════════════════════════════════════════════════
// Frames from the server
// ═══════════════════════════════════════════════════════════

/// A complete message or control frame from the server.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    Text(String),
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Close { code: u16, reason: String },
}

/// Puts frames and fragmented messages together from arbitrary pieces.
#[derive(Default)]
pub struct Reader {
    buf: Vec<u8>,
    /// Collected fragments and whether they are text.
    message: Option<(bool, Vec<u8>)>,
}

impl Reader {
    /// Take received bytes. An error is the close status for a server that
    /// broke the protocol; the connection cannot be used any longer.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Vec<Incoming>, u16> {
        self.buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        let mut pos = 0;
        while let Some((first, start, len)) = self.header(pos)? {
            let end = start + len;
            if self.buf.len() < end {
                break;
            }
            let payload = self.buf[start..end].to_vec();
            pos = end;
            self.frame(first, payload, &mut out)?;
        }
        self.buf.drain(..pos);
        Ok(out)
    }

    /// First byte, payload start and payload length of the frame at `pos`.
    fn header(&self, pos: usize) -> Result<Option<(u8, usize, usize)>, u16> {
        let rest = &self.buf[pos..];
        if rest.len() < 2 {
            return Ok(None);
        }
        // Extensions were not negotiated and servers never mask.
        if rest[0] & 0x70 != 0 || rest[1] & 0x80 != 0 {
            return Err(1002);
        }
        let short = (rest[1] & 0x7F) as usize;
        let extra = match short { 126 => 2, 127 => 8, _ => 0 };
        if rest[0] & 0x08 != 0 && (extra != 0 || rest[0] & 0x80 == 0) {
            return Err(1002);
        }
        if rest.len() < 2 + extra {
            return Ok(None);
        }
        let len = match extra {
            0 => short as u64,
            _ => rest[2..2 + extra].iter().fold(0, |n, b| n << 8 | *b as u64),
        };
        let collected = self.message.as_ref().map_or(0, |(_, data)| data.len());
        if len > (MAX_MESSAGE_BYTES - collected) as u64 {
            return Err(1009);
        }
        Ok(Some((rest[0], pos + 2 + extra, len as usize)))
    }

    fn frame(&mut self, first: u8, payload: Vec<u8>, out: &mut Vec<Incoming>) -> Result<(), u16> {
        match first & 0x0F {
            0 => self.message.as_mut().ok_or(1002u16)?.1.extend_from_slice(&payload),
            kind @ (1 | 2) if self.message.is_none() => self.message = Some((kind == 1, payload)),
            8 => {
                out.push(match payload.len() {
                    0 => Incoming::Close { code: 1005, reason: String::new() },
                    1 => return Err(1002),
                    _ => Incoming::Close {
                        code: u16::from_be_bytes([payload[0], payload[1]]),
                        reason: String::from_utf8(payload[2..].to_vec()).map_err(|_| 1007u16)?,
                    },
                });
                return Ok(());
            }
            9 => {
                out.push(Incoming::Ping(payload));
                return Ok(());
            }
            10 => return Ok(()),
            _ => return Err(1002),
        }
        if first & 0x80 != 0 {
            if let Some((text, data)) = self.message.take() {
                out.push(match text {
                    true => Incoming::Text(String::from_utf8(data).map_err(|_| 1007u16)?),
                    false => Incoming::Binary(data),
                });
            }
        }
        Ok(())
    }
}

// ═══════════════════════════════════════════════════════════
// HTTP Upgrade handshake helpers
// ═══════════════════════════════════════════════════════════

/// Base64 character table.
const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encode bytes as base64 (no line wrapping).
pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i] as u32;
        let b1 = if i + 1 < input.len() {
            input[i + 1] as u32
        } else {
            0
        };
        let b2 = if i + 2 < input.len() {
            input[i + 2] as u32
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64[((triple >> 18) & 63) as usize] as char);
        out.push(B64[((triple >> 12) & 63) as usize] as char);
        out.push(if i + 1 < input.len() {
            B64[((triple >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if i + 2 < input.len() {
            B64[(triple & 63) as usize] as char
        } else {
            '='
        });
        i += 3;
    }
    out
}

/// Generate a random 16-byte nonce for the `Sec-WebSocket-Key` header.
/// Uses a simple LCG seeded by the current WS ID counter.
pub fn generate_ws_key(ws_id: u64) -> String {
    let mut bytes = [0u8; 16];
    let mut state: u64 = ws_id
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    for chunk in bytes.chunks_mut(8) {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let b = state.to_le_bytes();
        for (d, s) in chunk.iter_mut().zip(b.iter()) {
            *d = *s;
        }
    }
    base64_encode(&bytes)
}

/// Build the HTTP/1.1 Upgrade request for a WebSocket URL.
///
/// `ws_url` — the full `ws://` or `wss://` URL.
/// Returns `(host, port, path, is_tls, request_bytes, ws_key)`.
pub fn build_upgrade_request(
    ws_url: &str,
    ws_id: u64,
    protocols: &[String],
    origin: &str,
    cookie: Option<&str>,
) -> Option<(String, u16, String, bool, Vec<u8>, String)> {
    if [ws_url, origin, cookie.unwrap_or("")].iter().any(|part| part.contains(['\r', '\n'])) {
        return None;
    }
    // Parse ws[s]://host[:port]/path
    let (is_tls, after_scheme) = if ws_url.starts_with("wss://") {
        (true, &ws_url[6..])
    } else if ws_url.starts_with("ws://") {
        (false, &ws_url[5..])
    } else {
        return None;
    };

    let (host_port, path) = if let Some(p) = after_scheme.find('/') {
        (&after_scheme[..p], &after_scheme[p..])
    } else {
        (after_scheme, "/")
    };

    let (host, port) = if let Some(p) = host_port.rfind(':') {
        let maybe_port = &host_port[p + 1..];
        if maybe_port.bytes().all(|b| b.is_ascii_digit()) {
            let port: u16 = maybe_port.parse().unwrap_or(if is_tls { 443 } else { 80 });
            (&host_port[..p], port)
        } else {
            (host_port, if is_tls { 443 } else { 80 })
        }
    } else {
        (host_port, if is_tls { 443 } else { 80 })
    };

    let ws_key = generate_ws_key(ws_id);

    let mut req = String::new();
    req.push_str("GET ");
    req.push_str(path);
    req.push_str(" HTTP/1.1\r\nHost: ");
    // The port belongs to the header unless it is the default of the scheme.
    req.push_str(if port == if is_tls { 443 } else { 80 } { host } else { host_port });
    req.push_str("\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: ");
    req.push_str(&ws_key);
    req.push_str("\r\nSec-WebSocket-Version: 13\r\nOrigin: ");
    req.push_str(origin);
    req.push_str("\r\n");
    if let Some(cookie) = cookie {
        req.push_str("Cookie: ");
        req.push_str(cookie);
        req.push_str("\r\n");
    }

    if !protocols.is_empty() {
        req.push_str("Sec-WebSocket-Protocol: ");
        for (i, p) in protocols.iter().enumerate() {
            if i > 0 {
                req.push_str(", ");
            }
            req.push_str(p);
        }
        req.push_str("\r\n");
    }

    req.push_str("\r\n");

    Some((
        String::from(host),
        port,
        String::from(path),
        is_tls,
        req.into_bytes(),
        ws_key,
    ))
}

/// Check the answer to the upgrade request (RFC 6455 §4.1).
/// Returns the negotiated sub-protocol, empty when the server chose none.
pub fn parse_upgrade_response(headers: &str, ws_key: &str, offered: &[String]) -> Option<String> {
    let mut lines = headers.lines();
    let status = lines.next()?;
    if !status.starts_with("HTTP/1.1 101") {
        return None;
    }
    let header = |name: &str| {
        headers.lines().skip(1).filter_map(|line| line.split_once(':'))
            .find(|(key, _)| key.trim().eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim())
    };
    if !header("upgrade")?.eq_ignore_ascii_case("websocket")
        || !header("connection")?.split(',').any(|v| v.trim().eq_ignore_ascii_case("upgrade"))
        || header("sec-websocket-accept")? != accept_value(ws_key)
        // No extension was offered, so none may be used.
        || header("sec-websocket-extensions").is_some_and(|v| !v.is_empty())
    {
        return None;
    }
    match header("sec-websocket-protocol") {
        None => Some(String::new()),
        Some(chosen) => offered.iter().find(|p| *p == chosen).cloned(),
    }
}

/// Proof that the server understood the handshake for `ws_key`.
fn accept_value(ws_key: &str) -> String {
    let text = alloc::format!("{ws_key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    base64_encode(&super::webapi::sha1(text.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_joins_split_frames_and_fragments_around_control_frames() {
        let mut reader = Reader::default();
        // "Hel" + ping + "lo", then a binary message.
        let wire = b"\x01\x03Hel\x89\x01p\x80\x02lo\x82\x02\x00\xff";
        let mut seen = Vec::new();
        for byte in wire {
            seen.extend(reader.feed(&[*byte]).unwrap());
        }
        let expected = [
            Incoming::Ping(b"p".to_vec()),
            Incoming::Text("Hello".into()),
            Incoming::Binary(alloc::vec![0, 255]),
        ];
        assert_eq!(seen, expected);
        assert_eq!(Reader::default().feed(wire).unwrap(), expected);
        let long = [&[0x82, 126, 1, 0][..], &[7; 256]].concat();
        assert_eq!(reader.feed(&long).unwrap(), [Incoming::Binary(alloc::vec![7; 256])]);
        assert_eq!(reader.feed(b"\x88\x05\x03\xe8bye").unwrap(),
            [Incoming::Close { code: 1000, reason: "bye".into() }]);
    }

    #[test]
    fn reader_refuses_what_the_protocol_forbids() {
        for (wire, code) in [
            (&b"\xc1\x00"[..], 1002),                  // unknown extension
            (b"\x81\x80\0\0\0\0", 1002),              // masked by the server
            (b"\x80\x00", 1002),                       // continues nothing
            (b"\x09\x00", 1002),                       // fragmented ping
            (b"\x01\x00\x81\x00", 1002),               // message inside a message
            (b"\x81\x01\xff", 1007),                   // not UTF-8
            (b"\x82\x7f\xff\xff\xff\xff\xff\xff\xff\xff", 1009),
        ] {
            assert_eq!(Reader::default().feed(wire), Err(code), "{wire:?}");
        }
    }

    #[test]
    fn handshake_names_the_page_and_checks_the_answer() {
        let offered = ["chat".into()];
        let (host, port, path, tls, request, _) = build_upgrade_request(
            "ws://example.com:8080/a?b", 1, &offered, "https://page.example", Some("k=v")).unwrap();
        assert_eq!((host.as_str(), port, path.as_str(), tls), ("example.com", 8080, "/a?b", false));
        let request = String::from_utf8(request).unwrap();
        for line in ["Host: example.com:8080\r\n", "Origin: https://page.example\r\n", "Cookie: k=v\r\n"] {
            assert!(request.contains(line), "{request}");
        }
        assert!(build_upgrade_request("ws://a/\r\nX: y", 1, &[], "null", None).is_none());
        // Key and proof from RFC 6455 §1.3.
        let key = "dGhlIHNhbXBsZSBub25jZQ==";
        let answer = |accept: &str, extra: &str| alloc::format!("HTTP/1.1 101 Switching Protocols\r\n\
            upgrade: WebSocket\r\nConnection: keep-alive, Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n{extra}\r\n");
        let good = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";
        assert_eq!(parse_upgrade_response(&answer(good, ""), key, &offered).as_deref(), Some(""));
        assert_eq!(parse_upgrade_response(&answer(good, "Sec-WebSocket-Protocol: chat\r\n"), key, &offered).as_deref(), Some("chat"));
        assert_eq!(parse_upgrade_response(&answer(good, "Sec-WebSocket-Protocol: other\r\n"), key, &offered), None);
        assert_eq!(parse_upgrade_response(&answer("wrong", ""), key, &offered), None);
    }

    #[test]
    fn page_talks_to_its_socket_from_handlers_and_listeners() {
        let dom = crate::html::parse("<html><body><p id='output'></p></body></html>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.com/page", &[String::from("
            var log = [], socket = new WebSocket('/live#x', ['a', 'b']);
            var shape = socket instanceof EventTarget && WebSocket.OPEN === 1 && socket.CLOSED === 3
                && window.WebSocket === WebSocket;
            try { socket.send('early'); } catch (e) { log.push(e.name); }
            try { new WebSocket('ftp://x/'); } catch (e) { log.push(e.name); }
            try { socket.close(1001); } catch (e) { log.push(e.name); }
            socket.onopen = () => { log.push('open ' + socket.protocol); socket.send('hi'); socket.send(new Uint8Array([1, 2])); };
            socket.addEventListener('message', e => { log.push(typeof e.data === 'string' ? e.data + e.origin : 'blob' + e.data.size);
                document.getElementById('output').textContent = 'x'; socket.binaryType = 'arraybuffer'; });
            socket.addEventListener('message', e => { if (e.data instanceof ArrayBuffer) { log.push('buffer' + e.data.byteLength); socket.close(3000, 'done'); } });
            socket.onclose = e => log.push('close ' + e.code + e.reason + e.wasClean + socket.readyState);")]);
        let connects = runtime.take_socket_connects();
        assert_eq!(connects.len(), 1);
        let id = connects[0].id;
        assert_eq!((connects[0].url.as_str(), connects[0].origin.as_str()), ("wss://example.com/live", "https://example.com"));
        runtime.socket_event(&dom, id, Event::Open { protocol: "b".into() });
        assert_eq!(runtime.take_socket_commands(), [(id, Command::Text(b"hi".to_vec())), (id, Command::Binary(alloc::vec![1, 2]))]);
        runtime.socket_event(&dom, id, Event::Text("t".into()));
        assert!(!runtime.mutations.is_empty());
        runtime.socket_event(&dom, id, Event::Binary(alloc::vec![0; 4]));
        assert_eq!(runtime.take_socket_commands(), [(id, Command::Close { code: Some(3000), reason: "done".into() })]);
        runtime.socket_event(&dom, id, Event::Text("late".into()));
        runtime.socket_event(&dom, id, Event::Closed { code: 3000, reason: "done".into(), clean: true, failed: false });
        runtime.socket_event(&dom, id, Event::failure());
        runtime.eval_with_dom("log = log.join('|')", &dom);
        assert!(runtime.engine.vm().get_global("shape").to_boolean());
        assert_eq!(runtime.engine.vm().get_global("log").to_js_string(),
            "InvalidStateError|SyntaxError|InvalidAccessError|open b|twss://example.com|blobundefined|buffer4|close 3000donetrue3");
    }
}
