//! Pure production address/target/history tests. No sockets or public targets.
//! rustc --edition=2021 --test tests/anysonar_ipv6.rs -o /tmp/anysonar-ipv6
#![allow(dead_code)]
extern crate alloc;
#[macro_use]
#[path = "../apps/anysonar/src/tr.rs"]
mod tr;
#[path = "../kernel/src/net/probe_budget.rs"]
mod probe_budget;
#[path = "../apps/anysonar/src/address.rs"]
mod address;
#[path = "../apps/anysonar/src/dual_health.rs"]
mod dual_health;
#[path = "../apps/anysonar/src/inventory.rs"]
mod inventory;
#[path = "../apps/anysonar/src/port_log.rs"]
mod port_log;
#[path = "../apps/anysonar/src/targets.rs"]
mod targets;
#[path = "../kernel/src/net/trace6_wire.rs"]
mod trace6_wire;
use address::{in_prefix, Target};
use core::net::IpAddr;

#[test]
fn canonical_ipv6_and_uri_authority() {
    let t = Target::parse(" [2001:0DB8:0000:0000:0000:0000:0000:0001] ").unwrap();
    assert_eq!(t.display(), "2001:db8::1");
    assert_eq!(t.authority(8080), "[2001:db8::1]:8080");
    assert_eq!(Target::parse("::").unwrap().display(), "::");
    assert_eq!(Target::parse("::1").unwrap().display(), "::1");
    assert_eq!(
        Target::parse("192.0.2.1").unwrap().authority(80),
        "192.0.2.1:80"
    );
}
#[test]
fn zones_distinguish_links_and_are_never_discarded_by_transport() {
    let a = Target::parse("fe80::1%eth0").unwrap();
    let b = Target::parse("[fe80::1%eth1]").unwrap();
    assert_ne!(a, b);
    assert_eq!(a.display(), "fe80::1%eth0");
    assert_eq!(a.authority(80), "[fe80::1%25eth0]:80");
    assert!(a.check_transport().is_ok());
    assert!(b.check_transport().is_ok());
    assert!(Target::parse("fe80::1").unwrap().check_transport().is_err());
}
#[test]
fn mapped_ipv4_normalizes_before_deduplication() {
    assert_eq!(
        Target::parse("::ffff:192.0.2.1").unwrap(),
        Target::parse("192.0.2.1").unwrap()
    );
    let (ips, _) = targets::parse_dual("192.0.2.1 ::ffff:c000:201 [::ffff:192.0.2.1]").unwrap();
    assert_eq!(ips.len(), 1);
    assert!(ips[0].is_ipv4());
}
#[test]
fn malformed_targets_cannot_become_names_or_port_specifications() {
    for s in [
        "",
        "2001:::1",
        "[::1",
        "::1]",
        "[::1]:80",
        "[192.0.2.1]",
        "fe80::1%",
        "fe80::1%eth0%2",
        "192.0.2.1%eth0",
        "::ffff:192.0.2.1%eth0",
        "fe80::1%a/b",
    ] {
        assert!(Target::parse(s).is_err(), "accepted {s}");
    }
}
#[test]
fn prefix_edges_are_family_specific() {
    let a: IpAddr = "2001:db8:1::1234".parse().unwrap();
    let b: IpAddr = "2001:db8:1::".parse().unwrap();
    assert!(in_prefix(a, b, 64));
    assert!(!in_prefix(a, b, 128));
    assert!(in_prefix(a, b, 0));
    assert!(!in_prefix(a, b, 129));
    assert!(!in_prefix(a, "192.0.2.1".parse().unwrap(), 0));
    assert!(in_prefix(
        "192.0.2.7".parse().unwrap(),
        "192.0.2.0".parse().unwrap(),
        24
    ));
}
#[test]
fn ipv6_reverse_dns_reverses_every_nibble() {
    let t = Target::parse("2001:db8::1234").unwrap();
    assert_eq!(
        t.reverse_name(),
        "4.3.2.1.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.8.b.d.0.1.0.0.2.ip6.arpa"
    );
    assert_eq!(
        Target::parse("192.0.2.7").unwrap().reverse_name(),
        "7.2.0.192.in-addr.arpa"
    );
}
#[test]
fn mixed_scan_list_is_bounded_and_never_sweeps_ipv6() {
    let (ips, names) =
        targets::parse_dual("192.0.2.1-3 2001:db8::1 [2001:db8::1] nas-01.local NAS-01.local")
            .unwrap();
    assert_eq!(ips.len(), 4);
    assert_eq!(names, ["nas-01.local"]);
    for s in ["2001:db8::/64", "::/0", "2001:db8::/128", "ff02::1", "::"] {
        assert!(targets::parse_dual(s).is_err());
    }
    let list = (0..1025)
        .map(|i| format!("2001:db8::{:x}", i))
        .collect::<Vec<_>>()
        .join(",");
    assert!(targets::parse_dual(&list).is_err());
}
#[test]
fn history_keeps_same_service_on_different_addresses_separate() {
    use port_log::{Log, State};
    let mut log: Log<IpAddr> = Log::new();
    let a = "192.0.2.1".parse().unwrap();
    let b = "2001:db8::1".parse().unwrap();
    log.record(a, 443, false, State::Open, "t1", "HTTPS", "IPv4");
    log.record(b, 443, false, State::Open, "t1", "HTTPS", "IPv6");
    log.record(b, 443, false, State::Closed, "t2", "", "");
    assert_eq!(
        log.host(a).unwrap().find(443, false).unwrap().last_state,
        State::Open
    );
    assert_eq!(
        log.host(b).unwrap().find(443, false).unwrap().last_state,
        State::Closed
    );
    assert_eq!(log.open_ever(), 2);
    let mut imported = Log::new();
    imported.merge(&log);
    imported.merge(&log);
    assert_eq!(imported.hosts.len(), 2);
    assert!(imported.checked(b, 443, false));
    assert!(!imported.checked(b, 443, true));
}

