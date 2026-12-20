//! Possible submarine links between consecutive, geographically located hops.
//!
//! This is a local heuristic inspired by Livadariu et al., *Tracking submarine
//! cables in the wild*, Computer Networks 242 (2024), doi:10.1016/j.comnet.2024.110234.
//! A single traceroute cannot reproduce that study's multi-vantage-point,
//! historical, AS ownership and directionality checks. Several matching links
//! can coexist and asymmetric return paths can distort the RTT difference.

use crate::geo_city::{distance_km, Located, Place, Src};
use alloc::vec::Vec;

/// Radius for a router city to be considered near a landing. Cable terminal
/// equipment and the responding router may be separated by terrestrial fibre.
const LANDING_RADIUS_KM: f32 = 500.0;

struct Cable {
    name: &'static str,
    landings: &'static str,
    countries: [[u8; 2]; 2],
    /// Schematic corridor, longitude then latitude. The first and last points
    /// approximate the publicly announced landing cities. Intermediate points
    /// are illustrative offshore waypoints, not surveyed cable positions.
    path: &'static [(f32, f32)],
}

// Small, deliberately selective catalogue. Landing locations are public facts
// from deployment announcements. Coordinates are rounded and waypoints are
// independently drawn; see resources/sea-cables-sources.md for provenance.
const CABLES: &[Cable] = &[
    Cable {
        name: "MAREA",
        landings: "Virginia Beach ↔ Bilbao",
        countries: [*b"US", *b"ES"],
        path: &[
            (-75.98, 36.85),
            (-65.0, 37.0),
            (-43.0, 39.0),
            (-20.0, 43.0),
            (-3.0, 43.39),
        ],
    },
    Cable {
        name: "Dunant",
        landings: "Virginia Beach ↔ Saint-Hilaire-de-Riez",
        countries: [*b"US", *b"FR"],
        path: &[
            (-75.98, 36.85),
            (-65.0, 39.0),
            (-40.0, 45.0),
            (-15.0, 47.0),
            (-1.96, 46.72),
        ],
    },
    Cable {
        name: "Grace Hopper",
        landings: "New York ↔ Bude",
        countries: [*b"US", *b"GB"],
        path: &[
            (-73.95, 40.57),
            (-65.0, 42.0),
            (-40.0, 49.0),
            (-15.0, 51.0),
            (-4.55, 50.83),
        ],
    },
    Cable {
        name: "Grace Hopper",
        landings: "New York ↔ Bilbao",
        countries: [*b"US", *b"ES"],
        path: &[
            (-73.95, 40.57),
            (-65.0, 42.0),
            (-40.0, 49.0),
            (-15.0, 46.0),
            (-3.0, 43.39),
        ],
    },
    Cable {
        name: "Amitié",
        landings: "Lynn ↔ Bude",
        countries: [*b"US", *b"GB"],
        path: &[
            (-70.95, 42.46),
            (-60.0, 44.0),
            (-37.0, 52.0),
            (-15.0, 52.0),
            (-4.55, 50.83),
        ],
    },
    Cable {
        name: "Amitié",
        landings: "Lynn ↔ Le Porge",
        countries: [*b"US", *b"FR"],
        path: &[
            (-70.95, 42.46),
            (-60.0, 44.0),
            (-37.0, 52.0),
            (-15.0, 48.0),
            (-1.22, 44.89),
        ],
    },
    Cable {
        name: "SACS",
        landings: "Fortaleza ↔ Sangano",
        countries: [*b"BR", *b"AO"],
        path: &[(-38.45, -3.73), (-24.0, -6.0), (-5.0, -9.0), (13.1, -9.2)],
    },
    Cable {
        name: "Curie",
        landings: "Los Angeles ↔ Valparaíso",
        countries: [*b"US", *b"CL"],
        path: &[
            (-118.5, 33.9),
            (-111.0, 23.0),
            (-94.0, 6.0),
            (-85.0, -15.0),
            (-71.63, -33.03),
        ],
    },
    Cable {
        name: "FASTER",
        landings: "Bandon ↔ Chikura",
        countries: [*b"US", *b"JP"],
        path: &[
            (-124.42, 43.12),
            (-150.0, 46.0),
            (180.0, 45.0),
            (155.0, 40.0),
            (139.96, 34.95),
        ],
    },
    Cable {
        name: "FASTER",
        landings: "Bandon ↔ Shima",
        countries: [*b"US", *b"JP"],
        path: &[
            (-124.42, 43.12),
            (-150.0, 46.0),
            (180.0, 45.0),
            (155.0, 40.0),
            (136.84, 34.25),
        ],
    },
    Cable {
        name: "Equiano",
        landings: "Sesimbra ↔ Melkbosstrand",
        countries: [*b"PT", *b"ZA"],
        path: &[
            (-9.10, 38.44),
            (-17.0, 29.0),
            (-21.0, 12.0),
            (-10.0, -3.0),
            (6.0, -20.0),
            (18.4, -33.72),
        ],
    },
    Cable {
        name: "INDIGO West",
        landings: "Perth ↔ Singapore",
        countries: [*b"AU", *b"SG"],
        path: &[
            (115.73, -31.95),
            (108.0, -24.0),
            (104.0, -10.0),
            (105.5, -5.0),
            (104.0, 1.3),
        ],
    },
];

