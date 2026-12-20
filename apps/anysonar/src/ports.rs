//! Port scanner: TCP connect scan (no privileges needed) with banner
//! grabbing, and a UDP scan that sends protocol-specific probes to
//! well-known services. SYN scans would need raw sockets, which anyOS
//! does not expose; the UI says so instead of faking it.

use crate::util::{self, Lock};
use crate::port_rules::Options;
use anyos_std::{format, String, Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    Open,
    Closed,
    Filtered,
}

/// TCP connect probe. A quick failure means RST (closed), running into
/// the timeout means the SYN was dropped (filtered).
pub fn tcp_probe(ip: [u8; 4], port: u16, timeout_ms: u32) -> Probe {
    let t0 = util::now_ms();
    let s = anyos_std::net::tcp_connect(&ip, port, timeout_ms);
    if s != u32::MAX {
        anyos_std::net::tcp_close(s);
        return Probe::Open;
    }
    if util::now_ms().wrapping_sub(t0) + 30 < timeout_ms { Probe::Closed } else { Probe::Filtered }
}

/// SYN scan requested for TCP probes (half-open, needs the kernel probe).
pub static SYN: AtomicBool = AtomicBool::new(false);
/// Ports that were probed by connect because SYN was unavailable.
pub static SYN_FALLBACK: AtomicU32 = AtomicU32::new(0);

/// Forget the outcome of earlier runs; call when a scan starts.
pub fn syn_reset() {
    SYN_FALLBACK.store(0, Ordering::Release);
}

/// SYN probe: SYN-ACK = open, RST = closed, silence = filtered. No
/// connection is established. Returns `None` if the kernel will not do it
/// for this target, so the caller can fall back to a connect probe.
pub fn syn_probe(ip: [u8; 4], port: u16, timeout_ms: u32) -> Option<Probe> {
    use anyos_std::net::{OsProbeError, SynResult};
    // The kernel rate limit is shared by all workers; wait it out briefly.
    for _ in 0..200 {
        match anyos_std::net::syn_probe(&ip, port, timeout_ms) {
            Ok(SynResult::Open) => return Some(Probe::Open),
            Ok(SynResult::Closed) => return Some(Probe::Closed),
            Ok(SynResult::Filtered) => return Some(Probe::Filtered),
            Err(OsProbeError::Throttled) => util::sleep(10),
            // Denied: outside what this user may probe; connect instead.
            Err(_) => return None,
        }
    }
    None
}

/// TCP probe honouring the SYN switch; falls back to connect.
pub fn tcp_probe_mode(ip: [u8; 4], port: u16, timeout_ms: u32) -> Probe {
    if SYN.load(Ordering::Acquire) {
        if let Some(r) = syn_probe(ip, port, timeout_ms) {
            return r;
        }
        SYN_FALLBACK.fetch_add(1, Ordering::AcqRel);
    }
    tcp_probe(ip, port, timeout_ms)
}

/// " · SYN-Scan …" suffix for the status line of a finished run.
pub fn syn_note() -> String {
    if !SYN.load(Ordering::Acquire) {
        return String::new();
    }
    let n = SYN_FALLBACK.load(Ordering::Acquire);
    if n == 0 {
        String::from(" · SYN-Scan")
    } else {
        format!(" · SYN-Scan, {} Ports per Connect (SYN vom Kernel verweigert)", n)
    }
}

