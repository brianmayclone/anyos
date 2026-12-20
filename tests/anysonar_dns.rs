//! Production DNS client with deterministic transports; no network access.
//! rustc --edition=2021 --test tests/anysonar_dns.rs -o /tmp/anysonar-dns
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
use std::{cell::RefCell, net::IpAddr};
pub use std::{format, string::String, vec::Vec};
#[path = "../apps/anysonar/src/address.rs"]
mod address;
#[path = "../apps/anysonar/src/dns.rs"]
mod dns;
#[derive(Default)]
struct Wire {
    requests: Vec<(IpAddr, Vec<u8>)>,
    truncated: bool,
    tcp: Vec<u8>,
    now: u32,
    connections: Vec<IpAddr>,
}
thread_local! { static WIRE: RefCell<Wire> = RefCell::new(Wire::default()); }
fn response(query: &[u8], truncated: bool) -> Vec<u8> {
    let mut answer = query.to_vec();
    answer[2] = if truncated { 0x83 } else { 0x81 };
    answer[3] = 0x80;
    answer
}
mod util {
    use super::*;
    pub fn printable(bytes: &[u8], max: usize) -> String {
        bytes
            .iter()
            .copied()
            .filter(|b| (32..127).contains(b))
            .take(max)
            .map(char::from)
            .collect()
    }
    pub fn target_for_ip(ip:IpAddr)->crate::address::Target{crate::address::Target{ip,zone:None}}
    pub fn validate_target(t:&crate::address::Target)->Result<(),String>{t.check_transport()}
    pub fn parse_ip(s: &str) -> Option<[u8; 4]> {
        s.parse::<std::net::Ipv4Addr>().ok().map(|ip| ip.octets())
    }
    pub fn ip_str(ip: &[u8; 4]) -> String {
        std::net::Ipv4Addr::from(*ip).to_string()
    }
    pub fn now_ms() -> u32 {
        WIRE.with(|w| {
            let mut w = w.borrow_mut();
            w.now += 1;
            w.now
        })
    }
    pub fn sleep(_: u32) {}
    pub fn udp_exchange_ip(
        ip: IpAddr,
        port: u16,
        q: &[u8],
        _: u32,
        accept: &dyn Fn(&[u8]) -> bool,
    ) -> Option<Vec<u8>> {
        assert_eq!(port, 53);
        WIRE.with(|w| {
            let mut w = w.borrow_mut();
            w.requests.push((ip, q.to_vec()));
            let r = response(q, w.truncated);
            assert!(accept(&r));
            Some(r)
        })
    }
    pub fn connect_ip(ip: IpAddr, port: u16, _: u32) -> u32 {
        assert_eq!(port, 53);
        WIRE.with(|w| w.borrow_mut().connections.push(ip));
        7
    }
}
mod net {
    use super::*;
    pub fn tcp_send(socket: u32, request: &[u8]) -> u32 {
        assert_eq!(socket, 7);
        WIRE.with(|w| {
            let mut w = w.borrow_mut();
            let r = response(&request[2..], false);
            w.tcp = (r.len() as u16).to_be_bytes().to_vec();
            w.tcp.extend(r);
        });
        request.len() as u32
    }
    pub fn tcp_recv_available(_: u32) -> u32 {
        WIRE.with(|w| w.borrow().tcp.len() as u32)
    }
    pub fn tcp_recv(_: u32, out: &mut [u8]) -> u32 {
        WIRE.with(|w| {
            let mut w = w.borrow_mut();
            let n = w.tcp.len().min(out.len());
            out[..n].copy_from_slice(&w.tcp[..n]);
            w.tcp.drain(..n);
            n as u32
        })
    }
    pub fn tcp_close(_: u32) -> u32 {
        0
    }
}
#[test]
fn ipv6_server_uses_same_family_for_udp_and_truncated_tcp_retry() {
    let ip = "2001:db8::53".parse().unwrap();
    WIRE.with(|w| w.borrow_mut().truncated = true);
    let a = dns::query_ip(ip, "example.test", dns::T_AAAA, 1000).unwrap();
    assert!(a.via_tcp);
    assert!(!a.truncated);
    WIRE.with(|w| {
        let w = w.borrow();
        assert_eq!(w.requests[0].0, ip);
        assert_eq!(w.connections, [ip]);
    });
}
#[test]
fn all_on_ipv6_literal_sends_only_ptr_with_ip6_arpa() {
    let ip = "192.0.2.53".parse().unwrap();
    let mut steps = Vec::new();
    let steps_ref = RefCell::new(&mut steps);
    dns::query_all_ip(ip, "2001:db8::1", 1000, &|t| steps_ref.borrow_mut().push(t)).unwrap();
    assert_eq!(steps, [dns::T_PTR]);
    WIRE.with(|w| {
        let w = w.borrow();
        assert_eq!(w.requests.len(), 1);
        let query = &w.requests[0].1;
        let (name, next) = dns::read_name(query, 12).unwrap();
        assert_eq!(
            name,
            address::Target::parse("2001:db8::1")
                .unwrap()
                .reverse_name()
        );
        assert_eq!(&query[next..next + 2], &dns::T_PTR.to_be_bytes());
    });
}
#[test]
fn invalid_resolver_never_opens_transport() {
    for ip in ["::", "ff02::1"] {
        assert!(dns::query_ip(ip.parse().unwrap(), "example.test", dns::T_A, 1000).is_err());
    }
    WIRE.with(|w| {
        let w = w.borrow();
        assert!(w.requests.is_empty());
        assert!(w.connections.is_empty());
    });
}
#[test]
fn ipv4_query_api_stays_compatible() {
    dns::query([192, 0, 2, 53], "example.test", dns::T_A, 1000).unwrap();
    WIRE.with(|w| {
        assert_eq!(
            w.borrow().requests[0].0,
            "192.0.2.53".parse::<IpAddr>().unwrap()
        )
    });
}

#[test]
fn dns_question_must_match_even_with_correct_id() {
    let q = dns::build_query("example.test", dns::T_AAAA, 42, true);
    let a = response(&q, false);
    assert!(dns::matches_question(&q, &a));
    for i in [0, 5, 13, q.len()-3, q.len()-1] {
        let mut bad = a.clone();
        bad[i] ^= 1;
        assert!(!dns::matches_question(&q, &bad));
    }
    for n in 0..a.len() { assert!(!dns::matches_question(&q, &a[..n])); }
}

#[path = "../kernel/src/net/checksum.rs"]
mod checksum;

#[test]
fn ipv6_checksum_binds_payload_protocol_and_peer() {
    let ip = std::net::Ipv6Addr::LOCALHOST.octets();
    let mut packet = [0,1,0,2,0,9,0,0,123];
    let mut wire = Vec::from(ip);
    wire.extend(ip);
    wire.extend([0,0,0,9,0,0,0,17]);
    wire.extend(packet);
    packet[6..8].copy_from_slice(&checksum::internet_checksum(&wire).to_be_bytes());
    assert!(checksum::valid_v6(&ip,&ip,17,&packet));
    assert!(!checksum::valid_v6(&ip,&ip,58,&packet));
    assert!(!checksum::valid_v6(&ip,&[0;16],17,&packet));
    packet[8] ^= 1;
    assert!(!checksum::valid_v6(&ip,&ip,17,&packet));
}
