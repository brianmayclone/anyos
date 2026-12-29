//! What somebody of the story calls out when a task of the first two chapters
//! does not get on: which words, and when. Rules only.

use alloc::vec::Vec;

use super::tasks::Need;
use super::{Facts, Story, Who, Who::*};
use crate::block::{self, Id};

/// Seconds without any progress until somebody says something.
pub const PATIENCE: f32 = 240.0;
/// The last chapter with hints.
const CHAPTERS: u8 = 2;
/// Fits whatever is still open of the task.
const ANY: u8 = u8::MAX;

pub struct Hint {
    pub task: u8,
    need: u8,
    pub who: Who,
    /// Only said when some of this was found close by, else air.
    pub seek: Id,
    pub words: &'static str,
}

const fn hint(task: u8, need: u8, who: Who, seek: Id, words: &'static str) -> Hint {
    Hint { task, need, who, seek, words }
}

/// In the order they are said: first in general, then more exactly.
pub static HINTS: [Hint; 69] = [
    hint(0, ANY, Mara, block::AIR, "Night comes early here. Begin with a tree: one log makes four planks."),
    hint(0, 0, Mara, block::AIR, "Four planks make a workbench. Put it down and stay close to it."),
    hint(0, 1, Mara, block::AIR, "Two planks are enough for a torch. With a piece of coal you even get four."),
    hint(0, ANY, Mara, block::AIR, "Look into your supplies. Everything you can make is there, then put it down beside you."),
    hint(1, 1, Jorin, block::AIR, "You will not find coal in the meadow. Look at bare rock and in caves, the black specks are it."),
    hint(1, 1, Jorin, block::COAL_ORE, "There is coal quite near you, I can smell it. Take light along and go slowly."),
    hint(1, ANY, Jorin, block::AIR, "Make yourself a pickaxe at the workbench, from iron ore and planks. With bare hands stone takes you far too long."),
    hint(1, 0, Jorin, block::AIR, "Iron hides lower than coal. In caves you see it in the walls, without any digging."),
    hint(1, 0, Jorin, block::IRON_ORE, "There is iron not far from you. Follow the rock, and keep your lamp up."),
    hint(2, 0, Mara, block::AIR, "Bring me whole trunks, no planks. Where the trees stand close, you have them quickly."),
    hint(2, 1, Mara, block::AIR, "Bread is made over a campfire. Hang wheat over the flames and wait a little."),
    hint(2, ANY, Mara, block::AIR, "You need not carry everything at once. Every load you give me counts."),
    hint(2, 1, Mara, block::AIR, "No wheat? Ask at the houses, people like to swap. Or turn over some grass with a pickaxe and sow."),
    hint(3, 0, Jorin, block::AIR, "Never dig straight down below your feet. Cut steps, or dig the shaft beside you."),
    hint(3, 1, Jorin, block::AIR, "Ladders you make by hand, from planks. Put them on the wall of the shaft, one above the other."),
    hint(3, 0, Jorin, block::AIR, "What counts is how deep you stand below the grass. A cave takes you down faster than digging."),
    hint(3, 2, Jorin, block::AIR, "Set up torches down there, close to you. In the dark you are never alone."),
    hint(4, 0, Mara, block::AIR, "Go back into your shaft and dig to the sides. Coal lies in small clumps, so look around every piece."),
    hint(4, 0, Mara, block::COAL_ORE, "Jorin says there is coal close to where you stand. He is usually right."),
    hint(4, 0, Mara, block::AIR, "Others have coal as well. The miners in the villages swap it for what they lack."),
    hint(4, 1, Mara, block::AIR, "The coal is here. Now you have to say who gets it. Come to me."),
    hint(5, ANY, Jorin, block::AIR, "Pure iron comes from the laboratory. You make one at the workbench, from planks, glass and iron ore."),
    hint(5, ANY, Jorin, block::AIR, "Put iron ore into the flask and heat it well above three hundred degrees. What is left is pure iron."),
    hint(5, ANY, Jorin, block::AIR, "No glass for the laboratory? Take sand to the workbench. You find it by the water."),
    hint(5, ANY, Jorin, block::AIR, "If nothing happens in the flask, it is too cold. Give it more fire and wait."),
    hint(6, 0, Mara, block::AIR, "Bricks are made at the workbench, from stone. Dig where the rock is bare."),
    hint(6, 1, Mara, block::AIR, "Glass is made of sand, at the workbench. You find sand by the water."),
    hint(6, ANY, Mara, block::AIR, "Bring it in several loads if you like. I will stack it beside the empty house."),
    hint(6, 0, Mara, block::AIR, "Take a pickaxe for the stone. It saves you half the day."),
    hint(7, ANY, Mara, block::AIR, "Go east, always along the old bed. It still shows where the rails lay."),
    hint(7, ANY, Mara, block::AIR, "It is far on foot, two villages. Take bread along, and light for the night."),
    hint(7, ANY, Mara, block::AIR, "Where the bridge has fallen, you have to climb. The people beyond it have seen more than I have."),
    hint(7, ANY, Mara, block::AIR, "If you have lost the bed, look for lanterns. At night you see a village from far away."),
    hint(8, ANY, Kasper, block::AIR, "Come to me when you have made up your mind. Thinking costs nothing, but it does not bring rails either."),
    hint(8, ANY, Kasper, block::AIR, "Three ways, my friend. Claim them back, buy them, or forge them. The forge is the longest."),
    hint(8, ANY, Kasper, block::AIR, "Claiming them back is cheap. Only, two villages will remember it."),
    hint(8, ANY, Kasper, block::AIR, "Buy them from me. I ask for gold and bread, and I ask no questions."),
    hint(9, ANY, Mara, block::AIR, "One log makes four planks. So count in trees, not in planks."),
    hint(9, ANY, Mara, block::AIR, "Fell a whole row of trees first and saw afterwards. Then you walk less."),
    hint(9, ANY, Mara, block::AIR, "Bring the planks in loads. Every roof we mend is one less to worry about."),
    hint(9, ANY, Mara, block::AIR, "Carpenters in the villages swap planks. Ask them what they lack."),
    hint(10, 0, Kasper, block::AIR, "Gold lies deep, far below the iron. Dig down first, then to the sides."),
    hint(10, 0, Kasper, block::GOLD_ORE, "I have a nose for gold, and it itches. There is some near you."),
    hint(10, 1, Kasper, block::AIR, "Bread is wheat over a campfire. Or you swap for it. I would."),
    hint(10, ANY, Kasper, block::AIR, "I take it in parts as well. Business is patience, my friend."),
    hint(11, ANY, Jorin, block::AIR, "Rails are made at the workbench, from iron ore and planks. One piece of ore gives eight."),
    hint(11, ANY, Jorin, block::AIR, "Turn the ore into pure iron first, in the laboratory. Then one piece gives sixteen rails instead of eight."),
    hint(11, ANY, Jorin, block::IRON_ORE, "There is iron near you, and we need every piece of it."),
    hint(11, ANY, Jorin, block::AIR, "No more iron? Go down into the caves, low down, and take the pickaxe."),
    hint(12, ANY, Jorin, block::AIR, "Begin right where the rails end behind the platform, and follow the old bed."),
    hint(12, ANY, Jorin, block::AIR, "You are there and it does not count? Then a rail is missing. Walk back and look for the gap."),
    hint(12, ANY, Jorin, block::AIR, "Take enough rails along before you set off. It is a long way back."),
    hint(12, ANY, Jorin, block::AIR, "Stay on the bed. Beside it the ground goes up and down, and an engine does not like that."),
    hint(18, ANY, Jorin, block::AIR, "Build the bridge of planks or stone, as high as the bed, and lay the rails on top."),
    hint(18, ANY, Jorin, block::AIR, "The tunnel is only buried. Dig it free with the pickaxe and put torches inside."),
    hint(18, ANY, Jorin, block::AIR, "Close the gap block by block from the edge. And do not look down."),
    hint(18, ANY, Jorin, block::AIR, "If the line does not join, look at both ends of the bridge. That is where a rail is usually missing."),
    hint(13, 0, Jorin, block::AIR, "I need pure iron, so heat the ore in the laboratory, well above three hundred degrees."),
    hint(13, 1, Jorin, block::AIR, "Cable is made at the workbench, from iron ore. One piece gives six."),
    hint(13, 2, Jorin, block::AIR, "Wheels are made at the workbench, from planks and iron ore, always two at a time."),
    hint(13, ANY, Jorin, block::AIR, "Bring me what you have. I can begin with that."),
    hint(14, ANY, Mara, block::AIR, "The wagon lays the rails by itself. Jorin says it belongs in front of the engine, and it wants to be filled."),
    hint(14, ANY, Mara, block::AIR, "If the wagon does not go on, it may have run out of rails. Load new ones."),
    hint(14, ANY, Mara, block::AIR, "Give the engine coal and water before you set off. It is far to the mill."),
    hint(14, ANY, Mara, block::AIR, "They will wait for you, however long it takes. Look for gaps in the line, one after the other."),
    hint(15, ANY, Jorin, block::AIR, "Give her coal and water and climb into the cab. The rest she knows by herself."),
    hint(15, ANY, Jorin, block::AIR, "Ride right to the last stop. The mill is where she wants to go."),
    hint(15, ANY, Jorin, block::AIR, "If she stops on the way, look at the rails in front of her. And at the fire."),
    hint(15, ANY, Jorin, block::AIR, "Brake in time before the last platform. I would like to keep her."),
];

