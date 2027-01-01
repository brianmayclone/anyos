//! Host test: an address from DHCP is renewed in time, and ends in time.
//! rustc --edition 2021 --test, one thread: the server is shared.
extern crate alloc;
use std::sync::{atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst}, Mutex, MutexGuard};

#[macro_export]
macro_rules! serial_verbose_println { ($($args:tt)*) => {}; }

#[path = "../../kernel/src/net/dhcp.rs"]
mod dhcp;
#[path = "../../kernel/src/net/lease.rs"]
mod lease;
#[path = "../../kernel/src/net/types.rs"]
mod types;
use lease::{keep, Outcome, Times};
use types::{Ipv4Addr, MacAddr, NetConfig};

mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(v: T) -> Self { Self(std::sync::Mutex::new(v)) }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap() }
        }
    }
}
mod arch {
    pub mod hal {
        pub fn timer_current_ticks() -> u32 { crate::TICKS.fetch_add(1, crate::SeqCst) }
        pub fn timer_frequency_hz() -> u64 { 1000 }
    }
}
static TICKS: AtomicU32 = AtomicU32::new(0);
static NOW: AtomicU64 = AtomicU64::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(1);
static BOUND: AtomicBool = AtomicBool::new(false);
static ADDRESS: Mutex<[Ipv4Addr; 4]> = Mutex::new([Ipv4Addr::ZERO; 4]);
static SERVER: Mutex<Server> = Mutex::new(Server::new());
static ONE: Mutex<()> = Mutex::new(());

const MAC: MacAddr = MacAddr([2, 1, 2, 3, 4, 5]);
const IP: Ipv4Addr = Ipv4Addr([10, 0, 0, 12]);
const HOME: Ipv4Addr = Ipv4Addr([10, 0, 0, 1]);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mood { Yes, No, Silent, LinkChanges, Other }
struct Server {
    mood: Mood,
    time: Option<u32>,
    dns: u8,
    /// Kind, target, ciaddr and whether the options 50 or 54 were there
    asked: Vec<(u8, Ipv4Addr, [u8; 4], bool)>,
    answers: Vec<Vec<u8>>,
    /// Happens while the guest waits for the answer
    meanwhile: Option<fn()>,
}
impl Server {
    const fn new() -> Self {
        Self { mood: Mood::Yes, time: Some(3600), dns: 1, asked: Vec::new(), answers: Vec::new(), meanwhile: None }
    }
}

fn physical_generation() -> u64 { GENERATION.load(SeqCst) }
fn uptime_ms() -> u64 { NOW.load(SeqCst) }
fn next_station(_: u64, _: Ipv4Addr) -> Option<MacAddr> { Some(MacAddr::BROADCAST) }
fn poll() {}
fn wait_for_poll_progress() {}
fn change_ipv4<T>(
    generation: u64,
    decide: impl FnOnce(MacAddr, [Ipv4Addr; 4]) -> (Option<[Ipv4Addr; 4]>, T),
) -> Option<T> {
    let mut address = ADDRESS.lock().unwrap();
    if generation != physical_generation() {
        return None;
    }
    let (new, result) = decide(MAC, *address);
    *address = new.unwrap_or(*address);
    Some(result)
}
/// Settings by hand, as `set_config` does it
fn by_hand(dns: u8) {
    let mut address = ADDRESS.lock().unwrap();
    lease::forget(MAC);
    address[3].0[3] = dns;
}
mod links {
    use super::*;
    pub fn alive(generation: u64) -> bool { generation == physical_generation() }
    pub fn config(generation: u64) -> Option<NetConfig> {
        let mut cfg = NetConfig::new();
        cfg.mac = MAC;
        [cfg.ip, cfg.mask, cfg.gateway, cfg.dns] = *ADDRESS.lock().unwrap();
        alive(generation).then_some(cfg)
    }
}
mod udp {
    use super::*;
    pub struct Datagram { pub src_port: u16, pub data: Vec<u8> }
    pub fn bind(_: u16) -> bool { !BOUND.swap(true, SeqCst) }
    pub fn unbind(_: u16) { BOUND.store(false, SeqCst) }
    pub fn recv(_: u16) -> Option<Datagram> {
        let meanwhile = SERVER.lock().unwrap().meanwhile.take();
        if let Some(run) = meanwhile {
            run();
        }
        SERVER.lock().unwrap().answers.pop().map(|data| Datagram { src_port: 67, data })
    }
    pub fn send_raw(from: Ipv4Addr, to: Ipv4Addr, _: MacAddr, _: u16, _: u16, q: &[u8], _: u64) -> bool {
        let mut server = SERVER.lock().unwrap();
        let named = q[243..].starts_with(&[50, 4]);
        assert_eq!(from.0, q[12..16], "source and ciaddr");
        server.asked.push((q[242], to, q[12..16].try_into().unwrap(), named));
        let kind = match (server.mood, q[242]) {
            (Mood::Silent, _) => return true,
            (Mood::LinkChanges, _) => { GENERATION.fetch_add(1, SeqCst); 5 }
            (Mood::No, 3) => 6,
            (_, 1) => 2,
            _ => 5,
        };
        let mut a = vec![0; 240];
        a[..3].copy_from_slice(&[2, 1, 6]);
        a[4..8].copy_from_slice(&q[4..8]);
        a[16..20].copy_from_slice(&if server.mood == Mood::Other { [10, 0, 0, 99] } else { IP.0 });
        a[28..34].copy_from_slice(&q[28..34]);
        a[236..240].copy_from_slice(&[99, 130, 83, 99]);
        a.extend([53, 1, kind, 54, 4, 10, 0, 0, 1, 1, 4, 255, 255, 255, 0, 3, 4, 10, 0, 0, 1, 6, 4, 10, 0, 0, server.dns]);
        if let Some(time) = server.time {
            a.extend([51, 4]);
            a.extend(time.to_be_bytes());
        }
        a.push(255);
        server.answers.push(a);
        true
    }
}

