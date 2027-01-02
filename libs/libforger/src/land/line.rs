//! Railway lines between villages far apart. A line runs from west to east
//! through its band of the map, with a stop every three kilometres. It keeps
//! gentle slopes: through cuttings and tunnels, over banks and viaducts.

#[path = "arch.rs"]
pub mod arch;
#[path = "bore.rs"]
pub mod bore;

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::{OnceCell, RefCell};
use core::ops::Range;

use super::places::{Kind, Site, INSIDE, SQUARE};
use super::cove::Cove;
use super::kept::Kept;
use super::wayside::Wayside;
use super::volcano::{self, Volcano};
use super::{dice, mix, wild, Column, Origin, Region, campaign, EIKDAL};
use crate::block;
use crate::world::{Chunk, SEA_LEVEL};

/// The first way of making land that has lines.
pub const SINCE: u8 = 2;
/// Squares between two stops, and between two lines.
const GAP: i32 = 16;
const BAND: i32 = 32;
/// Stops lie at most this many squares beside the middle of the band.
const ASIDE: i32 = 2;
/// Blocks from stop to stop, without the way to the side.
pub const HOP: i32 = GAP * SQUARE;
/// The rails pass a village this far south of its well.
pub const PASS: i32 = 30;
/// Half the length of a platform.
const PLATFORM: i32 = 16;
/// Columns beside the rails that are shaped for them.
const REACH: i32 = 13;
/// Blocks along the line for one up.
const GRADE: f32 = 11.0;
/// Ground this far above the rails is dug through, and this far below is
/// bridged.
const DEEP: i32 = 8;
const HIGH: i32 = 7;
/// Blocks from pillar to pillar.
const SPAN: i32 = 12;
const SAMPLE: i32 = 4;

/// The campaign: stops this near all have a village, and the rails lie only
/// at the first platform.
pub(super) const NEAR: i32 = 8;
const LEFT: i32 = PLATFORM + 8;
/// The leg with the broken viaduct and the buried tunnel, and how much of
/// them is gone.
const BROKEN: i32 = 1;
/// Steps of a bridge a flood takes.
const WASHED: i32 = 18;
const GAPE: i32 = 24;
const FALLEN: i32 = 14;

/// Where a line passes. Most have a village.
#[derive(Clone, Copy, Debug)]
pub struct Stop {
    pub pos: [i32; 3],
    pub village: Option<Site>,
}

pub fn stop(o: Origin, band: i32, k: i32) -> Stop {
    let x = k * HOP + SQUARE / 2;
    let room = (SQUARE - 2 * INSIDE) as u32;
    let n = dice(o.seed, k, band, 30);
    let mut best: Option<(i32, [i32; 3], u32)> = None;
    let told = campaign(o.land) && band == 0 && k.abs() <= NEAR;
    for i in 0..if told { 120 } else { 20 } {
        let n = mix(n.wrapping_add(i * 6151));
        let row = band * BAND + i as i32 % (2 * ASIDE + 1) - ASIDE;
        let z = row * SQUARE + INSIDE + (n % room) as i32;
        let c = wild(o.seed, x, z);
        let around = [(20, 0), (-20, 0), (0, 20), (0, -20), (28, 28), (-28, 28), (28, -28), (-28, -28)].map(|(dx, dz)| wild(o.seed, x + dx, z + dz).height);
        let rough = around.iter().map(|h| (h - c.height).abs()).max().unwrap_or(0);
        let wet = around.iter().chain([&c.height]).any(|h| *h <= SEA_LEVEL + 2);
        let harsh = matches!(c.region, Region::Desert | Region::Mountains) || c.height > 100;
        // In the story people also live in the mountains.
        let bad = rough + (wet as i32) * 100 + harsh as i32 * if told { 12 } else { 50 };
        if best.is_none_or(|b| bad < b.0) {
            best = Some((bad, [x, c.height.clamp(SEA_LEVEL + 3, 110), z], mix(n)));
        }
        if bad <= 5 {
            break;
        }
    }
    let (bad, pos, seed) = best.unwrap_or((999, [x, 80, band * BAND * SQUARE + 96], 0));
    // The first stops always have one, some of the others are lonely.
    let lonely = k.abs() > 1 && dice(o.seed, k, band, 31) % 100 < 22;
    let village = (if told { bad <= 26 } else { bad <= 11 && !lonely }).then_some(Site { kind: Kind::Village, pos, seed, station: true });
    Stop { pos, village }
}

/// Whether rails could lie in the row of squares of this column.
pub(super) fn passes(z: i32) -> bool {
    band(z.div_euclid(SQUARE)).is_some()
}

