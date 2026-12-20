//! Host-only tests of anySonar's city lookup for traceroute (host name hints,
//! DB-IP city table, RTT plausibility).
//! rustc --edition=2021 --test tests/anysonar_city.rs -o /tmp/anysonar-city && /tmp/anysonar-city
//! With ANYSONAR_RES=<dir with hints.bin / geo_city.bin> the real tables are checked too.
extern crate alloc;
#[path = "../apps/anysonar/src/geo_city.rs"]
#[allow(dead_code)]
mod geo_city;
use geo_city::*;
use std::net::IpAddr;

fn rec(kind: u8, key: &str, cc: &str, lat: f32, lon: f32, city: &str, region: &str) -> Vec<u8> {
    let mut d = vec![kind, key.len() as u8];
    d.extend(key.as_bytes());
    d.extend(cc.as_bytes());
    d.extend(((lat * 1e4) as i32).to_le_bytes());
    d.extend(((lon * 1e4) as i32).to_le_bytes());
    for s in [city, region] {
        d.push(s.len() as u8);
        d.extend(s.as_bytes());
    }
    d
}

/// Records must be sorted by key, like the generator writes them.
fn hints() -> Hints {
    let mut recs = vec![
        (2, "ffm", "DE", 50.03, 8.56, "Frankfurt am Main", "Hessen"),
        (0, "fra", "DE", 50.03, 8.56, "Frankfurt am Main", "Hessen"),
        (1, "frankfurt", "DE", 50.03, 8.56, "Frankfurt am Main", "Hessen"),
        (3, "dtagf", "DE", 50.11, 8.68, "Frankfurt am Main", "Hessen"),
        (3, "dtaghh", "DE", 53.55, 9.99, "Hamburg", "Hamburg"),
        (0, "zrh", "CH", 47.46, 8.55, "Zürich", "Zürich"),
        (0, "ear", "US", 40.73, -99.0, "Kearney", "Nebraska"),
        (1, "portland", "US", 45.59, -122.6, "Portland", "Oregon"),
        (1, "portland", "US", 43.65, -70.31, "Portland", "Maine"),
        (0, "ams", "NL", 52.31, 4.76, "Amsterdam", "Noord-Holland"),
    ];
    recs.sort_by(|a, b| a.1.cmp(b.1));
    let mut d = b"HNT1".to_vec();
    d.extend((recs.len() as u32).to_le_bytes());
    for r in recs {
        d.extend(rec(r.0, r.1, r.2, r.3, r.4, r.5, r.6));
    }
    Hints::parse(d).unwrap()
}

fn city(h: &Hints, name: &str, cc: &str) -> Option<String> {
    h.from_hostname(name, Some(cc.as_bytes().try_into().unwrap())).map(|p| p.city)
}

#[test]
fn hostname_hints() {
    let h = hints();
    assert_eq!(h.len(), 10);
    assert_eq!(city(&h, "ffm-bb2-link.ip.twelve99.net", "DE").as_deref(), Some("Frankfurt am Main"));
    assert_eq!(city(&h, "be3187.ccr41.fra03.atlas.cogentco.com", "DE").as_deref(), Some("Frankfurt am Main"));
    assert_eq!(city(&h, "ae-1-3502.ear2.Frankfurt1.Level3.net", "DE").as_deref(), Some("Frankfurt am Main"));
    assert_eq!(city(&h, "hh-eb2-i.HH.DE.NET.DTAG.DE", "DE").as_deref(), Some("Hamburg"));
    assert_eq!(city(&h, "f-ed11-i.F.DE.NET.DTAG.DE.", "DE").as_deref(), Some("Frankfurt am Main"));
    // Plain airport codes need the address' country; "ear" (Kearney) never wins for a German router.
    assert_eq!(city(&h, "ae-1.ear2.example.net", "DE"), None);
    assert_eq!(city(&h, "zrh-core.example.ch", "DE"), None);
    // Site codes with a number count anywhere (Cogent registers its European routers in the US).
    assert_eq!(city(&h, "zrh1-core.example.ch", "DE").as_deref(), Some("Zürich"));
    assert_eq!(city(&h, "be2332.ccr52.zrh02.atlas.cogentco.com", "SE").as_deref(), Some("Zürich"));
    assert_eq!(city(&h, "zrh1234.example.ch", "DE"), None);
    // Unique carrier codes and city names win over a head-office registration.
    assert_eq!(city(&h, "ffm-bb2-link.ip.twelve99.net", "SE").as_deref(), Some("Frankfurt am Main"));
    assert_eq!(city(&h, "ae-1.ear2.Frankfurt1.Level3.net", "US").as_deref(), Some("Frankfurt am Main"));
    assert_eq!(h.from_hostname("be1.fra03.example.net", None).map(|p| p.city).as_deref(), Some("Frankfurt am Main"));
    assert_eq!(h.from_hostname("be1.fra.example.net", None).map(|p| p.city), None);
    assert_eq!(h.from_hostname("hh-eb2-i.HH.DE.NET.DTAG.DE", None).map(|p| p.city).as_deref(), Some("Hamburg"));
    assert_eq!(city(&h, "zrh1-core.example.ch", "CH").as_deref(), Some("Zürich"));
    // Ambiguous names in one country stay unresolved; the domain is ignored.
    assert_eq!(city(&h, "portland-gw.example.net", "US"), None);
    assert_eq!(city(&h, "host.fra.de", "DE"), None);
    assert_eq!(city(&h, "localhost", "DE"), None);
}