#[test]
fn contact_identity_requires_same_link_and_observed_unicast_mac() {
    let mac = [0, 1, 2, 3, 4, 5];
    assert!(inventory::same_device(mac, "eth0", mac, "eth0", true));
    assert!(!inventory::same_device(mac, "eth0", mac, "eth1", true));
    assert!(!inventory::same_device(mac, "eth0", mac, "eth0", false));
    assert!(!inventory::same_device(
        [0; 6], "eth0", [0; 6], "eth0", true
    ));
    assert!(!inventory::same_device(
        [1; 6], "eth0", [1; 6], "eth0", true
    ));
}
#[test]
fn restored_or_expired_privacy_addresses_do_not_trigger_probes() {
    let mut address =
        inventory::Address::observed(Target::parse("2001:db8::1").unwrap(), "NDP", "date", 100);
    assert!(address.probeable(1000));
    assert!(!address.probeable(120100));
    address.seen_ms = None;
    assert!(!address.probeable(100));
}
#[test]
fn family_selection_is_binding_including_mapped_addresses() {
    use address::Family;
    let mapped = Target::parse("::ffff:192.0.2.1").unwrap();
    assert!(Family::V4.accepts(mapped.ip));
    assert!(!Family::V6.accepts(mapped.ip));
    assert!(Family::V6.accepts("::1".parse().unwrap()));
}
#[test]
fn ipv6_health_does_not_confuse_dns_records_with_connectivity() {
    use dual_health::{Family, Result};
    let v4 = Family::empty();
    let mut v6 = Family::empty();
    v6.configured = true;
    v6.address = Result::Passed;
    v6.dns_transport = Result::Passed;
    v6.a = Result::Passed;
    v6.aaaa = Result::Passed;
    assert_ne!(v6.label(), "works");
    v6.internet = Result::Passed;
    assert_eq!(
        dual_health::summary(&v4, &v6),
        "IPv4 not configured · IPv6 works"
    );
    v6.internet = Result::Failed;
    assert_eq!(v6.label(), "disturbed");
}
#[test]
fn icmpv6_quote_decoder_rejects_truncation_and_unrelated_packets() {
    let mut quote = vec![0; 56];
    quote[0] = 3;
    quote[8] = 0x60;
    quote[12..14].copy_from_slice(&8u16.to_be_bytes());
    quote[14] = 58;
    quote[48] = 128;
    quote[52..54].copy_from_slice(&42u16.to_be_bytes());
    quote[54..56].copy_from_slice(&17u16.to_be_bytes());
    let answer = trace6_wire::decode(&quote).unwrap();
    assert_eq!((answer.id, answer.sequence, answer.kind), (42, 17, 1));
    for n in 0..56 {
        assert!(trace6_wire::decode(&quote[..n]).is_none());
    }
    let mut malformed = quote.clone();
    malformed[14] = 17;
    assert!(trace6_wire::decode(&malformed).is_none());
    malformed = quote.clone();
    malformed[48] = 129;
    assert!(trace6_wire::decode(&malformed).is_none());
    malformed = quote;
    malformed[1] = 1;
    assert!(trace6_wire::decode(&malformed).is_none());
    let echo = [129, 0, 0, 0, 0, 42, 0, 17];
    assert_eq!(trace6_wire::decode(&echo).unwrap().kind, 0);
}

