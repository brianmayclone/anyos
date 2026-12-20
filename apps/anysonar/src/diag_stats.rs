//! Pure statistics and classification for ping and traceroute. No I/O, so it
//! can be tested on the host (see `tests/anysonar_diag_stats.rs`).
//!
//! RTT values are microseconds; `LOST` marks a probe without an answer.
use alloc::{format, string::String, vec::Vec};

pub const LOST: u32 = u32::MAX;
/// Chart bucket without any sample (not a loss, nothing was sent).
pub const GAP: u32 = u32::MAX - 1;

/// One ping sample: milliseconds since the start of the run and the RTT.
#[derive(Clone, Copy)]
pub struct Sample {
    pub at: u32,
    pub rtt: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stats {
    pub sent: u32,
    pub recv: u32,
    pub min: u32,
    pub max: u32,
    pub avg: u32,
    pub median: u32,
    pub p95: u32,
    /// Mean absolute difference of consecutive replies.
    pub jitter: u32,
    /// Loss in tenths of a percent.
    pub loss_x10: u32,
}

impl Stats {
    pub const EMPTY: Stats = Stats { sent: 0, recv: 0, min: LOST, max: 0, avg: LOST, median: LOST, p95: LOST, jitter: LOST, loss_x10: 0 };
}

/// Median of an already sorted slice (mean of the middle pair for even counts).
pub fn median_sorted(v: &[u32]) -> u32 {
    match v.len() {
        0 => LOST,
        n if n % 2 == 1 => v[n / 2],
        n => ((v[n / 2 - 1] as u64 + v[n / 2] as u64) / 2) as u32,
    }
}

/// Nearest-rank percentile (`pct` 1..=100) of an already sorted slice.
pub fn percentile_sorted(v: &[u32], pct: u32) -> u32 {
    if v.is_empty() { return LOST; }
    let pct = pct.clamp(1, 100) as usize;
    let rank = (pct * v.len() + 99) / 100; // ceil(p/100 * n)
    v[rank.clamp(1, v.len()) - 1]
}

/// Statistics over the samples of the last `window_ms` before `now_ms`
/// (`window_ms == 0` means all samples).
pub fn window_stats(samples: &[Sample], now_ms: u32, window_ms: u32) -> Stats {
    let from = if window_ms == 0 { 0 } else { now_ms.saturating_sub(window_ms) };
    let mut ok: Vec<u32> = Vec::new();
    let mut sent = 0u32;
    let mut sum = 0u64;
    let mut jit = 0u64;
    let mut jit_n = 0u32;
    let mut prev: Option<u32> = None;
    for s in samples.iter().filter(|s| s.at >= from) {
        sent += 1;
        if s.rtt == LOST { continue; }
        ok.push(s.rtt);
        sum += s.rtt as u64;
        if let Some(p) = prev {
            jit += (if s.rtt > p { s.rtt - p } else { p - s.rtt }) as u64;
            jit_n += 1;
        }
        prev = Some(s.rtt);
    }
    if sent == 0 { return Stats::EMPTY; }
    let recv = ok.len() as u32;
    ok.sort_unstable();
    Stats {
        sent,
        recv,
        min: ok.first().copied().unwrap_or(LOST),
        max: ok.last().copied().unwrap_or(0),
        avg: if recv == 0 { LOST } else { (sum / recv as u64) as u32 },
        median: median_sorted(&ok),
        p95: percentile_sorted(&ok, 95),
        jitter: if jit_n == 0 { LOST } else { (jit / jit_n as u64) as u32 },
        loss_x10: (sent - recv) * 1000 / sent,
    }
}

/// Time-aligned chart series for the last `window_ms`, at most `cols` entries,
/// oldest first. A bucket spans `max(window/cols, min_bucket_ms)` so that each
/// bucket normally holds a sample. Buckets show the slowest reply; a bucket
/// whose only samples were lost is `LOST`, an empty one `GAP`.
pub fn chart_series(samples: &[Sample], now_ms: u32, window_ms: u32, cols: usize, min_bucket_ms: u32) -> Vec<u32> {
    if cols == 0 || window_ms == 0 || samples.is_empty() { return Vec::new(); }
    let bucket = (window_ms / cols as u32).max(min_bucket_ms).max(1);
    let last = now_ms / bucket;
    let first_wanted = last.saturating_sub(cols as u32 - 1);
    let first_sample = samples[0].at / bucket;
    let first = first_wanted.max(first_sample);
    let n = (last + 1 - first) as usize;
    let mut out = alloc::vec![GAP; n];
    let mut lost = alloc::vec![false; n];
    for s in samples {
        let b = s.at / bucket;
        if b < first || b > last { continue; }
        let i = (b - first) as usize;
        if s.rtt == LOST { lost[i] = true; }
        else if out[i] == GAP || out[i] == LOST || s.rtt > out[i] { out[i] = s.rtt; }
    }
    for i in 0..n {
        if lost[i] && out[i] == GAP { out[i] = LOST; }
    }
    out
}

// ── Traceroute ──────────────────────────────────────────────────────────────

/// Median of the answered probes of a hop.
pub fn hop_median(rtts: &[u32]) -> u32 {
    let mut ok: Vec<u32> = rtts.iter().copied().filter(|&r| r != LOST).collect();
    ok.sort_unstable();
    median_sorted(&ok)
}

/// Spread (max - min) of the answered probes; `LOST` with fewer than two.
pub fn hop_spread(rtts: &[u32]) -> u32 {
    let ok: Vec<u32> = rtts.iter().copied().filter(|&r| r != LOST).collect();
    if ok.len() < 2 { return LOST; }
    ok.iter().max().unwrap() - ok.iter().min().unwrap()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    /// The hop that is our default gateway.
    Gateway,
    /// Other private address inside the local network.
    Local,
    /// 100.64.0.0/10: carrier-grade NAT, i.e. the provider's network.
    Provider,
    /// Link-local 169.254/16.
    LinkLocal,
    /// The destination itself.
    Target,
    /// Any other public address.
    Internet,
    /// No answer for this hop.
    Silent,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Role::Gateway => "Router",
            Role::Local => "Heimnetz",
            Role::Provider => "Anbieter (CGNAT)",
            Role::LinkLocal => "Link-Local",
            Role::Target => "Ziel",
            Role::Internet => "Internet",
            Role::Silent => "stumm",
        }
    }
    pub fn long(self) -> &'static str {
        match self {
            Role::Gateway => "dein Router (Standard-Gateway)",
            Role::Local => "ein Gerät in deinem lokalen Netz",
            Role::Provider => "Netz des Anbieters (Carrier-Grade-NAT, 100.64.0.0/10)",
            Role::LinkLocal => "Link-Local-Adresse",
            Role::Target => "das Ziel",
            Role::Internet => "öffentliches Internet",
            Role::Silent => "antwortet nicht auf Proben (oft nur gefiltert)",
        }
    }
}