pub fn to_state(p: Probe) -> crate::port_log::State {
    match p {
        Probe::Open => crate::port_log::State::Open,
        Probe::Closed => crate::port_log::State::Closed,
        Probe::Filtered => crate::port_log::State::Filtered,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Proto {
    Tcp,
    Udp,
    /// TCP-Connect and UDP probes in one run.
    Both,
}

#[derive(Clone)]
pub struct PortResult {
    pub address: core::net::IpAddr,
    pub port: u16,
    pub proto: Proto,
    pub service: String,
    pub banner: String,
    pub found_at: u32,
    pub elapsed_ms: u32,
    pub raw: String,
}

pub struct State {
    pub target: String,
    pub ip: core::net::IpAddr,
    pub proto: Proto,
    pub results: Vec<PortResult>,
    pub total: u32,
    pub scanned: u32,
    pub closed: u32,
    pub filtered: u32,
    pub started: u32,
    pub finished: u32,
    pub status: String,
    pub error: bool,
    /// Ports left out because an earlier run already checked them.
    pub skipped: u32,
}

pub static ST: Lock<State> = Lock::new(State {
    target: String::new(),
    ip: crate::address::UNRESOLVED,
    proto: Proto::Tcp,
    results: Vec::new(),
    total: 0,
    scanned: 0,
    closed: 0,
    filtered: 0,
    started: 0,
    finished: 0,
    status: String::new(),
    error: false,
    skipped: 0,
});

pub static RUN: AtomicBool = AtomicBool::new(false);
/// (port, is_udp) probes of the current run, TCP and UDP interleaved.
static PORT_LIST: Lock<Vec<(u16, bool)>> = Lock::new(Vec::new());
/// UDP probes currently in flight (UDP sockets are scarcer than TCP ones).
static UDP_LIMIT: AtomicU32 = AtomicU32::new(UDP_MAX);
static UDP_ACTIVE: AtomicU32 = AtomicU32::new(0);
pub const UDP_MAX: u32 = 6;
static NEXT: AtomicU32 = AtomicU32::new(0);
static OPTIONS: Lock<Options> = Lock::new(Options::DEFAULT);
static TIMEOUT: AtomicU32 = AtomicU32::new(700);
pub static DELAY: AtomicU32 = AtomicU32::new(0);

pub const QUICK: &[u16] = &[
    21, 22, 23, 25, 53, 80, 81, 88, 110, 111, 135, 139, 143, 389, 443, 445, 465, 515, 548, 554, 587,
    631, 993, 995, 1080, 1433, 1521, 1723, 1883, 2049, 2375, 3000, 3306, 3389, 5000, 5001, 5060, 5432,
    5900, 5985, 6379, 6443, 7000, 8000, 8008, 8009, 8080, 8081, 8443, 8888, 9000, 9090, 9100, 9200,
    10000, 11211, 27017, 32400, 49152, 62078,
];

/// UDP services we know how to probe.
pub const UDP_PORTS: &[u16] = &[53, 69, 123, 137, 161, 500, 1900, 5060, 5353, 11211];

/// Parse "1-1024", "22,80,443" or mixes. Returns sorted unique ports.
pub fn parse_ports(s: &str) -> Option<Vec<u16>> { crate::port_rules::parse_ports(s) }

pub fn service_name(port: u16, proto: Proto) -> &'static str {
    if proto == Proto::Udp {
        match port {
            53 => return "DNS",
            67 => return "DHCP",
            69 => return "TFTP",
            123 => return "NTP",
            137 => return "NetBIOS-NS",
            161 => return "SNMP",
            500 => return "IKE / IPsec",
            1900 => return "SSDP / UPnP",
            5060 => return "SIP",
            5353 => return "mDNS / Bonjour",
            11211 => return "Memcached",
            _ => {}
        }
    }
    match port {
        20 | 21 => "FTP",
        22 => "SSH",
        23 => "Telnet",
        25 | 465 | 587 => "SMTP",
        53 => "DNS",
        80 | 81 | 8000 | 8080 | 8081 | 8888 => "HTTP",
        88 => "Kerberos",
        110 => "POP3",
        111 => "RPC",
        135 => "MS-RPC",
        139 => "NetBIOS-SSN",
        143 => "IMAP",
        389 => "LDAP",
        443 | 8443 | 6443 => "HTTPS",
        445 => "SMB",
        515 => "LPD (Drucker)",
        548 => "AFP (Apple)",
        554 => "RTSP (Stream)",
        631 => "IPP (Drucker)",
        636 => "LDAPS",
        993 => "IMAPS",
        995 => "POP3S",
        1080 => "SOCKS",
        1433 => "MS-SQL",
        1521 => "Oracle DB",
        1723 => "PPTP-VPN",
        1883 => "MQTT",
        8883 => "MQTTS",
        8096 => "HTTP / Jellyfin",
        8200 => "HTTP / DLNA",
        2049 => "NFS",
        2375 => "Docker API",
        3000 => "Web-App",
        3306 => "MySQL",
        3389 => "RDP",
        5000 => "HTTP / NAS-Web",
        5001 => "HTTPS / NAS-Web",
        5060 => "SIP",
        5432 => "PostgreSQL",
        5900..=5909 => "VNC",
        5985 => "WinRM",
        6379 => "Redis",
        7000 => "AirPlay",
        8008 | 8009 => "Chromecast",
        9000 => "Web-Admin",
        9090 => "Web-Konsole",
        9100 => "JetDirect (Drucker)",
        9200 => "Elasticsearch",
        10000 => "Webmin",
        11211 => "Memcached",
        27017 => "MongoDB",
        32400 => "Plex",
        49152 => "UPnP",
        62078 => "Apple iDevice",
        _ => "",
    }
}

fn is_http_port(port: u16) -> bool {
    matches!(port, 80 | 81 | 3000 | 5000 | 7000 | 8000 | 8008 | 8096 | 8200 | 8080 | 8081 | 8888 | 9000 | 9090 | 10000 | 32400 | 49152 | 2375 | 9200)
}

fn recv_for(sock: u32, ms: u32, buf: &mut Vec<u8>) {
    let end = util::now_ms().wrapping_add(ms);
    let mut tmp = [0u8; 1024];
    while (end.wrapping_sub(util::now_ms()) as i32) > 0 && buf.len() < 2048 {
        let avail = anyos_std::net::tcp_recv_available(sock);
        if avail >= u32::MAX - 1 {
            break;
        }
        if avail == 0 {
            if !buf.is_empty() {
                // Give the rest of a multi-segment banner a moment.
                util::sleep(40);
                if anyos_std::net::tcp_recv_available(sock) == 0 {
                    break;
                }
                continue;
            }
            util::sleep(20);
            continue;
        }
        let cap=(2048-buf.len()).min(tmp.len());
        let n = anyos_std::net::tcp_recv(sock, &mut tmp[..cap]);
        if n == 0 || n == u32::MAX {
            break;
        }
        buf.extend_from_slice(&tmp[..n as usize]);
    }
}

fn header(resp: &str, name: &str) -> Option<String> {
    for line in resp.split("\r\n") {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case(name) {
                return Some(String::from(v.trim()));
            }
        }
    }
    None
}

