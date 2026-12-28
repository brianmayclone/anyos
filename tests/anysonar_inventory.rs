//! Runs production inventory/store code with host filesystem adapters and no network.
//! rustc --edition=2021 --test tests/anysonar_inventory.rs -o /tmp/anysonar-inventory
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
pub use std::{format, string::String, vec::Vec};
#[macro_use]
#[path = "../apps/anysonar/src/tr.rs"]
mod tr;
#[path = "../apps/anysonar/src/address.rs"] mod address;
#[path = "../apps/anysonar/src/inventory.rs"] mod inventory;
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
// Device-detail files are outside this inventory/store fixture. Match the
// existing no-network adapters below instead of touching real user state.
mod devdata {
    pub fn restore(_: &mut crate::scan::Device) {}
}
mod webid {
    pub fn collect(_: core::net::IpAddr, _: &[u16], _: &std::sync::atomic::AtomicBool) -> Vec<crate::devid::Page> {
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
    pub fn random(out:&mut[u8])->u32{out.fill(7);out.len() as u32}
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
    pub fn chmod_unix(_: &str, _: u16) -> u32 {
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
    use std::sync::{atomic::{AtomicBool, AtomicU32, Ordering}, Mutex, MutexGuard};
    pub static NOW_MS: AtomicU32 = AtomicU32::new(100_000);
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
    pub fn active_link()->String{String::from("eth0")}
    #[derive(Clone,Copy,Default)]
    pub struct NetCfg6{pub global:[u8;16],pub link_local:[u8;16],pub gateway:[u8;16],pub dns:[u8;16],pub prefix:u8}
    pub fn net_cfg6()->NetCfg6{NetCfg6{global:"2001:db8::5".parse::<std::net::Ipv6Addr>().unwrap().octets(),prefix:64,..NetCfg6::default()}}
    pub fn is_local_ip(ip:core::net::IpAddr)->bool{match ip{core::net::IpAddr::V4(ip)=>is_local(&ip.octets()),core::net::IpAddr::V6(ip)=>ip.is_unicast_link_local()||ip.octets()[..8]==net_cfg6().global[..8]}}
    pub fn ping_ip(_:core::net::IpAddr,_:u16,_:u32)->u32{u32::MAX}
    pub fn reverse_lookup(_:core::net::IpAddr,_:u32)->Option<String>{None}
    pub fn validate_target(t:&crate::address::Target)->Result<(),String>{t.check_transport()}
    pub fn now_ms() -> u32 {
        NOW_MS.load(Ordering::Relaxed)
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
    pub fn ip_str<T:Copy+Into<core::net::IpAddr>>(ip:&T)->String{format!("{}",(*ip).into())}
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
    pub fn tcp_probe_ip(_: core::net::IpAddr, _: u16, _: u32) -> Probe {
        Probe::Filtered
    }
}
mod discovery {
    pub fn browse() {}
}
mod net {
    #[derive(Clone)]
    pub struct Ndp{pub ip:[u8;16],pub mac:[u8;6],pub age_ms:u32,pub interface:u16}
    pub static NDP: std::sync::Mutex<Vec<Ndp>> = std::sync::Mutex::new(Vec::new());
    pub fn ndp_table()->Vec<Ndp>{NDP.lock().unwrap().clone()}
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
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn inventory_survives_restart_and_tracks_identity_without_alias_leak() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
        st.network_key = store::network_key(&cfg);
        st.devices = saved;
        st.baseline = true;
    }
    scan::upsert([192, 168, 1, 20], [0, 17, 34, 51, 68, 85]); // DHCP move, same MAC.
    {
        let st = scan::ST.lock();
        assert_eq!(st.devices.len(), 1);
        assert_eq!(st.devices[0].title(), "Mein NAS");
        assert_eq!(st.devices[0].ip, core::net::IpAddr::from([192,168,1,20]));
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
    scan::trust([192,168,1,20].into());
    assert!(!scan::ST.lock().devices[0].is_new);
    scan::edit([192,168,1,20].into(), "Neuer Server", Some(names::Kind::Server));
    store::flush();
    store::init();
    let d = store::devices(&cfg).0.remove(0);
    assert_eq!(d.alias, "Neuer Server");
    assert_eq!(d.kind, names::Kind::Server);
    // Private MACs are tracked, but never presented as an alarming new device.
    scan::upsert([192, 168, 1, 30], [2, 1, 2, 3, 4, 5]);
    assert!(!scan::ST.lock().devices.iter().find(|d| d.ip == core::net::IpAddr::from([192,168,1,30])).unwrap().is_new);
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
    store::set_favorites(&["8.8.8.8".into(), "1.1.1.1, 9.9.9.9".into()]);
    store::set_target_history("ping", &["a.example".into()]);
    store::set_target_history("bogus", &["x".into()]);
    store::flush();
    store::init();
    assert_eq!(store::favorites(), ["8.8.8.8", "1.1.1.1, 9.9.9.9"]);
    assert_eq!(store::target_history("ping"), ["a.example"]);
    assert!(store::target_history("bogus").is_empty());
    let other = json::Value::parse(
        r#"{"targets":{"ping":{"fav":["8.8.8.8","4.4.4.4","bad\u0007"],"hist":["a.example","b.example"]},"dns":{"fav":["wikipedia.org"],"hist":[]}}}"#,
    )
    .unwrap();
    let (_, _, _, added, _) = store::merge_state(&other);
    assert_eq!(added, 3); // 4.4.4.4, b.example, wikipedia.org; the control-character entry is rejected
    assert_eq!(store::favorites(), ["8.8.8.8", "1.1.1.1, 9.9.9.9", "4.4.4.4", "wikipedia.org"]);
    assert_eq!(store::target_history("ping"), ["a.example", "b.example"]);
    // Lists per field from an earlier version stay visible, and the first
    // change moves them into the shared list without touching the history.
    store::set_section(
        "targets",
        json::Value::parse(r#"{"ping":{"fav":["8.8.8.8","10.0.0.7"],"hist":["a.example"]},"trace":{"fav":["10.0.0.7","nas.local"],"hist":[]}}"#).unwrap(),
    );
    let mut fav = store::favorites();
    assert_eq!(fav, ["8.8.8.8", "10.0.0.7", "nas.local"]);
    fav.remove(1);
    store::set_favorites(&fav);
    store::flush();
    store::init();
    assert_eq!(store::favorites(), ["8.8.8.8", "nas.local"]); // removed everywhere
    assert_eq!(store::target_history("ping"), ["a.example"]);
    assert!(store::snapshot()["targets"]["trace"]["fav"].as_array().is_none());
    store::flush();
    // A malformed state is reported and preserved instead of silently replaced.
    std::fs::write(&path, b"{broken").unwrap();
    store::init();
    store::history("attempt");
    store::flush();
    assert_eq!(std::fs::read(&path).unwrap(), b"{broken");
    assert!(!store::error().is_empty());
    // Migration preserves an exact backup and all user metadata.
    let mut legacy=json::Value::parse(core::str::from_utf8(&original).unwrap()).unwrap();
    legacy.set("version",1i64.into());
    let legacy_bytes=legacy.to_json_string().into_bytes();
    std::fs::write(&path,&legacy_bytes).unwrap();
    store::init();
    assert!(store::error().is_empty());
    assert_eq!(store::snapshot()["version"].as_i64(),Some(2));
    assert_eq!(std::fs::read(path.with_file_name("state.json.v1.bak")).unwrap(),legacy_bytes);
    let migrated=store::devices(&cfg).0.remove(0);
    assert_eq!(migrated.alias,"Neuer Server");
    assert!(!migrated.device_id.is_empty());
    assert!(migrated.addresses.iter().all(|a|a.seen_ms.is_none()&&!a.online));
    let id=migrated.device_id.clone();
    store::history("migration");store::flush();store::init();
    assert_eq!(store::devices(&cfg).0[0].device_id,id);

    // Checkpointing an IPv6-only network must persist its device inventory
    // even when no IPv4 address exists. Restored observations are stale.
    let mut ipv6_only = cfg;
    ipv6_only.ip = [0; 4];
    ipv6_only.mask = [0; 4];
    ipv6_only.gw = [0; 4];
    let target = "fe80::abcd".parse::<core::net::IpAddr>().unwrap();
    let v6_id = {
        let mut st = scan::ST.lock();
        st.cfg = ipv6_only;
        st.network_key = store::network_key(&ipv6_only);
        let mut d = scan::Device::new(target, [0, 17, 34, 51, 68, 87]);
        d.alias = "IPv6-only NAS".into();
        let id = d.device_id.clone();
        st.devices = vec![d];
        id
    };
    scan::checkpoint();
    store::flush();
    store::init();
    let (saved_v6, _) = store::devices(&ipv6_only);
    assert_eq!(saved_v6.len(), 1);
    assert_eq!(saved_v6[0].device_id, v6_id);
    assert_eq!(saved_v6[0].alias, "IPv6-only NAS");
    assert_eq!(saved_v6[0].addresses[0].target.display(), "fe80::abcd%eth0");
    assert!(!saved_v6[0].addresses[0].probeable(util::now_ms()));
    assert_eq!(store::devices(&cfg).0[0].device_id, id);
    // Unknown future schemas must never be overwritten.
    let future=b"{\"version\":99,\"private_state\":\"preserve\"}";
    std::fs::write(&path,future).unwrap();store::init();store::history("attempt");store::flush();
    assert_eq!(std::fs::read(&path).unwrap(),future);
    // One same-link MAC joins A/AAAA observations while preserving device identity.
    {let mut st=scan::ST.lock();st.cfg=cfg;st.devices.clear();}
    let mac=[0,17,34,51,68,85];
    scan::upsert([192,168,1,10],mac);
    let first_id=scan::ST.lock().devices[0].device_id.clone();
    scan::upsert("2001:db8::10".parse::<core::net::IpAddr>().unwrap(),mac);
    {let st=scan::ST.lock();assert_eq!(st.devices.len(),1);assert_eq!(st.devices[0].device_id,first_id);assert_eq!(st.devices[0].addresses.len(),2);}
    scan::upsert("2001:db8::11".parse::<core::net::IpAddr>().unwrap(),[0,17,34,51,68,86]);
    assert_eq!(scan::ST.lock().devices.len(),2);
    // No MAC and equal hostname are not grounds for merging two contacts.
    let mut left=scan::Device::new("2001:db8::20".parse::<core::net::IpAddr>().unwrap(),[0;6]);left.name="same.local".into();
    let mut right=scan::Device::new("2001:db8::21".parse::<core::net::IpAddr>().unwrap(),[0;6]);right.name="same.local".into();
    let mut imported=json::Value::new_object();let mut nets=json::Value::new_object();let mut network=json::Value::new_object();
    network.set("devices",json::Value::Array(vec![left.saved(),right.saved()]));nets.set("identity-fixture",network);imported.set("networks",nets);
    store::merge_state(&imported);store::merge_state(&imported);
    assert_eq!(store::snapshot()["networks"]["identity-fixture"]["devices"].as_array().unwrap().len(),2);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn ndp_cache_preserves_age_and_newer_address_ownership() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // Repeated NDP cache reads must preserve the observation age. The entry
    // represents a possible contact, not proof of current reachability.
    use std::sync::atomic::Ordering;
    {
        let mut st = scan::ST.lock();
        st.cfg = util::net_cfg();
        st.devices.clear();
    }
    let mac = [0, 17, 34, 51, 68, 85];
    let neighbour = "fe80::10".parse::<std::net::Ipv6Addr>().unwrap();
    let mut ndp = net::Ndp {
        ip: neighbour.octets(),
        mac,
        age_ms: 100_000,
        interface: 1,
    };
    util::NOW_MS.store(200_000, Ordering::Relaxed);
    *net::NDP.lock().unwrap() = vec![ndp.clone()];
    scan::collect_ndp();
    {
        let st = scan::ST.lock();
        assert_eq!(st.devices.len(), 1);
        let device = &st.devices[0];
        assert!(!device.online);
        assert_eq!(device.addresses.len(), 1);
        let address = &device.addresses[0];
        assert_eq!(address.target, address::Target::parse("fe80::10%eth0").unwrap());
        assert_eq!(address.seen_ms, Some(100_000));
        assert!(!address.online);
        assert!(address.probeable(util::now_ms()));
    }
    ndp.age_ms = 119_999;
    util::NOW_MS.store(219_999, Ordering::Relaxed);
    *net::NDP.lock().unwrap() = vec![ndp.clone()];
    scan::collect_ndp();
    assert_eq!(scan::ST.lock().devices[0].addresses[0].seen_ms, Some(100_000));
    ndp.age_ms = 120_001;
    util::NOW_MS.store(220_001, Ordering::Relaxed);
    let mut wrong_link = ndp.clone();
    wrong_link.age_ms = 0;
    wrong_link.interface = 2;
    wrong_link.ip = "fe80::20".parse::<std::net::Ipv6Addr>().unwrap().octets();
    *net::NDP.lock().unwrap() = vec![ndp, wrong_link];
    scan::collect_ndp();
    {
        let st = scan::ST.lock();
        assert_eq!(st.devices.len(), 1);
        assert_eq!(st.devices[0].addresses.len(), 1);
        assert!(!st.devices[0].addresses[0].probeable(util::now_ms()));
    }
    net::NDP.lock().unwrap().clear();

    // Fresh evidence of a different device at the same IP must not be
    // displaced by stale neighbour-cache evidence for the previous owner.
    let replacement_mac = [0, 17, 34, 51, 68, 86];
    let ip = core::net::IpAddr::V6(neighbour);
    util::NOW_MS.store(230_000, Ordering::Relaxed);
    scan::observe(ip, replacement_mac, true, 0, "Discovery");
    let new_id = scan::ST.lock().devices[0].device_id.clone();
    assert_eq!(scan::ST.lock().devices[0].mac, replacement_mac);
    util::NOW_MS.store(231_000, Ordering::Relaxed);
    *net::NDP.lock().unwrap() = vec![net::Ndp {
        ip: neighbour.octets(), mac, age_ms: 2_000, interface: 1,
    }];
    scan::collect_ndp();
    {
        let st = scan::ST.lock();
        assert_eq!(st.devices.len(), 1);
        let device = &st.devices[0];
        assert_eq!(device.device_id, new_id);
        assert_eq!(device.mac, replacement_mac);
        assert!(device.online);
        assert_eq!(device.addresses[0].seen_ms, Some(230_000));
    }
    net::NDP.lock().unwrap().clear();
    util::NOW_MS.store(100_000, Ordering::Relaxed);
}

#[test]
fn provisional_ipv6_discovery_merges_with_known_ipv4_device() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // DNS-SD can discover the IPv6 address before the MAC is known. When
    // NDP supplies the MAC, the provisional entry must join the IPv4 device.
    {
        let mut st = scan::ST.lock();
        st.cfg = util::net_cfg();
        st.devices.clear();
    }
    let mac = [0, 17, 34, 51, 68, 85];
    let neighbour = "fe80::10".parse::<std::net::Ipv6Addr>().unwrap();
    let ip = core::net::IpAddr::V6(neighbour);
    scan::upsert([192, 168, 1, 10], mac);
    let original_id = {
        let mut st = scan::ST.lock();
        st.devices[0].alias = "Mein Drucker".into();
        st.devices[0].device_id.clone()
    };
    scan::discovered(ip, "printer.local", "Laser 123", &[String::from("IPP")]);
    assert_eq!(scan::ST.lock().devices.len(), 2);
    *net::NDP.lock().unwrap() = vec![net::Ndp {
        ip: neighbour.octets(), mac, age_ms: 0, interface: 1,
    }];
    scan::collect_ndp();
    {
        let st = scan::ST.lock();
        assert_eq!(st.devices.len(), 1);
        let device = &st.devices[0];
        assert_eq!(device.device_id, original_id);
        assert_eq!(device.addresses.len(), 2);
        assert_eq!(device.addresses.iter().filter(|a| a.target.ip == ip).count(), 1);
        assert_eq!(device.alias, "Mein Drucker");
        assert_eq!(device.name, "printer.local");
        assert_eq!(device.model, "Laser 123");
        assert!(device.services.iter().any(|s| s == "IPP"));
        assert!(device.addresses.iter().any(|a| a.target.ip == ip && a.online && a.source == "Discovery"));
    }
    net::NDP.lock().unwrap().clear();
}
