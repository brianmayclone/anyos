// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! OAuth 2.0 sign-in (authorization code + PKCE, RFC 7636) with a loopback
//! redirect (RFC 8252) for native Microsoft and Google accounts.
//!
//! The browser flow runs on a worker thread; the UI polls `poll()`. Access
//! tokens live in memory only. Refresh tokens belong to the account and are
//! stored in the keyring by the calling application.
//!
//! Client IDs are not part of the source: they come from
//! `/System/etc/accounts/entra.conf` or the per-user override (see `config()`).

#![no_std]
extern crate alloc;
use anyos_std::json::Value;
use anyos_std::{format, String, Vec};
use core::sync::atomic::{AtomicBool, Ordering};

mod config;
pub use config::{config, Config};

const CONF_PATH: &str = "/System/etc/anymail/oauth.conf";
/// Give up waiting for the browser after this long.
const LOGIN_TIMEOUT_MS: u32 = 300_000;
/// Refresh this long before the access token actually expires.
const EXPIRY_MARGIN_MS: u32 = 60_000;

mod provider;
pub use provider::Provider;

struct ClientConfig {
    authorize_url: String,
    token_url: String,
    client_id: String,
    client_secret: String,
}

/// Read the client registration of `provider` from the config file:
/// `google_client_id=`, `google_client_secret=`, `microsoft_client_id=`.
fn registration(provider: Provider) -> ClientConfig {
    if provider.is_microsoft() {
        let c = config().unwrap_or(Config {
            client_id: String::new(),
            tenant: "common".into(),
        });
        return ClientConfig {
            authorize_url: c.authorize_url(),
            token_url: c.token_url(),
            client_id: c.client_id,
            client_secret: String::new(),
        };
    }
    let mut cfg = ClientConfig {
        authorize_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
        token_url: "https://oauth2.googleapis.com/token".into(),
        client_id: String::new(),
        client_secret: String::new(),
    };
    let Ok(bytes) = anyos_std::fs::read_to_vec(CONF_PATH) else {
        return cfg;
    };
    let text = String::from_utf8_lossy(&bytes);
    let (id_key, secret_key) = match provider {
        Provider::Google => ("google_client_id", "google_client_secret"),
        _ => ("microsoft_client_id", "microsoft_client_secret"),
    };
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == id_key {
                cfg.client_id = String::from(v.trim());
            } else if k.trim() == secret_key {
                cfg.client_secret = String::from(v.trim());
            }
        }
    }
    cfg
}

/// Is a client ID configured for `provider`?
pub fn is_configured(provider: Provider) -> bool {
    !registration(provider).client_id.is_empty()
}

// ── Encoding helpers ───────────────────────────────────────────────────────

