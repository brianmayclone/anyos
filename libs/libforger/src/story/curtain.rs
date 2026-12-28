//! When which part of the end is seen: the title, line after line, then who
//! made the game. Rules only.

/// Milliseconds it is dark, the title stays, and one line stays.
const DARK: u32 = 2500;
const TITLE: u32 = 7000;
const LINE: u32 = 7500;
const FADES: u32 = 900;
/// How long the names roll by.
const ROLLS: u32 = 26000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Title,
    Line(usize),
    /// How far the names have rolled, 0 to 1.
    Names(f32),
}

/// What is shown so long after the start, and how clearly. Nothing once it
/// is over.
pub fn part(since: u32, lines: usize) -> Option<(Part, f32)> {
    let show = |t: u32, long: u32| (t.min(long - t) as f32 / FADES as f32).min(1.0);
    if since < DARK + TITLE {
        return Some((Part::Title, if since < DARK { 0.0 } else { show(since - DARK, TITLE) }));
    }
    let t = since - DARK - TITLE;
    if t < LINE * lines as u32 {
        return Some((Part::Line((t / LINE) as usize), show(t % LINE, LINE)));
    }
    let t = t - LINE * lines as u32;
    (t < ROLLS).then(|| (Part::Names(t as f32 / ROLLS as f32), show(t, ROLLS)))
}

/// How dark the picture is meanwhile, 0 to 1.
pub fn dark(since: u32) -> f32 {
    let t = since as f32 / DARK as f32;
    if t < 1.0 { (t * 3.0).min(1.0) } else { (2.0 - t).clamp(0.0, 1.0) }
}
