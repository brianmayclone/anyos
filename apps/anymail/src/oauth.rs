// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! OAuth 2.0 sign-in (authorization code + PKCE, RFC 7636) with a loopback
//! redirect (RFC 8252) for Google and Microsoft, plus SASL XOAUTH2 helpers.
//!
//! The browser flow runs on a worker thread; the UI polls `poll()`. Access
//! tokens live in memory only. Refresh tokens belong to the account and are
//! stored in the keyring by `storage::account`.
//!
//! Client IDs are not part of the source: they come from
//! `/System/etc/anymail/oauth.conf` (see `config()`).

use anyos_std::json::Value;
use anyos_std::{format, String, Vec};
use core::sync::atomic::{AtomicBool, Ordering};

use crate::mail::base64;
use crate::storage::account::Account;

const CONF_PATH: &str = "/System/etc/anymail/oauth.conf";
/// Give up waiting for the browser after this long.
const LOGIN_TIMEOUT_MS: u32 = 300_000;
/// Refresh this long before the access token actually expires.
const EXPIRY_MARGIN_MS: u32 = 60_000;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Provider {
    Google,
    /// Microsoft 365 / Outlook.com over IMAP + SMTP.
    Microsoft,
    /// Microsoft 365 over the Graph REST API.
    MicrosoftGraph,
    /// Exchange Online over EWS.
    MicrosoftEws,
}

impl Provider {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Provider::Google => "google",
            Provider::Microsoft => "microsoft",
            Provider::MicrosoftGraph => "microsoft-graph",
            Provider::MicrosoftEws => "microsoft-ews",
        }
    }

    /// Any of the Microsoft identity platform variants.
    fn is_microsoft(self) -> bool {
        !matches!(self, Provider::Google)
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        match id {
            "google" => Some(Provider::Google),
            "microsoft" => Some(Provider::Microsoft),
            "microsoft-graph" => Some(Provider::MicrosoftGraph),
            "microsoft-ews" => Some(Provider::MicrosoftEws),
            _ => None,
        }
    }

    fn auth_url(self) -> &'static str {
        match self {
            Provider::Google => "https://accounts.google.com/o/oauth2/v2/auth",
            _ => "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
        }
    }

    fn token_url(self) -> &'static str {
        match self {
            Provider::Google => "https://oauth2.googleapis.com/token",
            _ => "https://login.microsoftonline.com/common/oauth2/v2.0/token",
        }
    }

    fn scope(self) -> &'static str {
        match self {
            Provider::Google => "https://mail.google.com/",
            Provider::Microsoft => {
                "https://outlook.office.com/IMAP.AccessAsUser.All \
                 https://outlook.office.com/SMTP.Send offline_access"
            }
            Provider::MicrosoftGraph => {
                "https://graph.microsoft.com/Mail.ReadWrite \
                 https://graph.microsoft.com/Mail.Send offline_access"
            }
            Provider::MicrosoftEws => {
                "https://outlook.office365.com/EWS.AccessAsUser.All offline_access"
            }
        }
    }

    /// Host used in the loopback redirect URI (must match the registration).
    fn redirect_host(self) -> &'static str {
        match self {
            Provider::Google => "127.0.0.1",
            _ => "localhost",
        }
    }
}

struct ClientConfig {
    client_id: String,
    client_secret: String,
}

