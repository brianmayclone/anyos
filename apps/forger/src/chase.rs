//! The camera behind the own vehicle or a swimmer. It looks a little ahead of
//! the ride and gives way before a wall comes, so it stays calm in tunnels.

use crate::math::{add, atan2, scale, sin_cos, sub, V3};

/// Room the camera needs to every side.
const ROOM: f32 = 0.22;
/// How far above the head the view turns.
const LIFT: f32 = 0.9;
/// Seconds of the ride that count, the present first.
const SOON: [f32; 8] = [0.0, 0.12, 0.25, 0.4, 0.6, 0.8, 1.0, 1.2];
/// Seconds without anything in the way before it goes back again.
const CALM: f32 = 0.8;
/// A view from nearer than this shows little but walls.
const NARROW: f32 = 3.0;
/// Nearer than this it is within the vehicle, from here on outside again.
const CRAMPED: f32 = 1.6;
const FREE: f32 = 2.8;
/// Seconds without the mouse before the view may turn by itself.
const QUIET: f32 = 1.2;

/// A length that starts and stops softly.
#[derive(Default)]
struct Ease {
    is: f32,
    pace: f32,
}

impl Ease {
    /// A spring without any swinging, exact for every length of a picture.
    fn go(&mut self, goal: f32, seconds: f32, dt: f32) {
        let k = 2.0 / seconds;
        let x = k * dt;
        let fade = 1.0 / (1.0 + x + 0.48 * x * x + 0.235 * x * x * x);
        let off = self.is - goal;
        let push = (self.pace + k * off) * dt;
        self.pace = (self.pace - k * push) * fade;
        self.is = goal + (off + push) * fade;
    }

    /// Hold it below a wall that is there now.
    fn hold(&mut self, most: f32) {
        if self.is > most {
            (self.is, self.pace) = (most, self.pace.min(0.0));
        }
    }
}

#[derive(Default)]
pub struct Chase {
    /// Eye and time of the last picture.
    last: Option<(V3, u32)>,
    speed: V3,
    lift: Ease,
    reach: Ease,
    /// Seconds since something was in the way.
    calm: f32,
    /// Where the player looks, seen from the vehicle, and for how long.
    gaze: Option<[f32; 2]>,
    quiet: f32,
    turns: bool,
    inside: bool,
}

/// The short way round.
fn around(angle: f32) -> f32 {
    use core::f32::consts::{PI, TAU};
    angle - if angle > PI { TAU } else if angle < -PI { -TAU } else { 0.0 }
}

fn floor(v: f32) -> i32 {
    let whole = v as i32;
    whole - (v < whole as f32) as i32
}

/// Whether the camera fits here.
fn fits(solid: &impl Fn(i32, i32, i32) -> bool, p: V3) -> bool {
    (0..8).all(|k| {
        let at = |i: usize| floor(p[i] + if k >> i & 1 == 0 { -ROOM } else { ROOM });
        !solid(at(0), at(1), at(2))
    })
}

/// The way from a place that is free, without steps in the result.
fn way(solid: &impl Fn(i32, i32, i32) -> bool, from: V3, to: V3, most: f32) -> f32 {
    const STEP: f32 = 0.2;
    let free = |far: f32| fits(solid, add(from, scale(to, far)));
    let (mut good, mut bad) = (0.0, STEP.min(most));
    while free(bad) {
        good = bad;
        if good >= most {
            return most;
        }
        bad = (bad + STEP).min(most);
    }
    for _ in 0..6 {
        let middle = (good + bad) * 0.5;
        if free(middle) {
            good = middle;
        } else {
            bad = middle;
        }
    }
    good
}

impl Chase {
    /// Whether there is so little room that a view from the seat is better.
    /// It takes clearly more room to go out again.
    pub fn cramped(&mut self) -> bool {
        self.inside = self.reach.is < if self.inside { FREE } else { CRAMPED };
        self.inside
    }

    pub fn forget(&mut self) {
        self.last = None;
        (self.gaze, self.quiet, self.turns) = (None, 0.0, false);
    }