/// The band whose line may reach a row of squares.
fn band(rz: i32) -> Option<i32> {
    let b = (rz + BAND / 2).div_euclid(BAND);
    ((rz - b * BAND).abs() <= ASIDE + 1).then_some(b)
}

/// What a line makes of a square: `None` if it does not come here, else
/// the village at its stop, if there is one.
pub(super) fn site(o: Origin, rx: i32, rz: i32) -> Option<Option<Site>> {
    let b = band(rz).filter(|_| o.land >= SINCE)?;
    let k = rx.div_euclid(GAP);
    let row = |k| stop(o, b, k).pos[2].div_euclid(SQUARE);
    let from = stop(o, b, k);
    let here = from.pos[2].div_euclid(SQUARE);
    let step = rx - k * GAP;
    if step == 0 && here == rz {
        return Some(from.village);
    }
    let half = GAP / 2;
    let crossed = match step {
        _ if step < half => here == rz,
        _ if step > half => row(k + 1) == rz,
        _ => (here.min(row(k + 1))..=here.max(row(k + 1))).contains(&rz),
    };
    crossed.then_some(None)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    Ground,
    Tunnel,
    Bridge,
}

/// The line from one stop to the next: east, to the side in the middle,
/// and east again.
pub struct Leg {
    from: [i32; 2],
    /// Way to the side, south is positive.
    aside: i32,
    /// Highest block below the rails for every step, and what is there.
    beds: Vec<(i16, Way)>,
    /// Stops at both ends have a platform.
    halts: [bool; 2],
    /// Steps without a bridge, and steps where the tunnel came down.
    gone: Range<i32>,
    buried: Range<i32>,
    /// Steps that still have rails.
    laid: Range<i32>,
}

const TURN: i32 = HOP / 2;

impl Leg {
    fn new(o: Origin, band: i32, k: i32) -> Self {
        let (a, b) = (stop(o, band, k), stop(o, band, k + 1));
        let mut leg = Leg {
            from: [a.pos[0], a.pos[2] + PASS],
            aside: b.pos[2] - a.pos[2],
            beds: Vec::new(),
            halts: [a.village.is_some(), b.village.is_some()],
            gone: 0..0,
            buried: 0..0,
            laid: 0..i32::MAX,
        };
        let long = leg.long();
        let ground: Vec<f32> = (0..=long / SAMPLE + 1)
            .map(|i| {
                let [x, z] = leg.column(i * SAMPLE);
                wild(o.seed, x, z).height as f32
            })
            .collect();
        // The lowest slope limited line above the ground and the highest
        // below it. Their middle cuts hills and fills hollows.
        let step = SAMPLE as f32 / GRADE;
        let limit = |sign: f32, ground: &[f32]| {
            let mut v: Vec<f32> = ground.iter().map(|g| g * sign).collect();
            for i in 1..v.len() {
                v[i] = v[i].max(v[i - 1] - step);
            }
            for i in (1..v.len()).rev() {
                v[i - 1] = v[i - 1].max(v[i] - step);
            }
            v
        };
        // Humps and hollows of one hill count as little as in the middle.
        let ground_of = |i: usize, r: usize| {
            let near = &ground[i.saturating_sub(r)..(i + r + 1).min(ground.len())];
            near.iter().sum::<f32>() / near.len() as f32
        };
        let calm: Vec<f32> = (0..ground.len()).map(|i| ground_of(i, 5)).collect();
        let (above, below) = (limit(1.0, &calm), limit(-1.0, &calm));
        let blend = |v: &dyn Fn(usize) -> f32, s: i32| {
            let (i, t) = ((s / SAMPLE) as usize, (s % SAMPLE) as f32 / SAMPLE as f32);
            v(i) * (1.0 - t) + v(i + 1) * t
        };
        let cone = |s: i32| ((s - PLATFORM - 8).max(0)) as f32 / GRADE;
        let (ya, yb) = (a.pos[1] as f32, b.pos[1] as f32);
        let mut y = a.pos[1];
        // Steps since the last one, and whether that went up.
        let (mut since, mut rose) = (99, false);
        for s in 0..long {
            let want = blend(&|i| above[i] * 0.34 - below[i] * 0.66, s).max(SEA_LEVEL as f32 + 4.0);
            let want = want.clamp(ya - cone(s), ya + cone(s));
            let want = want.clamp(yb - cone(long - s), yb + cone(long - s));
            since += 1;
            let corner = [TURN, TURN + leg.aside.abs()].iter().any(|c| (s - c).abs() < 13);
            // Long level parts, exact only before the platforms.
            let play = if s.min(long - s) < 90 { 0.8 } else { 1.9 };
            let up = want > y as f32;
            // The ramps of two steps do not overlap.
            let free = since >= if up == rose { 9 } else { 18 };
            if free && !corner && (want - y as f32).abs() > play {
                y += if up { 1 } else { -1 };
                (since, rose) = (0, up);
            }
            let g = (blend(&|i| ground[i], s) + 0.5) as i32;
            let way = if s.min(long - s) <= PLATFORM + 4 {
                // Stops need firm ground beside the rails.
                Way::Ground
            } else if g - y >= DEEP {
                Way::Tunnel
            } else if y - g >= HIGH || g < SEA_LEVEL {
                Way::Bridge
            } else {
                Way::Ground
            };
            leg.beds.push((y as i16, way));
        }
        leg.tidy();
        if campaign(o.land) {
            let home = band == 0;
            leg.laid = match k {
                0 if home => 0..LEFT,
                -1 if home => leg.long() - LEFT..i32::MAX,
                _ => 0..0,
            };
            if home && k == BROKEN {
                leg.gone = leg.middle(Way::Bridge, GAPE);
                leg.buried = leg.middle(Way::Tunnel, FALLEN);
            }
        }
        leg
    }