/// How long nothing has got on, and what was said.
#[derive(Clone)]
pub struct Watch {
    waited: f32,
    /// Every task with the best it has got to, and what the player carried.
    best: Vec<(u8, u32)>,
    said: [bool; HINTS.len()],
    /// Everything was said so many times.
    rounds: u8,
}

impl Default for Watch {
    fn default() -> Self {
        Self { waited: 0.0, best: Vec::new(), said: [false; HINTS.len()], rounds: 0 }
    }
}

/// What is open of the tasks that have hints, with everything somebody has
/// done for it, also what they carry but have not brought yet.
fn state(story: &Story, f: &Facts) -> Vec<(u8, u32)> {
    let one = |t: &'static super::tasks::Task| {
        let done = (0..t.needs.len()).map(|i| {
            let (now, of) = story.progress(t, i, f);
            match t.needs[i] {
                Need::Bring(_, id, _) => (now + (f.carries)(id) as u32).min(of),
                // Whoever lays rails has fewer of them.
                Need::Join(_) => now * 10_000 + 9_999 - ((f.carries)(block::RAIL) as u32).min(9_999),
                _ => now,
            }
        });
        (t.number, done.sum())
    };
    story.open().filter(|t| t.chapter <= CHAPTERS && !t.side).map(one).collect()
}