/// Identify the service behind an open TCP port. Returns (service, info).
pub fn grab(ip: [u8; 4], port: u16) -> (String, String) {
    let (service, banner, _) = grab_detail(ip, port);
    (service, banner)
}

pub fn grab_detail(ip: [u8; 4], port: u16) -> (String, String, String) {
    grab_detail_ip(core::net::IpAddr::V4(ip.into()), port)
}

pub fn grab_detail_ip(ip: core::net::IpAddr, port: u16) -> (String, String, String) {
    let base = String::from(service_name(port, Proto::Tcp));
    if matches!(port,443|465|636|993|995|5001|6443|8443|8883) {
        let host=util::ip_str(&ip);
        let (info,raw)=crate::port_tls::inspect(ip,port,&host);
        return (base,info,raw);
    }
    let sock = util::connect_ip(ip, port, 1500);
    if sock == u32::MAX {
        return (base, String::new(), String::new());
    }
    let mut data = Vec::new();
    // Server-first protocols greet on their own.
    if !is_http_port(port) && port != 443 && port != 8443 {
        recv_for(sock, 1200, &mut data);
    }
    if port==445 && data.is_empty() {
        // A protocol negotiation only: no session setup or credentials.
        let dialect=b"\x02NT LM 0.12\0";
        let n=32+1+2+dialect.len();
        let mut request=alloc::vec![0u8;4+32];
        request[3]=n as u8; request[4..8].copy_from_slice(b"\xffSMB"); request[8]=0x72;
        request[13]=0x18; request[14]=1; request[15]=0x28;
        request.push(0); request.extend_from_slice(&(dialect.len() as u16).to_le_bytes()); request.extend_from_slice(dialect);
        if anyos_std::net::tcp_send(sock,&request)!=u32::MAX { recv_for(sock,1200,&mut data); }
        anyos_std::net::tcp_close(sock);
        let v1=crate::port_rules::smb1_reply(&data);
        return (String::from(if v1 {"SMBv1"}else{"SMB"}),String::from(if v1 {"SMBv1-Negotiation akzeptiert (ohne Anmeldung)"}else{"SMB-Port erreichbar; Version nicht bestätigt"}),crate::port_rules::raw_text(&data));
    }
    if data.is_empty() {
        let probe = if is_http_port(port) || base.starts_with("HTTP") || base.is_empty() {
            format!("HEAD / HTTP/1.0\r\nHost: {}\r\nUser-Agent: anysonar/1.0\r\n\r\n", crate::address::Target { ip, zone: None }.authority(port))
        } else if port == 6379 {
            String::from("PING\r\n")
        } else {
            String::new()
        };
        if !probe.is_empty() && anyos_std::net::tcp_send(sock, probe.as_bytes()) != u32::MAX {
            recv_for(sock, 1500, &mut data);
        }
    }
    anyos_std::net::tcp_close(sock);
    let (svc, mut info) = identify(port, &base, &data);
    if svc.starts_with("HTTP") && !svc.starts_with("HTTPS") {
        // HEAD has no body; retrieve a bounded prefix without following redirects.
        let sock=util::connect_ip(ip,port,700);
        if sock!=u32::MAX {
            let req=format!("GET / HTTP/1.0\r\nHost: {}\r\nUser-Agent: anysonar/1.0\r\nConnection: close\r\n\r\n",crate::address::Target { ip, zone: None }.authority(port));
            let mut body=Vec::new();
            if anyos_std::net::tcp_send(sock,req.as_bytes())!=u32::MAX {recv_for(sock,700,&mut body);}
            anyos_std::net::tcp_close(sock);
            if let Some(title)=crate::port_rules::http_title(&body) {if !info.is_empty(){info.push_str(" · ");}info.push_str(&title);}
        }
    }
    (svc, info, crate::port_rules::raw_text(&data))
}