/// The actual traceroute hop, before the map collapses stops by country/city.
pub struct Hop<'a> {
    pub ttl: u8,
    pub located: Option<&'a Located>,
    /// Minimum measured RTT in microseconds; None when no answer arrived.
    pub rtt: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    pub from_ttl: u8,
    pub to_ttl: u8,
    pub name: &'static str,
    /// Landing pair in catalogue order, with a bidirectional separator.
    pub landings: &'static str,
    pub path: &'static [(f32, f32)],
    /// The observed link runs from the last point towards the first point.
    pub reversed: bool,
}

fn near(place: &Place, country: [u8; 2], point: (f32, f32)) -> bool {
    place.cc == country
        && distance_km((place.lat, place.lon), (point.1, point.0)) <= LANDING_RADIUS_KM
}

/// Find every plausible catalogue link. Country-only locations, missing hops,
/// and non-increasing RTTs never produce candidates. A hostname-derived city
/// on at least one side is required, and both cities must be near compatible
/// landings. The RTT increase must be consistent with the propagation time in
/// fibre over the great-circle distance between the landings (9 µs/km allows
/// 10% tolerance for coarse endpoint coordinates and sample timing).
pub fn infer(hops: &[Hop<'_>]) -> Vec<Candidate> {
    let mut matches = Vec::new();
    for pair in hops.windows(2) {
        let (from, to) = (&pair[0], &pair[1]);
        if from.ttl == 0 || from.ttl.checked_add(1) != Some(to.ttl) {
            continue;
        }
        let (Some(a), Some(b), Some(rtt_a), Some(rtt_b)) =
            (from.located, to.located, from.rtt, to.rtt)
        else {
            continue;
        };
        if (a.src != Src::Hostname && b.src != Src::Hostname)
            || rtt_b <= rtt_a
            || rtt_a == u32::MAX
            || rtt_b == u32::MAX
        {
            continue;
        }
        for cable in CABLES {
            let first = cable.path[0];
            let last = cable.path[cable.path.len() - 1];
            let [ca, cb] = cable.countries;
            let reversed = if near(&a.place, ca, first) && near(&b.place, cb, last) {
                false
            } else if near(&a.place, cb, last) && near(&b.place, ca, first) {
                true
            } else {
                continue;
            };
            let min_rtt = distance_km((first.1, first.0), (last.1, last.0)) * 9.0;
            if ((rtt_b - rtt_a) as f32) < min_rtt {
                continue;
            }
            matches.push(Candidate {
                from_ttl: from.ttl,
                to_ttl: to.ttl,
                name: cable.name,
                landings: cable.landings,
                path: cable.path,
                reversed,
            });
        }
    }
    matches
}
