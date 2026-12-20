//! OS fingerprint classifier. Pure logic, shared with the host tests.
//!
//! Input is what the kernel observed in TCP headers (see `net_config` ops
//! 25-27): TTL, Don't-Fragment, window, and the order of the TCP options.
//! Every TCP/IP stack makes slightly different choices there, so the
//! combination points to a family. The result is a *guess* with a
//! confidence, never a fact: TTL and options can be rewritten by firewalls
//! or tuned by the owner. Weaker hints (vendor, open ports, banners) can
//! raise or lower the confidence but never override a clear fingerprint.
use alloc::{format, string::String, vec::Vec};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    Linux = 0,
    Windows = 1,
    Apple = 2,
    Bsd = 3,
    Network = 4,
    Embedded = 5,
    Other = 6,
}
const FAMILIES: usize = 7;
const ALL: [Family; FAMILIES] = [
    Family::Linux,
    Family::Windows,
    Family::Apple,
    Family::Bsd,
    Family::Network,
    Family::Embedded,
    Family::Other,
];

impl Family {
    pub fn label(self) -> &'static str {
        match self {
            Family::Linux => "Linux / Android",
            Family::Windows => "Windows",
            Family::Apple => "macOS / iOS",
            Family::Bsd => "BSD",
            Family::Network => "Netzwerkgerät",
            Family::Embedded => "Eingebettetes Gerät",
            Family::Other => "Unix-artig",
        }
    }
}

/// TCP header features of one observed segment.
#[derive(Clone, Debug)]
pub struct Syn {
    pub ttl: u8,
    pub df: bool,
    pub ip_id: u16,
    pub window: u16,
    pub flags: u8,
    /// Raw option bytes as far as the kernel kept them.
    pub opts: Vec<u8>,
    /// True option length (can exceed `opts.len()`).
    pub opt_len: usize,
    /// The option layout is meaningful: a client SYN, or a SYN-ACK that
    /// answered a probe offering MSS, window scale, SACK and timestamps.
    pub rich: bool,
}

pub const SYN: u8 = 0x02;
pub const ACK: u8 = 0x10;

impl Syn {
    /// `offered` is the probe variant that caused this segment, `None` for
    /// passively seen traffic. Only variants 0..=2 offer all common options.
    pub fn new(ttl: u8, ip_flags: u8, ip_id: u16, window: u16, flags: u8, opts: &[u8], opt_len: u8, offered: Option<u8>) -> Self {
        let syn = flags & SYN != 0;
        let rich = syn && (if flags & ACK != 0 { matches!(offered, Some(0..=2)) } else { offered.is_none() });
        Syn {
            ttl,
            df: ip_flags & 1 != 0,
            ip_id,
            window,
            flags,
            opts: opts.to_vec(),
            opt_len: opt_len as usize,
            rich,
        }
    }
}

/// The TTL a stack most likely started with.
pub fn initial_ttl(ttl: u8) -> u8 {
    match ttl {
        0..=32 => 32,
        33..=64 => 64,
        65..=128 => 128,
        _ => 255,
    }
}

/// Parsed TCP options: a layout string (one letter per option, in wire
/// order) plus the values that matter.
#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    /// M=MSS N=NOP W=window scale S=SACK permitted T=timestamps E=EOL O=other.
    pub layout: String,
    pub mss: Option<u16>,
    pub wscale: Option<u8>,
    /// Option list ended in the middle of an option or ran past its length.
    pub malformed: bool,
}

