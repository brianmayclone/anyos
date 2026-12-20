//! Runs production inventory/store code with host filesystem adapters and no network.
//! rustc --edition=2021 --test tests/anysonar_inventory.rs -o /tmp/anysonar-inventory
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
pub use std::{format, string::String, vec::Vec};
mod hashmap {
    pub use std::collections::HashMap;
}
#[path = "../libs/stdlib/src/json.rs"]
mod json;
#[path = "../apps/anysonar/src/health_rules.rs"]
mod health_rules;
#[path = "../apps/anysonar/src/osfp.rs"]
mod osfp;
#[path = "../apps/anysonar/src/devid.rs"]
mod devid;
mod webid {
    pub fn collect(_: [u8; 4], _: &[u16], _: &std::sync::atomic::AtomicBool) -> Vec<crate::devid::Page> {
        Vec::new()
    }
}
mod osprobe {
    pub fn active(_: [u8; 4], _: &[u16], _: &std::sync::atomic::AtomicBool) -> Vec<crate::osfp::Syn> {
        Vec::new()
    }
    pub fn passive_start() -> bool {
        false
    }
    pub fn passive_stop() {}
    pub fn passive_tick() -> Vec<([u8; 4], crate::osfp::Syn)> {
        Vec::new()
    }
}
#[path = "../apps/anysonar/src/activity.rs"]
mod activity;
#[path = "../apps/anysonar/src/scan.rs"]
mod scan;
#[path = "../apps/anysonar/src/store.rs"]
mod store;
mod process {
    pub fn getuid() -> u16 {
        1000
    }
    pub fn gethomedir(_: u16, out: &mut [u8]) -> u32 {
        let s = std::env::temp_dir()
            .join(format!("anysonar-inventory-{}", std::process::id()))
            .to_string_lossy()
            .into_owned();
        out[..s.len()].copy_from_slice(s.as_bytes());
        s.len() as u32
    }
}
mod sys {
    pub fn time(t: &mut [u8; 8]) -> u32 {
        *t = [0xea, 7, 12, 19, 22, 30, 0, 0];
        0
    }
    pub fn tick_hz() -> u32 {
        1000
    }
}
mod fs {
    use std::{
        fs::{self, File},
        io::Read,
        sync::{
            atomic::{AtomicBool, Ordering},
            Mutex,
        },
    };
    static FILES: Mutex<Vec<File>> = Mutex::new(Vec::new());
    pub static FAIL: AtomicBool = AtomicBool::new(false);
    pub fn mkdir(p: &str) -> u32 {
        if fs::create_dir(p).is_ok() {
            0
        } else {
            u32::MAX
        }
    }
    pub fn chmod(_: &str, _: u16) -> u32 {
        0
    }
    pub fn open(p: &str, _: u32) -> u32 {
        if let Ok(f) = File::open(p) {
            let mut v = FILES.lock().unwrap();
            v.push(f);
            (v.len() - 1) as u32
        } else {
            u32::MAX
        }
    }
    pub fn read(fd: u32, b: &mut [u8]) -> u32 {
        FILES.lock().unwrap()[fd as usize]
            .read(b)
            .map(|n| n as u32)
            .unwrap_or(u32::MAX)
    }
    pub fn close(_: u32) -> u32 {
        0
    }
    pub fn write_bytes(p: &str, b: &[u8]) -> std::io::Result<()> {
        if FAIL.load(Ordering::Relaxed) {
            Err(std::io::Error::other("injected failure"))
        } else {
            fs::write(p, b)
        }
    }
    pub fn rename(a: &str, b: &str) -> u32 {
        if fs::rename(a, b).is_ok() {
            0
        } else {
            u32::MAX
        }
    }
}
mod util {
    use std::sync::{atomic::AtomicBool, Mutex, MutexGuard};
    pub struct Lock<T>(Mutex<T>);
    impl<T> Lock<T> {
        pub const fn new(v: T) -> Self {
            Self(Mutex::new(v))
        }
        pub fn lock(&self) -> MutexGuard<'_, T> {
            self.0.lock().unwrap()
        }
    }
    #[derive(Clone, Copy, Default)]
    pub struct NetCfg {
        pub ip: [u8; 4],
        pub mask: [u8; 4],
        pub gw: [u8; 4],
        pub dns: [u8; 4],
        pub mac: [u8; 6],
        pub link: bool,
    }
    pub fn net_cfg() -> NetCfg {
        NetCfg {
            ip: [192, 168, 1, 5],
            mask: [255, 255, 255, 0],
            gw: [192, 168, 1, 1],
            link: true,
            ..NetCfg::default()
        }
    }
    pub fn now_ms() -> u32 {
        100_000
    }
    pub fn sleep(_: u32) {}
    pub fn sleep_while(_: u32, _: &AtomicBool) {}
    pub fn own_subnet() -> String {
        "192.168.1.0/24".into()
    }
    pub fn date_label() -> String {
        "2026-12-19 22:30".into()
    }
    pub fn ip_u32(ip: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*ip)
    }
    pub fn u32_ip(ip: u32) -> [u8; 4] {
        ip.to_be_bytes()
    }
    pub fn ip_str(ip: &[u8; 4]) -> String {
        format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])
    }
    pub fn mac_str(m: &[u8; 6]) -> String {
        m.iter().map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(":")
    }
    pub fn parse_ip(s: &str) -> Option<[u8; 4]> {
        let v = s.split('.').map(|s| s.parse::<u8>().ok()).collect::<Option<Vec<_>>>()?;
        v.try_into().ok()
    }
    pub fn is_local(ip: &[u8; 4]) -> bool {
        ip[..3] == [192, 168, 1]
    }
    pub fn prefix_len(m: &[u8; 4]) -> u32 {
        ip_u32(m).count_ones()
    }
    pub fn run_parallel(_: fn(), _: usize, _: &str) {}
    pub struct Pool;
    impl Pool {
        pub fn busy(&self) -> bool {
            false
        }
        pub fn spawn(&mut self, _: fn(), _: &str) -> bool {
            false
        }
    }
}
mod names {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Kind {
        Unknown,
        ThisDevice,
        Router,
        Computer,
        Windows,
        Apple,
        Phone,
        Server,
        Nas,
        Printer,
        Tv,
        Speaker,
        Camera,
        Iot,
        Console,
        Virtual,
    }
    impl Kind {
        pub fn from_id(id: usize) -> Self {
            [
                Self::Unknown,
                Self::ThisDevice,
                Self::Router,
                Self::Computer,
                Self::Windows,
                Self::Apple,
                Self::Phone,
                Self::Server,
                Self::Nas,
                Self::Printer,
                Self::Tv,
                Self::Speaker,
                Self::Camera,
                Self::Iot,
                Self::Console,
                Self::Virtual,
            ]
            .get(id)
            .copied()
            .unwrap_or(Self::Unknown)
        }
        pub fn label(self) -> &'static str {
            "Device"
        }
    }
    pub fn vendor(_: &[u8; 6]) -> String {
        "Vendor".into()
    }
    pub fn load_oui() {}
    pub fn hostname(_: [u8; 4], _: &[[u8; 4]]) -> Option<(String, &'static str)> {
        None
    }
    pub fn classify(_: &str, _: &[u16], _: &str, gw: bool) -> Kind {
        if gw {
            Kind::Router
        } else {
            Kind::Unknown
        }
    }
}
mod ports {
    #[derive(PartialEq, Eq)]
    pub enum Probe {
        Open,
        Closed,
        Filtered,
    }
    pub fn tcp_probe(_: [u8; 4], _: u16, _: u32) -> Probe {
        Probe::Filtered
    }
}
mod discovery {
    pub fn browse() {}
}
mod net {
    pub struct Arp {
        pub ip: [u8; 4],
        pub mac: [u8; 6],
        pub age_ms: u32,
    }
    pub fn ping(_: &[u8; 4], _: u32, _: u32) -> u32 {
        u32::MAX
    }
    pub fn arp_table_aged() -> Vec<Arp> {
        Vec::new()
    }
    pub fn arp_sweep(_: &[u8; 4], _: u32) -> u32 {
        0
    }
}
#[test]
fn inventory_survives_restart_and_tracks_identity_without_alias_leak() {
    let root = std::env::temp_dir().join(format!("anysonar-inventory-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    store::init();
    let cfg = util::net_cfg();
    let mut d = scan::Device::new([192, 168, 1, 10], [0, 17, 34, 51, 68, 85]);
    d.name = "nas.local".into();
    d.alias = "Mein NAS".into();
    d.kind_override = Some(names::Kind::Nas);
    d.kind = names::Kind::Nas;
    d.trusted = true;
    d.ports = vec![22, 445];
    d.model = "DS220+".into();
    // A Linux-style SYN (MSS, SACK, TS, NOP, WS) with TTL 64 gives a stored OS guess.
    let linux_opts = [2u8, 4, 5, 0xB4, 4, 2, 8, 10, 0, 0, 0, 1, 0, 0, 0, 0, 1, 3, 3, 7];
    // A Synology page makes the NAS a named product; only the result is stored.
    d.pages = vec![devid::Page::from_response(5000, b"HTTP/1.0 200 OK\r\n\r\n<title>Synology DiskStation</title>")];
    d.refresh_product();
    assert!(d.product.as_ref().is_some_and(|p| p.name.starts_with("Synology") && p.confidence >= 60));
    d.add_evidence(vec![osfp::Syn::new(64, 1, 0, 29200, 0x02, &linux_opts, linux_opts.len() as u8, None)]);
    assert_eq!(d.os.as_ref().map(|o| o.label.as_str()), Some("Linux / Android"));
    store::remember(&cfg, &[d], true);
    let mut settings = json::Value::new_object();
    settings.set("page", 6i64.into());
    store::set_settings(settings);
    for i in 0..25 {
        store::history(&format!("check {i}"));
    }
    store::flush();
    assert!(store::error().is_empty());
    store::init();
    let (saved, baseline) = store::devices(&cfg);
    assert!(baseline);
    assert_eq!(saved.len(), 1);
    let d = &saved[0];
    assert_eq!(d.title(), "Mein NAS");
    assert_eq!(d.ports, [22, 445]);
    let product = d.product.as_ref().expect("product guess is restored");
    assert!(product.name.starts_with("Synology"));
    assert!(d.pages.is_empty(), "raw pages are never persisted");
    let os = d.os.as_ref().expect("OS guess is restored");
    assert_eq!(os.label, "Linux / Android");
    assert!(os.confidence >= 60 && os.confidence <= 95);
    assert!(d.evidence.is_empty(), "raw observations are never persisted");
    assert!(!d.online);
    assert!(!d.is_new);
    assert_eq!(d.kind_override, Some(names::Kind::Nas));
    assert_eq!(store::settings()["page"].as_u64(), Some(6));
    assert_eq!(store::recent_history(), ["check 24", "check 23", "check 22"]);
    let mut other = cfg;
    other.gw = [192, 168, 1, 254];
    assert!(store::devices(&other).0.is_empty());
    {
        let mut st = scan::ST.lock();
        st.cfg = cfg;
        st.devices = saved;
        st.baseline = true;
    }
    scan::upsert([192, 168, 1, 20], [0, 17, 34, 51, 68, 85]); // DHCP move, same MAC.
    {
        let st = scan::ST.lock();
        assert_eq!(st.devices.len(), 1);
        assert_eq!(st.devices[0].title(), "Mein NAS");
        assert_eq!(st.devices[0].ip, [192, 168, 1, 20]);
    }
    scan::upsert([192, 168, 1, 20], [0, 18, 34, 51, 68, 86]); // Replacement must not inherit user name.
    {
        let st = scan::ST.lock();
        assert_eq!(st.devices.len(), 1);
        assert!(st.devices[0].alias.is_empty());
        assert!(st.devices[0].os.is_none(), "a replacement host must not inherit the old OS guess");
        assert!(st.devices[0].product.is_none(), "a replacement host must not inherit the old product");
        assert!(st.devices[0].is_new);
    }
    scan::trust([192, 168, 1, 20]);
    assert!(!scan::ST.lock().devices[0].is_new);
    scan::edit([192, 168, 1, 20], "Neuer Server", Some(names::Kind::Server));
    store::flush();
    store::init();
    let d = store::devices(&cfg).0.remove(0);
    assert_eq!(d.alias, "Neuer Server");
    assert_eq!(d.kind, names::Kind::Server);
    // Private MACs are tracked, but never presented as an alarming new device.
    scan::upsert([192, 168, 1, 30], [2, 1, 2, 3, 4, 5]);
    assert!(!scan::ST.lock().devices.iter().find(|d| d.ip[3] == 30).unwrap().is_new);
    // A failed write preserves the previous complete state and can be retried.
    let path = root.join(".config/anysonar/state.json");
    let original = std::fs::read(&path).unwrap();
    store::history("pending");
    fs::FAIL.store(true, std::sync::atomic::Ordering::Relaxed);
    store::flush();
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert!(store::dirty());
    fs::FAIL.store(false, std::sync::atomic::Ordering::Relaxed);
    store::flush();
    assert!(!store::dirty());
    // Target book: favorites + history persist, are bounded, and merge on import.
    store::book_set("ping", &["8.8.8.8".into(), "1.1.1.1, 9.9.9.9".into()], &["a.example".into()]);
    store::book_set("bogus", &["x".into()], &[]);
    store::flush();
    store::init();
    let (fav, hist) = store::book_get("ping");
    assert_eq!(fav, ["8.8.8.8", "1.1.1.1, 9.9.9.9"]);
    assert_eq!(hist, ["a.example"]);
    assert!(store::book_get("bogus").0.is_empty());
    let other = json::Value::parse(
        r#"{"targets":{"ping":{"fav":["8.8.8.8","4.4.4.4","bad\u0007"],"hist":["a.example","b.example"]},"dns":{"fav":["wikipedia.org"],"hist":[]}}}"#,
    )
    .unwrap();
    let (_, _, _, added, _) = store::merge_state(&other);
    assert_eq!(added, 3); // 4.4.4.4, b.example, wikipedia.org; the control-character entry is rejected
    let (fav, hist) = store::book_get("ping");
    assert_eq!(fav, ["8.8.8.8", "1.1.1.1, 9.9.9.9", "4.4.4.4"]);
    assert_eq!(hist, ["a.example", "b.example"]);
    assert_eq!(store::book_get("dns").0, ["wikipedia.org"]);
    assert_eq!(store::snapshot()["targets"]["dns"]["fav"][0].as_str(), Some("wikipedia.org"));
    store::flush();
    // A malformed state is reported and preserved instead of silently replaced.
    std::fs::write(&path, b"{broken").unwrap();
    store::init();
    store::history("attempt");
    store::flush();
    assert_eq!(std::fs::read(&path).unwrap(), b"{broken");
    assert!(!store::error().is_empty());
    std::fs::remove_dir_all(root).unwrap();
}