fn identify(port: u16, base: &str, data: &[u8]) -> (String, String) {
    if data.is_empty() {
        let info = match port {
            443 | 8443 | 6443 => "TLS-verschlüsselt",
            445 => "Windows-Dateifreigabe",
            3389 => "Windows Remote Desktop",
            139 => "NetBIOS-Sitzung",
            135 => "Windows RPC-Endpunkt",
            _ => "",
        };
        return (String::from(base), String::from(info));
    }
    let text = core::str::from_utf8(&data[..data.len().min(2048)]).unwrap_or("");
    let line = util::first_line(data);
    if line.starts_with("SSH-") {
        return (String::from("SSH"), line);
    }
    if line.starts_with("HTTP/") {
        let status = String::from(line.get(9..).unwrap_or("").trim());
        let mut info = String::new();
        if let Some(s) = header(text, "Server") {
            info.push_str(&s);
        }
        if let Some(p) = header(text, "X-Powered-By") {
            if !info.is_empty() {
                info.push_str(" · ");
            }
            info.push_str(&p);
        }
        if info.is_empty() {
            info = status.clone();
        } else if !status.starts_with("200") {
            info.push_str(&format!("  [{}]", status));
        }
        if let Some(loc) = header(text, "Location") {
            if loc.starts_with("https") {
                info.push_str(" → HTTPS");
            }
        }
        return (String::from(if base.is_empty() || base == "HTTP" { "HTTP" } else { base }), info);
    }
    if line.starts_with("RFB ") {
        return (String::from("VNC"), format!("Protokoll {}", line.get(4..).unwrap_or("")));
    }
    if line.starts_with("+PONG") {
        return (String::from("Redis"), String::from("antwortet ohne Passwort!"));
    }
    if line.starts_with("+OK") {
        return (String::from("POP3"), line);
    }
    if line.starts_with("* OK") {
        return (String::from("IMAP"), line);
    }
    if line.starts_with("220") {
        let low = line.to_ascii_lowercase();
        let svc = if low.contains("ftp") || port == 21 {
            "FTP"
        } else if low.contains("smtp") || low.contains("esmtp") || matches!(port, 25 | 465 | 587) {
            "SMTP"
        } else {
            base
        };
        return (String::from(svc), line);
    }
    // MySQL handshake: [len:3][seq][protocol 10][version\0]
    if data.len() > 6 && data[4] == 10 {
        let v: Vec<u8> = data[5..].iter().take_while(|&&b| b != 0).copied().collect();
        if !v.is_empty() && v.iter().all(|b| b.is_ascii_graphic()) {
            return (String::from("MySQL"), format!("Version {}", core::str::from_utf8(&v).unwrap_or("")));
        }
    }
    let p = util::printable(data, 120);
    (String::from(base), if p.len() >= 3 { p } else { format!("{} Bytes Binärdaten", data.len()) })
}

// ── UDP probes ──────────────────────────────────────────────────────────────

pub fn udp_probe(ip: [u8; 4], port: u16) -> Option<String> {
    udp_probe_ip(core::net::IpAddr::V4(ip.into()), port)
}

pub fn udp_probe_ip(ip: core::net::IpAddr, port: u16) -> Option<String> {
    let pkt: Vec<u8> = match port {
        53 => {
            // version.bind TXT in class CHAOS reveals the server software.
            let mut q = crate::dns::build_query("version.bind", crate::dns::T_TXT, 0xBEEF, false);
            let n = q.len();
            q[n - 1] = 3;
            q
        }
        123 => {
            let mut p = alloc::vec![0u8; 48];
            p[0] = 0x1B; // LI=0, VN=3, Mode=3 (client)
            p
        }
        137 => {
            // Reuse the NetBIOS status query.
            let core::net::IpAddr::V4(v4) = ip else { return None };
            return crate::names::netbios(v4.octets(), 900).map(|n| format!("Name: {}", n));
        }
        161 => snmp_get_sysdescr(),
        1900 => format!(
            "M-SEARCH * HTTP/1.1\r\nHOST: {}\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: ssdp:all\r\n\r\n",
            crate::address::Target { ip, zone: None }.authority(1900)
        )
        .into_bytes(),
        5353 => {
            if let core::net::IpAddr::V4(v4)=ip{return crate::names::mdns(v4.octets(),900).map(|n|format!("Bonjour-Name: {}",n));}
            crate::dns::build_query("_services._dns-sd._udp.local",crate::dns::T_PTR,0xBEEF,false)
        }
        5060 => format!(
            "OPTIONS sip:{0} SIP/2.0\r\nVia: SIP/2.0/UDP 0.0.0.0;branch=z9hG4bK-anysonar\r\nFrom: <sip:sonar@anyos>;tag=1\r\nTo: <sip:{0}>\r\nCall-ID: anysonar-1\r\nCSeq: 1 OPTIONS\r\nMax-Forwards: 70\r\nContent-Length: 0\r\n\r\n",
            format!("{}", ip)
        )
        .into_bytes(),
        11211 => b"\x00\x01\x00\x00\x00\x01\x00\x00stats\r\n".to_vec(),
        69 => b"\x00\x01anysonar-probe\x00octet\x00".to_vec(),
        500 => {
            // IKEv1 header with random initiator cookie, no payloads.
            let mut p = alloc::vec![0u8; 28];
            p[..8].copy_from_slice(&[0x41, 0x6E, 0x79, 0x53, 0x6F, 0x6E, 0x61, 0x72]);
            p[17] = 0x10;
            p[18] = 2;
            p[27] = 28;
            p
        }
        67 => return None,
        _ => alloc::vec![0u8; 0],
    };
    let resp = util::udp_exchange_ip(ip, port, &pkt, 1200, &|_p: &[u8]| true)?;
    Some(match port {
        53 => match crate::dns::parse(&resp, 0xBEEF) {
            Some(a) => {
                let v = a.records.iter().find(|r| r.rtype == crate::dns::T_TXT).map(|r| r.data.clone());
                format!("{}{}", crate::dns::rcode_name(a.rcode), v.map(|v| format!(" · {}", v)).unwrap_or_default())
            }
            None => String::from("DNS-Antwort"),
        },
        123 if resp.len() >= 2 => format!("NTP v{} · Stratum {}", (resp[0] >> 3) & 7, resp[1]),
        161 => parse_snmp_string(&resp).map(|s| format!("sysDescr: {}", s)).unwrap_or_else(|| String::from("SNMP antwortet (Community \"public\")")),
        1900 => {
            let t = core::str::from_utf8(&resp).unwrap_or("");
            header(t, "SERVER").or_else(|| header(t, "ST")).unwrap_or_else(|| String::from("UPnP-Gerät"))
        }
        5060 => {
            let t = core::str::from_utf8(&resp).unwrap_or("");
            header(t, "User-Agent").or_else(|| header(t, "Server")).unwrap_or_else(|| util::first_line(&resp))
        }
        11211 => util::first_line(&resp),
        _ => format!("{} Bytes Antwort", resp.len()),
    })
}

