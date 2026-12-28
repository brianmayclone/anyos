//! Google OAuth 2.0 (authorization code + PKCE, loopback redirect, RFC 8252).
//!
//! The browser flow runs on a worker thread; the UI polls [`poll`]. Access
//! tokens stay in memory, the refresh token becomes the calendar's secret
//! (kept in the keyring). Client credentials are never part of the source:
//! they come from `$HOME/.calendar/oauth.conf`, `/System/etc/calendar/oauth.conf`
//! or `/System/etc/anymail/oauth.conf` (`google_client_id=`, `google_client_secret=`).
use alloc::{format, string::String, vec::Vec};
use anyos_std::json::Value;
use core::sync::atomic::{AtomicBool, Ordering};

const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const SCOPE: &str = "https://www.googleapis.com/auth/calendar";
pub const CALDAV_ROOT: &str = "https://apidata.googleusercontent.com/caldav/v2/";
const LOGIN_TIMEOUT_MS: u32 = 300_000;
const EXPIRY_MARGIN_MS: u32 = 60_000;

#[derive(Clone)]
pub struct Grant {
    pub email: String,
    pub access: String,
    pub refresh: String,
}

pub enum Poll {
    Idle,
    Waiting,
    Done(Grant),
    Failed(String),
}

enum Phase {
    Idle,
    Waiting,
    Done(Grant),
    Failed(String),
}

struct Cached {
    email: String,
    access: String,
    expires_at: u32,
}

static LOCK: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
static mut PHASE: Phase = Phase::Idle;
static mut EMAIL: String = String::new();
static mut CACHE: Vec<Cached> = Vec::new();

fn lock() {
    while LOCK.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        core::hint::spin_loop();
    }
}
fn unlock() {
    LOCK.store(false, Ordering::Release);
}
fn phase() -> &'static mut Phase {
    unsafe { &mut *core::ptr::addr_of_mut!(PHASE) }
}
fn cache() -> &'static mut Vec<Cached> {
    unsafe { &mut *core::ptr::addr_of_mut!(CACHE) }
}
fn now() -> u32 {
    anyos_std::sys::uptime_ms()
}

// ── Client registration ────────────────────────────────────────────────────

pub struct Client {
    pub id: String,
    pub secret: String,
}

/// Parse `key=value` lines and pick the Google client registration.
pub fn parse_conf(text: &str) -> Client {
    let mut c = Client { id: String::new(), secret: String::new() };
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "google_client_id" => c.id = v.trim().into(),
                "google_client_secret" => c.secret = v.trim().into(),
                _ => {}
            }
        }
    }
    c
}

pub fn user_conf_path() -> String {
    let mut buf = [0u8; 256];
    let n = anyos_std::env::get("HOME", &mut buf);
    let home = if n == u32::MAX || n == 0 { "/tmp" } else { core::str::from_utf8(&buf[..n as usize]).unwrap_or("/tmp") };
    format!("{}/.calendar/oauth.conf", home)
}

pub fn client() -> Client {
    let user = user_conf_path();
    for path in [user.as_str(), "/System/etc/calendar/oauth.conf", "/System/etc/anymail/oauth.conf"] {
        if let Ok(bytes) = anyos_std::fs::read_to_vec(path) {
            let c = parse_conf(&String::from_utf8_lossy(&bytes));
            if !c.id.is_empty() {
                return c;
            }
        }
    }
    Client { id: String::new(), secret: String::new() }
}

// ── Encoding helpers ───────────────────────────────────────────────────────

pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3 / 2);
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() + 0 {
            if let (Some(h), Some(l)) = ((b[i + 1] as char).to_digit(16), (b[i + 2] as char).to_digit(16)) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn base64url(data: &[u8]) -> String {
    let mut s = crate::caldav::base64(data).replace('+', "-").replace('/', "_");
    while s.ends_with('=') {
        s.pop();
    }
    s
}

fn random_token(len: usize) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
    let mut raw = [0u8; 64];
    let n = len.min(raw.len());
    anyos_std::sys::random(&mut raw[..n]);
    raw[..n].iter().map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char).collect()
}

fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

// ── Public API ─────────────────────────────────────────────────────────────

/// Start the browser login on a worker thread.
pub fn start_login(email: &str) -> Result<(), String> {
    if client().id.is_empty() {
        return Err("No Google client ID set up – see docs/calendar.md (oauth.conf).".into());
    }
    lock();
    if matches!(phase(), Phase::Waiting) {
        unlock();
        return Err("A sign-in is already in progress.".into());
    }
    *phase() = Phase::Waiting;
    unsafe { *core::ptr::addr_of_mut!(EMAIL) = email.into() };
    CANCEL.store(false, Ordering::Release);
    unlock();
    match anyos_std::process::Thread::spawn_with_stack(login_worker, 512 * 1024, "calendar-oauth") {
        Ok(h) => {
            core::mem::forget(h);
            Ok(())
        }
        Err(_) => {
            lock();
            *phase() = Phase::Idle;
            unlock();
            Err("Could not start the sign-in thread.".into())
        }
    }
}

pub fn cancel_login() {
    CANCEL.store(true, Ordering::Release);
}

/// Sign-in state; `Done` and `Failed` are reported once.
pub fn poll() -> Poll {
    lock();
    let out = match phase() {
        Phase::Idle => Poll::Idle,
        Phase::Waiting => Poll::Waiting,
        Phase::Done(g) => Poll::Done(g.clone()),
        Phase::Failed(m) => Poll::Failed(m.clone()),
    };
    if matches!(out, Poll::Done(_) | Poll::Failed(_)) {
        *phase() = Phase::Idle;
    }
    unlock();
    out
}

/// A valid access token for `email`, refreshing with `refresh` when needed.
/// Runs on the sync worker thread.
pub fn access_token(email: &str, refresh: &str) -> Result<String, String> {
    let key = email.to_ascii_lowercase();
    lock();
    let hit = cache().iter().find(|t| t.email == key).map(|t| (t.access.clone(), t.expires_at));
    unlock();
    if let Some((a, exp)) = hit {
        if !a.is_empty() && now().wrapping_add(EXPIRY_MARGIN_MS) < exp {
            return Ok(a);
        }
    }
    if refresh.is_empty() {
        return Err("Not signed in – open the calendar settings and sign in with Google again.".into());
    }
    let c = client();
    let mut body = format!(
        "client_id={}&grant_type=refresh_token&refresh_token={}",
        percent_encode(&c.id),
        percent_encode(refresh)
    );
    if !c.secret.is_empty() {
        body.push_str(&format!("&client_secret={}", percent_encode(&c.secret)));
    }
    let t = token_request(&body)?;
    remember(email, &t.access, t.expires_in);
    Ok(t.access)
}

fn remember(email: &str, access: &str, expires_in_s: u32) {
    let key = email.to_ascii_lowercase();
    let expires_at = now().saturating_add(expires_in_s.saturating_mul(1000));
    lock();
    let c = cache();
    match c.iter_mut().find(|t| t.email == key) {
        Some(t) => {
            t.access = access.into();
            t.expires_at = expires_at;
        }
        None => c.push(Cached { email: key, access: access.into(), expires_at }),
    }
    unlock();
}

// ── Worker ─────────────────────────────────────────────────────────────────

pub struct Tokens {
    pub access: String,
    pub refresh: String,
    pub expires_in: u32,
}

fn token_request(body: &str) -> Result<Tokens, String> {
    let resp = libhttp_client::post(TOKEN_URL, body.as_bytes(), "application/x-www-form-urlencoded");
    let Some(resp) = resp else {
        return Err(format!("Token request failed (HTTP {}).", libhttp_client::last_status()));
    };
    parse_token_response(&String::from_utf8_lossy(&resp))
}