/// A fresh address at second 1000, then the server gets this mood.
fn begin(time: Option<u32>, mood: Mood) -> MutexGuard<'static, ()> {
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    *SERVER.lock().unwrap() = Server::new();
    *ADDRESS.lock().unwrap() = [Ipv4Addr::ZERO; 4];
    SERVER.lock().unwrap().time = time;
    NOW.store(1_000_000, SeqCst);
    let answer = dhcp::discover(None).unwrap();
    assert!(lease::obtained(&answer));
    let mut server = SERVER.lock().unwrap();
    server.mood = mood;
    server.asked.clear();
    one
}
fn at(second: u64) -> Outcome {
    NOW.store(1_000_000 + second * 1000, SeqCst);
    let outcome = keep(physical_generation());
    assert!(!BOUND.load(SeqCst), "port given back");
    outcome
}
fn asked() -> usize { SERVER.lock().unwrap().asked.len() }

#[test]
fn times_of_the_server() {
    let t = |renew, rebind, end| Some(Times { renew, rebind, end });
    assert_eq!(Times::new(Some(3600), None, None), t(1800, 3150, 3600));
    assert_eq!(Times::new(Some(3600), Some(600), Some(3000)), t(600, 3000, 3600));
    assert_eq!(Times::new(Some(3600), Some(9000), Some(9000)), t(1800, 3150, 3600), "nonsense");
    assert_eq!(Times::new(Some(3600), None, Some(60)), t(60, 60, 3600));
    for end in 1..200 {
        let t = Times::new(Some(end), None, None).unwrap();
        assert!(t.renew <= t.rebind && t.rebind <= t.end, "{t:?}");
    }
    assert_eq!(Times::new(None, Some(5), Some(6)), None);
    assert_eq!(Times::new(Some(u32::MAX), None, None), None);
    assert_eq!(Times::new(Some(0), None, None), None);
}

#[test]
fn renews_after_half_of_the_time_and_again() {
    let _one = begin(Some(3600), Mood::Yes);
    let before = *ADDRESS.lock().unwrap();
    assert_eq!(at(1799), Outcome::Same);
    assert_eq!(asked(), 0);
    assert_eq!(at(1800), Outcome::Same);
    assert_eq!(SERVER.lock().unwrap().asked, [(3, HOME, IP.0, false)]);
    // The time begins anew.
    assert_eq!(at(3599), Outcome::Same);
    assert_eq!(asked(), 1);
    assert_eq!(at(3600), Outcome::Same);
    assert_eq!(asked(), 2);
    assert_eq!(*ADDRESS.lock().unwrap(), before);
}