/// Read the client registration of `provider` from the config file:
/// `google_client_id=`, `google_client_secret=`, `microsoft_client_id=`.
fn config(provider: Provider) -> ClientConfig {
    let mut cfg = ClientConfig { client_id: String::new(), client_secret: String::new() };
    let Ok(bytes) = anyos_std::fs::read_to_vec(CONF_PATH) else { return cfg };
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
pub(crate) fn is_configured(provider: Provider) -> bool {
    !config(provider).client_id.is_empty()
}

// ── Encoding helpers ───────────────────────────────────────────────────────

fn base64url(data: &[u8]) -> String {
    let mut s = base64::encode_str(data);
    s = s.replace('+', "-").replace('/', "_");
    while s.ends_with('=') {
        s.pop();
    }
    s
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

fn random_token(len: usize) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
    let mut raw = [0u8; 64];
    let n = len.min(raw.len());
    anyos_std::sys::random(&mut raw[..n]);
    let mut s = String::with_capacity(n);
    for b in &raw[..n] {
        s.push(ALPHABET[(*b as usize) % ALPHABET.len()] as char);
    }
    s
}

/// SASL XOAUTH2 initial response, base64 encoded.
pub(crate) fn xoauth2_response(user: &str, token: &str) -> String {
    let raw = format!("user={}\x01auth=Bearer {}\x01\x01", user, token);
    base64::encode_str(raw.as_bytes())
}

// ── Shared state ───────────────────────────────────────────────────────────

/// Result of a completed browser login.
#[derive(Clone)]
pub(crate) struct Grant {
    pub(crate) provider: Provider,
    pub(crate) email: String,
    pub(crate) refresh: String,
}

pub(crate) enum Poll {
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
    crate::link::ascii_lower(s)
}

fn now() -> u32 {
    anyos_std::sys::uptime_ms()
}

fn remember(email: &str, access: &str, refresh: &str, expires_in_s: u32) {
    let key = lower(email);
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
pub(crate) fn start_login(provider: Provider, email: &str) -> Result<(), String> {
    if !is_configured(provider) {
        return Err(format!(
            "No OAuth client ID for {} is configured. Register an application with the provider and enter its ID in {}.",
            provider.id(),
            CONF_PATH
        ));
    }
    lock();
    if matches!(phase(), Phase::Waiting) {
        unlock();
        return Err(String::from("A sign-in is already in progress."));
    }
    *phase() = Phase::Waiting;
    unsafe { *core::ptr::addr_of_mut!(JOB) = Some(Job { provider, email: String::from(email) }) };
    CANCEL.store(false, Ordering::Release);
    unlock();

    match anyos_std::process::Thread::spawn_with_stack(login_worker, 512 * 1024, "anymail-oauth") {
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
pub(crate) fn cancel_login() {
    CANCEL.store(true, Ordering::Release);
}

/// Report the sign-in state; `Done` and `Failed` are returned once.
pub(crate) fn poll() -> Poll {
    lock();
    let out = match phase() {
        Phase::Idle => Poll::Idle,
        Phase::Waiting => Poll::Waiting,
        Phase::Done(g) => {
            let g = g.clone();
            unsafe { *core::ptr::addr_of_mut!(COMPLETED) = Some(g.clone()) };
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

/// Apply OAuth data to `acc` built from the account form: a fresh grant for
/// the same address wins, otherwise OAuth settings of the stored account with
/// that address are kept (the form itself does not carry them).
pub(crate) fn attach(acc: &mut Account, existing: &[Account]) {
    lock();
    let grant = unsafe { (*core::ptr::addr_of!(COMPLETED)).clone() };
    unlock();
    if let Some(g) = grant {
        if lower(&g.email) == lower(&acc.email) {
            acc.oauth_provider = String::from(g.provider.id());
            acc.oauth_refresh = g.refresh;
            return;
        }
    }
    if let Some(old) = existing.iter().find(|a| lower(&a.email) == lower(&acc.email)) {
        acc.oauth_provider = old.oauth_provider.clone();
        acc.oauth_refresh = old.oauth_refresh.clone();
    }
}

/// Get a valid access token for an OAuth account, refreshing when needed.
pub(crate) fn access_token(account: &Account) -> Result<String, String> {
    let Some(provider) = Provider::from_id(&account.oauth_provider) else {
        return Err(String::from("Account does not use OAuth."));
    };
    let key = lower(&account.email);

    lock();
    let cached = cache().iter().find(|t| t.email == key).map(|t| {
        (t.access.clone(), t.refresh.clone(), t.expires_at)
    });
    unlock();

    // Prefer the most recently rotated refresh token over the stored one.
    let mut refresh = account.oauth_refresh.clone();
    if let Some((access, newer_refresh, expires_at)) = cached {
        if !newer_refresh.is_empty() {
            refresh = newer_refresh;
        }
        if !access.is_empty() && now().wrapping_add(EXPIRY_MARGIN_MS) < expires_at {
            return Ok(access);
        }
    }
    if refresh.is_empty() {
        return Err(String::from("Not signed in. Please sign in again in the account settings."));
    }

    let cfg = config(provider);
    let mut body = format!(
        "client_id={}&grant_type=refresh_token&refresh_token={}",
        percent_encode(&cfg.client_id),
        percent_encode(&refresh)
    );
    if !cfg.client_secret.is_empty() {
        body.push_str(&format!("&client_secret={}", percent_encode(&cfg.client_secret)));
    }
    if provider.is_microsoft() {
        body.push_str(&format!("&scope={}", percent_encode(provider.scope())));
    }
    let tokens = token_request(provider, &body)?;
    // Providers may rotate the refresh token; keep and persist the new one.
    let new_refresh = if tokens.refresh.is_empty() { refresh.clone() } else { tokens.refresh.clone() };
    remember(&account.email, &tokens.access, &new_refresh, tokens.expires_in);
    if new_refresh != account.oauth_refresh {
        crate::storage::account::store_oauth_refresh(&account.id, &new_refresh);
    }
    Ok(tokens.access)
}

/// IMAP sign-in for an OAuth account.
pub(crate) fn imap_login(
    client: &mut crate::protocol::imap::ImapClient,
    account: &Account,
    user: &str,
) -> Result<(), String> {
    let token = access_token(account)?;
    client
        .authenticate_xoauth2(user, &token)
        .map_err(|e| format!("{:?}", e))
}

/// SMTP sign-in for an OAuth account.
pub(crate) fn smtp_login(
    smtp: &mut crate::protocol::smtp::SmtpClient,
    account: &Account,
    user: &str,
) -> Result<(), String> {
    let token = access_token(account)?;
    smtp.auth_xoauth2(user, &token).map_err(|e| format!("{:?}", e))
}

// ── Worker ─────────────────────────────────────────────────────────────────

struct Tokens {
    access: String,
    refresh: String,
    expires_in: u32,
}

fn token_request(provider: Provider, body: &str) -> Result<Tokens, String> {
    let resp = libhttp_client::post(
        provider.token_url(),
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
    let cfg = config(provider);
    if cfg.client_id.is_empty() {
        return Err(String::from("OAuth client ID missing."));
    }

    // PKCE and anti-CSRF state.
    let verifier = random_token(64);
    let challenge = base64url(&libtls::crypto::sha256::sha256(verifier.as_bytes()));
    let state = random_token(24);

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
        return Err(String::from("Could not open a local port for the sign-in redirect."));
    }

    let redirect = format!("http://{}:{}/", provider.redirect_host(), port);
    let mut url = format!(
        "{}?client_id={}&response_type=code&redirect_uri={}&scope={}&state={}\
         &code_challenge={}&code_challenge_method=S256&login_hint={}",
        provider.auth_url(),
        percent_encode(&cfg.client_id),
        percent_encode(&redirect),
        percent_encode(provider.scope()),
        state,
        challenge,
        percent_encode(email)
    );
    if provider == Provider::Google {
        url.push_str("&access_type=offline&prompt=consent");
    } else {
        url.push_str("&prompt=select_account");
    }
    anyos_std::process::launch_app("/Applications/Surf.app", &url);

    let result = wait_for_redirect(listener, &state);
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
        body.push_str(&format!("&client_secret={}", percent_encode(&cfg.client_secret)));
    }
    let tokens = token_request(provider, &body)?;
    if tokens.refresh.is_empty() {
        return Err(String::from(
            "The provider returned no refresh token. Remove the app's access in your account settings and sign in again.",
        ));
    }
    remember(email, &tokens.access, &tokens.refresh, tokens.expires_in);
    Ok(Grant { provider, email: String::from(email), refresh: tokens.refresh })
}

/// Wait for the browser's request to the redirect URI and return the code.
fn wait_for_redirect(listener: u32, state: &str) -> Result<String, String> {
    let start = now();
    while now().wrapping_sub(start) < LOGIN_TIMEOUT_MS {
        if CANCEL.load(Ordering::Acquire) {
            return Err(String::from("Sign-in cancelled."));
        }
        let (sock, _ip, _port) = anyos_std::net::tcp_accept_nowait(listener);
        if sock == u32::MAX {
            anyos_std::process::sleep(150);
            continue;
        }
        let request = read_request(sock);
        let outcome = parse_redirect(&request, state);
        match &outcome {
            Redirect::Ignore => respond(sock, "404 Not Found", "Not found."),
            Redirect::Code(_) => respond(
                sock,
                "200 OK",
                "<html><body style=\"font-family:sans-serif\"><h3>anyMail</h3>\
                 <p>Sign-in complete. You can close this window.</p></body></html>",
            ),
            Redirect::Error(_) => respond(
                sock,
                "200 OK",
                "<html><body style=\"font-family:sans-serif\"><h3>anyMail</h3>\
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
    anyos_std::net::tcp_send(sock, msg.as_bytes());
    anyos_std::process::sleep(100);
}

enum Redirect {
    Code(String),
    Error(String),
    Ignore,
}

/// Parse `GET /?code=…&state=… HTTP/1.1`. Requests that are not the
/// redirect (favicon, probes) are ignored; a wrong `state` is an error.
fn parse_redirect(request: &str, expected_state: &str) -> Redirect {
    let line = request.lines().next().unwrap_or("");
    let mut parts = line.split_whitespace();
    if parts.next() != Some("GET") {
        return Redirect::Ignore;
    }
    let target = parts.next().unwrap_or("");
    let Some((_, query)) = target.split_once('?') else { return Redirect::Ignore };

    let (mut code, mut state, mut error, mut desc) = (None, None, None, String::new());
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else { continue };
        let v = crate::link::percent_decode(&v.replace('+', " "));
        match k {
            "code" => code = Some(v),
            "state" => state = Some(v),
            "error" => error = Some(v),
            "error_description" => desc = v,
            _ => {}
        }
    }
    if state.as_deref() != Some(expected_state) {
        return Redirect::Error(String::from("The sign-in response did not match the request."));
    }
    if let Some(e) = error {
        return Redirect::Error(format!("{}: {}", e, clip(&desc, 200)));
    }
    match code {
        Some(c) if !c.is_empty() => Redirect::Code(c),
        _ => Redirect::Ignore,
    }
}