/// SNMPv1 GetRequest for sysDescr.0 with community "public".
fn snmp_get_sysdescr() -> Vec<u8> {
    let oid: &[u8] = &[0x06, 0x08, 0x2B, 0x06, 0x01, 0x02, 0x01, 0x01, 0x01, 0x00];
    let mut varbind = Vec::new();
    varbind.extend_from_slice(oid);
    varbind.extend_from_slice(&[0x05, 0x00]);
    let mut vb = alloc::vec![0x30, varbind.len() as u8];
    vb.extend_from_slice(&varbind);
    let mut vbl = alloc::vec![0x30, vb.len() as u8];
    vbl.extend_from_slice(&vb);
    let mut pdu_body = alloc::vec![0x02, 0x01, 0x2A, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00];
    pdu_body.extend_from_slice(&vbl);
    let mut pdu = alloc::vec![0xA0, pdu_body.len() as u8];
    pdu.extend_from_slice(&pdu_body);
    let mut msg_body = alloc::vec![0x02, 0x01, 0x00, 0x04, 0x06];
    msg_body.extend_from_slice(b"public");
    msg_body.extend_from_slice(&pdu);
    let mut msg = alloc::vec![0x30, msg_body.len() as u8];
    msg.extend_from_slice(&msg_body);
    msg
}

/// Last OCTET STRING in an SNMP response (the varbind value).
fn parse_snmp_string(resp: &[u8]) -> Option<String> {
    let mut best = None;
    let mut i = 0;
    while i + 2 < resp.len() {
        if resp[i] == 0x04 {
            let (len, hdr) = if resp[i + 1] & 0x80 != 0 {
                if resp[i + 1] == 0x81 && i + 2 < resp.len() { (resp[i + 2] as usize, 3) } else { (0, 2) }
            } else {
                (resp[i + 1] as usize, 2)
            };
            if len > 0 && i + hdr + len <= resp.len() {
                let s = util::printable(&resp[i + hdr..i + hdr + len], 160);
                if s != "public" && !s.is_empty() {
                    best = Some(s);
                }
                i += hdr + len;
                continue;
            }
        }
        i += 1;
    }
    best
}

// ── Engine ──────────────────────────────────────────────────────────────────

/// Split a port selection into the TCP and UDP port lists for a protocol
/// choice (0 = TCP-Connect, 1 = UDP, 2 = both). `preset` marks the built-in
/// lists, where UDP uses its own list of probeable services; otherwise UDP
/// only keeps the requested ports that have a probe.
pub fn split(choice: u8, tcp: Vec<u16>, preset: bool) -> Result<(Vec<u16>, Vec<u16>), String> {
    if choice == 0 {
        return Ok((tcp, Vec::new()));
    }
    let udp: Vec<u16> = if preset { UDP_PORTS.to_vec() } else { tcp.iter().copied().filter(|p| UDP_PORTS.contains(p)).collect() };
    if choice == 1 {
        if udp.is_empty() {
            return Err(String::from("Im Bereich liegt kein unterstützter UDP-Dienst"));
        }
        return Ok((Vec::new(), udp));
    }
    Ok((tcp, udp))
}