fn place(city: &str, lat: f32, lon: f32) -> Place {
    Place { city: city.into(), region: String::new(), cc: *b"DE", lat, lon }
}

#[test]
fn distance_and_bound() {
    let d = distance_km((47.37, 8.54), (53.55, 9.99)); // Zürich – Hamburg
    assert!((d - 695.0).abs() < 15.0, "{}", d);
    assert!(distance_km((50.0, 8.0), (50.0, 8.0)) < 0.01);
    let d = distance_km((40.64, -73.78), (51.47, -0.45)); // JFK – LHR
    assert!((d - 5540.0).abs() < 40.0, "{}", d);
    assert_eq!(max_apart_km(1_000, 2_000), 450.0);
}

#[test]
fn plausibility_drops_impossible_places() {
    let zrh = place("Zürich", 47.37, 8.54);
    let ham = place("Hamburg", 53.55, 9.99);
    let fra = place("Frankfurt am Main", 50.11, 8.68);
    // Hop 2 claims Hamburg at 3 ms while hop 1 sits in Zürich at 2 ms: 695 km > 650 km.
    let hops = vec![
        Candidates { hostname: Some(zrh.clone()), dbip: None, rtt: Some(2_000) },
        Candidates { hostname: None, dbip: Some(ham.clone()), rtt: Some(3_000) },
        Candidates { hostname: Some(fra.clone()), dbip: Some(ham.clone()), rtt: Some(6_000) },
    ];
    let r = resolve(&hops);
    assert_eq!(r[0].as_ref().unwrap().place.city, "Zürich");
    assert_eq!(r[0].as_ref().unwrap().src, Src::Hostname);
    assert!(r[1].is_none());
    assert_eq!(r[2].as_ref().unwrap().place.city, "Frankfurt am Main");
    // Without RTTs nothing can be checked, every candidate stays.
    let hops = vec![
        Candidates { hostname: Some(zrh), dbip: None, rtt: None },
        Candidates { hostname: None, dbip: Some(ham), rtt: Some(3_000) },
    ];
    assert!(resolve(&hops).iter().all(|x| x.is_some()));
}

#[test]
fn origin_bounds_every_hop() {
    let zrh = place("Zürich", 47.37, 8.54);
    let sto = place("Stockholm", 59.33, 18.07);
    // DB-IP puts a router answering after 10 ms in Stockholm, 1,450 km from Zürich.
    let hops = vec![Candidates { hostname: None, dbip: Some(sto.clone()), rtt: Some(10_000) }];
    assert!(resolve(&hops)[0].is_some());
    assert!(resolve_from(Some(&zrh), &hops)[0].is_none());
    let hops = vec![Candidates { hostname: None, dbip: Some(sto), rtt: Some(40_000) }];
    assert!(resolve_from(Some(&zrh), &hops)[0].is_some());
}

/// CIT1 file with the generator's layout.
fn city_table() -> Vec<u8> {
    let mut strings = Vec::new();
    let mut s = |t: &str| {
        let o = strings.len() as u32;
        strings.push(t.len() as u8);
        strings.extend(t.as_bytes());
        o
    };
    let regions = [("DE", s("Hessen")), ("CH", s("Zürich"))];
    let places = [(0u32, s("Frankfurt am Main"), 50.11f32, 8.68f32), (1, s("Zürich"), 47.37, 8.54)];
    // IPv4: 1.0.0.0 none, 1.2.0.0 Frankfurt, 1.2.128.0 Zürich, 1.3.0.0 none
    let v4: Vec<(u32, u32)> = vec![(0x0100_0000, u32::MAX), (0x0102_0000, 0), (0x0102_8000, 1), (0x0103_0000, u32::MAX)];
    let v6: Vec<(u64, u32)> = vec![(0x2a02_0000_0000_0000, 0), (0x2a03_0000_0000_0000, u32::MAX)];
    let idx = |keys: &[u64], shift: u32| -> Vec<u8> {
        (0..65537u64).flat_map(|b| (keys.iter().filter(|k| (*k >> shift) < b).count() as u32).to_le_bytes()).collect()
    };
    let k4: Vec<u64> = v4.iter().map(|e| e.0 as u64).collect();
    let k6: Vec<u64> = v6.iter().map(|e| e.0).collect();
    let mut parts: Vec<Vec<u8>> = Vec::new();
    parts.push(regions.iter().flat_map(|(cc, n)| cc.bytes().chain([0, 0]).chain(n.to_le_bytes())).collect());
    parts.push(places.iter().flat_map(|(r, n, la, lo)| [*r, *n, (*la * 1e4) as i32 as u32, (*lo * 1e4) as i32 as u32].into_iter().flat_map(u32::to_le_bytes)).collect());
    parts.push(idx(&k4, 16));
    parts.push(k4.iter().flat_map(|k| ((*k & 0xFFFF) as u16).to_le_bytes()).collect());
    parts.push(v4.iter().flat_map(|e| e.1.to_le_bytes()).collect());
    parts.push(idx(&k6, 48));
    parts.push(k6.iter().flat_map(|k| k.to_le_bytes()).collect());
    parts.push(v6.iter().flat_map(|e| e.1.to_le_bytes()).collect());
    parts.push(strings);
    let mut d = b"CIT12026-12-01\0\0".to_vec();
    for n in [2u32, 2, v4.len() as u32, v6.len() as u32] {
        d.extend(n.to_le_bytes());
    }
    let mut o = 68u32;
    for p in &parts {
        d.extend(o.to_le_bytes());
        o += p.len() as u32;
    }
    for p in parts {
        d.extend(p);
    }
    d
}

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

