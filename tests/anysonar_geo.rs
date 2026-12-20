//! Host-only tests of anySonar's geo tables (IP → country, world data, route stops).
//! rustc --edition=2021 --test tests/anysonar_geo.rs -o /tmp/anysonar-geo && /tmp/anysonar-geo
//! ANYSONAR_RES can point at the packaged resource directory instead of the source tree.
extern crate alloc;
#[path = "../apps/anysonar/src/geo_db.rs"]
mod geo_db;
use core::net::IpAddr;
use geo_db::*;

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

/// GEO1 table: codes, IPv4 (start, idx), IPv6 (upper-64 start, idx).
fn table(codes: &[&str], v4: &[(u32, u8)], v6: &[(u64, u8)]) -> IpTable {
    let mut d = b"GEO12026-12-20".to_vec();
    d.extend((codes.len() as u16).to_le_bytes());
    d.extend(0u16.to_le_bytes());
    d.extend((v4.len() as u32).to_le_bytes());
    d.extend((v6.len() as u32).to_le_bytes());
    for c in codes {
        d.extend(c.as_bytes());
    }
    d.extend(v4.iter().flat_map(|r| r.0.to_le_bytes()));
    d.extend(v4.iter().map(|r| r.1));
    d.extend(v6.iter().flat_map(|r| r.0.to_le_bytes()));
    d.extend(v6.iter().map(|r| r.1));
    IpTable::parse(d).unwrap()
}

#[test]
fn ipv4_ranges_end_at_the_next_start() {
    let t = table(&["DE", "US"], &[(0, 0), (u32::from_be_bytes([5, 0, 0, 0]), 1), (u32::from_be_bytes([8, 0, 0, 0]), 2)], &[]);
    assert_eq!(t.date, "2026-12-20");
    assert_eq!(t.ranges(), 3);
    assert_eq!(t.lookup(ip("4.255.255.255")), None);
    assert_eq!(t.lookup(ip("5.0.0.0")), Some(*b"DE"));
    assert_eq!(t.lookup(ip("7.255.255.255")), Some(*b"DE"));
    assert_eq!(t.lookup(ip("8.8.8.8")), Some(*b"US"));
    assert_eq!(t.lookup(ip("223.1.1.1")), Some(*b"US"));
}

#[test]
fn ipv6_uses_the_upper_64_bits() {
    let t = table(&["CH", "JP"], &[], &[(0, 0), (0x2001_0600_0000_0000, 1), (0x2400_0000_0000_0000, 2)]);
    assert_eq!(t.lookup(ip("2001:600::1")), Some(*b"CH"));
    assert_eq!(t.lookup(ip("2001:5ff:ffff:ffff::1")), None);
    assert_eq!(t.lookup(ip("2404:6800::1")), Some(*b"JP"));
    // Documentation prefix is never looked up.
    assert_eq!(t.lookup(ip("2001:db8::1")), None);
    // An empty IPv4 part must not panic.
    assert_eq!(t.lookup(ip("8.8.8.8")), None);
}

#[test]
fn private_and_special_space_has_no_country() {
    let t = table(&["US"], &[(0, 1)], &[(0, 1)]);
    for a in ["10.1.2.3", "172.16.0.1", "172.31.255.255", "192.168.1.1", "100.64.0.1", "100.127.255.255", "127.0.0.1",
              "169.254.1.1", "192.0.2.5", "198.18.0.1", "198.19.255.255", "198.51.100.1", "203.0.113.9", "224.0.0.1", "255.255.255.255",
              "0.1.2.3", "fe80::1", "fd00::1", "::1", "ff02::1"] {
        assert_eq!(t.lookup(ip(a)), None, "{a}");
    }
    for a in ["172.32.0.1", "100.128.0.1", "1.1.1.1", "2a00:1450::1"] {
        assert_eq!(t.lookup(ip(a)), Some(*b"US"), "{a}");
    }
}

#[test]
fn broken_tables_are_rejected() {
    assert!(IpTable::parse(b"GEO1".to_vec()).is_none());
    let mut d = b"GEO12026-12-20".to_vec();
    d.extend([1, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0]);
    d.extend(b"DE");
    assert!(IpTable::parse(d).is_none(), "five IPv4 entries announced, none present");
}