pub fn parse_options(opts: &[u8]) -> Options {
    let mut out = Options { layout: String::new(), mss: None, wscale: None, malformed: false };
    let mut i = 0;
    while i < opts.len() {
        let kind = opts[i];
        match kind {
            0 => {
                out.layout.push('E');
                // Trailing EOL padding is one letter however long it is.
                break;
            }
            1 => {
                out.layout.push('N');
                i += 1;
            }
            _ => {
                let len = match opts.get(i + 1) {
                    Some(&l) if l >= 2 => l as usize,
                    _ => {
                        out.malformed = true;
                        break;
                    }
                };
                if i + len > opts.len() {
                    out.malformed = true;
                    break;
                }
                match (kind, len) {
                    (2, 4) => {
                        out.layout.push('M');
                        out.mss = Some(u16::from_be_bytes([opts[i + 2], opts[i + 3]]));
                    }
                    (3, 3) => {
                        out.layout.push('W');
                        out.wscale = Some(opts[i + 2]);
                    }
                    (4, 2) => out.layout.push('S'),
                    (8, 10) => out.layout.push('T'),
                    _ => out.layout.push('O'),
                }
                i += len;
            }
        }
    }
    out
}

struct Rule {
    os: &'static str,
    fam: Family,
    ittl: u8,
    layouts: &'static [&'static str],
    /// Typical window sizes; empty means "varies".
    windows: &'static [u16],
    /// Typical window-scale shifts; empty means "varies".
    wscales: &'static [u8],
    df: Option<bool>,
}

/// Option order and defaults of common stacks (client SYN and the SYN-ACK
/// to a probe offering everything). Values from public p0f/nmap knowledge;
/// treat them as heuristics, not as proof.
const RULES: &[Rule] = &[
    Rule { os: "Windows 10 / 11", fam: Family::Windows, ittl: 128, layouts: &["MNWNNS"], windows: &[64240, 65535], wscales: &[8], df: Some(true) },
    Rule { os: "Windows 7 / 8 / Server", fam: Family::Windows, ittl: 128, layouts: &["MNWNNS"], windows: &[8192], wscales: &[2, 8], df: Some(true) },
    Rule { os: "Windows XP / 2000", fam: Family::Windows, ittl: 128, layouts: &["MNNS", "MNNTS"], windows: &[64240, 65535, 16384, 8192], wscales: &[], df: Some(true) },
    Rule { os: "Linux / Android", fam: Family::Linux, ittl: 64, layouts: &["MSTNW", "MSNW", "MNW"], windows: &[], wscales: &[], df: Some(true) },
    Rule { os: "macOS / iOS", fam: Family::Apple, ittl: 64, layouts: &["MNWNNTSE", "MNWNNTS"], windows: &[65535], wscales: &[5, 6], df: Some(true) },
    Rule { os: "FreeBSD", fam: Family::Bsd, ittl: 64, layouts: &["MNWST"], windows: &[65535], wscales: &[6], df: Some(true) },
    Rule { os: "OpenBSD", fam: Family::Bsd, ittl: 64, layouts: &["MNNSNWNNT"], windows: &[16384], wscales: &[], df: Some(true) },
    Rule { os: "Solaris / illumos", fam: Family::Other, ittl: 64, layouts: &["NWNNTNNSM"], windows: &[], wscales: &[], df: Some(true) },
    Rule { os: "Cisco IOS / Netzwerkgerät", fam: Family::Network, ittl: 255, layouts: &["M"], windows: &[4128, 16384], wscales: &[], df: None },
    Rule { os: "Eingebettet (lwIP / RTOS)", fam: Family::Embedded, ittl: 255, layouts: &["M"], windows: &[], wscales: &[], df: None },
    Rule { os: "Eingebettet (lwIP / RTOS)", fam: Family::Embedded, ittl: 64, layouts: &["M"], windows: &[], wscales: &[], df: None },
];

/// Score one observation against one rule (0 = no match).
fn score_rule(r: &Rule, s: &Syn, o: &Options) -> i32 {
    if o.malformed || !r.layouts.contains(&o.layout.as_str()) {
        return 0;
    }
    // A TTL other than the rule's start value is a different stack, not
    // just extra hops: `initial_ttl` already absorbs the hops.
    if initial_ttl(s.ttl) != r.ittl {
        return 0;
    }
    let mut score = 70;
    score += if r.windows.is_empty() {
        5
    } else if r.windows.contains(&s.window) {
        15
    } else {
        -15
    };
    score += match (r.wscales.is_empty(), o.wscale) {
        (true, _) => 5,
        (false, Some(w)) if r.wscales.contains(&w) => 10,
        _ => -10,
    };
    score += match r.df {
        Some(d) if d == s.df => 5,
        Some(_) => -10,
        None => 0,
    };
    score.max(0)
}