    /// So many steps near the middle of the longest bridge or tunnel, on a
    /// straight part. Empty if there is none.
    fn middle(&self, way: Way, most: i32) -> Range<i32> {
        let (mut best, mut begin) = (0..0, 0);
        while begin < self.beds.len() {
            let run = self.beds[begin..].iter().take_while(|b| b.1 == self.beds[begin].1).count();
            if self.beds[begin].1 == way && run > best.len() {
                best = begin..begin + run;
            }
            begin += run;
        }
        let (from, to) = (best.start as i32, best.end as i32);
        let (mid, half) = ((from + to) / 2, most / 2);
        // Some of it stands on both sides.
        let fits = |m: &i32| {
            let straight = [TURN, TURN + self.aside.abs()].iter().all(|c| (m - c).abs() > half + 12);
            straight && m - half - 4 >= from && m + half + 4 <= to
        };
        (0..to - from).flat_map(|i| [mid - i, mid + i]).find(fits).map_or(0..0, |m| m - half..m + half)
    }

    /// Short tunnels become cuttings.
    fn tidy(&mut self) {
        let mut begin = 0;
        while begin < self.beds.len() {
            let way = self.beds[begin].1;
            let run = self.beds[begin..].iter().take_while(|b| b.1 == way).count();
            if way == Way::Tunnel && run < 7 {
                self.beds[begin..begin + run].iter_mut().for_each(|b| b.1 = Way::Ground);
            }
            begin += run;
        }
    }

    /// Blocks on the ground, in tunnels and on bridges.
    #[allow(dead_code)] // Tests ask it.
    pub fn ways(&self) -> [usize; 3] {
        [Way::Ground, Way::Tunnel, Way::Bridge].map(|w| self.beds.iter().filter(|b| b.1 == w).count())
    }

    pub fn long(&self) -> i32 {
        HOP + self.aside.abs()
    }

    /// The column after so many steps.
    pub fn column(&self, s: i32) -> [i32; 2] {
        let [x, z] = self.from;
        let side = (s - TURN).clamp(0, self.aside.abs());
        [x + s - side, z + side * self.aside.signum()]
    }

    /// The nearest step of the line and how far it is, north is negative.
    fn nearest(&self, x: i32, z: i32) -> Option<(i32, i32)> {
        let (dx, dz) = (x - self.from[0], z - self.from[1]);
        if !(0..HOP).contains(&dx) {
            return None;
        }
        let far = self.aside.abs();
        let along = (dz * self.aside.signum()).clamp(0, far);
        let first = (dx.min(TURN), dx.max(TURN) - TURN, dz);
        let last = (TURN + far + (dx - TURN).max(0), (TURN - dx).max(0), dz - self.aside);
        let side = (TURN + along, 0, dx - TURN);
        let size = |c: &(i32, i32, i32)| c.1.max(c.2.abs());
        let over = dz - along * self.aside.signum();
        let side = (side.0, over.abs(), side.2);
        let best = [first, last, side].into_iter().min_by_key(size)?;
        let d = size(&best);
        (d <= REACH).then_some((best.0, if best.2 < 0 { -d } else { d }))
    }

    /// Direction from a step to the next one: north, east, south, west.
    fn ahead(&self, s: i32) -> usize {
        if (TURN..TURN + self.aside.abs()).contains(&s) { if self.aside < 0 { 0 } else { 2 } } else { 1 }
    }