fn base64url(data: &[u8]) -> String {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    let mut bits = 0u32;
    let mut n = 0;
    for &byte in data {
        bits = (bits << 8) | byte as u32;
        n += 8;
        while n >= 6 {
            n -= 6;
            out.push(alphabet[((bits >> n) & 63) as usize] as char);
        }
    }
    if n > 0 {
        out.push(alphabet[((bits << (6 - n)) & 63) as usize] as char);
    }
    out
}
fn percent_encode(s: &str) -> String {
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

fn random_token() -> Result<String, String> {
    let mut raw = [0u8; 32];
    if !anyos_std::sys::random_strong(&mut raw) {
        return Err("Secure random generator unavailable.".into());
    }
    Ok(base64url(&raw))
}

/// Result of a completed browser login.
#[derive(Clone)]
pub struct Grant {
    pub provider: Provider,
    pub email: String,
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

struct Job {
    provider: Provider,
    email: String,
}

struct CachedToken {
    email: String,
    access: String,
    refresh: String,
    expires_at: u32,
}

static LOCK: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
static mut PHASE: Phase = Phase::Idle;
static mut JOB: Option<Job> = None;
/// Latest grant, kept until the account form picks it up.
static mut COMPLETED: Option<Grant> = None;
static mut CACHE: Vec<CachedToken> = Vec::new();

fn lock() {
    while LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

fn unlock() {
    LOCK.store(false, Ordering::Release);
}

fn phase() -> &'static mut Phase {
    unsafe { &mut *core::ptr::addr_of_mut!(PHASE) }
}

fn cache() -> &'static mut Vec<CachedToken> {
    unsafe { &mut *core::ptr::addr_of_mut!(CACHE) }
}

fn lower(s: &str) -> String {
    s.to_ascii_lowercase()
}

fn now() -> u32 {
    anyos_std::sys::uptime_ms()
}

fn remember(
    cfg: &ClientConfig,
    provider: Provider,
    email: &str,
    access: &str,
    refresh: &str,
    expires_in_s: u32,
) {
    let key = format!(
        "{}:{}:{}:{}",
        cfg.token_url,
        cfg.client_id,
        provider.id(),
        lower(email)
    );
    let expires_at = now().saturating_add(expires_in_s.saturating_mul(1000));
    lock();
    let c = cache();
    match c.iter_mut().find(|t| t.email == key) {
        Some(t) => {
            t.access = String::from(access);
            if !refresh.is_empty() {
                t.refresh = String::from(refresh);
            }
            t.expires_at = expires_at;
        }
        None => c.push(CachedToken {
            email: key,
            access: String::from(access),
            refresh: String::from(refresh),
            expires_at,
        }),
    }
    unlock();
}

// ── Public API ─────────────────────────────────────────────────────────────

/// Start the browser login on a worker thread.
pub fn start_login(provider: Provider, email: &str) -> Result<(), String> {
    if provider.scope().is_empty() {
        return Err("Select at least one service.".into());
    }
    if !is_configured(provider) {
        return Err(format!(
            "No OAuth client ID for {} is configured. Register an application with the provider and enter its ID in {}.",
            provider.id(),
            if provider.is_microsoft() {config::PATH} else {CONF_PATH}
        ));
    }
    lock();
    if matches!(phase(), Phase::Waiting) {
        unlock();
        return Err(String::from("A sign-in is already in progress."));
    }
    *phase() = Phase::Waiting;
    unsafe {
        *core::ptr::addr_of_mut!(JOB) = Some(Job {
            provider,
            email: String::from(email),
        })
    };
    CANCEL.store(false, Ordering::Release);
    unlock();

    match anyos_std::process::Thread::spawn_with_stack(login_worker, 512 * 1024, "oauth") {
        Ok(handle) => {
            core::mem::forget(handle);
            Ok(())
        }
        Err(_) => {
            lock();
            *phase() = Phase::Idle;
            unlock();
            Err(String::from("Could not start the sign-in thread."))
        }
    }
}

/// Abort a running sign-in.
pub fn cancel_login() {
    CANCEL.store(true, Ordering::Release);
}

/// Report the sign-in state; `Done` and `Failed` are returned once.
pub fn poll() -> Poll {
    lock();
    let out = match phase() {
        Phase::Idle => Poll::Idle,
        Phase::Waiting => Poll::Waiting,
        Phase::Done(g) => {
            let g = g.clone();
            if !g.provider.combined() {
                unsafe { *core::ptr::addr_of_mut!(COMPLETED) = Some(g.clone()) };
            }
            Poll::Done(g)
        }
        Phase::Failed(m) => Poll::Failed(m.clone()),
    };
    if matches!(out, Poll::Done(_) | Poll::Failed(_)) {
        *phase() = Phase::Idle;
    }
    unlock();
    out
}

pub fn completed() -> Option<Grant> {
    lock();
    let grant = unsafe { (*core::ptr::addr_of!(COMPLETED)).clone() };
    unlock();
    grant
}
pub fn access_token(
    provider: Provider,
    email: &str,
    stored: &str,
) -> Result<(String, String), String> {
    if provider.combined() {
        return Err("Request each service separately.".into());
    }
    let cfg = registration(provider);
    if cfg.client_id.is_empty() {
        return Err(String::from("OAuth client ID missing."));
    }
    let key = format!(
        "{}:{}:{}:{}",
        cfg.token_url,
        cfg.client_id,
        provider.id(),
        lower(email)
    );

    lock();
    let cached = cache()
        .iter()
        .find(|t| t.email == key)
        .map(|t| (t.access.clone(), t.refresh.clone(), t.expires_at));
    unlock();

    // Prefer the most recently rotated refresh token over the stored one.
    let mut refresh = String::from(stored);
    if let Some((access, newer_refresh, expires_at)) = cached {
        if !newer_refresh.is_empty() {
            refresh = newer_refresh;
        }
        if !access.is_empty() && now().wrapping_add(EXPIRY_MARGIN_MS) < expires_at {
            return Ok((access, refresh));
        }
    }
    if refresh.is_empty() {
        return Err(String::from(
            "Not signed in. Please sign in again in the account settings.",
        ));
    }

    let (tokens, new_refresh) = request_refresh(&cfg, provider, &refresh, false)?;
    remember(
        &cfg,
        provider,
        email,
        &tokens.access,
        &new_refresh,
        tokens.expires_in,
    );
    Ok((tokens.access, new_refresh))
}

/// For the system account broker only. Never reuse an earlier session's
/// cached grant. The caller must persist the rotated refresh token before use.
pub fn service_token(provider: Provider, refresh: &str) -> Result<(String, String), String> {
    if !matches!(
        provider,
        Provider::MicrosoftGraph | Provider::MicrosoftCalendar | Provider::MicrosoftContacts
    ) {
        return Err("Unsupported service.".into());
    }
    let cfg = registration(provider);
    if cfg.client_id.is_empty() || refresh.is_empty() {
        return Err("Account needs sign-in.".into());
    }
    let (token, next) = request_refresh(&cfg, provider, refresh, true)?;
    Ok((token.access, next))
}

fn request_refresh(
    cfg: &ClientConfig,
    provider: Provider,
    refresh: &str,
    strict: bool,
) -> Result<(Tokens, String), String> {
    let mut body = format!(
        "client_id={}&grant_type=refresh_token&refresh_token={}",
        percent_encode(&cfg.client_id),
        percent_encode(refresh)
    );
    if !cfg.client_secret.is_empty() {
        body.push_str(&format!(
            "&client_secret={}",
            percent_encode(&cfg.client_secret)
        ));
    }
    if provider.is_microsoft() {
        body.push_str(&format!("&scope={}", percent_encode(&provider.scope())));
    }
    let tokens = token_request(cfg, &body)?;
    if strict && !provider.permits(&tokens.scope) {
        return Err("The access token did not match the selected service.".into());
    }
    // Providers may rotate the refresh token; keep and persist the new one.
    let new_refresh = if tokens.refresh.is_empty() {
        String::from(refresh)
    } else {
        tokens.refresh.clone()
    };
    Ok((tokens, new_refresh))
}

struct Tokens {
    scope: String,
    access: String,
    refresh: String,
    expires_in: u32,
}

fn token_request(cfg: &ClientConfig, body: &str) -> Result<Tokens, String> {
    let resp = libhttp_client::post(
        &cfg.token_url,
        body.as_bytes(),
        "application/x-www-form-urlencoded",
    );
    let Some(resp) = resp else {
        return Err(format!(
            "Token request failed (HTTP {}).",
            libhttp_client::last_status()
        ));
    };
    let text = String::from_utf8_lossy(&resp);
    let json = Value::parse(&text).map_err(|_| String::from("Unreadable token response."))?;
    if let Some(err) = json["error"].as_str() {
        let desc = json["error_description"].as_str().unwrap_or("");
        return Err(format!("{}: {}", err, clip(desc, 200)));
    }
    let access = json["access_token"].as_str().unwrap_or("");
    if access.is_empty() {
        return Err(String::from("The token response had no access token."));
    }
    Ok(Tokens {
        scope: String::from(json["scope"].as_str().unwrap_or("")),
        access: String::from(access),
        refresh: String::from(json["refresh_token"].as_str().unwrap_or("")),
        expires_in: json["expires_in"].as_i64().unwrap_or(3600).max(0) as u32,
    })
}

fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn finish(result: Result<Grant, String>) {
    lock();
    *phase() = match result {
        Ok(g) => Phase::Done(g),
        Err(m) => Phase::Failed(m),
    };
    unlock();
}

fn login_worker() {
    let job = {
        lock();
        let j = unsafe { (*core::ptr::addr_of_mut!(JOB)).take() };
        unlock();
        j
    };
    if let Some(job) = job {
        finish(run_login(job.provider, &job.email));
    } else {
        finish(Err(String::from("Internal error: no sign-in job.")));
    }
    // A spawned thread has no return address: kill it explicitly.
    anyos_std::process::kill(anyos_std::process::getpid());
    loop {
        core::hint::spin_loop();
    }
}

fn run_login(provider: Provider, email: &str) -> Result<Grant, String> {
    let cfg = registration(provider);
    if cfg.client_id.is_empty() {
        return Err(String::from("OAuth client ID missing."));
    }

    // PKCE and anti-CSRF state.
    let verifier = random_token()?;
    let challenge = base64url(&libtls::crypto::sha256::sha256(verifier.as_bytes()));
    let state = random_token()?;
    let entry = format!("/signin/{}", random_token()?);

    // Loopback listener on a free high port.
    let mut listener = u32::MAX;
    let mut port = 0u16;
    let mut seed = [0u8; 2];
    for _ in 0..20 {
        anyos_std::sys::random(&mut seed);
        let candidate = 49152 + (u16::from_le_bytes(seed) % 16000);
        let id = anyos_std::net::tcp_listen(candidate, 2);
        if id != u32::MAX {
            listener = id;
            port = candidate;
            break;
        }
    }
    if listener == u32::MAX {
        return Err(String::from(
            "Could not open a local port for the sign-in redirect.",
        ));
    }

    let redirect = format!("http://{}:{}/", provider.redirect_host(), port);
    let mut url = format!(
        "{}?client_id={}&response_type=code&redirect_uri={}&scope={}&state={}\
         &code_challenge={}&code_challenge_method=S256&login_hint={}",
        cfg.authorize_url,
        percent_encode(&cfg.client_id),
        percent_encode(&redirect),
        percent_encode(&provider.scope()),
        state,
        challenge,
        percent_encode(email)
    );
    if provider == Provider::Google {
        url.push_str("&access_type=offline&prompt=consent");
    } else {
        url.push_str("&prompt=select_account");
    }
    // The launcher and some browsers truncate long startup arguments.
    // Send only a short-lived loopback URL through the launcher.
    let launch = format!("http://127.0.0.1:{port}{entry}");
    let tid = anyos_std::process::launch_app_quiet_args("/Applications/Surf.app", &launch);
    if tid == 0 || tid == u32::MAX {
        anyos_std::net::tcp_close(listener);
        return Err("Cannot open the sign-in browser.".into());
    }
    let result = wait_for_redirect(listener, &state, &entry, &url);
    anyos_std::net::tcp_close(listener);
    let code = result?;

    let mut body = format!(
        "client_id={}&grant_type=authorization_code&code={}&redirect_uri={}&code_verifier={}",
        percent_encode(&cfg.client_id),
        percent_encode(&code),
        percent_encode(&redirect),
        verifier
    );
    if !cfg.client_secret.is_empty() {
        body.push_str(&format!(
            "&client_secret={}",
            percent_encode(&cfg.client_secret)
        ));
    }
    let tokens = token_request(&cfg, &body)?;
    if tokens.refresh.is_empty() {
        return Err(String::from(
            "The provider returned no refresh token. Remove the app's access in your account settings and sign in again.",
        ));
    }
    if !provider.combined() {
        remember(
            &cfg,
            provider,
            email,
            &tokens.access,
            &tokens.refresh,
            tokens.expires_in,
        );
    }
    Ok(Grant {
        provider,
        email: String::from(email),
        refresh: tokens.refresh,
    })
}

/// Wait for the browser's request to the redirect URI and return the code.
fn wait_for_redirect(
    listener: u32,
    state: &str,
    entry: &str,
    authorize: &str,
) -> Result<String, String> {
    let mut launched = false;
    let start = now();
    while now().wrapping_sub(start) < LOGIN_TIMEOUT_MS {
        if CANCEL.load(Ordering::Acquire) {
            return Err(String::from("Sign-in cancelled."));
        }
        let (sock, ip, _port) = anyos_std::net::tcp_accept_nowait(listener);
        if sock == u32::MAX {
            anyos_std::process::sleep(150);
            continue;
        }
        if ip != [127, 0, 0, 1] {
            anyos_std::net::tcp_close(sock);
            continue;
        }
        let request = read_request(sock);
        if !launched {
            if let Some(response) = callback::start_response(&request, entry, authorize) {
                launched = send_response(sock, response.as_bytes());
            } else {
                respond(sock, "404 Not Found", "Not found.");
            }
            anyos_std::net::tcp_close(sock);
            continue;
        }
        let outcome = parse_redirect(&request, state);
        match &outcome {
            Redirect::Ignore => respond(sock, "404 Not Found", "Not found."),
            Redirect::Code(_) => respond(
                sock,
                "200 OK",
                "<html><body style=\"font-family:sans-serif\"><h3>anyOS</h3>\
                 <p>Return to the app to finish signing in.</p></body></html>",
            ),
            Redirect::Error(_) => respond(
                sock,
                "200 OK",
                "<html><body style=\"font-family:sans-serif\"><h3>anyOS</h3>\
                 <p>Sign-in failed. You can close this window.</p></body></html>",
            ),
        }
        anyos_std::net::tcp_close(sock);
        match outcome {
            Redirect::Ignore => continue,
            Redirect::Code(c) => return Ok(c),
            Redirect::Error(e) => return Err(e),
        }
    }
    Err(String::from("Sign-in timed out."))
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

fn respond(sock: u32, status: &str, body: &str) {
    let msg = format!(
        "HTTP/1.1 {}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        status,
        body.len(),
        body
    );
    send_response(sock, msg.as_bytes());
}

fn send_response(sock: u32, mut bytes: &[u8]) -> bool {
    while !bytes.is_empty() {
        let n = anyos_std::net::tcp_send(sock, bytes) as usize;
        if n == 0 || n > bytes.len() {
            return false;
        }
        bytes = &bytes[n..];
    }
    anyos_std::process::sleep(100);
    true
}

mod callback;
use callback::{parse_redirect, Redirect};