#[test]
fn scoped_port_histories_keep_identical_link_local_addresses_separate() {
    use address::{InterfaceName, PortAddress};
    use port_log::{Log, State};
    let ip = "fe80::1".parse().unwrap();
    let a = PortAddress {
        ip,
        zone: InterfaceName::new("eth0"),
    };
    let b = PortAddress {
        ip,
        zone: InterfaceName::new("eth1"),
    };
    let mut log: Log<PortAddress> = Log::new();
    log.record(a, 80, false, State::Open, "t1", "HTTP", "");
    log.record(b, 80, false, State::Closed, "t1", "", "");
    assert_eq!(
        log.host(a).unwrap().find(80, false).unwrap().last_state,
        State::Open
    );
    assert!(log.host(b).unwrap().find(80, false).is_none());
    assert_eq!(a.display(), "fe80::1%eth0");
    assert_eq!(b.display(), "fe80::1%eth1");
}

#[test]
fn ipv6_prefixes_filter_observed_candidates_only() {
    let known = vec![
        Target::parse("2001:db8:1::7").unwrap(),
        Target::parse("2001:db8:2::8").unwrap(),
        Target::parse("fe80::1%eth0").unwrap(),
        Target::parse("fe80::1%eth1").unwrap(),
    ];
    let (targets, names) = targets::parse_with_known("2001:db8:1::/64 nas.local", &known).unwrap();
    assert_eq!(targets, known[..1]);
    assert_eq!(names, ["nas.local"]);
    assert!(targets::parse_with_known("2001:db8:3::/64", &known).is_err());
    assert!(targets::parse_with_known("fe80::/64", &known).is_err());
    assert_eq!(
        targets::parse_with_known("fe80::%eth1/64", &known)
            .unwrap()
            .0,
        [known[3].clone()]
    );
    assert!(targets::parse_with_known("::/129", &known).is_err());
}

#[test]
fn one_working_family_prevents_a_total_failure_but_reports_degradation(){
    use dual_health::{Family,Result,overall_level};
    let mut v4=Family::empty();v4.configured=true;v4.address=Result::Failed;
    let mut v6=Family::empty();v6.configured=true;v6.address=Result::Passed;v6.internet=Result::Passed;v6.dns_transport=Result::Passed;v6.a=Result::Passed;v6.aaaa=Result::Passed;
    assert_eq!(overall_level(&[v4,v6],2),1);
}

#[test]
fn dns_response_with_failed_records_does_not_report_working_internet() {
    use dual_health::{Family, Result};
    let mut v6 = Family::empty();
    v6.configured = true;
    v6.address = Result::Passed;
    v6.internet = Result::Passed;
    v6.dns_transport = Result::Passed;
    v6.a = Result::Failed;
    v6.aaaa = Result::Failed;
    assert_ne!(v6.label(), "works");
    v6.a = Result::Passed;
    assert_ne!(v6.label(), "works", "the AAAA lookup still failed");
}

#[test]
fn captive_portal_warning_survives_working_ip_transport() {
    use dual_health::{Family, Result, overall_level};
    let mut v6 = Family::empty();
    v6.configured = true;
    v6.address = Result::Passed;
    v6.internet = Result::Passed;
    v6.dns_transport = Result::Passed;
    v6.a = Result::Passed;
    v6.aaaa = Result::Passed;
    assert_eq!(overall_level(&[Family::empty(), v6], 1), 1);
}

#[test]
fn ipv6_link_local_only_or_external_checks_disabled_remains_incomplete() {
    use dual_health::{Family, Result, overall_level};
    let mut v6 = Family::configured(false, false);
    v6.address = Result::Passed;
    assert_eq!(v6.router, Result::NotConfigured);
    assert_eq!(v6.dns_transport, Result::NotConfigured);
    assert_eq!(v6.internet, Result::NotTested);
    assert_eq!(v6.label(), "local only / not fully checked");
    assert_eq!(overall_level(&[Family::empty(), v6], 1), 1);
}

