//! Pure scanner profiles and evidence-based descriptions. No network I/O.
use anyos_std::{format, String, Vec};

/// Common home-network services; broad ranges belong to expert mode.
pub const NORMAL: &[u16] = &[
    21,22,23,25,53,80,110,139,143,443,445,465,515,548,554,587,631,993,995,
    1883,2049,3000,3306,3389,5000,5001,5432,5900,6379,8000,8080,8096,8200,
    8443,8883,9000,9090,9100,27017,32400,
];

#[derive(Clone, Copy)]
pub struct Options {
    pub parallel: usize,
    pub timeout: u32,
    /// Pause before every probe (slow scan). 0 = full speed.
    pub delay_ms: u32,
    /// Probe ports of external hosts again even if they were checked before.
    pub rescan: bool,
}
pub const MAX_DELAY_MS: u32 = 60 * 60 * 1000;

/// "500ms", "5s", "2min", "1h"; a bare number means milliseconds.
pub fn parse_delay(s: &str) -> Result<u32, String> {
    let err = || String::from("Pause: z. B. 500ms, 5s oder 2min (höchstens 60min)");
    let t = s.trim().to_ascii_lowercase();
    let split = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    let (num, unit) = t.split_at(split);
    let n: u64 = num.parse().map_err(|_| err())?;
    let factor: u64 = match unit.trim() {
        "" | "ms" => 1,
        "s" | "sek" | "sec" => 1000,
        "m" | "min" => 60_000,
        "h" => 3_600_000,
        _ => return Err(err()),
    };
    let ms = n.checked_mul(factor).filter(|&v| v <= MAX_DELAY_MS as u64).ok_or_else(err)?;
    Ok(ms as u32)
}

pub fn fmt_delay(ms: u32) -> String {
    if ms >= 60_000 && ms % 60_000 == 0 { format!("{}min", ms / 60_000) }
    else if ms >= 1000 && ms % 1000 == 0 { format!("{}s", ms / 1000) }
    else { format!("{}ms", ms) }
}

impl Options {
    pub const DEFAULT: Self = Self { parallel: 32, timeout: 1200, delay_ms: 0, rescan: false };
    /// Slow scan: one probe at a time with a pause in between.
    pub fn slow(mut self, delay_ms: u32) -> Self {
        if delay_ms > 0 { self.parallel = 1; self.delay_ms = delay_ms; }
        self
    }
    pub fn parse(parallel: &str, timeout: &str) -> Result<Self, String> {
        let parallel = parallel.trim().parse::<usize>().ok().filter(|n| (1..=256).contains(n))
            .ok_or_else(|| String::from("Parallelität: 1 bis 256 Verbindungen"))?;
        let timeout = timeout.trim().parse::<u32>().ok().filter(|n| (100..=10000).contains(n))
            .ok_or_else(|| String::from("Timeout: 100 bis 10000 ms"))?;
        Ok(Self { parallel, timeout, ..Self::DEFAULT })
    }
}

pub fn parse_ports(s: &str) -> Option<Vec<u16>> {
    if s.len() > 4096 { return None; }
    // A bitmap bounds memory even with repeated full ranges.
    let mut bits = alloc::vec![false; 65536];
    for part in s.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).filter(|p| !p.is_empty()) {
        let (a,b) = if let Some((a,b)) = part.split_once('-') {
            (a.parse::<u16>().ok()?, b.parse::<u16>().ok()?)
        } else { let p = part.parse::<u16>().ok()?; (p,p) };
        if a == 0 || a > b { return None; }
        for p in a as usize..=b as usize { bits[p] = true; }
    }
    let out: Vec<u16> = (1..65536).filter(|&p| bits[p]).map(|p| p as u16).collect();
    if out.is_empty() { None } else { Some(out) }
}