fn world() -> World {
    let mut d = b"WLD1".to_vec();
    for v in [2u16, 4, 2, 1, 1, 1] {
        d.extend(v.to_le_bytes());
    }
    // AT without flag, DE with a 1×1 flag.
    d.extend(b"AT");
    d.extend(1413i16.to_le_bytes());
    d.extend(4752i16.to_le_bytes());
    let name = "Österreich".as_bytes();
    d.extend([0, name.len() as u8]);
    d.extend(name);
    d.extend(b"DE");
    d.extend(968i16.to_le_bytes());
    d.extend(5096i16.to_le_bytes());
    d.extend([1, 11]);
    d.extend(b"Deutschland");
    d.extend([255, 0, 0]);
    // Grid 4×2: north row = water, DE, DE, water; south row all AT.
    d.extend(3u16.to_le_bytes());
    d.extend(1u16.to_le_bytes());
    d.push(0);
    d.extend(2u16.to_le_bytes());
    d.push(2);
    d.extend(1u16.to_le_bytes());
    d.push(0);
    d.extend(1u16.to_le_bytes());
    d.extend(4u16.to_le_bytes());
    d.push(1);
    // One coastline with two points.
    d.extend(2u16.to_le_bytes());
    for v in [-1000i16, 4500, 1000, 5500] {
        d.extend(v.to_le_bytes());
    }
    World::parse(d).unwrap()
}

#[test]
fn world_countries_flags_grid_and_coast() {
    let w = world();
    assert_eq!(w.countries.len(), 2);
    assert_eq!(w.countries[0].name, "Österreich");
    assert_eq!(w.index(*b"DE"), Some(1));
    assert_eq!(w.index(*b"FR"), None);
    assert_eq!(w.countries[1].pos, Some((9.68, 50.96)));
    assert!(w.flag(0).is_none());
    assert_eq!(w.flag(1), Some(&[255u8, 0, 0][..]));
    assert_eq!(w.cell(-170.0, 45.0), 0);
    assert_eq!(w.cell(-10.0, 45.0), 2);
    assert_eq!(w.cell(100.0, -45.0), 1);
    assert_eq!(w.cell(190.0, 45.0), 0, "longitude wraps");
    assert_eq!(w.coast, [(-10.0, 45.0), (10.0, 55.0)]);
    assert_eq!(w.line_starts, [0, 2]);
}

#[test]
fn truncated_world_is_rejected() {
    let mut d = b"WLD1".to_vec();
    for v in [1u16, 4, 2, 1, 1, 0] {
        d.extend(v.to_le_bytes());
    }
    d.extend(b"DE");
    assert!(World::parse(d).is_none());
}

fn hop(ttl: u8, country: Option<usize>, rtt: u32) -> RouteHop {
    RouteHop { ttl, country, rtt, place: None }
}

#[test]
fn route_merges_hops_per_country() {
    let hops = [hop(1, None, 500), hop(2, Some(3), 9_000), hop(3, Some(3), 10_000), hop(4, None, u32::MAX),
                hop(5, Some(7), 20_000), hop(6, Some(7), u32::MAX), hop(7, Some(3), 30_000)];
    let s = route_stops(None, &hops);
    assert_eq!(s.len(), 3);
    assert_eq!((s[0].country, s[0].first_ttl, s[0].last_ttl, s[0].hops, s[0].rtt), (3, 2, 3, 2, 10_000));
    assert_eq!((s[1].country, s[1].hops, s[1].rtt), (7, 2, 20_000), "a lost probe keeps the last answer");
    assert_eq!((s[2].country, s[2].first_ttl), (3, 7));
    assert!(!s[0].origin);
}

#[test]
fn route_starts_at_the_origin() {
    let s = route_stops(Some(3), &[hop(1, Some(3), 4_000), hop(2, Some(5), 8_000)]);
    assert_eq!(s.len(), 2);
    assert!(s[0].origin);
    assert_eq!((s[0].first_ttl, s[0].last_ttl, s[0].hops, s[0].rtt), (1, 1, 1, 4_000));
    let s = route_stops(Some(9), &[]);
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].hops, 0);
}

#[test]
fn shipped_map_is_available_offline() {
    let w = World::parse(include_bytes!("../apps/anysonar/resources/world.bin").to_vec()).unwrap();
    let de = w.index(*b"DE").unwrap();
    assert_eq!(w.countries[de].name, "Deutschland");
    assert!(w.flag(de).is_some());
    assert!(!w.coast.is_empty());
    let (lon, lat) = w.countries[de].pos.unwrap();
    assert_eq!(w.cell(lon, lat) as usize, de + 1);
}

