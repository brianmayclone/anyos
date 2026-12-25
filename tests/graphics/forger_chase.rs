//! The camera behind a vehicle: calm in tunnels and never inside of rock.
#![allow(dead_code)]
#[path = "../../apps/forger/src/chase.rs"]
mod chase;
#[path = "../../apps/forger/src/math.rs"]
mod math;

use chase::Chase;
use math::V3;

/// A tunnel three wide and five high that climbs a block every eight, with a
/// lower beam now and then. Open land before x = 0 and behind x = 120.
fn rock(x: i32, y: i32, z: i32) -> bool {
    let floor = x.clamp(0, 120).div_euclid(8);
    let high = if x.rem_euclid(13) == 5 { 4 } else { 5 };
    y < floor || (0..120).contains(&x) && (!(-1..=1).contains(&z) || y >= floor + high)
}

/// Eye of a driver in the train, on the slope between the steps.
fn eye(x: f32) -> V3 {
    [x, x.clamp(0.0, 120.0) / 8.0 + 1.9, 0.5]
}

/// Largest and mean change of the distance from picture to picture, in blocks
/// for each second.
fn ride(rate: u32, yaw: f32, camera: &mut dyn FnMut(V3, V3, u32) -> V3) -> (f32, f32) {
    let back = [-0.96 * yaw.cos(), 0.28, 0.96 * yaw.sin()];
    let (mut most, mut sum, mut last, mut n) = (0.0f32, 0.0, None, 0);
    for i in 0..rate * 20 {
        let t = i as f32 / rate as f32;
        let e = eye(-20.0 + t * 8.0);
        let at = camera(e, back, (t * 1000.0) as u32);
        assert!(!rock(at[0].floor() as i32, at[1].floor() as i32, at[2].floor() as i32), "inside of rock at {at:?}");
        let off = math::sub(at, e);
        if let Some(before) = last.replace(off) {
            let step = math::length(math::sub(off, before));
            most = most.max(step);
            sum += step;
            n += 1;
        }
    }
    (most, sum / n as f32 * rate as f32)
}

/// What the game did before.
fn stepped(e: V3, back: V3, _: u32) -> V3 {
    let from = [e[0], e[1] + 0.9, e[2]];
    let free = (1..=32).map(|i| math::add(from, math::scale(back, i as f32 * 0.25))).take_while(|p| {
        let [x, y, z] = p.map(|v| v.floor() as i32);
        !rock(x, y, z) && !rock(x, (p[1] - 0.3).floor() as i32, z)
    });
    free.last().unwrap_or(from)
}

#[test]
fn a_ride_through_a_climbing_tunnel_stays_calm() {
    for yaw in [0.0, 0.2, 0.75, 1.4] {
        for rate in [30, 60, 144] {
            let mut chase = Chase::default();
            let (most, mean) = ride(rate, yaw, &mut |e, b, t| chase.follow(rock, e, b, 8.0, f32::MAX, t));
            let (jump, wobble) = ride(rate, yaw, &mut |e, b, t| if rock(e[0].floor() as i32, (e[1] + 0.9).floor() as i32, 0) { [e[0], e[1], e[2]] } else { stepped(e, b, t) });
            println!("yaw {yaw} at {rate}: largest step {most:.2} (was {jump:.2}), mean {mean:.2} each second (was {wobble:.2})");
            assert!(most < 0.55 && mean < 1.3 && jump > 3.0, "yaw {yaw} at {rate}");
        }
    }
}

#[test]
fn it_goes_back_in_the_open_and_starts_there() {
    let mut chase = Chase::default();
    let open = |_: i32, y: i32, _: i32| y < 0;
    let back = [-1.0, 0.0, 0.0];
    assert!((chase.follow(open, [0.5, 2.0, 0.5], back, 8.0, f32::MAX, 5)[0] + 7.5).abs() < 0.01);
    // A wall close behind, then none any more.
    let wall = |x: i32, y: i32, _: i32| y < 0 || x < -3;
    let mut at = [0.0; 3];
    for i in 0..120 {
        at = chase.follow(wall, [0.5, 2.0, 0.5], back, 8.0, f32::MAX, 5 + i * 16);
        assert!(at[0] > -3.0 || i == 0);
    }
    for i in 0..400 {
        at = chase.follow(open, [0.5, 2.0, 0.5], back, 8.0, f32::MAX, 1941 + i * 16);
    }
    assert!((at[0] + 7.5).abs() < 0.1, "{at:?}");
}

#[test]
fn a_diver_is_never_seen_from_above_the_water() {
    let mut chase = Chase::default();
    let ground = |_: i32, y: i32, _: i32| y < 0;
    let (roof, mut last) = (9.6, None);
    // Up to just below the surface and down again, with the view from above.
    for i in 0..1200u32 {
        let up = 2.0 + 7.5 * (i as f32 * 0.00524).sin().max(0.0);
        let eye = [0.0, up, 0.0];
        let at = chase.follow(ground, eye, math::normalize([-1.0, 0.7, 0.0]), 3.25, roof, i * 16);
        assert!(at[1] <= roof + 0.001, "{at:?}");
        let off = math::sub(at, eye);
        if let Some(before) = last.replace(off) {
            assert!(math::length(math::sub(off, before)) < 0.15, "a hop at {i}");
        }
    }
}
