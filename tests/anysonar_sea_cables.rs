//! Host-only tests for the traceroute submarine-cable candidate inference.
//! rustc --edition=2021 --test tests/anysonar_sea_cables.rs -o /tmp/anysonar-sea-cables && /tmp/anysonar-sea-cables
#![allow(dead_code)]
extern crate alloc;
#[path = "../apps/anysonar/src/geo_city.rs"]
mod geo_city;
#[path = "../apps/anysonar/src/sea_cables.rs"]
mod sea_cables;

use geo_city::{Located, Place, Src};
use sea_cables::{infer, Hop};

fn place(city: &str, cc: [u8; 2], lat: f32, lon: f32, src: Src) -> Located {
    Located {
        place: Place {
            city: city.into(),
            region: String::new(),
            cc,
            lat,
            lon,
        },
        src,
    }
}

fn virginia(src: Src) -> Located {
    place("Virginia Beach", *b"US", 36.85, -75.98, src)
}

fn bilbao(src: Src) -> Located {
    place("Bilbao", *b"ES", 43.26, -2.93, src)
}

fn leg<'a>(a: &'a Located, b: &'a Located) -> [Hop<'a>; 2] {
    [
        Hop {
            ttl: 5,
            located: Some(a),
            rtt: Some(10_000),
        },
        Hop {
            ttl: 6,
            located: Some(b),
            rtt: Some(85_000),
        },
    ]
}

#[test]
fn transatlantic_leg_has_possible_named_cable_and_path() {
    let (a, b) = (virginia(Src::Hostname), bilbao(Src::Hostname));
    let forward = infer(&leg(&a, &b));
    let cable = forward
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case("MAREA"))
        .expect("Virginia Beach to Bilbao is a plausible MAREA route");
    assert_eq!((cable.from_ttl, cable.to_ttl), (5, 6));
    assert!(cable.path.len() >= 2);
    for &(lon, lat) in cable.path {
        assert!((-180.0..=180.0).contains(&lon));
        assert!((-90.0..=90.0).contains(&lat));
    }

    let reverse = infer(&leg(&b, &a));
    let other = reverse
        .iter()
        .find(|c| c.name == cable.name)
        .expect("the same cable can carry the reverse route");
    assert_eq!((other.from_ttl, other.to_ttl), (5, 6));
    assert_ne!(other.reversed, cable.reversed);
    assert_eq!(other.path, cable.path);
}

#[test]
fn country_or_database_locations_alone_are_insufficient() {
    let (a, b) = (virginia(Src::Dbip), bilbao(Src::Dbip));
    assert!(infer(&leg(&a, &b)).is_empty());
    let a = virginia(Src::Hostname);
    let mut hops = leg(&a, &b);
    hops[0].located = None;
    assert!(infer(&hops).is_empty());
}

#[test]
fn missing_hops_do_not_prove_a_direct_cable_leg() {
    let (a, b) = (virginia(Src::Hostname), bilbao(Src::Hostname));
    let [first, mut last] = leg(&a, &b);
    last.ttl = 7;
    assert!(infer(&[first, last]).is_empty());
    let [first, mut last] = leg(&a, &b);
    last.ttl = 7;
    assert!(infer(&[
        first,
        Hop {
            ttl: 6,
            located: None,
            rtt: None
        },
        last
    ])
    .is_empty());
}

#[test]
fn insufficient_rtt_evidence_does_not_assign_cables() {
    let (a, b) = (virginia(Src::Hostname), bilbao(Src::Hostname));
    for rtt in [None, Some(0), Some(10_000), Some(10_100)] {
        let mut hops = leg(&a, &b);
        hops[1].rtt = rtt;
        assert!(infer(&hops).is_empty(), "RTT {rtt:?}");
    }
    let mut hops = leg(&a, &b);
    hops[0].rtt = None;
    assert!(infer(&hops).is_empty());
}

#[test]
fn same_side_cities_do_not_assign_transatlantic_cables() {
    let (a, b) = (
        virginia(Src::Hostname),
        place("New York", *b"US", 40.71, -74.01, Src::Hostname),
    );
    assert!(infer(&leg(&a, &b)).is_empty());
}

