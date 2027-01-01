//! Fishing with a rod: the float flies and drifts, a fish takes the bait,
//! and then line and patience decide. Rules only, the host runs them.

#[path = "angling/fish.rs"]
pub mod fish;

use alloc::vec::Vec;

use crate::block;
use crate::life::Person;
use crate::math::*;
use crate::world::World;
use fish::{swim, wet, Kind, Shoal};

/// Blocks of line on the reel.
/// Persons from here on are rods that lie at the lake, not in a hand.
pub const RESTS: u32 = u32::MAX - 1;
pub const LINE: f32 = 24.0;
/// Seconds to strike after a bite.
const BITE: f32 = 1.3;
/// Blocks per second the reel takes in.
const REEL: f32 = 2.3;
/// A fish this near is out of the water.
const LANDING: f32 = 2.8;
/// Seconds a spider holds out at least.
const WRESTLES: f32 = 4.0;
/// How near midges have to be to help.
const HATCH: f32 = 6.0;
/// Height of still water in its block, as it is drawn.
const SURFACE: f32 = 1.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Flying,
    /// Lies on the ground, nothing bites there.
    Ashore,
    Waiting,
    Bite(f32),
    Fight,
    /// The hook sits in a spider.
    Beast,
}

/// Something on land that a hook can catch.
#[derive(Clone, Copy, Debug)]
pub struct Quarry {
    pub id: u32,
    pub pos: V3,
    pub half: f32,
    pub tall: f32,
    /// How much it has grown.
    pub stage: u8,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub person: u32,
    /// The float, or the mouth of the fish on the hook.
    pub float: V3,
    vel: V3,
    pub state: State,
    pub reels: bool,
    /// 1 tears the line.
    pub strain: f32,
    /// The fish that comes or hangs on it.
    pub fish: Option<u32>,
    /// The spider that hangs on it.
    beast: Option<u32>,
    since: f32,
    /// Seconds until the fish changes its mind, and whether it runs now.
    turn: f32,
    pub runs: bool,
    tired: f32,
    slack: f32,
}

impl State {
    /// For the way to a guest, who only has to see the difference.
    pub fn to_u8(self) -> u8 {
        match self {
            Self::Flying => 0,
            Self::Ashore => 1,
            Self::Waiting => 2,
            Self::Bite(_) => 3,
            Self::Fight => 4,
            Self::Beast => 5,
        }
    }
    pub fn from_u8(n: u8) -> Option<Self> {
        [Self::Flying, Self::Ashore, Self::Waiting, Self::Bite(1.0), Self::Fight, Self::Beast].get(n as usize).copied()
    }
}

impl Line {
    /// One as a guest sees it.
    pub fn shown(person: u32, float: V3, state: State, strain: f32) -> Self {
        Self { person, float, vel: [0.0; 3], state, reels: false, strain, fish: None, beast: None, since: 0.0, turn: 0.0, runs: false, tired: 0.0, slack: 0.0 }
    }
}

/// What an angler gets to know.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum News {
    Splash,
    Bites,
    Hooked,
    Snapped,
    Escaped,
    Caught(Kind, f32),
    /// A spider hangs on the hook, is a friend from now on, has lost silk,
    /// has torn the line, or got off.
    Grips,
    Tamed,
    Silk,
    Enraged,
    Off,
}

pub struct Angling {
    pub lines: Vec<Line>,
    pub shoal: Shoal,
    /// What walks about on land near the lines. The host fills it in.
    pub quarry: Vec<Quarry>,
    /// Where midges dance over the water, fish come there. The host fills
    /// it in.
    pub hatch: Vec<V3>,
    /// Where lines pull something, and who is through with it: the spider,
    /// the person, and whether it was drawn all the way.
    pub pulls: Vec<(u32, V3)>,
    pub beaten: Vec<(u32, u32, bool)>,
    random: Random,
}

/// The grip of a rod and its tip while nothing pulls.
pub fn rod(pos: V3, ahead: V3) -> [V3; 2] {
    let right = [-ahead[2], 0.0, ahead[0]];
    let grip = add(pos, add(add(scale(right, 0.34), scale(ahead, 0.42)), [0.0, 1.12, 0.0]));
    [grip, add(grip, add(scale(ahead, 1.5), [0.0, 1.05, 0.0]))]
}

/// Whether the head of somebody is under water, where nobody can fish.
pub fn dives(world: &World, pos: V3) -> bool {
    let [x, y, z] = cell(add(pos, [0.0, 1.5, 0.0]));
    world.get_block(x, y, z) == block::WATER
}