#[test]
fn without_an_answer_all_servers_are_asked_until_the_end() {
    let _one = begin(Some(3600), Mood::Silent);
    let mut outcome = Outcome::Same;
    let mut second = 0;
    while outcome == Outcome::Same {
        second += 2;
        outcome = at(second);
    }
    assert_eq!((outcome, second), (Outcome::Ended, 3600));
    assert_eq!(ADDRESS.lock().unwrap()[0], Ipv4Addr::ZERO);
    let asked = SERVER.lock().unwrap().asked.clone();
    type Rows = Vec<(u8, Ipv4Addr, [u8; 4], bool)>;
    let (own, all): (Rows, Rows) = asked.into_iter().partition(|a| a.1 == HOME);
    assert!((3..20).contains(&own.len()) && (2..10).contains(&all.len()), "{} {}", own.len(), all.len());
    assert!(all.iter().all(|a| a.1 == Ipv4Addr::BROADCAST));
}

#[test]
fn a_refused_address_goes_at_once() {
    let _one = begin(Some(3600), Mood::No);
    assert_eq!(at(1800), Outcome::Ended);
    assert_eq!(ADDRESS.lock().unwrap()[0], Ipv4Addr::ZERO);
    assert_eq!(at(1802), Outcome::Same, "nothing left to renew");
    assert_eq!(asked(), 1);
}

#[test]
fn an_answer_after_a_link_change_is_dropped() {
    let _one = begin(Some(3600), Mood::LinkChanges);
    SERVER.lock().unwrap().dns = 9;
    assert_eq!(at(1800), Outcome::Same);
    assert_eq!(ADDRESS.lock().unwrap()[3].0[3], 1);
    SERVER.lock().unwrap().mood = Mood::Yes;
    // The address went along to the new role, and so does its time.
    assert_eq!(at(1802), Outcome::Same);
    assert_eq!(asked(), 1);
    assert_eq!(at(3600), Outcome::Ended);
}

#[test]
fn other_settings_are_taken_but_no_other_address() {
    let _one = begin(Some(3600), Mood::Yes);
    SERVER.lock().unwrap().dns = 9;
    assert_eq!(at(1800), Outcome::Changed);
    assert_eq!(ADDRESS.lock().unwrap()[3].0[3], 9);
    SERVER.lock().unwrap().mood = Mood::Other;
    assert_eq!(at(3600), Outcome::Same);
    assert_eq!(ADDRESS.lock().unwrap()[0], IP);
}

#[test]
fn addresses_without_an_end_stay() {
    let _one = begin(None, Mood::Yes);
    assert_eq!(at(1 << 32), Outcome::Same);
    assert_eq!(asked(), 0);
    drop(_one);
    // Somebody set the same address by hand, with another name server.
    let _one = begin(Some(3600), Mood::Yes);
    by_hand(7);
    assert_eq!(at(9999), Outcome::Same);
    assert_eq!(asked(), 0);
    let address = *ADDRESS.lock().unwrap();
    assert_eq!((address[0], address[3].0[3]), (IP, 7));
}

#[test]
fn settings_made_while_it_waits_win() {
    for mood in [Mood::Yes, Mood::No] {
        let _one = begin(Some(3600), mood);
        let mut server = SERVER.lock().unwrap();
        server.dns = 9;
        server.meanwhile = Some(|| by_hand(7));
        drop(server);
        assert_eq!(at(1800), Outcome::Same, "{mood:?}");
        let address = *ADDRESS.lock().unwrap();
        assert_eq!((address[0], address[3].0[3]), (IP, 7), "{mood:?}");
        assert_eq!(at(9999), Outcome::Same);
        assert_eq!(asked(), 1);
    }
}

#[test]
fn a_new_lease_of_the_same_address_wins() {
    let _one = begin(Some(3600), Mood::No);
    SERVER.lock().unwrap().meanwhile = Some(|| {
        let times = Times::new(Some(100_000), None, None);
        let (mask, asked) = (Ipv4Addr([255, 255, 255, 0]), uptime_ms());
        let generation = physical_generation();
        assert!(lease::obtained(&dhcp::DhcpResult {
            generation, ip: IP, mask, gateway: HOME, dns: HOME, server_ip: HOME, mac: MAC, asked, times,
        }));
    });
    assert_eq!(at(1800), Outcome::Same);
    assert_eq!(ADDRESS.lock().unwrap()[0], IP);
    assert_eq!(at(9999), Outcome::Same, "the new times count");
    assert_eq!(asked(), 1);
}

#[test]
fn a_router_set_by_hand_stays() {
    let _one = begin(Some(3600), Mood::Yes);
    ADDRESS.lock().unwrap()[2].0[3] = 77;
    assert_eq!(at(1800), Outcome::Same);
    assert_eq!(asked(), 1);
    assert_eq!(ADDRESS.lock().unwrap()[2].0[3], 77);
}