    /// Whether the bridge goes on for `more` level steps on both sides.
    fn within(&self, s: i32, more: i32) -> bool {
        (s - more..=s + more).all(|s| usize::try_from(s).ok().and_then(|s| self.beds.get(s)).is_some_and(|b| b.1 == Way::Bridge))
    }

    /// The rail of a step, with the numbers of `physics::rail`.
    fn shape(&self, s: i32) -> u8 {
        let y = |s: i32| self.beds[s.clamp(0, self.long() - 1) as usize].0;
        let (to, from) = (self.ahead(s), (self.ahead((s - 1).max(0)) + 2) % 4);
        if (to + 2) % 4 != from {
            return 2 + if (from + 1) % 4 == to { from } else { to } as u8;
        }
        // Eight pieces of a ramp lead up to every step.
        let step = |by: i32| (0..8).find(|n| y(s + by * (n + 1)) != y(s)).filter(|n| y(s + by * (n + 1)) > y(s));
        match (step(1), step(-1)) {
            (Some(n), _) => block::rail_ramp(to, 7 - n as u8),
            (_, Some(n)) => block::rail_ramp(from, 7 - n as u8),
            _ => to as u8 % 2,
        }
    }
}

/// The line near a column.
#[derive(Clone, Copy)]
pub struct Bed {
    /// Steps along the line and blocks beside it.
    s: i32,
    beside: i32,
    /// Highest block below the rails.
    y: i32,
    way: Way,
}

impl Bed {
    /// Highest block below the rails.
    #[allow(dead_code)] // Tests ask it.
    pub fn top(&self) -> i32 {
        self.y
    }

    /// Whether it lies on open ground, and how many blocks beside it this is.
    pub(super) fn open(&self) -> Option<i32> {
        (self.way == Way::Ground).then_some(self.beside.abs())
    }

    /// Cut into the ground or fill it up.
    pub(super) fn shape(&self, c: &mut Column) {
        let far = self.beside.abs();
        if far <= 6 {
            c.trees = 0.0;
        }
        let slope = (far - 3).max(0);
        match self.way {
            Way::Ground => c.height = c.height.clamp(self.y - slope, self.y + slope),
            Way::Bridge => c.height = c.height.min(self.y - 2 + slope),
            Way::Tunnel => {}
        }
        if self.way == Way::Ground && far <= 3 {
            c.rock = c.rock.min(0.3);
        }
    }

    /// No caves below the rails.
    pub(super) fn firm(&self) -> Option<i32> {
        (self.beside.abs() <= 4).then_some(self.y - 6)
    }
}

/// All lines of a world. Remembers the legs that were needed.
pub struct Lines {
    pub of: Origin,
    legs: RefCell<BTreeMap<(i32, i32), Arc<Leg>>>,
    /// Places by square. To find the next station takes long.
    sites: RefCell<BTreeMap<(i32, i32), Option<Site>>>,
    /// What the caves have to offer, by square.
    pub(super) finds: super::karst::Memory,
    volcanoes: RefCell<BTreeMap<(i32, i32), Option<Volcano>>>,
    cove: OnceCell<Option<Cove>>,
    /// Where the land stays as an older game made it.
    pub kept: Kept,
    /// Where somebody had changed something before sunflowers led to the lake.
    pub trodden: Kept,
    wayside: OnceCell<Wayside>,
    /// Towns that grow. None in worlds that have not asked for them.
    pub cities: Vec<Arc<super::city::City>>,
    /// The small town at a ford, in the same worlds.
    pub ford: Option<Arc<super::ford::Ford>>,
}

impl Lines {
    pub fn new(of: Origin) -> Self {
        Self { of, legs: Default::default(), sites: Default::default(), finds: Default::default(), volcanoes: Default::default(), cove: Default::default(), kept: Default::default(), trodden: Default::default(), wayside: Default::default(), cities: Vec::new(), ford: None }
    }

    /// The place whose ground reaches this column.
    pub fn near(&self, x: i32, z: i32) -> Option<Site> {
        let mut sites = self.sites.borrow_mut();
        let key = super::places::square(x, z);
        if sites.len() > 96 && !sites.contains_key(&key) {
            sites.clear();
        }
        *sites.entry(key).or_insert_with(|| super::places::near(self.of, x, z))
    }

    /// The still lake of this world.
    pub fn cove(&self) -> Option<Cove> {
        *self.cove.get_or_init(|| if self.of.land < super::cove::SINCE { None } else { super::cove::find(self, &Default::default()) })
    }

