//! Product identification: which kind of device is this, and which product?
//!
//! Pure logic, shared with the host tests. It combines everything anySonar
//! already knows about a device: the title, Server header and text of its web
//! page, the certificate names, the UPnP/mDNS model, host name, vendor and
//! open ports. Each rule awards points for the hints it finds; the best rule
//! wins and its score is the confidence. The result is a guess, shown as
//! such. A single strong hint (a page title such as "FRITZ!Box") gives about
//! 60 %, several independent hints give more, never more than 95 %.
use alloc::{format, string::String, vec::Vec};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Router,
    Nas,
    Tv,
    Speaker,
    Camera,
    Printer,
    Iot,
    Server,
    Console,
}

/// One fetched web page (or the TLS certificate of an HTTPS port).
#[derive(Clone, Debug, Default)]
pub struct Page {
    pub port: u16,
    pub https: bool,
    pub status: u16,
    pub server: String,
    pub location: String,
    pub title: String,
    /// First part of the body, for generator tags and product names.
    pub body: String,
    /// Certificate names (CN/SAN) of an HTTPS port.
    pub cert: String,
}

const BODY_CAP: usize = 6000;

impl Page {
    /// Build a page from a raw HTTP response (headers and body, no decoding).
    /// Anything that does not look like HTTP yields an empty page.
    pub fn from_response(port: u16, raw: &[u8]) -> Page {
        let mut page = Page { port, ..Page::default() };
        let text = String::from_utf8_lossy(&raw[..raw.len().min(BODY_CAP + 2048)]);
        let (head, body) = match text.split_once("\r\n\r\n") {
            Some(x) => x,
            None => (text.as_ref(), ""),
        };
        let mut lines = head.split("\r\n");
        match lines.next().and_then(|l| l.strip_prefix("HTTP/")) {
            Some(rest) => page.status = rest.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0),
            None => return page,
        }
        for line in lines.take(64) {
            if let Some((k, v)) = line.split_once(':') {
                let v: String = v.trim().chars().filter(|c| !c.is_control()).take(160).collect();
                match k.trim().to_ascii_lowercase().as_str() {
                    "server" => page.server = v,
                    "location" => page.location = v,
                    "www-authenticate" if page.server.is_empty() => page.server = v,
                    _ => {}
                }
            }
        }
        page.title = title_of(body);
        page.body = body.chars().filter(|c| !c.is_control() || *c == '\n').take(BODY_CAP).collect();
        page
    }
}

/// Text of the first `<title>` element, collapsed and bounded.
pub fn title_of(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let Some(open) = lower.find("<title") else { return String::new() };
    let Some(gt) = lower[open..].find('>') else { return String::new() };
    let start = open + gt + 1;
    let Some(len) = lower[start..].find("</title>") else { return String::new() };
    html.get(start..start + len)
        .unwrap_or("")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect()
}

/// Everything known about one device.
#[derive(Default)]
pub struct Evidence<'a> {
    pub vendor: &'a str,
    pub name: &'a str,
    /// UPnP / mDNS model, e.g. "AVM FRITZ!Box 7590".
    pub model: &'a str,
    /// mDNS and SSDP service strings, joined.
    pub services: &'a str,
    pub ports: &'a [u16],
    pub pages: &'a [Page],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ident {
    /// Brand and product, e.g. "AVM FRITZ!Box 7590".
    pub product: String,
    pub class: Class,
    /// 0..=95
    pub confidence: u8,
    /// Short, readable reason.
    pub basis: String,
    /// Port and scheme of the management page, when one is open.
    pub admin: Option<(u16, bool)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum F {
    Title,
    Hdr,
    Body,
    Model,
    Vendor,
    Name,
    Cert,
    Service,
}

impl F {
    fn label(self) -> &'static str {
        match self {
            F::Title => "Seitentitel",
            F::Hdr => "Server-Header",
            F::Body => "Seiteninhalt",
            F::Model => "Modellangabe",
            F::Vendor => "Hersteller",
            F::Name => "Hostname",
            F::Cert => "Zertifikat",
            F::Service => "Dienste",
        }
    }
}

struct Rule {
    brand: &'static str,
    /// Used when no model name can be found.
    product: &'static str,
    class: Class,
    /// (field, lowercase needles separated by `|`, points)
    sigs: &'static [(F, &'static str, u8)],
    ports: &'static [(u16, u8)],
    /// Keys after which a model name follows, e.g. "fritz!box".
    after: &'static [&'static str],
    /// Management page candidates, first open one is used.
    admin: &'static [(u16, bool)],
}