/// Weaker evidence from outside the TCP header.
#[derive(Default)]
pub struct Hints<'a> {
    pub vendor: &'a str,
    pub ports: &'a [u16],
    /// Banners, mDNS service types, model and host name, joined.
    pub text: &'a str,
}

fn hint_scores(h: &Hints) -> [i32; FAMILIES] {
    let mut s = [0i32; FAMILIES];
    let vendor = h.vendor.to_ascii_lowercase();
    let text = h.text.to_ascii_lowercase();
    let has = |hay: &str, n: &str| hay.contains(n);
    if has(&vendor, "apple") {
        s[Family::Apple as usize] += 25;
    }
    if has(&vendor, "raspberry") || has(&vendor, "synology") || has(&vendor, "qnap") {
        s[Family::Linux as usize] += 20;
    }
    if has(&vendor, "espressif") {
        s[Family::Embedded as usize] += 30;
    }
    if has(&vendor, "cisco") || has(&vendor, "mikrotik") || has(&vendor, "ubiquiti") || has(&vendor, "netgear") || has(&vendor, "tp-link") || has(&vendor, "avm") {
        s[Family::Network as usize] += 15;
    }
    if has(&vendor, "microsoft") {
        s[Family::Windows as usize] += 15;
    }
    let mut win = 0;
    for p in h.ports {
        match p {
            135 | 3389 | 5985 | 5357 => win += 15,
            139 | 445 => win += 5,
            62078 => s[Family::Apple as usize] += 40,
            548 => s[Family::Apple as usize] += 20,
            _ => {}
        }
    }
    s[Family::Windows as usize] += win.min(30);
    for (needle, fam, pts) in [
        ("ubuntu", Family::Linux, 40),
        ("debian", Family::Linux, 40),
        ("raspbian", Family::Linux, 40),
        ("fedora", Family::Linux, 40),
        ("centos", Family::Linux, 40),
        ("openwrt", Family::Linux, 40),
        ("linux", Family::Linux, 30),
        ("win32", Family::Windows, 40),
        ("win64", Family::Windows, 40),
        ("windows", Family::Windows, 35),
        ("microsoft-iis", Family::Windows, 40),
        ("microsoft-httpapi", Family::Windows, 40),
        ("freebsd", Family::Bsd, 40),
        ("openbsd", Family::Bsd, 40),
        ("netbsd", Family::Bsd, 40),
        ("darwin", Family::Apple, 40),
        ("macos", Family::Apple, 35),
        ("_airplay", Family::Apple, 20),
        ("_companion-link", Family::Apple, 25),
        ("cisco", Family::Network, 30),
        ("routeros", Family::Network, 40),
        ("lwip", Family::Embedded, 40),
        ("iphone", Family::Apple, 35),
        ("ipad", Family::Apple, 35),
        ("macbook", Family::Apple, 30),
        ("imac", Family::Apple, 30),
        ("android", Family::Linux, 30),
        ("raspberrypi", Family::Linux, 30),
        ("desktop-", Family::Windows, 15),
    ] {
        if has(&text, needle) {
            s[fam as usize] += pts;
        }
    }
    s
}

/// A classification result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OsGuess {
    pub family: Family,
    pub label: String,
    /// 0..=95. Never 100: a fingerprint is a guess.
    pub confidence: u8,
    /// Short, human-readable reason.
    pub basis: String,
}

/// Words for a confidence value, used wherever a guess is shown.
pub fn certainty(confidence: u8) -> &'static str {
    match confidence {
        0..=39 => "unsicher",
        40..=69 => "wahrscheinlich",
        _ => "sehr wahrscheinlich",
    }
}