    /// The sunflowers on the way to it.
    pub(super) fn wayside(&self) -> &Wayside {
        self.wayside.get_or_init(|| Wayside::new(self))
    }

    /// Which way somebody on foot goes to the still lake, one long.
    pub fn lakeward(&self, at: [i32; 2]) -> Option<[f32; 2]> {
        let to = self.wayside().next(&self.cove()?, at.map(|v| v as f32));
        let way = [0, 1].map(|i| to[i] - at[i] as f32);
        let far = crate::math::sqrt(way[0] * way[0] + way[1] * way[1]);
        (far > 1.0).then(|| way.map(|v| v / far))
    }

    /// The same land with the lake where a world has it, or without one.
    pub fn with_lake(of: Origin, pos: Option<[i32; 3]>) -> Self {
        let lines = Self::new(of);
        let _ = lines.cove.set(pos.map(|pos| Cove::at(of, pos)));
        lines
    }

    /// Whether the ground closes over narrow holes of caves in this chunk.
    pub fn closes(&self, cx: i32, cz: i32) -> bool {
        !self.kept.holds(cx, cz) && self.cove().is_none_or(|c| !c.around(cx * 16 + 8, cz * 16 + 8))
    }

    /// The volcano in this part of the map.
    pub fn volcano(&self, x: i32, z: i32) -> Option<Volcano> {
        if self.of.land < volcano::SINCE {
            return None;
        }
        let mut all = self.volcanoes.borrow_mut();
        if all.len() > 256 {
            all.clear();
        }
        *all.entry(volcano::square(x, z)).or_insert_with(|| volcano::near(self.of, x, z))
    }

    /// The leg whose columns these could be.
    pub fn leg(&self, x: i32, z: i32) -> Option<Arc<Leg>> {
        let b = band(z.div_euclid(SQUARE)).filter(|_| self.of.land >= SINCE)?;
        let k = (x - SQUARE / 2).div_euclid(HOP);
        let mut legs = self.legs.borrow_mut();
        if legs.len() > 24 && !legs.contains_key(&(b, k)) {
            legs.clear();
        }
        Some(legs.entry((b, k)).or_insert_with(|| Arc::new(Leg::new(self.of, b, k))).clone())
    }

    pub fn bed(&self, x: i32, z: i32) -> Option<Bed> {
        let leg = self.leg(x, z)?;
        let (s, beside) = leg.nearest(x, z)?;
        let (y, way) = *leg.beds.get(s as usize)?;
        Some(Bed { s, beside, y: y as i32, way })
    }

    /// The rail that was laid in a cell when the land was made.
    pub fn rail(&self, [x, y, z]: [i32; 3]) -> Option<u8> {
        let bed = self.bed(x, z).filter(|b| b.beside == 0 && b.y + 1 == y)?;
        let leg = self.leg(x, z)?;
        leg.laid.contains(&bed.s).then(|| leg.shape(bed.s))
    }

    /// The rail that belongs into a cell of a line, even if it was taken up.
    pub fn planned(&self, [x, y, z]: [i32; 3]) -> Option<u8> {
        let bed = self.bed(x, z).filter(|b| b.beside == 0 && b.y + 1 == y)?;
        Some(self.leg(x, z)?.shape(bed.s))
    }

    /// 0 on the ground, 1 in a tunnel and 2 on a bridge.
    pub fn way(&self, [x, _, z]: [i32; 3]) -> u8 {
        self.bed(x, z).map_or(0, |b| b.way as u8)
    }

    /// The rail at the platform where new players begin.
    pub fn home(&self) -> Option<[i32; 3]> {
        let [x, y, z] = first(self.of).filter(|_| self.of.land >= SINCE)?.pos;
        Some([x, y + 1, z + PASS])
    }

    /// The exposed end of the seam across from the platform at Eikdal.
    pub fn coal(&self) -> Option<[i32; 3]> {
        if self.of.land != EIKDAL {
            return None;
        }
        let [x, _, z] = self.home()?;
        Some([x - 8, self.height(x - 8, z + 4), z + 4])
    }