pub fn label(port: u16, service: &str) -> &'static str {
    match port {
        22 => "Fernzugriff (SSH)", 23 => "Telnet (unverschlüsselt)",
        21 => "Dateiübertragung (FTP)", 139|445 => "Windows-/NAS-Dateifreigabe",
        548 => "Apple-Dateifreigabe", 2049 => "NFS-Dateifreigabe",
        515|631|9100 => "Druckdienst", 3389 => "Bildschirm-Fernzugriff (RDP)",
        5900..=5909 => "Bildschirm-Fernzugriff (VNC)",
        32400|8096|8200 => "Medienserver", 1883|8883 => "Smart Home (MQTT)",
        53 => "Namensauflösung (DNS)", 1433|1521|3306|5432|6379|27017 => "Datenbank",
        25|465|587 => "E-Mail-Versand", 110|143|993|995 => "E-Mail-Abruf",
        _ if service.starts_with("HTTP") || matches!(port,80|81|443|3000|5000|5001|8000|8080|8443|9000|9090) => "Web-Oberfläche",
        _ => "Netzwerkdienst",
    }
}

/// A port number indicates reachability, never an authenticated protocol version.
pub fn advisories(port: u16, udp: bool, service: &str, banner: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    if !udp {
        match port {
            23 => out.push("Unverschlüsselter Fernzugriff. Passwörter können mitgelesen werden. Wenn möglich abschalten oder SSH nutzen."),
            21 => out.push("FTP kann Dateien und Anmeldedaten unverschlüsselt übertragen. Ob FTPS verwendet wird, wurde nicht geprüft."),
            1433|1521|3306|5432|6379|27017 => out.push("Eine Datenbank ist im Netz erreichbar. Das ist meist nur für Server gewollt."),
            3389|5900..=5909 => out.push("Bildschirm-Fernzugriff ist eingeschaltet. Prüfe, ob das gewollt ist."),
            _ => {}
        }
    }
    if service == "SMBv1" {
        out.push("Veraltete Dateifreigabe mit bekannten Sicherheitslücken. SMBv1 möglichst abschalten.");
    }
    if banner.contains("InternetGatewayDevice") || banner.contains("WANIPConnection") || banner.contains("WANPPPConnection") {
        out.push("UPnP-Gateway erkannt: Programme können abhängig von der Router-Konfiguration selbstständig Ports öffnen.");
    }
    out
}

pub fn ssh_command(ip: &str, port: u16, user: &str) -> Option<String> {
    let user = user.trim();
    if user.is_empty() || user.len() > 64 || user.starts_with('-') ||
        !user.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'_'|b'-'|b'.')) { return None; }
    Some(format!("ssh -p {} {}@{}",port,user,ip))
}

pub fn raw_text(data: &[u8]) -> String {
    let mut out = String::new();
    for &b in data.iter().take(2048) {
        match b { b'\r' => out.push_str("\\r"), b'\n' => out.push_str("\\n"),
            b'\t' => out.push_str("\\t"), 32..=126 => out.push(b as char),
            _ => out.push_str(&format!("\\x{:02x}",b)) }
    }
    out
}

pub fn http_title(data:&[u8])->Option<String> {
    let text=core::str::from_utf8(data).ok()?;
    let lower=text.to_ascii_lowercase();
    let start=lower.find("<title")?+6;
    let content=start+lower.get(start..)?.find('>')?+1;
    let end=content+lower.get(content..)?.find("</title>")?;
    let value=text.get(content..end)?.split_whitespace().collect::<Vec<_>>().join(" ");
    if value.is_empty() {None}else{Some(value.chars().take(120).collect())}
}

/// SMB1 negotiate reply, selected dialect zero from a one-dialect request.
pub fn smb1_reply(data:&[u8])->bool {
    if data.len()<41 || data[0]!=0 || data[4..8]!=*b"\xffSMB" || data[8]!=0x72 || data[13]&0x80==0 {return false;}
    let n=((data[1] as usize)<<16)|((data[2] as usize)<<8)|data[3] as usize;
    n>=37 && data.len()>=n+4 && data[9..13]==[0,0,0,0] && data[36]>=1 && data[37..39]==[0,0]
}