/// Top of the water over a place.
pub fn surface(world: &World, p: V3) -> Option<f32> {
    let [x, y, z] = cell(p);
    let water = |y| world.get_block(x, y, z) == block::WATER;
    let mut top = [y, y - 1].into_iter().find(|y| water(*y))?;
    while water(top + 1) {
        top += 1;
    }
    Some(top as f32 + SURFACE)
}

impl Angling {
    pub fn new(seed: u32) -> Self {
        Self { lines: Vec::new(), shoal: Shoal::new(seed), quarry: Vec::new(), hatch: Vec::new(), pulls: Vec::new(), beaten: Vec::new(), random: Random(seed ^ 0xA461) }
    }

    pub fn line(&self, person: u32) -> Option<&Line> {
        self.lines.iter().find(|l| l.person == person)
    }

    /// Throw the float. `look` is where the angler looks to.
    pub fn cast(&mut self, world: &World, person: u32, pos: V3, look: V3) -> bool {
        if self.line(person).is_some() || dives(world, pos) {
            return false;
        }
        let level = normalize([look[0], 0.0, look[2] + 0.0001]);
        let [_, tip] = rod(pos, level);
        let mut line = Line::shown(person, tip, State::Flying, 0.0);
        line.vel = add(scale(look, 11.5), [0.0, 4.2, 0.0]);
        self.lines.push(line);
        true
    }

    /// Lay a line out from the tip of a rod with a soft swing.
    pub fn toss(&mut self, world: &World, person: u32, from: V3, ahead: V3) {
        if self.line(person).is_none() && !dives(world, from) {
            let [_, tip] = rod(from, ahead);
            let mut line = Line::shown(person, tip, State::Flying, 0.0);
            line.vel = add(scale(ahead, 5.6), [0.0, 3.4, 0.0]);
            self.lines.push(line);
        }
    }

    /// Hold or let go the handle of the reel. It also strikes.
    pub fn reel(&mut self, person: u32, on: bool) -> Option<News> {
        let line = self.lines.iter_mut().find(|l| l.person == person)?;
        let pressed = on && !line.reels;
        line.reels = on;
        let State::Bite(_) = line.state else { return None };
        if !pressed {
            return None;
        }
        let fish = self.shoal.get(line.fish?)?;
        fish.hooked = true;
        (line.state, line.strain, line.tired, line.slack) = (State::Fight, 0.3, 0.0, 0.0);
        (line.runs, line.turn) = (true, 1.2);
        Some(News::Hooked)
    }

    /// Fish and lines of everybody. What happened comes with the place.
    pub fn step(&mut self, world: &World, people: &[Person], dt: f32) -> Vec<(u32, News, V3)> {
        let mut news = Vec::new();
        // While the float dips the fish still belongs to the line, even
        // though the angler has not struck yet.
        let baits: Vec<(V3, u32)> = self.lines.iter().filter(|l| matches!(l.state, State::Waiting | State::Bite(_)))
            .filter_map(|l| Some((hook(world, l.float), l.fish?))).collect();
        let places: Vec<V3> = people.iter().map(|p| p.pos).collect();
        self.shoal.step(world, &places, &baits, dt);
        let mut lines = core::mem::take(&mut self.lines);
        lines.retain_mut(|l| {
            let angler = people.iter().find(|p| p.id == l.person && p.hand == block::ROD && !dives(world, p.pos));
            let stays = angler.is_some_and(|p| self.move_line(world, l, p, &mut news, dt));
            if !stays {
                if let Some(f) = l.fish.and_then(|id| self.shoal.get(id)) {
                    (f.hooked, f.wary) = (false, 20.0);
                }
            }
            stays
        });
        self.lines = lines;
        news
    }