use Class::*;
use F::*;

const RULES: &[Rule] = &[
    // ── Routers and gateways ────────────────────────────────────────────
    Rule { brand: "AVM", product: "FRITZ!-Gerät", class: Router,
        sigs: &[(Title, "fritz!", 60), (Model, "fritz!", 60), (Cert, "fritz.box|myfritz.net", 50), (Body, "fritz!os", 40),
            (Name, "fritz", 30), (Vendor, "avm", 25), (Service, "fritz", 30)],
        ports: &[(49000, 15)], after: &["fritz!box", "fritz!repeater", "fritz!powerline", "fritz!wlan", "fritz!fon"], admin: &[(80, false), (443, true)] },
    Rule { brand: "Telekom", product: "Speedport", class: Router,
        sigs: &[(Title, "speedport", 60), (Model, "speedport", 60), (Name, "speedport", 40), (Body, "speedport", 40)],
        ports: &[], after: &["speedport"], admin: &[(80, false), (443, true)] },
    Rule { brand: "Vodafone", product: "Vodafone Station", class: Router,
        sigs: &[(Title, "vodafone station|easybox", 60), (Model, "easybox|vodafone station", 60), (Name, "easybox", 40)],
        ports: &[], after: &["easybox", "vodafone station"], admin: &[(80, false), (443, true)] },
    Rule { brand: "TP-Link", product: "Router", class: Router,
        sigs: &[(Title, "tp-link|tplink", 55), (Hdr, "tp-link", 40), (Model, "tp-link", 50), (Vendor, "tp-link", 25), (Body, "tplink", 20)],
        ports: &[], after: &["archer ", "deco ", "tl-"], admin: &[(80, false), (443, true)] },
    Rule { brand: "OpenWrt", product: "Router", class: Router,
        sigs: &[(Title, "openwrt", 60), (Body, "openwrt", 50), (Title, "luci", 30), (Body, "luci", 25)],
        ports: &[], after: &[], admin: &[(80, false), (443, true)] },
    Rule { brand: "MikroTik", product: "RouterOS", class: Router,
        sigs: &[(Title, "routeros|mikrotik", 60), (Hdr, "mikrotik", 40), (Vendor, "mikrotik|routerboard", 30)],
        ports: &[(8291, 25)], after: &[], admin: &[(80, false), (443, true)] },
    Rule { brand: "Ubiquiti", product: "UniFi", class: Router,
        sigs: &[(Title, "unifi", 55), (Cert, "ubnt|unifi", 40), (Vendor, "ubiquiti", 25), (Name, "unifi|ubnt", 30)],
        ports: &[(8443, 15)], after: &["unifi "], admin: &[(443, true), (8443, true), (80, false)] },
    Rule { brand: "pfSense", product: "Firewall", class: Router,
        sigs: &[(Title, "pfsense", 60), (Body, "pfsense", 40)], ports: &[], after: &[], admin: &[(443, true), (80, false)] },
    Rule { brand: "OPNsense", product: "Firewall", class: Router,
        sigs: &[(Title, "opnsense", 60), (Body, "opnsense", 40)], ports: &[], after: &[], admin: &[(443, true), (80, false)] },
    Rule { brand: "NETGEAR", product: "Router", class: Router,
        sigs: &[(Title, "netgear", 55), (Hdr, "netgear", 40), (Vendor, "netgear", 25), (Model, "netgear", 50)],
        ports: &[], after: &["netgear "], admin: &[(80, false), (443, true)] },
    Rule { brand: "ASUS", product: "Router", class: Router,
        sigs: &[(Body, "asuswrt", 60), (Title, "asus router|asuswrt", 60), (Hdr, "httpd/2.0", 10), (Vendor, "asus", 15)],
        ports: &[], after: &["rt-", "gt-", "zenwifi "], admin: &[(80, false), (8443, true)] },
    Rule { brand: "ZyXEL", product: "Router", class: Router,
        sigs: &[(Title, "zyxel", 55), (Vendor, "zyxel", 25), (Model, "zyxel", 50)], ports: &[], after: &[], admin: &[(80, false), (443, true)] },
    Rule { brand: "DrayTek", product: "Vigor", class: Router,
        sigs: &[(Title, "vigor|draytek", 55), (Vendor, "draytek", 25)], ports: &[], after: &["vigor"], admin: &[(80, false), (443, true)] },
    Rule { brand: "Linksys", product: "Router", class: Router,
        sigs: &[(Title, "linksys", 55), (Vendor, "linksys", 25)], ports: &[], after: &[], admin: &[(80, false), (443, true)] },
    Rule { brand: "D-Link", product: "Router", class: Router,
        sigs: &[(Title, "d-link|dlink", 55), (Hdr, "d-link", 30), (Vendor, "d-link", 25)], ports: &[], after: &["dir-", "dsl-"], admin: &[(80, false), (443, true)] },
    Rule { brand: "Technicolor", product: "Router", class: Router,
        sigs: &[(Title, "technicolor", 55), (Vendor, "technicolor", 25)], ports: &[], after: &[], admin: &[(80, false), (443, true)] },
    // ── NAS and storage ─────────────────────────────────────────────────
    Rule { brand: "Synology", product: "DiskStation", class: Nas,
        sigs: &[(Title, "synology", 60), (Cert, "synology", 50), (Body, "synology|syno.sds", 40), (Vendor, "synology", 30),
            (Model, "synology", 55), (Service, "synology|diskstation", 30), (Name, "diskstation|synology", 30)],
        ports: &[(5000, 15), (5001, 15)], after: &[], admin: &[(5000, false), (5001, true)] },
    Rule { brand: "QNAP", product: "NAS", class: Nas,
        sigs: &[(Title, "qnap", 60), (Body, "qnap|qts", 40), (Vendor, "qnap", 30), (Model, "qnap", 55), (Name, "qnap", 30)],
        ports: &[(8080, 10)], after: &["ts-", "tvs-"], admin: &[(8080, false), (443, true)] },
    Rule { brand: "TrueNAS", product: "NAS", class: Nas,
        sigs: &[(Title, "truenas|freenas", 60), (Body, "truenas|freenas", 40)], ports: &[], after: &[], admin: &[(443, true), (80, false)] },
    Rule { brand: "openmediavault", product: "NAS", class: Nas,
        sigs: &[(Title, "openmediavault", 60), (Body, "openmediavault", 40)], ports: &[], after: &[], admin: &[(80, false), (443, true)] },
    Rule { brand: "Unraid", product: "Server", class: Nas,
        sigs: &[(Title, "unraid", 55), (Body, "unraid", 30), (Name, "unraid|tower", 20)], ports: &[], after: &[], admin: &[(80, false), (443, true)] },
    Rule { brand: "Western Digital", product: "My Cloud", class: Nas,
        sigs: &[(Title, "my cloud|wd2go", 55), (Vendor, "western digital", 25), (Name, "wdmycloud", 40)], ports: &[], after: &["my cloud"], admin: &[(80, false), (443, true)] },
    Rule { brand: "ASUSTOR", product: "NAS", class: Nas,
        sigs: &[(Title, "asustor|adm ", 50), (Vendor, "asustor", 30)], ports: &[(8000, 10)], after: &[], admin: &[(8000, false), (8001, true)] },
    Rule { brand: "Nextcloud", product: "Server", class: Server,
        sigs: &[(Title, "nextcloud", 60), (Body, "nextcloud", 40)], ports: &[], after: &[], admin: &[(443, true), (80, false)] },
    // ── TV and streaming ────────────────────────────────────────────────
    Rule { brand: "Samsung", product: "Smart-TV (Tizen)", class: Tv,
        sigs: &[(Model, "samsung", 30), (Service, "samsung", 25), (Body, "tizen", 40), (Vendor, "samsung", 15)],
        ports: &[(8001, 30), (8002, 30), (9197, 15)], after: &[], admin: &[] },
    Rule { brand: "LG", product: "webOS-TV", class: Tv,
        sigs: &[(Service, "webos|lge", 50), (Model, "webos|lg ", 40), (Vendor, "lg electronics", 25), (Name, "lgwebostv|[lg]", 40)],
        ports: &[(3001, 30), (3000, 10)], after: &[], admin: &[] },
    Rule { brand: "Sony", product: "BRAVIA", class: Tv,
        sigs: &[(Model, "bravia", 60), (Service, "bravia", 60), (Name, "bravia", 50), (Vendor, "sony", 15)],
        ports: &[], after: &["bravia "], admin: &[(80, false)] },
    Rule { brand: "Roku", product: "Streaming-Gerät", class: Tv,
        sigs: &[(Hdr, "roku", 60), (Vendor, "roku", 30), (Model, "roku", 55)], ports: &[(8060, 40)], after: &[], admin: &[] },
    Rule { brand: "Google", product: "Chromecast / Cast-Gerät", class: Tv,
        sigs: &[(Model, "chromecast", 60), (Service, "googlecast|_googlecast", 40), (Name, "chromecast", 50)],
        ports: &[(8009, 30), (8008, 20)], after: &[], admin: &[] },
    Rule { brand: "Apple", product: "Apple TV", class: Tv,
        sigs: &[(Model, "appletv", 70), (Name, "apple-tv|appletv", 40), (Service, "_airplay", 10)], ports: &[], after: &[], admin: &[] },
    Rule { brand: "Panasonic", product: "Viera-TV", class: Tv,
        sigs: &[(Model, "viera", 60), (Service, "viera", 50), (Vendor, "panasonic", 15)], ports: &[(55000, 25)], after: &[], admin: &[] },
    Rule { brand: "Amazon", product: "Fire TV", class: Tv,
        sigs: &[(Name, "fire-tv|firetv|amazon-", 40), (Model, "fire tv|aft", 50), (Vendor, "amazon", 15)], ports: &[(8009, 10)], after: &[], admin: &[] },
    // ── Speakers ────────────────────────────────────────────────────────
    Rule { brand: "Sonos", product: "Lautsprecher", class: Speaker,
        sigs: &[(Title, "sonos", 60), (Hdr, "sonos", 55), (Vendor, "sonos", 40), (Model, "sonos", 60), (Name, "sonos", 40)],
        ports: &[(1400, 40)], after: &["sonos "], admin: &[(1400, false)] },
    Rule { brand: "Apple", product: "HomePod", class: Speaker,
        sigs: &[(Model, "homepod|audioaccessory", 70), (Name, "homepod", 50)], ports: &[], after: &[], admin: &[] },
    // ── Printers ────────────────────────────────────────────────────────
    Rule { brand: "HP", product: "Drucker", class: Printer,
        sigs: &[(Title, "laserjet|officejet|deskjet|envy |pagewide", 55), (Hdr, "hp http|hp-chai|hp_compact", 50), (Body, "laserjet|officejet", 40)],
        ports: &[(9100, 15), (631, 10)], after: &["laserjet", "officejet", "deskjet", "envy", "pagewide"], admin: &[(80, false), (443, true)] },
    Rule { brand: "Brother", product: "Drucker", class: Printer,
        sigs: &[(Title, "brother", 55), (Hdr, "debut|brother", 40), (Vendor, "brother", 30), (Name, "brw|brother", 30)],
        ports: &[(9100, 15), (631, 10)], after: &["hl-", "mfc-", "dcp-"], admin: &[(80, false), (443, true)] },
    Rule { brand: "Epson", product: "Drucker", class: Printer,
        sigs: &[(Title, "epson", 55), (Hdr, "epson", 45), (Vendor, "epson", 30), (Name, "epson", 30)],
        ports: &[(9100, 15), (631, 10)], after: &["et-", "xp-", "wf-", "l3"], admin: &[(80, false), (443, true)] },
    Rule { brand: "Canon", product: "Drucker", class: Printer,
        sigs: &[(Title, "canon", 50), (Hdr, "canon", 40), (Vendor, "canon", 25)],
        ports: &[(9100, 20), (631, 15)], after: &["pixma", "imageclass"], admin: &[(80, false), (443, true)] },
    Rule { brand: "Kyocera", product: "Drucker", class: Printer,
        sigs: &[(Title, "kyocera|ecosys", 55), (Vendor, "kyocera", 30)], ports: &[(9100, 15)], after: &["ecosys"], admin: &[(80, false), (443, true)] },
    Rule { brand: "Ricoh", product: "Drucker", class: Printer,
        sigs: &[(Title, "ricoh|web image monitor", 55), (Vendor, "ricoh", 30)], ports: &[(9100, 15)], after: &[], admin: &[(80, false), (443, true)] },
    Rule { brand: "Lexmark", product: "Drucker", class: Printer,
        sigs: &[(Title, "lexmark", 55), (Vendor, "lexmark", 30)], ports: &[(9100, 15)], after: &[], admin: &[(80, false), (443, true)] },
    Rule { brand: "Xerox", product: "Drucker", class: Printer,
        sigs: &[(Title, "xerox|workcentre|versalink", 55), (Vendor, "xerox", 30)], ports: &[(9100, 15)], after: &["workcentre", "versalink"], admin: &[(80, false), (443, true)] },
    Rule { brand: "CUPS", product: "Druckserver", class: Server,
        sigs: &[(Title, "cups", 50), (Hdr, "cups", 50)], ports: &[(631, 25)], after: &[], admin: &[(631, false)] },
    // ── Cameras ─────────────────────────────────────────────────────────
    Rule { brand: "Hikvision", product: "Kamera / Rekorder", class: Camera,
        sigs: &[(Hdr, "app-webs|dnvrs-webs|hikvision", 55), (Title, "hikvision", 55), (Vendor, "hikvision", 35), (Body, "hikvision", 30)],
        ports: &[(554, 10), (8000, 10)], after: &["ds-"], admin: &[(80, false), (443, true)] },
    Rule { brand: "Dahua", product: "Kamera / Rekorder", class: Camera,
        sigs: &[(Title, "dahua|web service", 25), (Hdr, "dahua|dh-", 50), (Vendor, "dahua", 35), (Body, "dahua", 40)],
        ports: &[(554, 10), (37777, 30)], after: &[], admin: &[(80, false), (443, true)] },
    Rule { brand: "Axis", product: "Netzwerkkamera", class: Camera,
        sigs: &[(Title, "axis", 40), (Hdr, "axis", 40), (Vendor, "axis", 35), (Body, "axis communications", 40)],
        ports: &[(554, 10)], after: &["axis "], admin: &[(80, false), (443, true)] },
    Rule { brand: "Reolink", product: "Kamera", class: Camera,
        sigs: &[(Title, "reolink", 60), (Vendor, "reolink", 35), (Body, "reolink", 40)], ports: &[(554, 10), (9000, 10)], after: &[], admin: &[(80, false), (443, true)] },
    Rule { brand: "Foscam", product: "Kamera", class: Camera,
        sigs: &[(Title, "foscam", 55), (Vendor, "foscam", 35), (Hdr, "foscam", 40)], ports: &[(554, 10)], after: &[], admin: &[(88, false), (80, false)] },
    Rule { brand: "TP-Link", product: "Tapo-Kamera", class: Camera,
        sigs: &[(Title, "tapo", 60), (Name, "tapo", 40), (Model, "tapo", 55)], ports: &[(554, 10), (2020, 25)], after: &["tapo "], admin: &[] },
    // ── Smart home ──────────────────────────────────────────────────────
    Rule { brand: "Philips", product: "Hue Bridge", class: Iot,
        sigs: &[(Model, "philips hue|hue bridge", 70), (Body, "hue personal wireless|philips hue", 55), (Name, "philips-hue|hue-bridge", 40), (Vendor, "signify|philips lighting", 25)],
        ports: &[], after: &[], admin: &[(80, false), (443, true)] },
    Rule { brand: "Shelly", product: "Smart-Home-Gerät", class: Iot,
        sigs: &[(Title, "shelly", 60), (Name, "shelly", 45), (Vendor, "allterco|shelly", 35), (Hdr, "mongoose", 15), (Service, "shelly", 40)],
        ports: &[], after: &["shelly"], admin: &[(80, false)] },
    Rule { brand: "Tasmota", product: "Smart-Home-Gerät", class: Iot,
        sigs: &[(Title, "tasmota", 60), (Body, "tasmota", 50), (Name, "tasmota", 40)], ports: &[], after: &[], admin: &[(80, false)] },
    Rule { brand: "Home Assistant", product: "Smart-Home-Zentrale", class: Iot,
        sigs: &[(Title, "home assistant", 60), (Body, "home assistant", 40), (Service, "home-assistant|_home-assistant", 50), (Name, "homeassistant", 40)],
        ports: &[(8123, 40)], after: &[], admin: &[(8123, false)] },
    Rule { brand: "Homematic", product: "Zentrale", class: Iot,
        sigs: &[(Title, "homematic|raspberrymatic|ccu3|ccu2", 55), (Name, "ccu|homematic|raspberrymatic", 35), (Vendor, "eq-3", 30)],
        ports: &[], after: &[], admin: &[(80, false), (443, true)] },
    Rule { brand: "IKEA", product: "TRÅDFRI Gateway", class: Iot,
        sigs: &[(Model, "tradfri|tr\u{e5}dfri", 60), (Name, "tradfri|gw-", 35), (Vendor, "ikea", 25)], ports: &[], after: &[], admin: &[] },
    Rule { brand: "OctoPrint", product: "3D-Druckserver", class: Iot,
        sigs: &[(Title, "octoprint", 60), (Body, "octoprint", 40)], ports: &[], after: &[], admin: &[(80, false), (5000, false)] },
    // ── Services and servers ────────────────────────────────────────────
    Rule { brand: "Pi-hole", product: "DNS-Filter", class: Server,
        sigs: &[(Title, "pi-hole", 60), (Body, "pi-hole", 50), (Hdr, "pi-hole", 40)], ports: &[], after: &[], admin: &[(80, false), (443, true)] },
    Rule { brand: "AdGuard", product: "Home", class: Server,
        sigs: &[(Title, "adguard", 60), (Body, "adguard home", 40)], ports: &[(3000, 10)], after: &[], admin: &[(3000, false), (80, false)] },
    Rule { brand: "Proxmox", product: "VE", class: Server,
        sigs: &[(Title, "proxmox", 60), (Body, "proxmox", 40), (Cert, "proxmox|pve", 40)], ports: &[(8006, 35)], after: &[], admin: &[(8006, true)] },
    Rule { brand: "VMware", product: "ESXi", class: Server,
        sigs: &[(Title, "esxi|vmware", 55), (Body, "vmware esxi", 40), (Cert, "vmware", 30)], ports: &[(902, 20)], after: &[], admin: &[(443, true)] },
    Rule { brand: "Portainer", product: "Container-Verwaltung", class: Server,
        sigs: &[(Title, "portainer", 60), (Body, "portainer", 40)], ports: &[(9000, 10), (9443, 20)], after: &[], admin: &[(9000, false), (9443, true)] },
    Rule { brand: "Jellyfin", product: "Medienserver", class: Server,
        sigs: &[(Title, "jellyfin", 60), (Body, "jellyfin", 40)], ports: &[(8096, 30)], after: &[], admin: &[(8096, false)] },
    Rule { brand: "Plex", product: "Medienserver", class: Server,
        sigs: &[(Title, "plex", 50), (Hdr, "plex", 40), (Body, "plex", 20)], ports: &[(32400, 40)], after: &[], admin: &[(32400, false)] },
    Rule { brand: "Grafana", product: "Dashboard", class: Server,
        sigs: &[(Title, "grafana", 60), (Body, "grafana", 40)], ports: &[(3000, 10)], after: &[], admin: &[(3000, false)] },
    // ── Game consoles ───────────────────────────────────────────────────
    Rule { brand: "Sony", product: "PlayStation", class: Console,
        sigs: &[(Name, "ps4|ps5|playstation", 55), (Model, "playstation", 60), (Vendor, "sony interactive", 40)], ports: &[(9295, 30)], after: &[], admin: &[] },
    Rule { brand: "Microsoft", product: "Xbox", class: Console,
        sigs: &[(Name, "xbox", 55), (Model, "xbox", 60)], ports: &[(3074, 15)], after: &[], admin: &[] },
    Rule { brand: "Nintendo", product: "Konsole", class: Console,
        sigs: &[(Vendor, "nintendo", 55), (Name, "nintendo|switch", 25)], ports: &[], after: &[], admin: &[] },
];

