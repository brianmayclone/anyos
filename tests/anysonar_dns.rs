//! Production DNS client with deterministic transports; no network access.
//! rustc --edition=2021 --test tests/anysonar_dns.rs -o /tmp/anysonar-dns
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
use std::{cell::RefCell, net::IpAddr};
pub use std::{format, string::String, vec::Vec};
#[macro_use]
#[path = "../apps/anysonar/src/tr.rs"]
mod tr;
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
    // Signed adjustment to the advertised frame body length. Simulates early
    // close with bytes missing, or bytes belonging to a subsequent frame.
    tcp_length_adjustment: i32,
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
            w.tcp = ((r.len() as i32 + w.tcp_length_adjustment) as u16).to_be_bytes().to_vec();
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
fn truncated_dns_tcp_frame_is_not_a_successful_answer() {
    for adjustment in [1, -1] {
        WIRE.with(|w| {
            let mut w = w.borrow_mut();
            *w = Wire::default();
            w.truncated = true;
            w.tcp_length_adjustment = adjustment;
        });
        assert!(dns::query_ip("fd72::1".parse().unwrap(), "health.test", dns::T_AAAA, 1000).is_err());
        WIRE.with(|w| assert!(!w.borrow().connections.is_empty()));
    }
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

fn encoded_name(name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for label in name.trim_end_matches('.').split('.') {
        out.push(label.len() as u8);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    out
}

fn rr(owner: &str, kind: u16, data: &[u8]) -> Vec<u8> {
    let mut out = encoded_name(owner);
    out.extend_from_slice(&kind.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes()); // IN
    out.extend_from_slice(&60u32.to_be_bytes());
    out.extend_from_slice(&(data.len() as u16).to_be_bytes());
    out.extend_from_slice(data);
    out
}

fn wire_answer(kind: u16, flags: u8, sections: &[Vec<Vec<u8>>; 3]) -> dns::Answer {
    let q = dns::build_query("health.test", kind, 42, true);
    let mut reply = response(&q, false);
    reply[3] |= flags;
    for (index, section) in sections.iter().enumerate() {
        let pos = 6 + index * 2;
        reply[pos..pos + 2].copy_from_slice(&(section.len() as u16).to_be_bytes());
        for record in section {
            reply.extend_from_slice(record);
        }
    }
    assert!(dns::matches_question(&q, &reply));
    dns::parse(&reply, 42).expect("wire fixture must parse")
}

#[test]
fn health_dns_accepts_only_addresses_on_the_query_cname_chain() {
    let ipv4 = [10, 72, 0, 1];
    let ipv6 = "fd72::1".parse::<std::net::Ipv6Addr>().unwrap().octets();
    for (kind, address, expected) in [
        (dns::T_A, ipv4.as_slice(), "10.72.0.1"),
        (dns::T_AAAA, ipv6.as_slice(), "fd72::1"),
    ] {
        let records = vec![
            rr("unrelated.test", kind, address),
            rr("HEALTH.TEST", dns::T_CNAME, &encoded_name("alias.test")),
            rr("alias.test", dns::T_CNAME, &encoded_name("service.test")),
            rr("SERVICE.TEST", kind, address),
        ];
        let answer = wire_answer(kind, 0, &[records, vec![], vec![]]);
        assert_eq!(dns::answer_addresses(&answer, "health.test.", kind), [expected.parse::<IpAddr>().unwrap()]);
        let unrelated = wire_answer(kind, 0, &[
            vec![rr("elsewhere.test", kind, address)],
            vec![rr("health.test", kind, address)],
            vec![rr("health.test", kind, address)],
        ]);
        assert!(dns::answer_addresses(&unrelated, "health.test", kind).is_empty());
        let nxdomain = wire_answer(kind, 3, &[vec![rr("health.test", kind, address)], vec![], vec![]]);
        assert!(dns::answer_addresses(&nxdomain, "health.test", kind).is_empty());
    }
}

#[test]
fn health_dns_rejects_wrong_family_and_cycles_or_overlong_cname_chains() {
    let address = [10, 72, 0, 1];
    let wrong_family = wire_answer(dns::T_AAAA, 0, &[vec![rr("health.test", dns::T_A, &address)], vec![], vec![]]);
    assert!(dns::answer_addresses(&wrong_family, "health.test", dns::T_AAAA).is_empty());
    let cycle = wire_answer(dns::T_A, 0, &[
        vec![rr("health.test", dns::T_CNAME, &encoded_name("alias.test")), rr("alias.test", dns::T_CNAME, &encoded_name("health.test"))],
        vec![], vec![],
    ]);
    assert!(dns::answer_addresses(&cycle, "health.test", dns::T_A).is_empty());
    let mut chain = vec![rr("health.test", dns::T_CNAME, &encoded_name("hop0.test"))];
    for hop in 0..9 {
        chain.push(rr(&format!("hop{hop}.test"), dns::T_CNAME, &encoded_name(&format!("hop{}.test", hop + 1))));
    }
    chain.push(rr("hop9.test", dns::T_A, &address));
    let too_long = wire_answer(dns::T_A, 0, &[chain, vec![], vec![]]);
    assert!(dns::answer_addresses(&too_long, "health.test", dns::T_A).is_empty());
}

#[test]
fn non_internet_dns_class_cannot_satisfy_an_in_question() {
    let ipv4 = [10, 72, 0, 1];
    let mut wrong_class = rr("health.test", dns::T_A, &ipv4);
    let class_pos = encoded_name("health.test").len() + 2;
    wrong_class[class_pos..class_pos + 2].copy_from_slice(&3u16.to_be_bytes()); // CH
    let answer = wire_answer(dns::T_A, 0, &[vec![wrong_class], vec![], vec![]]);
    assert!(dns::answer_addresses(&answer, "health.test", dns::T_A).is_empty());
    let mut wrong_class_cname = rr("health.test", dns::T_CNAME, &encoded_name("alias.test"));
    wrong_class_cname[class_pos..class_pos + 2].copy_from_slice(&3u16.to_be_bytes());
    let answer = wire_answer(dns::T_A, 0, &[
        vec![wrong_class_cname, rr("alias.test", dns::T_A, &ipv4)], vec![], vec![],
    ]);
    assert!(dns::answer_addresses(&answer, "health.test", dns::T_A).is_empty());
}

#[test]
fn mdns_cache_flush_class_is_accepted_only_by_mdns_parser() {
    let owner = "10.0.72.10.in-addr.arpa";
    let q = dns::build_query(owner, dns::T_PTR, 0, false);
    let mut reply = response(&q, false);
    reply[6..8].copy_from_slice(&1u16.to_be_bytes());
    let mut record = rr(owner, dns::T_PTR, &encoded_name("printer.local"));
    let class_pos = encoded_name(owner).len() + 2;
    record[class_pos..class_pos + 2].copy_from_slice(&0x8001u16.to_be_bytes());
    reply.extend_from_slice(&record);
    assert!(dns::parse(&reply, 0).unwrap().records.is_empty());
    let mdns = dns::parse_mdns(&reply, 0).unwrap();
    assert_eq!(mdns.records.len(), 1);
    assert_eq!(mdns.records[0].rtype, dns::T_PTR);
    assert_eq!(mdns.records[0].data, "printer.local");
    // Cache-flush may accompany IN only; it cannot make class CH valid.
    let pos = reply.len() - record.len() + class_pos;
    reply[pos..pos + 2].copy_from_slice(&0x8003u16.to_be_bytes());
    assert!(dns::parse_mdns(&reply, 0).unwrap().records.is_empty());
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
