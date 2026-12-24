//! Pure diagnosis and quality rules, shared with host regression tests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Diagnosis {
    Link,
    Address,
    Apipa,
    Gateway,
    Dns,
    DnsServer,
    /// Router is fine but nothing answers beyond it (modem/line/provider).
    Modem,
    Portal,
    Upstream,
    Healthy,
    LocalOnly,
    Uncertain,
    Partial,
}
#[derive(Default, Clone, Copy)]
pub struct Evidence {
    pub link: bool,
    pub address: bool,
    pub apipa: bool,
    pub gateway: bool,
    pub dns: bool,
    pub external: bool,
    pub tcp: bool,
    pub portal: bool,
    pub http_ok: bool,
    /// A public resolver was asked for comparison.
    pub public_tested: bool,
    pub public_dns: bool,
    /// A TTL-2 probe was sent; `provider_hop` says whether a hop behind the router answered.
    pub provider_tested: bool,
    pub provider_hop: bool,
}
impl Diagnosis {
    pub fn title(self) -> &'static str {
        match self {
            Self::Link => "No network connection",
            Self::Address => "No valid network configuration",
            Self::Apipa => "No address received from the router",
            Self::Gateway => "Router does not answer",
            Self::Dns => "Name resolution disturbed",
            Self::DnsServer => "The configured DNS server does not answer",
            Self::Portal => "The network may require you to sign in",
            Self::Upstream => "Internet connection disturbed",
            Self::Modem => "No answer from behind the router",
            Self::Healthy => "Network and internet reachable",
            Self::LocalOnly => "Local network checked",
            Self::Uncertain => "Internet only partly checked",
            Self::Partial => "Connection partly disturbed",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
        Self::Link=>"Check the network cable or connect to a Wi-Fi network.",
        Self::Apipa=>"Your device has a self-assigned address (169.254). Check DHCP on the router or restart the router.",
        Self::Address=>"Check addresses, prefixes, router and automatic configuration in the system settings.",
        Self::Gateway=>"Check the router address and the connection to the router. A firewall can also cause a missing answer.",
        Self::Dns=>"Test a public DNS server. Then check the DNS server set in the router.",
        Self::DnsServer=>"The internet works and a public DNS server answers, but the configured one does not. The DNS server of the router probably has a problem; a public DNS server as a replacement helps.",
        Self::Portal=>"Open a web page in the browser and check the sign-in. The answer can also come from a filter or proxy.",
        Self::Upstream=>"The router is reachable. Check its internet status and a possible outage at the provider.",
        Self::Modem=>"The router is reachable, but external probes stay unanswered. Check the modem, the line and the provider status; filters can block these probes too.",
        Self::Healthy=>"Name resolution and external reachability were checked successfully.",
        Self::LocalOnly=>"Check the router and the DNS configuration. Turn on internet tests to check external targets.",
        Self::Uncertain=>"An external connection works, but the HTTP test answer is missing. This alone does not prove a fault.",
        Self::Partial=>"At least a part of the connection works. Check the failed IPv4 or IPv6 tests in the cards.", }
    }
}
impl Diagnosis {
    /// 0 green, 1 yellow (partly checked or fixable), 2 red.
    pub fn level(self) -> u8 {
        match self {
            Self::Healthy => 0,
            Self::Partial | Self::Uncertain | Self::LocalOnly | Self::Portal | Self::DnsServer => 1,
            _ => 2,
        }
    }
    /// One-sentence verdict for the big status line.
    pub fn verdict(self) -> &'static str {
        match self {
            Self::Link => "No network – check the cable or Wi-Fi",
            Self::Address => "Connected, but without a valid address",
            Self::Apipa => "No DHCP address – check the router",
            Self::Gateway => "The router does not answer",
            Self::Dns => "Name resolution does not work",
            Self::DnsServer => "The internet works – only your DNS server does not answer",
            Self::Portal => "This network requires you to sign in",
            Self::Upstream => "Router fine, but no internet",
            Self::Modem => "Router fine, but no connection to the provider",
            Self::Healthy => "Everything is fine",
            Self::LocalOnly => "Local network fine – internet not checked",
            Self::Uncertain => "Internet reachable – test answer unclear",
            Self::Partial => "Network partly reachable",
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Self::Link => "link",
            Self::Address => "address",
            Self::Apipa => "apipa",
            Self::Gateway => "gateway",
            Self::Dns => "dns",
            Self::DnsServer => "dns_server",
            Self::Portal => "portal",
            Self::Upstream => "upstream",
            Self::Modem => "modem",
            Self::Healthy => "healthy",
            Self::LocalOnly => "local",
            Self::Uncertain => "uncertain",
            Self::Partial => "partial",
        }
    }
    pub fn from_code(c: &str) -> Option<Self> {
        [
            Self::Link,
            Self::Address,
            Self::Apipa,
            Self::Gateway,
            Self::Dns,
            Self::DnsServer,
            Self::Portal,
            Self::Upstream,
            Self::Modem,
            Self::Healthy,
            Self::LocalOnly,
            Self::Uncertain,
            Self::Partial,
        ]
        .into_iter()
        .find(|d| d.code() == c)
    }
}