impl Watch {
    /// `dt` seconds have gone by in which the player could have done
    /// something. True once somebody should help.
    pub fn wait(&mut self, story: &Story, f: &Facts, dt: f32) -> bool {
        let now = state(story, f);
        let on = now.iter().any(|(t, much)| self.best.iter().find(|b| b.0 == *t).is_none_or(|b| much > &b.1));
        if on || now.len() != self.best.len() {
            // Less than before is no way back to fresh progress, apart from
            // rails that were made again.
            let best = |t: u8| self.best.iter().find(|b| b.0 == t).map_or(0, |b| b.1);
            self.best = now.iter().map(|(t, much)| (*t, (*much).max(best(*t)))).collect();
            self.waited = 0.0;
        }
        self.waited += dt;
        !now.is_empty() && self.waited >= PATIENCE * (1 + self.rounds.min(3)) as f32
    }

    /// Somebody moved far, talked or fought: that is no standstill.
    pub fn rest(&mut self) {
        self.waited = 0.0;
    }

    /// Wait a little longer, for what is in the way now.
    pub fn later(&mut self, seconds: f32) {
        self.waited = self.waited.min(PATIENCE * (1 + self.rounds.min(3)) as f32 - seconds);
    }

    /// The next words that fit. `found` tells whether something is close by,
    /// and is asked only for hints that lead there.
    pub fn next(&mut self, story: &Story, f: &Facts, found: impl Fn(Id) -> bool) -> Option<&'static Hint> {
        let fits = |h: &Hint| {
            story.open().find(|t| t.number == h.task).is_some_and(|t| {
                let lacks = |i: usize| {
                    let (now, of) = story.progress(t, i, f);
                    let bag = if let Need::Bring(_, id, _) = t.needs[i] { (f.carries)(id) as u32 } else { 0 };
                    // A question is there when everything else was brought.
                    if matches!(t.needs[i], Need::Decide(_)) { story.question().is_some() } else { now + bag < of }
                };
                if h.need == ANY { (0..t.needs.len()).any(lacks) } else { lacks(h.need as usize) }
            }) && (h.seek == block::AIR || found(h.seek))
        };
        let pick = |said: &[bool]| HINTS.iter().enumerate().filter(|(i, _)| !said[*i]).find(|(_, h)| fits(h)).map(|(i, _)| i);
        let i = pick(&self.said).or_else(|| {
            // All were heard. They begin again, but more seldom.
            let first = pick(&[false; HINTS.len()])?;
            for (h, said) in HINTS.iter().zip(&mut self.said) {
                *said &= h.task != HINTS[first].task;
            }
            self.rounds = self.rounds.saturating_add(1);
            Some(first)
        });
        self.waited = 0.0;
        let i = i?;
        self.said[i] = true;
        Some(&HINTS[i])
    }
}

