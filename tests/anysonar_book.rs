//! Which favorite is offered in which input field.
//! rustc --edition=2021 --test tests/anysonar_book.rs -o /tmp/anysonar-book
#![allow(dead_code)]
extern crate alloc;
#[macro_use]
#[path = "../apps/anysonar/src/tr.rs"]
mod tr;
#[path = "../apps/anysonar/src/address.rs"]
mod address;
#[path = "../apps/anysonar/src/book_rules.rs"]
mod book_rules;
#[path = "../apps/anysonar/src/subnet.rs"]
mod subnet;
#[path = "../apps/anysonar/src/targets.rs"]
mod targets;
use book_rules::{fits, value, Fit};

const ALL: [Fit; 8] =
    [Fit::Host, Fit::Hosts(4), Fit::Targets, Fit::Targets4, Fit::DnsName, Fit::DnsServer, Fit::Subnet, Fit::TlsHost];

fn fields(text: &str) -> Vec<Fit> {
    ALL.into_iter().filter(|f| fits(*f, text)).collect()
}

#[test]
fn a_single_address_is_offered_everywhere() {
    assert_eq!(fields("192.168.1.20"), ALL);
    let v6 = fields("2001:db8::7");
    assert_eq!(v6.len(), ALL.len() - 1);
    assert!(!v6.contains(&Fit::Targets4));
}

#[test]
fn names_need_a_field_for_names() {
    assert_eq!(
        fields("nas.local"),
        [Fit::Host, Fit::Hosts(4), Fit::Targets, Fit::Targets4, Fit::DnsName, Fit::TlsHost]
    );
    assert_eq!(fields("https://nas.local/login"), [Fit::TlsHost]);
}

#[test]
fn networks_ranges_and_lists() {
    assert_eq!(fields("192.168.1.0/24"), [Fit::Targets, Fit::Targets4, Fit::Subnet]);
    assert_eq!(fields("10.0.0.0/8"), [Fit::Subnet]); // more hosts than a scan allows
    assert_eq!(fields("2001:db8::/64"), [Fit::Targets, Fit::Subnet]);
    assert_eq!(fields("192.168.1.10-20"), [Fit::Targets, Fit::Targets4]);
    assert_eq!(fields("192.168.1.20-10"), []);
    assert_eq!(fields("1.1.1.1, 9.9.9.9"), [Fit::Hosts(4), Fit::Targets, Fit::Targets4]);
    assert_eq!(fields("1.1.1.1, 1.1.1.2, 1.1.1.3, 1.1.1.4, 1.1.1.5"), [Fit::Targets, Fit::Targets4]);
    assert_eq!(fields(" , "), []);
    assert_eq!(fields("192.168.1.300"), []);
}

#[test]
fn link_local_needs_its_interface() {
    assert!(!fits(Fit::Host, "fe80::7"));
    assert!(fits(Fit::Host, "fe80::7%eth0"));
    assert!(!fits(Fit::DnsServer, "fe80::7%eth0"));
}

/// The cheap check agrees with the parsers that run at the start.
#[test]
fn agrees_with_the_scan() {
    for t in [
        "192.168.1.20", "nas.local", "192.168.1.0/24", "10.0.0.0/8", "10.0.0.0/22", "10.0.0.0/21", "10.0.0.1-9",
        "10.0.0.1-10.0.4.1", "10.0.0.1-10.0.4.0", "10.0.0.9-1", "1.2.3.4, nas", "2001:db8::7", "a/24", "10.0.0.1/33", "-a.de", "1.2.3",
    ] {
        assert_eq!(fits(Fit::Targets4, t), targets::parse(t).is_ok(), "{t}");
        assert_eq!(fits(Fit::Targets, t), targets::parse_with_known(t, &[]).is_ok(), "{t}");
    }
}

#[test]
fn subnet_field_gets_a_prefix() {
    let own = ([192, 168, 1, 5], 25);
    assert_eq!(value(Fit::Subnet, "192.168.1.20", own), "192.168.1.20/25");
    assert_eq!(value(Fit::Subnet, "10.0.0.1", own), "10.0.0.1/24");
    assert_eq!(value(Fit::Subnet, "2001:db8::7", own), "2001:db8::7/64");
    assert_eq!(value(Fit::Subnet, "10.0.0.0/8", own), "10.0.0.0/8");
    assert_eq!(value(Fit::Subnet, "10.0.0.1", ([0; 4], 0)), "10.0.0.1/24");
    assert_eq!(value(Fit::Host, "10.0.0.1", own), "10.0.0.1");
    for t in ["192.168.1.20", "2001:db8::7"] {
        assert!(subnet::calculate(&value(Fit::Subnet, t, own)).is_ok());
    }
}