#[test]
fn city_table_lookup() {
    let mut t = CityTable::open(city_table()).unwrap();
    assert_eq!(t.date, "2026-12-01");
    assert_eq!(t.lookup(ip("1.2.3.4")).unwrap().city, "Frankfurt am Main");
    assert_eq!(t.lookup(ip("1.2.3.4")).unwrap().region, "Hessen");
    assert_eq!(t.lookup(ip("1.2.200.1")).unwrap().city, "Zürich");
    // 1.2.255.255 is still Zürich, 1.3.0.0 starts "none".
    assert_eq!(t.lookup(ip("1.2.255.255")).unwrap().cc, *b"CH");
    assert!(t.lookup(ip("1.3.0.1")).is_none());
    // Bucket without own entries falls back to the range before it.
    assert!(t.lookup(ip("1.1.9.9")).is_none());
    assert!(t.lookup(ip("0.9.9.9")).is_none());
    assert_eq!(t.lookup(ip("2a02:8070::1")).unwrap().city, "Frankfurt am Main");
    assert!(t.lookup(ip("2a03::1")).is_none());
    assert!(CityTable::open(b"nope".to_vec()).is_none());
}

#[test]
fn bundled_tables() {
    let Ok(dir) = std::env::var("ANYSONAR_RES") else { return };
    let h = Hints::parse(std::fs::read(format!("{}/hints.bin", dir)).unwrap()).unwrap();
    assert!(h.len() > 5000);
    assert_eq!(city(&h, "be3187.ccr41.fra03.atlas.cogentco.com", "DE").as_deref(), Some("Frankfurt am Main"));
    assert_eq!(city(&h, "ae-6.r24.frnkge13.de.bb.gin.ntt.net", "DE").as_deref(), Some("Frankfurt am Main"));
    assert_eq!(city(&h, "zch-b2-link.ip.twelve99.net", "CH").as_deref(), Some("Zürich"));
    assert_eq!(city(&h, "ae-2-3602.ear2.Zurich1.Level3.net", "CH").as_deref(), Some("Zürich"));
    assert_eq!(city(&h, "m-eb1-i.M.DE.NET.DTAG.DE", "DE").as_deref(), Some("München"));
    // A real route Zürich → Boston (Cogent registers the addresses elsewhere).
    assert_eq!(city(&h, "be2332.ccr52.zrh02.atlas.cogentco.com", "SE").as_deref(), Some("Zürich"));
    assert_eq!(city(&h, "be3073.ccr22.muc03.atlas.cogentco.com", "FR").as_deref(), Some("München"));
    assert_eq!(city(&h, "be7946.ccr42.par01.atlas.cogentco.com", "SE").as_deref(), Some("Paris"));
    assert_eq!(city(&h, "port-channel2732.ccr92.lhr01.atlas.cogentco.com", "GB").as_deref(), Some("London"));
    assert_eq!(city(&h, "be3467.ccr32.bos01.atlas.cogentco.com", "US").as_deref(), Some("Boston"));
    // Company names are no places ("International Falls").
    assert_eq!(city(&h, "endurance-international-group.demarc.cogentco.com", "US"), None);
    if let Ok(d) = std::fs::read(format!("{}/geo_city.bin", dir)) {
        let mut t = CityTable::open(d).unwrap();
        let p = t.lookup(ip("1.0.1.1")).unwrap();
        assert_eq!(&p.cc, b"CN");
        let p = t.lookup(ip("8.8.8.8")).unwrap();
        assert_eq!(&p.cc, b"US");
        assert!(t.lookup(ip("10.1.2.3")).is_none());
    }
}