pub fn proto_of(tcp: &[u16], udp: &[u16]) -> Proto {
    if udp.is_empty() { Proto::Tcp } else if tcp.is_empty() { Proto::Udp } else { Proto::Both }
}

/// Merge both lists so UDP probes are spread evenly between the TCP ones.
pub fn interleave(tcp: &[u16], udp: &[u16]) -> Vec<(u16, bool)> {
    let mut out = Vec::with_capacity(tcp.len() + udp.len());
    let (mut ti, mut ui) = (0usize, 0usize);
    while ti < tcp.len() || ui < udp.len() {
        // Take UDP when its share of the finished work lags behind.
        let take_udp = ti >= tcp.len() || (ui < udp.len() && ui * tcp.len() <= ti * udp.len());
        if take_udp {
            out.push((udp[ui], true));
            ui += 1;
        } else {
            out.push((tcp[ti], false));
            ti += 1;
        }
    }
    out
}

/// Wait for a free UDP slot. False when the scan was stopped meanwhile.
pub fn udp_acquire(run: &AtomicBool, max: u32) -> bool {
    loop {
        if !run.load(Ordering::Relaxed) {
            return false;
        }
        let c = UDP_ACTIVE.load(Ordering::Acquire);
        if c < max && UDP_ACTIVE.compare_exchange(c, c + 1, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            return true;
        }
        util::sleep(5);
    }
}

pub fn udp_release() {
    UDP_ACTIVE.fetch_sub(1, Ordering::AcqRel);
}

static SCAN_FAMILY: AtomicU32 = AtomicU32::new(0);

pub fn start(pool: &mut util::Pool, target: &str, tcp: Vec<u16>, udp: Vec<u16>, options: Options, family: crate::address::Family) -> Result<(), String> {
    if RUN.load(Ordering::Acquire) || pool.busy() {
        return Err(String::from("Scan läuft bereits"));
    }
    let target = String::from(target.trim());
    if target.is_empty() {
        return Err(String::from("Bitte ein Ziel eingeben"));
    }
    let proto = proto_of(&tcp, &udp);
    let ports = interleave(&tcp, &udp);
    if ports.is_empty() {
        return Err(String::from("Keine Ports ausgewählt"));
    }
    {
        let mut st = ST.lock();
        st.target = target;
        st.ip = crate::address::UNRESOLVED;
        st.proto = proto;
        st.results.clear();
        st.total = ports.len() as u32;
        st.scanned = 0;
        st.closed = 0;
        st.filtered = 0;
        st.started = util::now_ms();
        st.finished = 0;
        st.error = false;
        st.skipped = 0;
        st.status = String::from("Löse Ziel auf…");
    }
    *OPTIONS.lock() = options;
    SCAN_FAMILY.store(family as u32, Ordering::Release);
    syn_reset();
    *PORT_LIST.lock() = ports;
    NEXT.store(0, Ordering::Release);
    PAUSE.store(false, Ordering::Release);
    RUN.store(true, Ordering::Release);
    if !pool.spawn(coordinator, "portscan") {
        RUN.store(false, Ordering::Release);
        return Err(String::from("Konnte Scan-Thread nicht starten"));
    }
    Ok(())
}

pub static PAUSE: AtomicBool = AtomicBool::new(false);
static PAUSED_AT: AtomicU32 = AtomicU32::new(0);

pub fn stop() {
    RUN.store(false, Ordering::Release);
    PAUSE.store(false, Ordering::Release);
}

pub fn paused() -> bool {
    PAUSE.load(Ordering::Relaxed)
}

/// Pause: running probes finish, no new ones start.
pub fn pause() {
    if RUN.load(Ordering::Acquire) && !PAUSE.swap(true, Ordering::AcqRel) {
        PAUSED_AT.store(util::now_ms(), Ordering::Release);
    }
}

/// Resume and shift the start time so the pause does not count as scan time.
pub fn resume() {
    if PAUSE.swap(false, Ordering::AcqRel) {
        let d = util::now_ms().wrapping_sub(PAUSED_AT.load(Ordering::Acquire));
        let mut st = ST.lock();
        if st.started != 0 { st.started = st.started.wrapping_add(d); }
    }
}