#[test]
fn ipv6_only_diagnosis_and_dual_stack_partial_failure() {
    use dual_health::{diagnose, Family, Outcome, Result};
    let mut v6 = Family::configured(true, true);
    v6.address = Result::Passed;
    v6.router = Result::Passed;
    v6.internet = Result::Passed;
    v6.dns_transport = Result::Passed;
    v6.a = Result::Passed;
    v6.aaaa = Result::Passed;
    let mut families = [Family::empty(), v6];
    assert_eq!(diagnose(&families, true, true, false, true), Some(Outcome::Healthy));
    assert_eq!(diagnose(&families, true, true, true, false), Some(Outcome::Portal));
    assert_eq!(diagnose(&families, true, true, false, false), Some(Outcome::Uncertain));
    families[1].aaaa = Result::Failed;
    assert_eq!(diagnose(&families, true, true, false, false), Some(Outcome::Dns));
    families[1].aaaa = Result::Passed;
    families[0] = Family::configured(true, true);
    families[0].address = Result::Failed;
    assert_eq!(diagnose(&families, true, true, false, true), Some(Outcome::Partial));
    families[0] = Family::empty();
    families[1] = Family::configured(false, false);
    families[1].address = Result::Passed;
    assert_eq!(diagnose(&families, true, false, false, false), Some(Outcome::LocalOnly));
    assert_eq!(diagnose(&families, true, true, false, false), Some(Outcome::LocalOnly));
    assert_eq!(diagnose(&families, false, true, false, false), Some(Outcome::Link));
}

#[test]
fn local_dual_stack_diagnosis_uses_both_families_when_internet_tests_disabled() {
    use dual_health::{diagnose, Family, Outcome, Result};
    let mut good = Family::configured(true, true);
    good.address = Result::Passed;
    good.router = Result::Passed;
    good.dns_transport = Result::Passed;
    good.a = Result::Passed;
    good.aaaa = Result::Passed;
    let mut bad_dns = good.clone();
    bad_dns.dns_transport = Result::Failed;
    bad_dns.a = Result::Failed;
    bad_dns.aaaa = Result::Failed;
    assert_eq!(diagnose(&[bad_dns.clone(), good.clone()], true, false, false, false), Some(Outcome::Partial));
    assert_eq!(diagnose(&[good.clone(), bad_dns], true, false, false, false), Some(Outcome::Partial));
    assert_eq!(diagnose(&[good.clone(), good], true, false, false, false), Some(Outcome::LocalOnly));
}

#[test]
fn internet_reachable_through_one_family_with_dns_success_through_the_other() {
    use dual_health::{diagnose, Family, Outcome, Result};
    let mut reachable = Family::configured(true, true);
    reachable.address = Result::Passed;
    reachable.router = Result::Passed;
    reachable.internet = Result::Passed;
    reachable.dns_transport = Result::Failed;
    let mut dns = Family::configured(true, true);
    dns.address = Result::Passed;
    dns.router = Result::Passed;
    dns.dns_transport = Result::Passed;
    dns.a = Result::Passed;
    dns.aaaa = Result::Passed;
    dns.internet = Result::Failed;
    assert_eq!(diagnose(&[reachable.clone(), dns.clone()], true, true, false, true), Some(Outcome::Partial));
    assert_eq!(diagnose(&[dns, reachable], true, true, false, true), Some(Outcome::Partial));
}

#[test]
fn traceroute_budget_is_shared_by_both_families_and_releases_and_expires(){
    let mut budget=probe_budget::Budget::new();
    let v4=budget.take(1000,10,100).unwrap();
    let _v6=budget.take(1000,10,100).unwrap();
    assert!(budget.take(1000,10,100).is_some());assert!(budget.take(1000,10,100).is_some());
    assert!(budget.take(1000,10,100).is_none());
    budget.release(v4);assert!(budget.take(1000,10,100).is_some());
    assert!(budget.take(1000,1211,100).is_some());
    for _ in 0..16{assert!(budget.take(0,1211,100).is_some());}assert!(budget.take(0,1211,100).is_none());
}
