//! The map of the guided start: rustc --test --edition=2021 tests/zone_map.rs
//! ZONE_MAP_PICTURE=file.pgm keeps a picture.
extern crate alloc;
#[allow(dead_code)]
#[path = "../system/compositor/settings/src/zone_map.rs"]
mod zone_map;
use zone_map::World;

const MAP: &[u8] = include_bytes!("../system/compositor/settings/src/introduction/zones.map");
const ZONES: &str = include_str!("../sysroot/System/timezones.tsv");

fn world() -> World {
    World::parse(MAP).unwrap()
}
/// Miller projection as in tools/zone_map.py
fn at(world: &World, lat: f64, lon: f64) -> &str {
    let y = |lat: f64| 1.25 * (std::f64::consts::FRAC_PI_4 + 0.4 * lat.to_radians()).tan().ln();
    let scale = world.width as f64 / std::f64::consts::TAU;
    let x = (lon + 180.0) / 360.0 * world.width as f64;
    &world.cities[world.city_at(x as u32, ((y(79.0) - y(lat)) * scale) as u32).unwrap()].id
}

#[test]
fn every_city_is_in_the_list() {
    for city in &world().cities {
        assert!(ZONES.lines().any(|l| l.split('\t').next() == Some(&city.id)), "{}", city.id);
    }
}

#[test]
fn places() {
    let w = world();
    for (lat, lon, city) in [
        (48.1, 11.6, "Europe/Berlin"),
        (47.0, 8.3, "Europe/Zurich"),
        (45.0, 3.0, "Europe/Paris"),
        (40.0, -75.5, "America/New_York"),
        (37.5, -120.5, "America/Los_Angeles"),
        (-25.0, 122.0, "Australia/Perth"),
        (20.0, 78.0, "Asia/Kolkata"),
        (55.0, 83.0, "Asia/Novosibirsk"),
        (4.0, -53.0, "America/Cayenne"),
        (78.2, 16.0, "Arctic/Longyearbyen"),
        // At sea
        (36.0, -26.0, "Atlantic/Azores"),
        (-21.1, 55.5, "Indian/Reunion"),
    ] {
        assert_eq!(at(&w, lat, lon), city);
    }
    // Beyond the edges
    assert!(w.city_at(u32::MAX, u32::MAX).is_some());
}

#[test]
fn light() {
    let w = world();
    let offsets: Vec<i32> = w.cities.iter().map(|c| if c.id == "Europe/Berlin" { 3600 } else { 0 }).collect();
    for (width, height) in [(560, 259), (1120, 518), (700, 324)] {
        let light = w.light(width, height, &offsets, 3600);
        assert_eq!(light.len(), (width * height) as usize);
        let berlin = w.cities.iter().find(|c| c.id == "Europe/Berlin").unwrap();
        let n = |x: u32, y: u32| (y * height / w.height * width + x * width / w.width) as usize;
        assert_eq!(light[n(berlin.x, berlin.y)], 255);
        let kyiv = w.cities.iter().find(|c| c.id == "Europe/Kyiv").unwrap();
        assert_eq!(light[n(kyiv.x, kyiv.y)], 84);
        // Water in the zone of the same hour, and far from it
        let south = (height - 2) * width;
        assert_eq!(light[(south + width / 2 + width / 24) as usize], 26);
        assert_eq!(light[(south + width / 2 - width / 24) as usize], 0);
    }
    if let Ok(file) = std::env::var("ZONE_MAP_PICTURE") {
        let mut out = b"P5 1120 518 255\n".to_vec();
        out.extend(w.light(1120, 518, &offsets, 3600));
        std::fs::write(file, out).unwrap();
    }
}

#[test]
fn damaged_maps_are_refused() {
    assert!(World::parse(b"").is_none());
    assert!(World::parse(&MAP[..MAP.len() - 3]).is_none());
    assert!(World::parse(&MAP[..2000]).is_none());
    let mut wrong = MAP.to_vec();
    let end = wrong.len();
    wrong[end - 3..end - 1].copy_from_slice(&[0xFF, 0xFF]);
    assert!(World::parse(&wrong).is_none());
}