    /// A narrow, winding band on the ground, dipping into rock towards the
    /// south. Keep the existing slope, trees, track and water untouched.
    pub(super) fn outcrop(&self, x0: i32, z0: i32, chunk: &mut Chunk) {
        if self.of.land != EIKDAL || (x0 - SQUARE / 2).abs() > 32 {
            return;
        }
        let Some([x, _, z]) = self.coal() else { return };
        if !(z - 15..=z + 6).contains(&z0) {
            return;
        }
        for dx in -6i32..=6 {
            let lx = x + dx - x0;
            if !(0..16).contains(&lx) { continue; }
            let bend = (dx.abs() + 1) / 3;
            for dz in 0..=4 {
                let lz = z + dz + bend - z0;
                if !(0..16).contains(&lz) { continue; }
                let (lx, lz) = (lx as usize, lz as usize);
                let top = self.height(x0 + lx as i32, z0 + lz as i32);
                for depth in 0..=4 {
                    let y = (top - depth) as usize;
                    if !matches!(chunk.get(lx, y, lz), block::GRASS | block::DIRT | block::SNOW | block::STONE | block::GRAVEL) {
                        continue;
                    }
                    let layer = dz - depth;
                    let id = match layer {
                        0 | 1 if dx.abs() < 6 => block::COAL_ORE,
                        -3 if depth >= 3 && dx.abs() < 5 => block::IRON_ORE,
                        -1..=2 => block::STONE,
                        _ => continue,
                    };
                    chunk.set(lx, y, lz, id);
                }
            }
        }
    }

    /// Name of the next stop for somebody who goes along the rails here, and
    /// how many blocks of rails are left.
    pub fn next(&self, [x, _, z]: [i32; 3], look: [f32; 3]) -> Option<(alloc::string::String, i32)> {
        let leg = self.leg(x, z)?;
        let (s, _) = leg.nearest(x, z).filter(|n| n.1.abs() <= 1)?;
        let on = match leg.ahead(s) {
            0 => -look[2],
            1 => look[0],
            _ => look[2],
        };
        let k = (x - SQUARE / 2).div_euclid(HOP);
        let b = band(z.div_euclid(SQUARE))?;
        let (k, left) = if on > 0.0 { (k + 1, leg.long() - s) } else { (k, s) };
        Some((title(self.of, k, b), left))
    }

    /// The stop of the first line somebody stands at, counted to the east.
    pub fn at_stop(&self, [x, _, z]: [i32; 3]) -> Option<i32> {
        let k = (x - SQUARE / 2 + HOP / 2).div_euclid(HOP);
        let [sx, _, sz] = stop(self.of, 0, k).pos;
        ((x - sx).abs() <= 40 && (z - sz).abs() <= 48).then_some(k)
    }

    /// The well of the village at a stop of the first line.
    pub fn village(&self, stop: i32) -> Option<[i32; 3]> {
        self::stop(self.of, 0, stop).village.map(|v| v.pos)
    }

    /// Where the line to the north ends: the stop of the next line whose
    /// village is closest to the first one. None in lands without a story.
    pub fn north(&self) -> Option<Stop> {
        let home = first(self.of).filter(|_| campaign(self.of.land))?.pos;
        let far = |s: &Stop| (s.pos[0] - home[0]).abs() + (s.pos[2] - home[2]).abs();
        (-NEAR..=NEAR).map(|k| stop(self.of, -1, k)).filter(|s| s.village.is_some()).min_by_key(far)
    }

    /// The same for rails: they count once they lead to the platform.
    pub fn at_platform(&self, c: [i32; 3]) -> Option<i32> {
        let k = self.at_stop(c)?;
        ((c[0] - stop(self.of, 0, k).pos[0]).abs() <= 8).then_some(k)
    }

    /// The middle of the gap in the viaduct, and a place in the tunnel some
    /// steps before it is buried.
    pub fn wounds(&self) -> Option<([i32; 3], [[i32; 3]; 2])> {
        let at = stop(self.of, 0, BROKEN).pos;
        let leg = self.leg(at[0], at[2] + PASS)?;
        let place = |s: i32| {
            let [x, z] = leg.column(s);
            leg.beds.get(s as usize).map(|b| [x, b.0 as i32 + 1, z])
        };
        if leg.gone.is_empty() || leg.buried.is_empty() {
            return None;
        }
        Some((place((leg.gone.start + leg.gone.end) / 2)?, [place(leg.buried.start - 7)?, place(leg.buried.start)?]))
    }

    /// Steps of the viaduct and of the tunnel that are gone.
    pub fn broken(&self) -> (usize, usize) {
        let at = stop(self.of, 0, BROKEN).pos;
        self.leg(at[0], at[2] + PASS).map_or((0, 0), |l| (l.gone.len(), l.buried.len()))
    }

