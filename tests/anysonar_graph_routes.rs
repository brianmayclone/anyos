//! Host-only regression tests for the port scanner's routing branches.
//! rustc --edition=2021 --test tests/anysonar_graph_routes.rs -o /tmp/anysonar-graph-routes
#![allow(dead_code)]
extern crate alloc;
#[path = "../apps/anysonar/src/address.rs"]
mod address;
#[path = "../apps/anysonar/src/graph_routes.rs"]
mod graph_routes;

use core::net::{IpAddr, Ipv6Addr};
use graph_routes::{Branch, Config};

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

fn octets6(s: &str) -> [u8; 16] {
    s.parse::<Ipv6Addr>().unwrap().octets()
}

fn config() -> Config {
    Config {
        ip4: [192, 168, 188, 222],
        mask4: [255, 255, 255, 0],
        gw4: [192, 168, 188, 1],
        ip6: octets6("2001:db8:188::222"),
        prefix6: 64,
        link6: octets6("fe80::222"),
        gw6: octets6("fe80::1"),
    }
}

#[test]
fn separate_remote_targets_share_the_configured_first_hop() {
    let cfg = config();
    let expected = Branch::Gateway(ip("192.168.188.1"));
    for target in ["192.168.178.1", "192.168.178.88", "192.168.178.64", "203.0.113.22"] {
        assert_eq!(cfg.branch(ip(target)), expected, "{target}");
    }
    // The scanned gateway itself must have the same identity as its branch.
    assert_eq!(cfg.branch(ip("192.168.188.1")), expected);
    assert_eq!(cfg.branch(ip("192.168.188.94")), Branch::Direct);
    assert_eq!(cfg.branch(ip("192.168.188.222")), Branch::Direct);
}

#[test]
fn subnet_boundaries_follow_the_actual_ipv4_mask() {
    let mut cfg = config();
    cfg.mask4 = [255, 255, 240, 0];
    for target in ["192.168.176.12", "192.168.178.88", "192.168.191.254"] {
        assert_eq!(cfg.branch(ip(target)), Branch::Direct, "{target}");
    }
    assert_eq!(cfg.branch(ip("192.168.175.254")), Branch::Gateway(ip("192.168.188.1")));
    assert_eq!(cfg.branch(ip("192.168.192.1")), Branch::Gateway(ip("192.168.188.1")));
}

#[test]
fn ipv6_destinations_use_only_the_ipv6_gateway() {
    let cfg = config();
    assert_eq!(cfg.branch(ip("2001:db8:188::7")), Branch::Direct);
    assert_eq!(cfg.branch(ip("fe80::9")), Branch::Direct);
    let expected = Branch::Gateway(ip("fe80::1"));
    for target in ["2001:db8:178::88", "2001:db8:179::2", "fe80::1"] {
        assert_eq!(cfg.branch(ip(target)), expected, "{target}");
    }
}

#[test]
fn missing_gateways_are_unknown_but_local_devices_still_direct() {
    let mut cfg = config();
    cfg.gw4 = [0; 4];
    cfg.gw6 = [0; 16];
    assert_eq!(cfg.branch(ip("192.168.178.88")), Branch::Unknown(false));
    assert_eq!(cfg.branch(ip("2001:db8:178::88")), Branch::Unknown(true));
    assert_eq!(cfg.branch(ip("192.168.188.55")), Branch::Direct);
    assert_eq!(cfg.branch(ip("2001:db8:188::55")), Branch::Direct);
}

#[test]
fn absent_local_configuration_cannot_make_every_route_direct() {
    let mut cfg = config();
    cfg.ip4 = [0; 4];
    cfg.mask4 = [0; 4];
    cfg.gw4 = [0; 4];
    cfg.ip6 = [0; 16];
    cfg.prefix6 = 0;
    cfg.link6 = [0; 16];
    cfg.gw6 = [0; 16];
    assert_eq!(cfg.branch(ip("192.168.178.88")), Branch::Unknown(false));
    assert_eq!(cfg.branch(ip("2001:db8:178::88")), Branch::Unknown(true));
    assert_eq!(cfg.branch(ip("127.0.0.1")), Branch::Direct);
    assert_eq!(cfg.branch(ip("::1")), Branch::Direct);
}

#[test]
fn no_ipv6_gateway_does_not_fall_back_to_ipv4_gateway() {
    let mut cfg = config();
    cfg.gw6 = [0; 16];
    assert_eq!(cfg.branch(ip("2001:db8:178::88")), Branch::Unknown(true));
    assert_eq!(cfg.branch(ip("192.168.178.88")), Branch::Gateway(ip("192.168.188.1")));
}

#[test]
fn non_unicast_addresses_do_not_create_gateway_branches() {
    let cfg = config();
    for target in ["0.0.0.0", "224.0.0.1"] {
        assert_eq!(cfg.branch(ip(target)), Branch::Unknown(false));
    }
    for target in ["::", "ff02::1"] {
        assert_eq!(cfg.branch(ip(target)), Branch::Unknown(true));
    }
}

#[test]
fn invalid_or_missing_subnet_information_does_not_claim_a_route() {
    let mut cfg = config();
    cfg.mask4 = [0; 4];
    cfg.prefix6 = 0;
    assert_eq!(cfg.branch(ip("192.168.178.88")), Branch::Unknown(false));
    assert_eq!(cfg.branch(ip("2001:db8:178::88")), Branch::Unknown(true));
    assert_eq!(cfg.branch(ip("192.168.188.222")), Branch::Direct);
    assert_eq!(cfg.branch(ip("2001:db8:188::222")), Branch::Direct);
    cfg.prefix6 = 129;
    assert_eq!(cfg.branch(ip("2001:db8:188::33")), Branch::Unknown(true));
}