fn coordinator() {
    let target = ST.lock().target.clone();
    let resolved = util::resolve_family(&target,crate::address::Family::from_u32(SCAN_FAMILY.load(Ordering::Acquire)));
    let ip = match resolved { Ok(t) => t.ip, Err(e) => {
        let mut st = ST.lock();
        st.status = e;
        st.error = true;
        st.finished = util::now_ms();
        RUN.store(false, Ordering::Release);
        return;
    }};
    if let Err(e) = util::check_scan_ip(ip) {
        let mut st = ST.lock();
        st.ip = ip;
        st.status = e;
        st.error = true;
        st.finished = util::now_ms();
        RUN.store(false, Ordering::Release);
        return;
    }
    let proto = {
        let mut st = ST.lock();
        st.ip = ip;
        st.status = String::from("Scanne…");
        st.proto
    };
    if !RUN.load(Ordering::Acquire) {
        let mut st = ST.lock(); st.status = String::from("Abgebrochen"); st.finished = util::now_ms(); return;
    }
    let options = *OPTIONS.lock();
    TIMEOUT.store(options.timeout, Ordering::Release);
    DELAY.store(options.delay_ms, Ordering::Release);
    crate::port_history::begin_scan(ip);
    // External hosts are probed once; later runs only add unchecked ports.
    if !options.rescan && !util::is_local_ip(ip) {
        let all = PORT_LIST.lock().clone();
        let todo: Vec<(u16, bool)> = all.iter().copied().filter(|&(p, udp)| !crate::port_history::checked(ip, p, udp)).collect();
        let skipped = (all.len() - todo.len()) as u32;
        let empty = todo.is_empty();
        *PORT_LIST.lock() = todo;
        let mut st = ST.lock();
        st.skipped = skipped;
        st.total = st.total.saturating_sub(skipped);
        if empty {
            st.status = format!("Alle {} Ports wurden schon geprüft – siehe Historie", skipped);
            st.finished = util::now_ms();
            drop(st);
            RUN.store(false, Ordering::Release);
            return;
        }
    }
    let total = ST.lock().total as usize;
    let threads = if proto == Proto::Udp { options.parallel.min(UDP_MAX as usize) } else { options.parallel };
    UDP_LIMIT.store(options.parallel.min(UDP_MAX as usize) as u32, Ordering::Release);
    util::run_parallel(worker, threads.min(total.max(1)), "portscan-w");
    let mut st = ST.lock();
    st.finished = util::now_ms();
    let stopped = !RUN.load(Ordering::Acquire);
    let n = st.results.len();
    st.status = format!(
        "{} – {} {} gefunden",
        if stopped && st.scanned < st.total { "Abgebrochen" } else { "Fertig" },
        n,
        if n == 1 { "offener Port" } else { "offene Ports" }
    );
    st.status.push_str(&syn_note());
    if st.skipped > 0 {
        let skipped = st.skipped;
        st.status.push_str(&format!(" · {} schon geprüft", skipped));
    }
    st.results.sort_by_key(|r| (r.port, r.proto == Proto::Udp));
    drop(st);
    RUN.store(false, Ordering::Release);
}

fn next_port() -> Option<(u16, bool)> {
    if !RUN.load(Ordering::Relaxed) {
        return None;
    }
    util::wait_while_paused(&PAUSE, &RUN);
    if !RUN.load(Ordering::Relaxed) {
        return None;
    }
    let i = NEXT.fetch_add(1, Ordering::AcqRel) as usize;
    let job = PORT_LIST.lock().get(i).copied()?;
    // Slow scan: pause before each probe, but stay stoppable.
    let delay = DELAY.load(Ordering::Acquire);
    if delay > 0 {
        util::sleep_while(delay, &RUN);
        if !RUN.load(Ordering::Relaxed) {
            return None;
        }
    }
    Some(job)
}

fn worker() {
    let ip = ST.lock().ip;
    let timeout = TIMEOUT.load(Ordering::Acquire);
    while let Some((port, udp)) = next_port() {
        if udp {
            if !udp_acquire(&RUN, UDP_LIMIT.load(Ordering::Acquire)) {
                return;
            }
            udp_one(ip, port);
            udp_release();
        } else {
            tcp_one(ip, port, timeout);
        }
    }
}

fn tcp_one(ip: core::net::IpAddr, port: u16, timeout: u32) {
    let t0 = util::now_ms();
    let r = tcp_probe_ip(ip, port, timeout);
    let elapsed_ms = util::now_ms().wrapping_sub(t0);
    // Remember the finding right away, before the (slower) banner grab.
    crate::port_history::record(ip, port, false, to_state(r), service_name(port, Proto::Tcp), "");
    let res = if r == Probe::Open && RUN.load(Ordering::Acquire) { Some(grab_detail_ip(ip, port)) } else { None };
    if let Some((service, banner, _)) = &res {
        crate::port_history::set_info(ip, port, false, service, banner);
    }
    let mut st = ST.lock();
    st.scanned += 1;
    match r {
        Probe::Open => {
            let (service, banner, raw) = res.unwrap_or_default();
            st.results.push(PortResult { address:ip, port, proto: Proto::Tcp, service, banner, raw, elapsed_ms, found_at: util::now_ms() });
        }
        Probe::Closed => st.closed += 1,
        Probe::Filtered => st.filtered += 1,
    }
}