/// True if `hay` (already lowercase) contains any `|`-separated needle.
fn has_any(hay: &str, needles: &str) -> bool {
    !hay.is_empty() && needles.split('|').any(|n| !n.is_empty() && hay.contains(n))
}

/// Case-insensitive find that returns a byte index valid in `hay`.
/// Only ASCII is lowercased, so indices stay aligned.
fn find_ci(hay: &str, key: &str) -> Option<usize> {
    hay.to_ascii_lowercase().find(key)
}

/// Model name that follows `key` in `hay`: letters, digits and a few
/// model punctuation marks, at most three words.
fn model_after(hay: &str, key: &str) -> Option<String> {
    let at = find_ci(hay, key)?;
    let tail = hay.get(at..)?;
    let mut out = String::new();
    let mut words = 0;
    let mut last_space = false;
    for c in tail.chars().take(40) {
        if c.is_alphanumeric() || matches!(c, '!' | '+' | '-' | '.' | '_' | '/') {
            out.push(c);
            last_space = false;
        } else if c == ' ' && !last_space {
            words += 1;
            if words >= 3 {
                break;
            }
            out.push(c);
            last_space = true;
        } else {
            break;
        }
    }
    let out = out.trim().trim_end_matches(|c| matches!(c, '-' | '.' | '/')).trim();
    if out.is_empty() {
        None
    } else {
        Some(String::from(out))
    }
}

