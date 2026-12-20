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
            Self::Link => "Keine Netzwerkverbindung",
            Self::Address => "Keine gültige Netzkonfiguration",
            Self::Apipa => "Keine Adresse vom Router erhalten",
            Self::Gateway => "Router antwortet nicht",
            Self::Dns => "Namensauflösung gestört",
            Self::DnsServer => "Der konfigurierte DNS-Server antwortet nicht",
            Self::Portal => "Das Netz verlangt möglicherweise eine Anmeldung",
            Self::Upstream => "Internetverbindung gestört",
            Self::Modem => "Keine Antwort hinter dem Router",
            Self::Healthy => "Netzwerk und Internet erreichbar",
            Self::LocalOnly => "Lokales Netzwerk geprüft",
            Self::Uncertain => "Internet nur teilweise geprüft",
            Self::Partial => "Verbindung teilweise gestört",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
        Self::Link=>"Prüfe das Netzwerkkabel oder verbinde dich mit einem WLAN.",
        Self::Apipa=>"Dein Gerät hat eine selbst zugewiesene Adresse (169.254). Prüfe DHCP am Router oder starte den Router neu.",
        Self::Address=>"Prüfe Adressen, Präfixe, Router und automatische Konfiguration in den Systemeinstellungen.",
        Self::Gateway=>"Prüfe die Router-Adresse und die Verbindung zum Router. Eine fehlende Antwort kann auch an einer Firewall liegen.",
        Self::Dns=>"Teste einen öffentlichen DNS-Server. Prüfe anschließend den eingestellten DNS-Server am Router.",
        Self::DnsServer=>"Das Internet funktioniert, ein öffentlicher DNS-Server antwortet aber der eingestellte nicht. Der DNS-Server des Routers hat vermutlich ein Problem; ein öffentlicher DNS-Server als Ersatz hilft.",
        Self::Portal=>"Öffne eine Webseite im Browser und prüfe die Anmeldung. Die Antwort kann auch von einem Filter oder Proxy stammen.",
        Self::Upstream=>"Der Router ist erreichbar. Prüfe dessen Internetstatus und eine mögliche Störung beim Anbieter.",
        Self::Modem=>"Der Router ist erreichbar, aber externe Proben bleiben ohne Antwort. Prüfe Modem, Leitung und Anbieterstatus; Filter können diese Proben ebenfalls blockieren.",
        Self::Healthy=>"Namensauflösung und externe Erreichbarkeit wurden erfolgreich geprüft.",
        Self::LocalOnly=>"Prüfe Router und DNS-Konfiguration. Aktiviere Internettests für die Prüfung externer Ziele.",
        Self::Uncertain=>"Eine externe Verbindung funktioniert, aber die HTTP-Prüfantwort fehlt. Das allein beweist keine Störung.",
        Self::Partial=>"Mindestens ein Teil der Verbindung funktioniert. Prüfe die fehlgeschlagenen IPv4- oder IPv6-Tests in den Karten.", }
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
            Self::Link => "Kein Netzwerk – Kabel oder WLAN prüfen",
            Self::Address => "Verbunden, aber ohne gültige Adresse",
            Self::Apipa => "Keine DHCP-Adresse – Router prüfen",
            Self::Gateway => "Der Router antwortet nicht",
            Self::Dns => "Namensauflösung funktioniert nicht",
            Self::DnsServer => "Internet läuft – nur dein DNS-Server antwortet nicht",
            Self::Portal => "Dieses Netz verlangt eine Anmeldung",
            Self::Upstream => "Router ok, aber kein Internet",
            Self::Modem => "Router ok, aber keine Verbindung zum Anbieter",
            Self::Healthy => "Alles gut",
            Self::LocalOnly => "Lokales Netz ok – Internet nicht geprüft",
            Self::Uncertain => "Internet erreichbar – Prüfantwort unklar",
            Self::Partial => "Netzwerk teilweise erreichbar",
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
        Some(alloc::format!(
            "Der Ping ist etwa {}× höher als in diesem Netz üblich.",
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
        Some(alloc::format!("Vorher: {} – {}", p.at, p.diag.verdict()))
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
        name: "Surfen / E-Mail",
        max_avg: 150_000,
        max_jitter: u32::MAX,
        max_loss: 20,
        high_latency: "Hohe Latenz – Webseiten reagieren träge",
        high_jitter: "",
        loss: "Paketverlust – Webseiten und E-Mails laden eventuell stockend",
    },
    Usage {
        name: "Videoanrufe*",
        max_avg: 150_000,
        max_jitter: 30_000,
        max_loss: 10,
        high_latency: "Hohe Latenz – Gespräche kommen verzögert an",
        high_jitter: "Hoher Jitter – Videoanrufe könnten ruckeln",
        loss: "Paketverlust – Bild und Ton könnten aussetzen",
    },
    Usage {
        name: "Gaming",
        max_avg: 50_000,
        max_jitter: 15_000,
        max_loss: 5,
        high_latency: "Hoher Ping – Spiele reagieren verzögert",
        high_jitter: "Hoher Jitter – Spiele könnten ruckeln",
        loss: "Paketverlust – Spiele könnten Aussetzer zeigen",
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