pub fn is_private(ip: [u8; 4]) -> bool {
    ip[0] == 10 || (ip[0] == 172 && (16..=31).contains(&ip[1])) || (ip[0] == 192 && ip[1] == 168)
}

/// Role of a hop. `reached` is true when this hop answered as the destination.
pub fn classify(ip: Option<[u8; 4]>, gateway: [u8; 4], reached: bool) -> Role {
    let Some(ip) = ip else { return Role::Silent };
    if reached { return Role::Target; }
    if gateway != [0; 4] && ip == gateway { return Role::Gateway; }
    if ip[0] == 100 && (64..=127).contains(&ip[1]) { return Role::Provider; }
    if ip[0] == 169 && ip[1] == 254 { return Role::LinkLocal; }
    if is_private(ip) || ip[0] == 127 { return Role::Local; }
    Role::Internet
}

/// A hop that is much slower than a later answering hop cannot be a real
/// bottleneck: routers answer expiring probes with low priority. Returns the
/// TTL of such hops (median more than twice and 10 ms above a later hop).
pub fn slow_but_harmless(hops: &[(u8, u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, &(ttl, med)) in hops.iter().enumerate() {
        if med == LOST { continue; }
        let later_min = hops[i + 1..].iter().map(|h| h.1).filter(|&m| m != LOST).min();
        if let Some(l) = later_min {
            if med > l.saturating_mul(2) && med > l + 10_000 { out.push(ttl); }
        }
    }
    out
}

/// Short hint for the footer of the hop table.
pub fn hop_hint(harmless: &[u8]) -> String {
    if harmless.is_empty() {
        String::from("Ein einzelner langsamer Hop ist oft harmlos: Router beantworten Proben mit niedriger Priorität. Entscheidend sind die Hops danach.")
    } else {
        let list: Vec<String> = harmless.iter().map(|t| format!("{}", t)).collect();
        format!("Hop {} ist langsamer als spätere Hops. Das ist meist harmlos: Router beantworten Proben mit niedriger Priorität, der Datenverkehr ist nicht betroffen.", list.join(", "))
    }
}