    fn move_line(&mut self, world: &World, l: &mut Line, p: &Person, news: &mut Vec<(u32, News, V3)>, dt: f32) -> bool {
        let [_, tip] = rod(p.pos, p.ahead);
        l.since += dt;
        let away = sub(l.float, p.pos);
        let far = sqrt(away[0] * away[0] + away[2] * away[2]);
        if length(away) > LINE + 6.0 {
            return false;
        }
        if let Some(q) = matches!(l.state, State::Flying | State::Ashore).then(|| self.caught(l)).flatten() {
            (l.state, l.beast, l.since, l.strain, l.tired, l.slack) = (State::Beast, Some(q.id), 0.0, 0.3, 0.0, 0.0);
            (l.runs, l.turn, l.reels) = (true, 1.2, false);
            news.push((l.person, News::Grips, l.float));
        }
        match l.state {
            State::Beast => return self.wrestle(l, p, news, dt),
            State::Flying => {
                l.vel = add(scale(l.vel, 1.0 - 0.25 * dt), [0.0, -13.0 * dt, 0.0]);
                if length(sub(l.float, tip)) > LINE - 4.0 {
                    // The reel stops it.
                    (l.vel[0], l.vel[2]) = (l.vel[0] * 0.8, l.vel[2] * 0.8);
                }
                let to = add(l.float, scale(l.vel, dt));
                let [x, y, z] = cell(to);
                if world.get_block(x, y, z) == block::WATER && world.frozen(to[0], to[2]) > 0.0 {
                    // It slides on the ice.
                    l.float = [to[0], world.level(), to[2]];
                    (l.state, l.since) = (State::Ashore, 0.0);
                } else if world.get_block(x, y, z) == block::WATER {
                    l.float = [to[0], surface(world, to).unwrap_or(to[1]), to[2]];
                    (l.state, l.since) = (State::Waiting, 0.0);
                    news.push((l.person, News::Splash, l.float));
                } else if world.is_solid(x, y, z) {
                    let below = world.is_solid(x, floor(l.float[1] - 0.3), z);
                    if below || l.vel[1] < -0.1 && !world.is_solid(x, y + 1, z) {
                        (l.state, l.since) = (State::Ashore, 0.0);
                    } else {
                        (l.vel[0], l.vel[2]) = (0.0, 0.0);
                    }
                } else {
                    l.float = to;
                }
            }
            State::Ashore => return !(l.reels || l.since > 2.5),
            State::Waiting => {
                let Some(top) = surface(world, l.float) else { return false };
                let wave = sin_cos(l.since * 2.1 + l.float[0]).0 * 0.025;
                l.float[1] += (top + wave - l.float[1]) * (dt * 6.0).min(1.0);
                if l.reels {
                    let step = scale([-away[0], 0.0, -away[2]], REEL * dt / far.max(0.1));
                    let to = add(l.float, step);
                    let [x, y, z] = cell(to);
                    if far < LANDING || world.is_solid(x, y, z) || world.frozen(to[0], to[2]) > 0.0 {
                        return false;
                    }
                    l.float = to;
                }
                let bait = hook(world, l.float);
                let near = l.fish.and_then(|id| self.shoal.get(id)).map(|f| (length(sub(f.pos, bait)), f.wary <= 0.0 && f.allowed(world, bait)));
                match near {
                    Some((gap, true)) if gap < 0.45 && l.since > 1.0 => {
                        (l.state, l.reels) = (State::Bite(BITE), false);
                        news.push((l.person, News::Bites, l.float));
                    }
                    Some((gap, true)) if gap < 12.0 => {}
                    // Nobody would strike.
                    _ if l.person >= RESTS => l.fish = None,
                    _ => {
                        l.fish = None;
                        // It takes a while until one looks this way.
                        let hatch = self.hatch.iter().any(|h| length(sub(*h, l.float)) < HATCH);
                        if l.since > 2.0 && self.random.unit() < dt * if hatch { 1.1 } else { 0.35 } {
                            l.fish = self.shoal.curious(world, bait);
                        }
                    }
                }
            }
            State::Bite(left) => {
                let Some(top) = surface(world, l.float) else { return false };
                // The float is pulled below, twice.
                l.float[1] = top - 0.12 - sin_cos(l.since * 17.0).0.abs() * 0.16;
                l.state = State::Bite(left - dt);
                if let Some(f) = l.fish.and_then(|id| self.shoal.get(id)) {
                    f.wary = 9.0;
                }
                if left <= dt {
                    (l.state, l.fish, l.since) = (State::Waiting, None, 0.0);
                    news.push((l.person, News::Escaped, l.float));
                }
            }
            State::Fight => return self.fight(world, l, p, far, news, dt),
        }
        true
    }

    /// The spider the float touches. On the ground it lies in its way.
    fn caught(&self, l: &Line) -> Option<Quarry> {
        let wide = if l.state == State::Ashore { 1.0 } else { 0.55 };
        let busy = |id| self.lines.iter().any(|o| o.beast == Some(id));
        self.quarry.iter().copied().find(|q| {
            let gap = sub(l.float, q.pos);
            let near = sqrt(gap[0] * gap[0] + gap[2] * gap[2]) < q.half + wide;
            near && (-0.5..q.tall + 0.5).contains(&gap[1]) && !busy(q.id)
        })
    }