    /// Where the player looks next. In a tunnel a view from the side shows only
    /// rock, so it turns behind the ride, unless the mouse has moved.
    /// `course` is where the vehicle heads, the view turns with that anyway.
    pub fn turn(&mut self, solid: impl Fn(i32, i32, i32) -> bool, eye: V3, [yaw, pitch]: [f32; 2], course: f32, now: u32) -> f32 {
        let dt = self.last.map_or(0.0, |(_, t)| (now.wrapping_sub(t) as f32 * 0.001).min(0.1));
        let own = around(around(yaw - course));
        let same = self.gaze.is_some_and(|g| around(own - g[0]).abs() < 0.002 && (pitch - g[1]).abs() < 0.002);
        self.quiet = if same { self.quiet + dt } else { 0.0 };
        self.turns &= same;
        let [vx, _, vz] = self.speed;
        let mut next = yaw;
        if vx * vx + vz * vz > 2.0 {
            let goal = atan2(vx, -vz);
            let off = around(around(goal - around(around(yaw))));
            if self.quiet > QUIET && self.reach.is < NARROW && off.abs() > 0.25 {
                let ((up, level), (side, ahead)) = (sin_cos(-pitch), sin_cos(goal));
                let there = way(&solid, add(eye, [0.0, self.lift.is, 0.0]), scale([side * level, up, -ahead * level], -1.0), NARROW * 2.0);
                self.turns |= there > self.reach.is + 1.0;
            }
            if self.turns {
                next += (off * (dt * 2.5).min(1.0)).clamp(-1.4 * dt, 1.4 * dt);
                self.turns = off.abs() > 0.03;
            }
        }
        self.gaze = Some([around(around(next - course)), pitch]);
        next
    }

    /// Where the camera is now. `back` leads away from what it looks at. It
    /// stays below `roof`, the surface of the water for somebody who dives.
    pub fn follow(&mut self, solid: impl Fn(i32, i32, i32) -> bool, eye: V3, back: V3, most: f32, roof: f32, now: u32) -> V3 {
        let up = [0.0, 1.0, 0.0];
        let known = self.last.map(|(at, t)| (sub(eye, at), now.wrapping_sub(t) as f32 * 0.001));
        self.last = Some((eye, now));
        // Not a ride but another place, or the first picture.
        let fresh = !matches!(known, Some((by, dt)) if dt < 0.5 && by.iter().all(|v| v.abs() < 4.0));
        let (by, dt) = known.filter(|_| !fresh).unwrap_or(([0.0; 3], 0.0));
        if fresh {
            self.speed = [0.0; 3];
        } else if dt > 0.0 {
            let part = (dt * 8.0).min(1.0);
            self.speed = add(self.speed, scale(sub(scale(by, 1.0 / dt), self.speed), part));
        }

        let rise = |from: V3| way(&solid, from, up, LIFT).min((roof - from[1]).max(0.0));
        let away = |from: V3| {
            let far = way(&solid, from, back, most);
            if back[1] > 0.001 { far.min(((roof - from[1]) / back[1]).max(0.0)) } else { far }
        };
        // The narrowest place of the next moments counts, for both ways.
        let (mut lift, mut reach) = (LIFT, most);
        let mut present = LIFT;
        for (i, t) in SOON.into_iter().enumerate() {
            let at = add(eye, scale(self.speed, t));
            if i > 0 && !fits(&solid, at) {
                continue;
            }
            let high = rise(at);
            let far = away(add(at, scale(up, high.min(self.lift.is.max(0.1)))));
            if i == 0 {
                present = high;
            }
            (lift, reach) = (lift.min(high), reach.min(far));
        }
        if fresh {
            self.lift = Ease { is: lift, pace: 0.0 };
            self.reach = Ease { is: away(add(eye, scale(up, lift))), pace: 0.0 };
            self.calm = 0.0;
        } else {
            let tight = lift < self.lift.is - 0.02 || reach < self.reach.is + 0.05 && reach < most;
            self.calm = if tight { 0.0 } else { self.calm + dt };
            for (ease, goal) in [(&mut self.lift, lift), (&mut self.reach, reach)] {
                if goal < ease.is {
                    ease.go(goal, 0.35, dt);
                } else {
                    // Wait where it is until the way back stays free.
                    ease.go(if self.calm > CALM { goal } else { ease.is }, 1.2, dt);
                }
            }
        }
        // Never into the rock, whatever the plan was.
        self.lift.hold(present);
        let from = add(eye, scale(up, self.lift.is));
        self.reach.hold(away(from));
        add(from, scale(back, self.reach.is))
    }
}