fn udp_one(ip: core::net::IpAddr, port: u16) {
    let t0 = util::now_ms();
    let r = udp_probe_ip(ip, port);
    let elapsed_ms = util::now_ms().wrapping_sub(t0);
    crate::port_history::record(
        ip,
        port,
        true,
        if r.is_some() { crate::port_log::State::Open } else { crate::port_log::State::Filtered },
        service_name(port, Proto::Udp),
        r.as_deref().unwrap_or(""),
    );
    let mut st = ST.lock();
    st.scanned += 1;
    match r {
        Some(info) => st.results.push(PortResult {
            address:ip,
            port,
            proto: Proto::Udp,
            service: String::from(service_name(port, Proto::Udp)),
            raw: String::from("UDP-Protokollzusammenfassung; Rohpaket wird nicht aufbewahrt."),
            elapsed_ms,
            banner: info,
            found_at: util::now_ms(),
        }),
        None => st.filtered += 1,
    }
}

/// Open a discovered service in the matching app. Returns a status text.
pub fn open_service(ip: impl Into<core::net::IpAddr>, port: u16, service: &str) -> String {
    let ip = ip.into();
    let host = match ip { core::net::IpAddr::V4(_) => format!("{}", ip), core::net::IpAddr::V6(_) => format!("[{}]", ip) };
    let svc = service.to_ascii_uppercase();
    if let core::net::IpAddr::V6(v6) = ip {
        // Client applications do not yet expose a verified scoped IPv6 launch API.
        let target = util::target_for_ip(ip);
        let scheme = if svc.starts_with("HTTPS") || port == 443 { "https" }
            else if svc.starts_with("HTTP") || is_http_port(port) { "http" }
            else if svc == "SSH" || port == 22 { "ssh" }
            else if svc == "FTP" || port == 21 { "ftp" } else { "tcp" };
        let uri = format!("{}://{}/", scheme, target.authority(port));
        libanyui_client::clipboard_set(&uri);
        return format!("{} kopiert – IPv6-Aufruf der Zielanwendung noch nicht unterstützt{}", uri,
            if v6.is_unicast_link_local() { " (Interface erforderlich)" } else { "" });
    }
    // process::args() skips the first token as argv[0], so it must be prepended.
    let launch = |app: &str, args: &str| {
        let name = app.rsplit('/').next().unwrap_or(app).trim_end_matches(".app");
        anyos_std::process::launch_app(app, &format!("\"{}\" {}", name, args)) != u32::MAX
    };
    if svc.starts_with("HTTPS") || matches!(port, 443 | 8443 | 6443 | 5001 | 8006 | 9443) {
        let url = if port == 443 { format!("https://{}/", host) } else { format!("https://{}:{}/", host, port) };
        launch("/Applications/Surf.app", &url);
        return format!("Öffne {} in Surf", url);
    }
    if svc.starts_with("HTTP") || svc.contains("WEB") || is_http_port(port) {
        let url = if port == 80 { format!("http://{}/", host) } else { format!("http://{}:{}/", host, port) };
        launch("/Applications/Surf.app", &url);
        return format!("Öffne {} in Surf", url);
    }
    if port == 21 || svc == "FTP" {
        launch("/Applications/anyzilla.app", &format!("ftp://{}:{}", host, port));
        return format!("Öffne FTP {} in anyzilla", host);
    }
    if port == 3389 || svc == "RDP" {
        launch("/Applications/Remote Desktop.app", &host);
        return format!("Öffne Remote Desktop zu {}", host);
    }
    if svc == "SSH" || svc == "TELNET" {
        let cmd = if svc == "SSH" {
            if port == 22 { format!("ssh {}", host) } else { format!("ssh -p {} {}", port, host) }
        } else {
            format!("telnet {} {}", host, port)
        };
        libanyui_client::clipboard_set(&cmd);
        launch("/Applications/Terminal.app", &format!("--run {}", cmd));
        return format!("Terminal: {}  (auch in Zwischenablage)", cmd);
    }
    let addr = format!("{}:{}", host, port);
    libanyui_client::clipboard_set(&addr);
    format!("{} in die Zwischenablage kopiert", addr)
}


pub fn tcp_probe_ip(ip: core::net::IpAddr, port: u16, timeout_ms: u32) -> Probe {
    if let core::net::IpAddr::V4(v4) = ip { return tcp_probe_mode(v4.octets(), port, timeout_ms); }
    if SYN.load(Ordering::Acquire) { SYN_FALLBACK.fetch_add(1, Ordering::Relaxed); }
    let t0 = util::now_ms();
    let socket = util::connect_ip(ip, port, timeout_ms);
    if socket != u32::MAX { anyos_std::net::tcp_close(socket); Probe::Open }
    else if util::now_ms().wrapping_sub(t0) + 30 < timeout_ms { Probe::Closed }
    else { Probe::Filtered }
}