fn join(brand: &str, product: &str) -> String {
    if product.to_ascii_lowercase().contains(&brand.to_ascii_lowercase()) {
        String::from(product)
    } else {
        format!("{} {}", brand, product)
    }
}

/// Identify the product behind a device, or `None` if no rule reaches 40 points.
pub fn identify(ev: &Evidence) -> Option<Ident> {
    let vendor = ev.vendor.to_ascii_lowercase();
    let name = ev.name.to_ascii_lowercase();
    let model = ev.model.to_ascii_lowercase();
    let services = ev.services.to_ascii_lowercase();
    let join_pages = |f: fn(&Page) -> &str| -> String {
        let mut s = String::new();
        for p in ev.pages.iter().take(8) {
            s.push_str(&f(p).to_ascii_lowercase());
            s.push('\n');
        }
        s
    };
    let title = join_pages(|p| &p.title);
    let server = {
        let mut s = join_pages(|p| &p.server);
        s.push_str(&join_pages(|p| &p.location));
        s
    };
    let body = join_pages(|p| &p.body);
    let cert = join_pages(|p| &p.cert);

    let hay = |f: F| -> &str {
        match f {
            Title => &title,
            Hdr => &server,
            Body => &body,
            Model => &model,
            Vendor => &vendor,
            Name => &name,
            Cert => &cert,
            Service => &services,
        }
    };
    let port_open = |p: u16| ev.ports.contains(&p) || ev.pages.iter().any(|g| g.port == p);

    let mut best: Option<(u32, usize, &Rule, String)> = None;
    for rule in RULES {
        let mut score = 0u32;
        let mut hits = 0usize;
        let mut why = String::new();
        for &(field, needles, pts) in rule.sigs {
            if has_any(hay(field), needles) {
                score += pts as u32;
                hits += 1;
                if !why.is_empty() {
                    why.push_str(", ");
                }
                why.push_str(field.label());
            }
        }
        // Ports only add weight to a rule with other support, except the
        // distinctive ones (>= 30 points).
        let mut port_pts = 0u32;
        let mut port_names = String::new();
        for &(port, pts) in rule.ports {
            if port_open(port) {
                port_pts += pts as u32;
                if !port_names.is_empty() {
                    port_names.push('/');
                }
                port_names.push_str(&format!("{}", port));
            }
        }
        if hits > 0 || port_pts >= 30 {
            score += port_pts;
            if port_pts > 0 {
                if !why.is_empty() {
                    why.push_str(", ");
                }
                why.push_str(&format!("Port {}", port_names));
            }
        }
        if score < 40 {
            continue;
        }
        let better = match &best {
            None => true,
            Some((s, h, _, _)) => score > *s || (score == *s && hits > *h),
        };
        if better {
            best = Some((score, hits, rule, why));
        }
    }
    let (score, _, rule, why) = best?;

    // Product name: a model that already names the brand wins, then a name
    // found after a known key, then the rule's generic name.
    let mut product = None;
    if !ev.model.trim().is_empty() && model.contains(&rule.brand.to_ascii_lowercase()) {
        product = Some(ev.model.trim().chars().take(60).collect::<String>());
    }
    if product.is_none() {
        'find: for key in rule.after {
            for hay in [ev.model, ev.name]
                .into_iter()
                .chain(ev.pages.iter().map(|p| p.title.as_str()))
                .chain(ev.pages.iter().map(|p| p.body.get(..p.body.len().min(2000)).unwrap_or("")))
            {
                if let Some(m) = model_after(hay, key) {
                    product = Some(m);
                    break 'find;
                }
            }
        }
    }
    let product = join(rule.brand, product.as_deref().unwrap_or(rule.product));
    let admin = rule.admin.iter().copied().find(|(p, _)| port_open(*p));
    Some(Ident {
        product,
        class: rule.class,
        confidence: score.min(95) as u8,
        basis: format!("Hinweise: {}", why),
        admin,
    })
}