/// Combine all observations of one host with the weaker hints.
pub fn guess(items: &[Syn], hints: &Hints) -> Option<OsGuess> {
    let mut fp = [0i32; FAMILIES];
    let mut label: [Option<&'static str>; FAMILIES] = [None; FAMILIES];
    let mut agree = [0u8; FAMILIES];
    let mut basis = String::new();
    let mut best_layout = String::new();
    let mut best_ttl = 0u8;

    for s in items {
        let o = parse_options(&s.opts);
        if s.rich {
            let mut hit = false;
            for r in RULES {
                let sc = score_rule(r, s, &o);
                if sc == 0 {
                    continue;
                }
                hit = true;
                let f = r.fam as usize;
                if sc > fp[f] {
                    fp[f] = sc;
                    label[f] = Some(r.os);
                    best_layout = o.layout.clone();
                    best_ttl = s.ttl;
                }
                agree[f] += 1;
            }
            if hit {
                continue;
            }
        }
        // No usable layout: the start TTL alone says little.
        let weak: &[(Family, i32)] = match initial_ttl(s.ttl) {
            128 => &[(Family::Windows, 32)],
            64 => &[(Family::Linux, 22), (Family::Apple, 18), (Family::Bsd, 12)],
            255 => &[(Family::Network, 25), (Family::Embedded, 15), (Family::Other, 12)],
            _ => &[],
        };
        for &(f, v) in weak {
            if v > fp[f as usize] {
                fp[f as usize] = v;
                if best_ttl == 0 {
                    best_ttl = s.ttl;
                }
            }
        }
    }
    // A second probe that agrees makes a fluke less likely.
    for f in 0..FAMILIES {
        if agree[f] >= 2 && fp[f] > 0 {
            fp[f] += 5;
        }
    }

    let hs = hint_scores(hints);
    let mut total = [0i32; FAMILIES];
    for f in 0..FAMILIES {
        total[f] = if fp[f] > 0 {
            (fp[f] + hs[f].min(25)).min(95)
        } else {
            hs[f].min(40)
        };
        // A strong clash lowers a fingerprint a little: Samba on Linux
        // opens 445, but a Windows-only banner on a Linux TTL is odd.
        if fp[f] > 0 {
            let others: i32 = (0..FAMILIES).filter(|&g| g != f).map(|g| hs[g]).max().unwrap_or(0);
            if others >= 40 {
                total[f] -= 15;
            }
        }
    }
    let (mut win, mut best) = (0usize, -1);
    for f in 0..FAMILIES {
        if total[f] > best {
            best = total[f];
            win = f;
        }
    }
    let (mut run_idx, mut runner) = (win, 0);
    for f in 0..FAMILIES {
        if f != win && total[f] > runner {
            runner = total[f];
            run_idx = f;
        }
    }
    let close = runner > 0 && runner >= best - 8;
    let mut conf = best;
    if close {
        conf -= 10;
    }
    // Even a weak guess is shown, with its percentage; only noise is dropped.
    if conf < 8 {
        return None;
    }
    let family = ALL[win];
    let mut name = match label[win] {
        Some(l) => String::from(l),
        None => String::from(family.label()),
    };
    // Port 62078 is Apple's lockdown service: a phone or tablet.
    // Two near-equal candidates without a matching rule: name both.
    if label[win].is_none() && close {
        name = format!("{} oder {}", family.label(), ALL[run_idx].label());
    }
    if family == Family::Apple && hints.ports.contains(&62078) {
        name = String::from("iOS / iPadOS");
    }
    if fp[win] > 0 {
        basis = format!("TCP-Fingerprint: TTL {}, Optionen {}", initial_ttl(best_ttl), if best_layout.is_empty() { "-" } else { best_layout.as_str() });
        if hs[win] > 0 {
            basis.push_str(", Hinweise passen");
        }
    } else {
        basis.push_str("nur Hinweise (Hersteller, Ports, Banner)");
    }
    Some(OsGuess { family, label: name, confidence: conf.clamp(0, 95) as u8, basis })
}