#[test]
fn empty_and_single_hop_have_no_candidate() {
    assert!(infer(&[]).is_empty());
    let a = virginia(Src::Hostname);
    assert!(infer(&[Hop {
        ttl: 5,
        located: Some(&a),
        rtt: Some(85_000)
    }])
    .is_empty());
}

#[test]
fn nearby_landings_can_yield_multiple_candidates() {
    let (a, b) = (
        place("New York", *b"US", 40.71, -74.01, Src::Hostname),
        bilbao(Src::Dbip),
    );
    let candidates = infer(&leg(&a, &b));
    assert!(candidates.iter().any(|c| c.name == "MAREA"));
    assert!(candidates.iter().any(|c| c.name == "Grace Hopper"));
}

#[test]
fn geographic_proximity_and_country_must_both_agree() {
    let b = bilbao(Src::Hostname);
    let a = place("Los Angeles", *b"US", 34.05, -118.24, Src::Hostname);
    assert!(
        infer(&leg(&a, &b)).is_empty(),
        "a distant US city is insufficient"
    );
    let a = place("Virginia Beach", *b"CA", 36.85, -75.98, Src::Hostname);
    assert!(
        infer(&leg(&a, &b)).is_empty(),
        "a city with inconsistent country is insufficient"
    );
}

#[test]
fn invalid_ttls_and_invalid_rtt_sentinel_are_rejected() {
    let (a, b) = (virginia(Src::Hostname), bilbao(Src::Hostname));
    for (first, last) in [(0, 1), (5, 5), (6, 5), (255, 0)] {
        let mut hops = leg(&a, &b);
        hops[0].ttl = first;
        hops[1].ttl = last;
        assert!(infer(&hops).is_empty(), "TTL {first} -> {last}");
    }
    let mut hops = leg(&a, &b);
    hops[1].rtt = Some(u32::MAX);
    assert!(infer(&hops).is_empty());
}

#[test]
fn bundled_router_hostname_hints_feed_cable_inference() {
    use geo_city::{resolve_from, Candidates, Hints};
    let hints =
        Hints::parse(include_bytes!("../apps/anysonar/resources/hints.bin").to_vec()).unwrap();
    let rows = [
        Candidates {
            hostname: hints.from_hostname("xe-0-0-0.orf01.example.net", Some(*b"US")),
            dbip: None,
            rtt: Some(10_000),
        },
        Candidates {
            hostname: hints.from_hostname("xe-0-1-0.bio01.example.net", Some(*b"ES")),
            dbip: None,
            rtt: Some(85_000),
        },
    ];
    let resolved = resolve_from(None, &rows);
    assert_eq!(resolved[0].as_ref().unwrap().place.city, "Norfolk");
    assert_eq!(resolved[1].as_ref().unwrap().place.city, "Bilbao");
    let hops = [
        Hop {
            ttl: 5,
            located: resolved[0].as_ref(),
            rtt: rows[0].rtt,
        },
        Hop {
            ttl: 6,
            located: resolved[1].as_ref(),
            rtt: rows[1].rtt,
        },
    ];
    assert!(infer(&hops).iter().any(|c| c.name == "MAREA"));
}

#[test]
fn faster_branches_have_distinct_landing_labels_and_paths() {
    let a = place("Bandon", *b"US", 43.12, -124.42, Src::Hostname);
    let b = place("Tokyo", *b"JP", 35.68, 139.76, Src::Hostname);
    let mut hops = leg(&a, &b);
    hops[1].rtt = Some(120_000);
    let candidates = infer(&hops);
    let branches: Vec<_> = candidates.iter().filter(|c| c.name == "FASTER").collect();
    assert_eq!(branches.len(), 2);
    let chikura = branches
        .iter()
        .find(|c| c.landings == "Bandon ↔ Chikura")
        .unwrap();
    let shima = branches
        .iter()
        .find(|c| c.landings == "Bandon ↔ Shima")
        .unwrap();
    assert_ne!(chikura.path.last(), shima.path.last());
    assert!(chikura.path.iter().any(|&(lon, _)| lon.abs() == 180.0));
    assert!(shima.path.iter().any(|&(lon, _)| lon.abs() == 180.0));
}