pub fn parse_token_response(text: &str) -> Result<Tokens, String> {
    let json = Value::parse(text).map_err(|_| String::from("Unreadable token response."))?;
    if let Some(err) = json["error"].as_str() {
        return Err(format!("{}: {}", err, clip(json["error_description"].as_str().unwrap_or(""), 200)));
    }
    let access = json["access_token"].as_str().unwrap_or("");
    if access.is_empty() {
        return Err("The token response had no access token.".into());
    }
    Ok(Tokens {
        access: access.into(),
        refresh: json["refresh_token"].as_str().unwrap_or("").into(),
        expires_in: json["expires_in"].as_i64().unwrap_or(3600).max(0) as u32,
    })
}

fn finish(r: Result<Grant, String>) {
    lock();
    *phase() = match r {
        Ok(g) => Phase::Done(g),
        Err(m) => Phase::Failed(m),
    };
    unlock();
}

fn login_worker() {
    let email = unsafe { (*core::ptr::addr_of!(EMAIL)).clone() };
    finish(run_login(&email));
    anyos_std::process::kill(anyos_std::process::getpid());
    loop {
        core::hint::spin_loop();
    }
}

fn run_login(email: &str) -> Result<Grant, String> {
    let cfg = client();
    if cfg.id.is_empty() {
        return Err("OAuth client ID missing.".into());
    }
    let verifier = random_token(64);
    let challenge = base64url(&libtls::crypto::sha256::sha256(verifier.as_bytes()));
    let state = random_token(24);

    let mut listener = u32::MAX;
    let mut port = 0u16;
    let mut seed = [0u8; 2];
    for _ in 0..20 {
        anyos_std::sys::random(&mut seed);
        let cand = 49152 + (u16::from_le_bytes(seed) % 16000);
        let id = anyos_std::net::tcp_listen(cand, 2);
        if id != u32::MAX {
            listener = id;
            port = cand;
            break;
        }
    }
    if listener == u32::MAX {
        return Err("Could not open a local port for the sign-in redirect.".into());
    }
    let redirect = format!("http://127.0.0.1:{}/", port);
    let url = format!(
        "{}?client_id={}&response_type=code&redirect_uri={}&scope={}&state={}&code_challenge={}\
         &code_challenge_method=S256&login_hint={}&access_type=offline&prompt=consent",
        AUTH_URL,
        percent_encode(&cfg.id),
        percent_encode(&redirect),
        percent_encode(SCOPE),
        state,
        challenge,
        percent_encode(email)
    );
    anyos_std::process::launch_app("/Applications/Surf.app", &format!("Surf {}", url));
    let result = wait_for_redirect(listener, &state);
    anyos_std::net::tcp_close(listener);
    let code = result?;

    let mut body = format!(
        "client_id={}&grant_type=authorization_code&code={}&redirect_uri={}&code_verifier={}",
        percent_encode(&cfg.id),
        percent_encode(&code),
        percent_encode(&redirect),
        verifier
    );
    if !cfg.secret.is_empty() {
        body.push_str(&format!("&client_secret={}", percent_encode(&cfg.secret)));
    }
    let t = token_request(&body)?;
    if t.refresh.is_empty() {
        return Err("Google returned no refresh token. Remove the app's access in your Google account and sign in again.".into());
    }
    remember(email, &t.access, t.expires_in);
    Ok(Grant { email: email.into(), access: t.access, refresh: t.refresh })
}