    /// What a flood takes of the leg from this stop to the next: rails and
    /// deck in the middle of its longest bridge, or of the bed without one.
    pub fn washed(&self, stop: i32) -> Vec<[i32; 3]> {
        let at = self::stop(self.of, 0, stop).pos;
        let Some(leg) = self.leg(at[0], at[2] + PASS) else { return Vec::new() };
        let part = Some(leg.middle(Way::Bridge, WASHED)).filter(|r| !r.is_empty()).unwrap_or_else(|| leg.middle(Way::Ground, WASHED));
        let place = |s: i32, by: i32, up: i32| {
            let ([x, z], y) = (leg.column(s), leg.beds[s as usize].0 as i32);
            // Beside the rails, whichever way they lead here.
            if leg.ahead(s) == 1 { [x, y + up, z + by] } else { [x + by, y + up, z] }
        };
        part.flat_map(|s| (-2..=2).flat_map(move |by| (-1..=2).map(move |up| (s, by, up)))).map(|(s, by, up)| place(s, by, up)).collect()
    }

    /// The villages at the next stops both ways.
    pub fn neighbours(&self, [x, _, z]: [i32; 3]) -> Vec<[i32; 3]> {
        let Some(b) = band(z.div_euclid(SQUARE)).filter(|_| self.of.land >= SINCE) else { return Vec::new() };
        let k = (x - SQUARE / 2).div_euclid(HOP);
        // Lonely stops are passed.
        let first = |way: i32| (1..6).find_map(|i| stop(self.of, b, k + i * way).village).map(|v| v.pos);
        [1, -1].into_iter().filter_map(first).collect()
    }

    /// Name of the village at a stop.
    pub fn called(&self, [x, z]: [i32; 2]) -> Option<alloc::string::String> {
        let b = band(z.div_euclid(SQUARE)).filter(|_| self.of.land >= SINCE)?;
        Some(title(self.of, (x - SQUARE / 2).div_euclid(HOP), b))
    }

    /// What the land around a village is like.
    pub fn region(&self, [x, _, z]: [i32; 3]) -> Region {
        wild(self.of.seed, x, z).region
    }

    /// Everything of a line in a chunk.
    pub(super) fn build(&self, x0: i32, z0: i32, ground: &dyn Fn(i32, i32) -> i32, chunk: &mut Chunk) {
        let (mut decks, mut spans) = (Vec::new(), Vec::new());
        for (lx, lz) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
            let (x, z) = (x0 + lx, z0 + lz);
            let Some(bed) = self.bed(x, z) else { continue };
            let Some(leg) = self.leg(x, z) else { continue };
            let mut put = |y: i32, id: block::Id| {
                if (1..250).contains(&y) {
                    chunk.set(lx as usize, y as usize, lz as usize, id);
                }
            };
            let (y, far, s) = (bed.y, bed.beside.abs(), bed.s);
            if leg.gone.contains(&s) {
                continue;
            }
            if leg.buried.contains(&s) && far <= 1 {
                (1..=4).for_each(|i| put(y + i, if (s + i + far) % 3 == 0 { block::COBBLESTONE } else { block::GRAVEL }));
            }
            match bed.way {
                Way::Tunnel if far <= 1 && leg.buried.contains(&s) => {}
                Way::Tunnel if far <= 1 => (1..=4).for_each(|i| put(y + i, block::AIR)),
                Way::Tunnel if far == 2 => {
                    let frame = if s % 6 == 0 { block::COBBLESTONE } else { block::STONE };
                    (0..=4).for_each(|i| put(y + i, frame));
                    if s % 12 == 3 {
                        put(y + 2, block::TORCH);
                        put(y + 3, block::AIR);
                    }
                }
                Way::Bridge if far <= 2 => {
                    // Arches between pillars that reach into the ground.
                    let t = (s % SPAN - 1).rem_euclid(SPAN);
                    let t = t.min(SPAN - t);
                    let foot = ground(x, z) + 1;
                    let down = match t {
                        0 | 1 if far <= 1 => foot,
                        0..=2 => y - 5,
                        3 => y - 3,
                        4 => y - 2,
                        _ => y - 1,
                    };
                    (down.max(foot)..=y).for_each(|i| put(i, block::COBBLESTONE));
                    if down > foot + 1 && leg.within(s, 2) {
                        spans.push((lx as usize, lz as usize));
                    }
                    if far == 2 {
                        put(y + 1, block::FENCE);
                    }
                }
                _ => {}
            }
            if bed.way == Way::Tunnel && far <= 2 {
                put(y + 5, if s % 6 == 0 { block::COBBLESTONE } else { block::STONE });
            }
            if far <= 1 {
                put(y - 1, if bed.way == Way::Bridge { block::COBBLESTONE } else { block::STONE });
                // Loose stone has long fallen from the edge of a gap.
                let edge = !leg.gone.is_empty() && (leg.gone.start - 3..leg.gone.end + 3).contains(&s);
                put(y, if edge { block::COBBLESTONE } else { block::GRAVEL });
                // The first steps of a bridge belong to the bank before it.
                if bed.way == Way::Bridge && leg.within(s, 1) {
                    decks.push((lx as usize, y, lz as usize));
                }
            }
            if far == 0 && leg.laid.contains(&s) {
                put(y + 1, block::rail_cell(leg.shape(s)));
            }
            let along = if s < HOP / 2 { s } else { s - leg.long() };
            if leg.halts[(along < 0) as usize] {
                platform(along, bed.beside, y, &mut put);
            }
            stores(along, bed.beside, y, bed.way, &mut put);
        }
        for (x, y, z) in decks {
            chunk.bear(x, y, z);
            chunk.wall(x, z);
        }
        spans.into_iter().for_each(|(x, z)| chunk.span(x, z));
    }
}

