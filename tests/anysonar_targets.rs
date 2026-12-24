//! Host-only target parser regression tests (no network access).
//! Run manually: rustc --edition=2021 --test tests/anysonar_targets.rs -o /tmp/anysonar-targets && /tmp/anysonar-targets
extern crate alloc;
#[macro_use]
#[path = "../apps/anysonar/src/tr.rs"]
mod tr;
#[path = "../apps/anysonar/src/address.rs"]
mod address;
#[path = "../apps/anysonar/src/targets.rs"]
mod targets;

#[test]
fn mixed_targets_are_deduplicated() {
    let (ips, names) = targets::parse("192.168.1.1;192.168.1.1-3 192.168.1.2/31,nas-01.local NAS-01.local").unwrap();
    assert_eq!(ips, [[192,168,1,1], [192,168,1,2], [192,168,1,3]]);
    assert_eq!(names, ["nas-01.local"]);
}

#[test]
fn hyphenated_hosts_are_not_ranges() {
    let (ips, names) = targets::parse("my-pc printer-2.local").unwrap();
    assert!(ips.is_empty());
    assert_eq!(names, ["my-pc", "printer-2.local"]);
}

#[test]
fn cidr_edges_do_not_overflow() {
    assert_eq!(targets::parse("255.255.255.255/32").unwrap().0, [[255,255,255,255]]);
    assert_eq!(targets::parse("255.255.255.254/31").unwrap().0, [[255,255,255,254], [255,255,255,255]]);
    let ips = targets::parse("255.255.255.255/22").unwrap().0;
    assert_eq!(ips.len(), 1022);
    assert_eq!(ips.first(), Some(&[255,255,252,1]));
    assert_eq!(ips.last(), Some(&[255,255,255,254]));
}

#[test]
fn ordinary_network_excludes_network_and_broadcast() {
    let ips = targets::parse("192.168.1.42/24").unwrap().0;
    assert_eq!(ips.len(), 254);
    assert_eq!(ips.first(), Some(&[192,168,1,1]));
    assert_eq!(ips.last(), Some(&[192,168,1,254]));
}

#[test]
fn full_ranges_include_both_ends() {
    let ips = targets::parse("10.0.0.254-10.0.1.1").unwrap().0;
    assert_eq!(ips, [[10,0,0,254], [10,0,0,255], [10,0,1,0], [10,0,1,1]]);
}

#[test]
fn invalid_and_oversized_targets_are_rejected() {
    for spec in ["", " , ; ", "10.0.0.5-2", "10.0.0.1/33", "10.0.0.0/21", "999.1.1.1", "a..local", "-host", "10.0.0.1-999", "https://host", "10.0.0.0-10.0.4.0"] {
        assert!(targets::parse(spec).is_err(), "accepted {spec}");
    }
    let names = (0..1025).map(|i| format!("host-{i}")).collect::<Vec<_>>().join(",");
    assert!(targets::parse(&names).is_err());
}