/// Looks for a material around a place, one ring of columns after the other,
/// so that no picture waits for it.
#[derive(Clone)]
pub struct Search {
    pub id: Id,
    from: [i32; 3],
    ring: i32,
    /// Can be seen from a cave or from outside.
    open: Option<([i32; 3], i32)>,
    buried: Option<([i32; 3], i32)>,
}

/// Blocks to every side.
const FAR: i32 = 56;
const HIGH: i32 = 48;

impl Search {
    pub fn new(id: Id, from: [i32; 3]) -> Self {
        Self { id, from, ring: 0, open: None, buried: None }
    }

    /// Look at the next ring. True when it is over.
    pub fn step(&mut self, block: impl Fn(i32, i32, i32) -> Id) -> bool {
        let r = self.ring;
        if r > FAR || self.open.is_some_and(|(_, d)| r * r > d) {
            return true;
        }
        let [x0, y0, z0] = self.from;
        let mut column = |dx: i32, dz: i32| {
            for dy in -HIGH..=HIGH {
                let (x, y, z) = (x0 + dx, y0 + dy, z0 + dz);
                if block(x, y, z) != self.id {
                    continue;
                }
                let far = dx * dx + dy * dy + dz * dz;
                let free = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]].iter().any(|d| block(x + d[0], y + d[1], z + d[2]) == block::AIR && y + d[1] >= 0);
                let best = if free { &mut self.open } else { &mut self.buried };
                if best.is_none_or(|(_, d)| far < d) {
                    *best = Some(([x, y, z], far));
                }
            }
        };
        for i in -r..=r {
            column(i, -r);
            if r > 0 {
                column(i, r);
            }
            if i.abs() < r {
                column(-r, i);
                column(r, i);
            }
        }
        self.ring += 1;
        false
    }

    /// Where the closest is that can be reached, else the closest at all.
    pub fn found(&self) -> Option<[i32; 3]> {
        self.open.or(self.buried).map(|f| f.0)
    }
}

/// One of eight directions, north is where z gets smaller.
pub fn direction(dx: i32, dz: i32) -> &'static str {
    let (x, z) = (dx.abs(), dz.abs());
    // Closer to an axis than to the diagonal.
    let (east, north) = (x * 5 > z * 2, z * 5 > x * 2);
    match (east.then_some(dx > 0), north.then_some(dz < 0)) {
        (Some(true), Some(true)) => "to the north-east",
        (Some(true), Some(false)) => "to the south-east",
        (Some(false), Some(true)) => "to the north-west",
        (Some(false), Some(false)) => "to the south-west",
        (Some(true), None) => "to the east",
        (Some(false), None) => "to the west",
        (None, Some(true)) => "to the north",
        (None, _) => "to the south",
    }
}