fn wait_for_redirect(listener: u32, state: &str) -> Result<String, String> {
    let start = now();
    while now().wrapping_sub(start) < LOGIN_TIMEOUT_MS {
        if CANCEL.load(Ordering::Acquire) {
            return Err("Sign-in cancelled.".into());
        }
        let (sock, _ip, _port) = anyos_std::net::tcp_accept_nowait(listener);
        if sock == u32::MAX {
            anyos_std::process::sleep(150);
            continue;
        }
        let request = read_request(sock);
        let outcome = parse_redirect(&request, state);
        let (status, body) = match &outcome {
            Redirect::Ignore => ("404 Not Found", "Not found."),
            Redirect::Code(_) => ("200 OK", "<html><body style=\"font-family:sans-serif\"><h3>Calendar</h3><p>Sign-in complete. You can close this window.</p></body></html>"),
            Redirect::Error(_) => ("200 OK", "<html><body style=\"font-family:sans-serif\"><h3>Calendar</h3><p>Sign-in failed. You can close this window.</p></body></html>"),
        };
        let msg = format!(
            "HTTP/1.1 {}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            status,
            body.len(),
            body
        );
        anyos_std::net::tcp_send_all(sock, msg.as_bytes());
        anyos_std::process::sleep(100);
        anyos_std::net::tcp_close(sock);
        match outcome {
            Redirect::Ignore => continue,
            Redirect::Code(c) => return Ok(c),
            Redirect::Error(e) => return Err(e),
        }
    }
    Err("Sign-in timed out.".into())
}

fn read_request(sock: u32) -> String {
    let mut data: Vec<u8> = Vec::new();
    let mut buf = [0u8; 1024];
    for _ in 0..40 {
        if anyos_std::net::tcp_recv_available(sock) > 0 {
            let n = anyos_std::net::tcp_recv(sock, &mut buf);
            if n == 0 || n == u32::MAX {
                break;
            }
            data.extend_from_slice(&buf[..n as usize]);
            if data.windows(2).any(|w| w == b"\r\n") || data.len() > 8192 {
                break;
            }
        } else {
            anyos_std::process::sleep(50);
        }
    }
    String::from_utf8_lossy(&data).into_owned()
}

pub enum Redirect {
    Code(String),
    Error(String),
    Ignore,
}

/// Parse `GET /?code=…&state=… HTTP/1.1`; unrelated requests are ignored,
/// a wrong `state` is an error.
pub fn parse_redirect(request: &str, expected_state: &str) -> Redirect {
    let line = request.lines().next().unwrap_or("");
    let mut parts = line.split_whitespace();
    if parts.next() != Some("GET") {
        return Redirect::Ignore;
    }
    let Some((_, query)) = parts.next().unwrap_or("").split_once('?') else { return Redirect::Ignore };
    let (mut code, mut state, mut error, mut desc) = (None, None, None, String::new());
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else { continue };
        let v = percent_decode(&v.replace('+', " "));
        match k {
            "code" => code = Some(v),
            "state" => state = Some(v),
            "error" => error = Some(v),
            "error_description" => desc = v,
            _ => {}
        }
    }
    if state.as_deref() != Some(expected_state) {
        return Redirect::Error("The sign-in response did not match the request.".into());
    }
    if let Some(e) = error {
        return Redirect::Error(format!("{}: {}", e, clip(&desc, 200)));
    }
    match code {
        Some(c) if !c.is_empty() => Redirect::Code(c),
        _ => Redirect::Ignore,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conf_and_redirect() {
        let c = parse_conf("# x\ngoogle_client_id = abc\ngoogle_client_secret=s3\n");
        assert_eq!((c.id.as_str(), c.secret.as_str()), ("abc", "s3"));
        assert!(matches!(parse_redirect("GET /?code=a%2Fb&state=ST HTTP/1.1\r\n", "ST"), Redirect::Code(c) if c == "a/b"));
        assert!(matches!(parse_redirect("GET /?code=x&state=BAD HTTP/1.1", "ST"), Redirect::Error(_)));
        assert!(matches!(parse_redirect("GET /favicon.ico HTTP/1.1", "ST"), Redirect::Ignore));
        assert!(matches!(parse_redirect("GET /?error=access_denied&state=ST HTTP/1.1", "ST"), Redirect::Error(_)));
    }

    #[test]
    fn tokens() {
        let t = parse_token_response(r#"{"access_token":"A","refresh_token":"R","expires_in":3599}"#).unwrap();
        assert_eq!((t.access.as_str(), t.refresh.as_str(), t.expires_in), ("A", "R", 3599));
        assert!(parse_token_response(r#"{"error":"invalid_grant","error_description":"bad"}"#).is_err());
    }
}