    /// The same as with a fish, but on land and with eight legs.
    fn wrestle(&mut self, l: &mut Line, p: &Person, news: &mut Vec<(u32, News, V3)>, dt: f32) -> bool {
        let Some(q) = self.quarry.iter().copied().find(|q| Some(q.id) == l.beast) else { return false };
        let goal = wear(&mut self.random, l, 0.8 + q.stage as f32 * 0.25, dt);
        let away = sub(q.pos, p.pos);
        let far = sqrt(away[0] * away[0] + away[2] * away[2]);
        let level = normalize([away[0], 0.0, away[2] + 0.0001]);
        let side = if l.runs { sin_cos(l.since * 2.3).0 * 1.5 * (1.0 - l.tired) } else { 0.0 };
        self.pulls.push((q.id, add(scale(level, goal), [-level[2] * side, 0.0, level[0] * side])));
        l.float = add(q.pos, [0.0, q.tall * 0.8, 0.0]);
        let end = if l.strain >= 1.0 || far > LINE {
            News::Enraged
        } else if l.slack > 5.0 {
            News::Off
        } else if far < LANDING && l.since > WRESTLES {
            if q.stage > 0 { News::Silk } else { News::Tamed }
        } else {
            return true;
        };
        if end != News::Off {
            self.beaten.push((q.id, l.person, end != News::Enraged));
        }
        news.push((l.person, end, q.pos));
        false
    }

    fn fight(&mut self, world: &World, l: &mut Line, p: &Person, far: f32, news: &mut Vec<(u32, News, V3)>, dt: f32) -> bool {
        let Some(f) = l.fish.and_then(|id| self.shoal.get(id)) else { return false };
        let strong = (0.55 + f.weight * 0.16).min(1.7);
        let level = normalize([f.pos[0] - p.pos[0], 0.0, f.pos[2] - p.pos[2] + 0.0001]);
        let goal = wear(&mut self.random, l, strong, dt);
        // It breaks out to the sides and up while it runs.
        let side = if l.runs { sin_cos(l.since * 2.3).0 * 1.5 * (1.0 - l.tired) } else { 0.0 };
        let top = surface(world, f.pos).unwrap_or(f.pos[1]);
        let rise = (top - 0.5 - f.pos[1]).clamp(-0.6, 0.6);
        let want = add(scale(level, goal), [-level[2] * side, rise, level[0] * side]);
        f.vel = add(f.vel, scale(sub(want, f.vel), (dt * 6.0).min(1.0)));
        // A protected water boundary is not a bank where a fish can be
        // landed. Release the line instead of pulling against it forever.
        if !f.allowed(world, add(f.pos, scale(f.vel, dt))) {
            news.push((l.person, News::Escaped, f.pos));
            return false;
        }
        let free = swim(world, f, dt);
        // Dragged along, the mouth points to the line.
        l.float = add(f.pos, scale(f.ahead, f.long() * 0.5));
        let done = far < LANDING || !free && l.reels && !l.runs && far < 9.0 && !wet(world, sub(f.pos, scale(level, 0.6)));
        let end = if l.strain >= 1.0 || far > LINE {
            Some(News::Snapped)
        } else if l.slack > 5.0 {
            Some(News::Escaped)
        } else if done {
            Some(News::Caught(f.kind, f.weight))
        } else {
            None
        };
        let Some(end) = end else { return true };
        news.push((l.person, end, f.pos));
        if matches!(end, News::Caught(..)) {
            let id = f.id;
            self.shoal.fish.retain(|f| f.id != id);
        }
        false
    }
}

/// One moment of the struggle: whether it runs, and what that does to the
/// line. Hands back how fast it gets away from the angler.
fn wear(random: &mut Random, l: &mut Line, strong: f32, dt: f32) -> f32 {
    l.turn -= dt;
    if l.turn <= 0.0 {
        l.runs = !l.runs;
        let n = random.unit();
        l.turn = if l.runs { (0.7 + n * 1.5) * (1.1 - l.tired) } else { 0.9 + n * 1.3 + l.tired };
    }
    let (goal, pull, work) = match (l.runs, l.reels) {
        (true, true) => (0.5, 0.52 * strong * (1.0 - l.tired * 0.5), 0.10),
        (true, false) => (2.7 * (1.0 - l.tired * 0.6), -0.22, 0.07),
        (false, true) => (-REEL * (1.15 - strong * 0.25), 0.05, 0.05),
        (false, false) => (0.25, -0.6, -0.03),
    };
    l.strain = (l.strain + pull * dt).max(if l.reels { 0.15 } else { 0.04 });
    l.tired = (l.tired + work / strong * dt).clamp(0.0, 0.95);
    l.slack = if l.reels || l.runs { 0.0 } else { l.slack + dt };
    goal
}

/// The bait hangs below the float, but not on the ground.
fn hook(world: &World, float: V3) -> V3 {
    let deep = |d: f32| wet(world, sub(float, [0.0, d + 0.25, 0.0]));
    let d = [1.3, 1.0, 0.75].into_iter().find(|d| deep(*d)).unwrap_or(0.5);
    sub(float, [0.0, d, 0.0])
}