/// One finished check, persisted per network for the timeline and baseline.
#[derive(Clone)]
pub struct Run {
    pub at: alloc::string::String,
    pub net: alloc::string::String,
    pub diag: Diagnosis,
    /// Mean external (else router) ping in µs; 0 = not measured.
    pub avg: u32,
    /// Permille.
    pub loss: u32,
}
/// Typical latency of this network: median over healthy runs (needs 3).
pub fn baseline(runs: &[Run]) -> Option<u32> {
    let mut v: alloc::vec::Vec<u32> = runs
        .iter()
        .filter(|r| r.diag == Diagnosis::Healthy && r.avg > 0)
        .map(|r| r.avg)
        .collect();
    if v.len() < 3 {
        return None;
    }
    v.sort_unstable();
    Some(v[v.len() / 2])
}
/// Hint when the current latency is far above what is usual for this network.
pub fn latency_note(avg: u32, base: Option<u32>) -> Option<alloc::string::String> {
    let b = base?;
    if avg > 20_000 && avg / 2 > b {
        Some(tr!("The ping is about {}× higher than usual in this network.",
            (avg / b.max(1)).max(2)
        ))
    } else {
        None
    }
}
/// Difference to the previous check of the same network.
pub fn change_note(prev: Option<&Run>, cur: Diagnosis) -> Option<alloc::string::String> {
    let p = prev?;
    if p.diag == cur {
        None
    } else {
        Some(tr!("Before: {} – {}", p.at, p.diag.verdict()))
    }
}
/// How many of the newest runs share the level of the latest one, with that level.
pub fn since(runs: &[Run]) -> Option<(usize, u8)> {
    let last = runs.last()?.diag.level();
    Some((runs.iter().rev().take_while(|r| r.diag.level() == last).count(), last))
}
/// Mask the host part of private IPv4 addresses so reports can be shared.
pub fn redact_text(text: &str) -> alloc::string::String {
    let b = text.as_bytes();
    let mut out = alloc::string::String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() && (i == 0 || !(b[i - 1].is_ascii_digit() || b[i - 1] == b'.')) {
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') {
                j += 1;
            }
            let tok = &text[i..j];
            let parts: alloc::vec::Vec<&str> = tok.split('.').collect();
            let oct: alloc::vec::Vec<Option<u8>> = parts.iter().map(|p| p.parse().ok()).collect();
            if oct.len() == 4 && oct.iter().all(|o| o.is_some()) {
                let o: alloc::vec::Vec<u8> = oct.into_iter().flatten().collect();
                let private = o[0] == 10
                    || (o[0] == 192 && o[1] == 168)
                    || (o[0] == 172 && (16..32).contains(&o[1]))
                    || (o[0] == 169 && o[1] == 254);
                if private {
                    out.push_str(&alloc::format!("{}.{}.{}.x", o[0], o[1], o[2]));
                } else {
                    out.push_str(tok);
                }
            } else {
                out.push_str(tok);
            }
            i = j;
        } else {
            let ch = text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

pub fn diagnose(e: Evidence) -> Diagnosis {
    // Ordered rules: strong positive evidence outranks a filtered gateway probe.
    if !e.link {
        Diagnosis::Link
    } else if e.apipa {
        Diagnosis::Apipa
    } else if !e.address {
        Diagnosis::Address
    } else if e.portal {
        Diagnosis::Portal
    } else if !e.dns && e.public_tested && e.public_dns {
        Diagnosis::DnsServer
    } else if e.external && e.tcp && !e.dns {
        Diagnosis::Dns
    } else if e.external && e.tcp && e.dns && e.http_ok {
        Diagnosis::Healthy
    } else if !e.gateway {
        Diagnosis::Gateway
    } else if !e.dns {
        Diagnosis::Dns
    } else if !e.external {
        Diagnosis::LocalOnly
    } else if !e.tcp {
        if e.provider_tested && !e.provider_hop {
            Diagnosis::Modem
        } else {
            Diagnosis::Upstream
        }
    } else {
        Diagnosis::Uncertain
    }
}
/// None: no successful samples, rather than a fictitious zero latency.
pub fn quality(samples: &[u32]) -> Option<(u32, u32, u32)> {
    if samples.is_empty() {
        return None;
    }
    let good: alloc::vec::Vec<u32> = samples.iter().copied().filter(|s| *s != u32::MAX).collect();
    if good.is_empty() {
        return None;
    }
    let avg = (good.iter().map(|s| *s as u64).sum::<u64>() / good.len() as u64) as u32;
    // Fixed-point RFC-3550-style smoothing, applied to consecutive RTTs.
    let mut jitter = 0i64;
    for w in samples.windows(2) {
        if w[0] != u32::MAX && w[1] != u32::MAX {
            jitter += (w[0].abs_diff(w[1]) as i64 * 16 - jitter) / 16;
        }
    }
    Some((
        avg,
        (jitter / 16) as u32,
        ((samples.len() - good.len()) * 1000 / samples.len()) as u32,
    ))
}
/// Thresholds per usage; the UI and the rules read only this table.
pub struct Usage {
    pub name: &'static str,
    pub max_avg: u32,
    /// u32::MAX: jitter is irrelevant for this usage.
    pub max_jitter: u32,
    /// Permille.
    pub max_loss: u32,
    pub high_latency: &'static str,
    pub high_jitter: &'static str,
    pub loss: &'static str,
}
pub const USAGES: [Usage; 3] = [
    Usage {
        name: "Browsing / email",
        max_avg: 150_000,
        max_jitter: u32::MAX,
        max_loss: 20,
        high_latency: "High latency – web pages react slowly",
        high_jitter: "",
        loss: "Packet loss – web pages and emails may load haltingly",
    },
    Usage {
        name: "Video calls*",
        max_avg: 150_000,
        max_jitter: 30_000,
        max_loss: 10,
        high_latency: "High latency – calls arrive with a delay",
        high_jitter: "High jitter – video calls could stutter",
        loss: "Packet loss – picture and sound could drop out",
    },
    Usage {
        name: "Gaming",
        max_avg: 50_000,
        max_jitter: 15_000,
        max_loss: 5,
        high_latency: "High ping – games react with a delay",
        high_jitter: "High jitter – games could stutter",
        loss: "Packet loss – games could drop out",
    },
];
/// 0 green, 1 yellow, 2 red.
pub fn grade(avg: u32, jitter: u32, loss: u32, mode: usize) -> u8 {
    let u = &USAGES[mode.min(USAGES.len() - 1)];
    let (max_avg, max_jitter, max_loss) = (u.max_avg, u.max_jitter, u.max_loss);
    if avg < max_avg && jitter < max_jitter && loss < max_loss {
        0
    } else if avg < max_avg * 2 && (max_jitter == u32::MAX || jitter < max_jitter * 2) && loss < 100 {
        1
    } else {
        2
    }
}
/// Concrete reason for a yellow/red grade (None when green).
pub fn reason(avg: u32, jitter: u32, loss: u32, mode: usize) -> Option<&'static str> {
    let u = &USAGES[mode.min(USAGES.len() - 1)];
    if grade(avg, jitter, loss, mode) == 0 {
        None
    } else if loss >= u.max_loss {
        Some(u.loss)
    } else if jitter >= u.max_jitter {
        Some(u.high_jitter)
    } else {
        Some(u.high_latency)
    }
}
/// Worst grade over several measured series (gateway, internet targets).
/// None when no series has a successful sample.
pub fn assess(series: &[Option<(u32, u32, u32)>], mode: usize) -> Option<(u8, Option<&'static str>)> {
    let mut worst: Option<(u8, Option<&'static str>)> = None;
    for (avg, jitter, loss) in series.iter().flatten().copied() {
        let g = grade(avg, jitter, loss, mode);
        if worst.map(|w| g > w.0).unwrap_or(true) {
            worst = Some((g, reason(avg, jitter, loss, mode)));
        }
    }
    worst
}

/// Ethernet IPv4 configuration: reject APIPA, multicast and unusable host addresses.
pub fn valid_config(ip: [u8; 4], mask: [u8; 4], gw: [u8; 4]) -> bool {
    let addr = u32::from_be_bytes(ip);
    let mask = u32::from_be_bytes(mask);
    let host = !mask;
    let gateway = u32::from_be_bytes(gw);
    let unicast = |a: [u8; 4]| a[0] != 0 && a[0] != 127 && a[0] < 224;
    unicast(ip)
        && unicast(gw)
        && ip[..2] != [169, 254]
        && mask != 0
        && host & host.wrapping_add(1) == 0
        && (host <= 1 || (addr & host != 0 && addr & host != host))
        && (addr & mask) == (gateway & mask)
        && (host <= 1 || (gateway & host != 0 && gateway & host != host))
        && gw[..2] != [169, 254]
        && addr != gateway
}