#[test]
fn bundled_tables_parse() {
    let dir = std::env::var("ANYSONAR_RES").unwrap_or_else(|_| "apps/anysonar/resources".into());
    let w = World::parse(std::fs::read(format!("{dir}/world.bin")).unwrap()).unwrap();
    let de = w.index(*b"DE").unwrap();
    assert_eq!(w.countries[de].name, "Deutschland");
    assert!(w.flag(de).is_some());
    let (lon, lat) = w.countries[de].pos.unwrap();
    assert_eq!(w.cell(lon, lat) as usize, de + 1, "label point lies in the country");
    for f in ["geo_rir.bin", "geo_dbip.bin"] {
        let path = std::path::Path::new(&dir).join(f);
        if f == "geo_dbip.bin" && !path.exists() {
            continue;
        }
        let t = IpTable::parse(std::fs::read(path).unwrap()).unwrap();
        assert!(t.ranges() > 100_000, "{f}");
        for (a, cc) in [("8.8.8.8", *b"US"), ("193.0.6.139", *b"NL"), ("2001:67c:2e8::1", *b"NL")] {
            let got = t.lookup(ip(a)).unwrap();
            assert!(w.index(got).is_some(), "{f}: {a} code {:?} unknown to world.bin", got);
            if f == "geo_rir.bin" {
                assert_eq!(got, cc, "{f}: {a}");
            }
        }
    }
}

/// ASN1 table: systems (asn, name), IPv4 (/24 key, idx), IPv6 (/48 key, idx).
fn asn_table(sys: &[(u32, &str)], v4: &[(u32, u32)], v6: &[(u64, u32)]) -> AsnTable {
    let mut d = b"ASN12026-12-20".to_vec();
    for n in [sys.len(), v4.len(), v6.len()] {
        d.extend((n as u32).to_le_bytes());
    }
    let mut blob = Vec::new();
    for (asn, name) in sys {
        d.extend(asn.to_le_bytes());
        d.extend((blob.len() as u32).to_le_bytes());
        blob.push(name.len() as u8);
        blob.extend(name.as_bytes());
    }
    d.extend(v4.iter().flat_map(|r| r.0.to_le_bytes()[..3].to_vec()));
    d.extend(v4.iter().flat_map(|r| r.1.to_le_bytes()[..3].to_vec()));
    d.extend(v6.iter().flat_map(|r| r.0.to_le_bytes()[..6].to_vec()));
    d.extend(v6.iter().flat_map(|r| r.1.to_le_bytes()[..3].to_vec()));
    d.extend(blob);
    AsnTable::parse(d).unwrap()
}

const UNROUTED: u32 = 0xFF_FFFF;

#[test]
fn asn_lookup_by_prefix() {
    // 1.0.0.0/24 Cloudflare, 1.0.1.0-1.0.3.255 unrouted, 80.81.192.0/21 unrouted (exchange LAN), 80.81.200.0 Telekom.
    let t = asn_table(
        &[(3320, "Deutsche Telekom"), (13335, "Cloudflare")],
        &[(0, UNROUTED), (0x01_00_00, 1), (0x01_00_01, UNROUTED), (0x50_51_C0, UNROUTED), (0x50_51_C8, 0)],
        &[(0, UNROUTED), (0x2003_0000_0000, 0), (0x2003_0001_0000, UNROUTED)],
    );
    assert_eq!(t.date, "2026-12-20");
    assert_eq!(t.ranges(), 8);
    assert_eq!(t.lookup(ip("1.0.0.1")), Some(AsInfo { asn: 13335, name: String::from("Cloudflare") }));
    assert_eq!(t.lookup(ip("1.0.2.9")), None);
    assert_eq!(t.lookup(ip("80.81.192.123")), None, "exchange LAN is not credited to a neighbour");
    assert_eq!(t.lookup(ip("80.81.200.1")).map(|a| a.asn), Some(3320));
    assert_eq!(t.lookup(ip("223.255.255.1")).map(|a| a.asn), Some(3320), "last range runs to the end");
    assert_eq!(t.lookup(ip("2003:0:ffff::1")).map(|a| a.asn), Some(3320));
    assert_eq!(t.lookup(ip("2003:1::1")), None);
    assert_eq!(t.lookup(ip("192.168.1.1")), None);
}

#[test]
fn asn_broken_table_is_rejected() {
    let mut d = b"ASN12026-12-20".to_vec();
    d.extend([1, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0]);
    assert!(AsnTable::parse(d).is_none());
}

#[test]
fn bundled_asn_table() {
    let Ok(dir) = std::env::var("ANYSONAR_RES") else { return };
    let path = std::path::Path::new(&dir).join("asn.bin");
    if !path.exists() { return; }
    let t = AsnTable::parse(std::fs::read(path).unwrap()).unwrap();
    assert!(t.ranges() > 300_000);
    assert!(t.systems() > 50_000 && t.systems() < t.ranges());
    assert_eq!(t.lookup(ip("1.1.1.1")).map(|a| a.asn), Some(13335));
    assert_eq!(t.lookup(ip("8.8.8.8")).map(|a| a.asn), Some(15169));
    assert_eq!(t.lookup(ip("2001:4860:4860::8888")).map(|a| a.asn), Some(15169));
    let tel = t.lookup(ip("194.25.0.2")).unwrap();
    assert_eq!(tel.asn, 3320);
    assert!(tel.name.contains("Telekom"), "{}", tel.name);
}