/// A platform with a shelter on the side of the village.
fn platform(along: i32, beside: i32, y: i32, put: &mut dyn FnMut(i32, block::Id)) {
    let inside = along.abs() <= PLATFORM;
    if inside && (-4..=-2).contains(&beside) {
        put(y, block::COBBLESTONE);
        put(y + 1, if beside == -2 { block::COBBLESTONE } else { block::WOOD_PLANKS });
        (2..=6).for_each(|i| put(y + i, block::AIR));
        if along.abs() <= 7 {
            put(y + 6, block::WOOD_PLANKS);
            if beside == -4 && along.abs() % 7 == 0 {
                (2..=5).for_each(|i| put(y + i, block::WOOD_LOG));
            }
            if beside == -4 && along.abs() == 3 {
                put(y + 2, block::WOOD_LOG);
                put(y + 3, block::TORCH);
            }
        }
        if beside == -4 && along.abs() == 13 {
            put(y + 2, block::FENCE);
            put(y + 3, block::FENCE);
            put(y + 4, block::TORCH);
        }
    }
}

/// Water and coal for the engines, at the lonely stops as well.
fn stores(along: i32, beside: i32, y: i32, way: Way, put: &mut dyn FnMut(i32, block::Id)) {
    if !(8..=15).contains(&along) || !(2..=4).contains(&beside) || way != Way::Ground {
        return;
    }
    // The tank stands on four legs.
    let (a, b) = (along - 9, beside - 3);
    if a.abs() <= 1 && b.abs() <= 1 {
        if a != 0 && b != 0 {
            (1..=2).for_each(|i| put(y + i, block::WOOD_LOG));
        }
        put(y + 3, block::WOOD_PLANKS);
        put(y + 4, if a == 0 && b == 0 { block::WATER } else { block::WOOD_PLANKS });
    }
    if (13..=15).contains(&along) && (3..=4).contains(&beside) {
        put(y + 1, block::COAL_ORE);
        if along == 14 {
            put(y + 2, block::COAL_ORE);
        }
    }
}

pub(super) fn quiet(o: Origin, rx: i32, rz: i32, kind: Kind) -> bool {
    // With lines the other places are further apart.
    let n = dice(o.seed, rx, rz, 32) % 12;
    o.land >= SINCE
        && match kind {
            Kind::Village => n >= 2,
            Kind::Tower => n >= 5,
            Kind::Temple => n >= 8,
        }
}

/// The campaign begins in Eikdal, whatever the land.
fn title(o: Origin, k: i32, band: i32) -> alloc::string::String {
    if campaign(o.land) && (k, band) == (0, 0) { "Eikdal".into() } else { name(dice(o.seed, k, band, 33)) }
}

/// A name for a stop, put together from two parts.
fn name(n: u32) -> alloc::string::String {
    const FIRST: [&str; 16] = ["Eik", "Mor", "Hal", "Birk", "Sten", "Fal", "Lun", "Tor", "Wel", "Asch", "Kol", "Ros", "Grun", "Har", "Lind", "Ott"];
    const LAST: [&str; 12] = ["dal", "wick", "feld", "holm", "brook", "mark", "stead", "by", "au", "ford", "moor", "berg"];
    alloc::format!("{}{}", FIRST[n as usize % 16], LAST[(n >> 8) as usize % 12])
}

/// Where a new player begins: at the first stop with a village.
pub(super) fn first(o: Origin) -> Option<Site> {
    (0..40).find_map(|i: i32| stop(o, 0, if i % 2 == 0 { i / 2 } else { -(i / 2) - 1 }).village)
}
