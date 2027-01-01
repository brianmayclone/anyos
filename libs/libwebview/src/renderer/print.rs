//! Reuse the screen paint order. Unsupported effects need the same backdrop
//! as on screen, so composite the selected page as a unit in that case.
use super::{DisplayList, DrawCmd, DrawKind, ImageCache, LayoutBox};
use alloc::vec::Vec;
use libprint::pages::Page;

fn simple(cmd: &DrawCmd, page: &mut Page) -> bool {
    if cmd.rotation.is_some() || cmd.clip.is_some() || cmd.opacity != 255 || cmd.colors.is_some()
        || !cmd.masks.is_empty() || !cmd.rounded_clips.is_empty() {
        return false;
    }
    match &cmd.kind {
        DrawKind::Rect { color } => color >> 24 == 255,
        DrawKind::Text { color, font_id, font_size, scale_x_percent: 100, letter_spacing: 0, synthesis, text, visual: None, .. } => {
            // Single-character outlines cannot reproduce shaping or joined
            // glyphs. Bound prefix measurements and keep such runs intact.
            color >> 24 == 255 && !synthesis.bold && !synthesis.italic
                && text.len() <= 256 && text.is_ascii() && !text.contains("fi") && !text.contains("fl")
                && !text.contains("ff") && !crate::is_ahem_font_id(*font_id)
                && libfont_client::ascent(*font_id, font_size.face()).is_some()
                && text.chars().all(|c| c == ' ' || page.has_outline(*font_id, c))
        }
        _ => false,
    }
}

/// Longer runs are not measured letter by letter.
const MEASURED: usize = 1024;

/// Text painted over other text needs a picture of its own. Deeper piles are
/// left out.
const PILED: usize = 8;

/// A weaker trace of a letter cannot be read.
const SEEN: u8 = 12;

/// Left, top, right, bottom.
type Edges = [i32; 4];

fn round(value: f64) -> i32 {
    let cut = (value + 0.5) as i32;
    if f64::from(cut) > value + 0.5 { cut - 1 } else { cut }
}

fn meet(a: Edges, b: Edges) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

fn edges(cmd: &DrawCmd) -> Edges {
    [cmd.x, cmd.y, cmd.x.saturating_add(cmd.w), cmd.y.saturating_add(cmd.h)]
}

/// The baseline of a text and the area from there to the top of its capitals,
/// where every letter leaves a trace.
fn band(cmd: &DrawCmd) -> Option<(f64, Edges)> {
    let DrawKind::Text { font_id, font_size, .. } = &cmd.kind else { return None };
    let ascent = libfont_client::ascent(*font_id, font_size.face()).map_or(font_size.in_pixels() * 0.8, f64::from);
    let baseline = f64::from(cmd.src_y) + ascent;
    let low = round(baseline);
    let high = round(baseline - font_size.in_pixels() * 0.7 - 0.5);
    Some((baseline, [cmd.src_x, high.min(low - 1), cmd.src_x.saturating_add(cmd.src_w), low]))
}

/// Whether a filled area lies over text. Its outlines would still be in the
/// file below it. Lines through and under text are thinner.
fn blackened(cmds: &[&DrawCmd]) -> bool {
    cmds.iter().enumerate().any(|(at, cmd)| band(cmd).is_some_and(|(_, text)| {
        cmds[at + 1..].iter().any(|over| {
            let over_it = edges(over);
            matches!(over.kind, DrawKind::Rect { .. }) && meet(over_it, text)
                && (over_it[3].min(text[3]) - over_it[1].max(text[1])) * 3 > text[3] - text[1]
        })
    }))
}

/// Text of the page in groups that do not touch each other.
fn groups(cmds: &[DrawCmd], (top, bottom): (i32, i32)) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<(usize, Edges, Edges)>> = Vec::new();
    for (at, cmd) in cmds.iter().enumerate() {
        let DrawKind::Text { color, text, .. } = &cmd.kind else { continue };
        let Some((baseline, band)) = band(cmd) else { continue };
        // A line between two pages belongs to one of them.
        if color >> 24 == 0 || cmd.opacity == 0 || cmd.rotation.is_some() || text.is_empty()
            || baseline < f64::from(top) || baseline >= f64::from(bottom)
            // Nobody reads through a blur, although traces are left.
            || cmds[at + 1..].iter().any(|over| matches!(over.kind, DrawKind::BackdropBlur { .. }) && meet(edges(over), band)) {
            continue;
        }
        let whole = edges(cmd);
        let free = groups.iter().position(|group| {
            !group.iter().any(|(_, other, its_band)| meet(whole, *its_band) || meet(*other, band))
        });
        match free {
            Some(group) => groups[group].push((at, whole, band)),
            None if groups.len() < PILED => groups.push(alloc::vec![(at, whole, band)]),
            None => {}
        }
    }
    groups.into_iter().map(|group| group.into_iter().map(|(at, ..)| at).collect()).collect()
}

/// A page as a picture, with the text that is really seen on it. Whatever
/// covers, clips or masks a letter, without it the picture is the same.
struct Shot<'a> {
    with: &'a [u32],
    without: &'a [u32],
    width: i32,
    top: i32,
}

impl Shot<'_> {
    fn seen(&self, [left, top, right, bottom]: Edges) -> bool {
        let height = (self.with.len() / self.width as usize) as i32;
        let (left, right) = (left.clamp(0, self.width), right.clamp(0, self.width));
        (top.saturating_sub(self.top).max(0)..bottom.saturating_sub(self.top).min(height)).any(|y| {
            let row = (y * self.width) as usize;
            let part = row + left as usize..row + right.max(left) as usize;
            self.with[part.clone()].iter().zip(&self.without[part]).any(|(a, b)| {
                a.to_le_bytes().iter().zip(b.to_le_bytes()).take(3).any(|(a, b)| a.abs_diff(b) >= SEEN)
            })
        })
    }

    /// Whether the whole text is seen. Its letters may be in another order.
    fn all_seen(&self, [left, top, right, bottom]: Edges) -> bool {
        // Wider than a space.
        let step = (bottom - top).max(1) * 3 / 2;
        let parts = ((right - left) / step).max(1);
        (0..parts).all(|n| {
            let from = left + n * step;
            self.seen([from, top, if n + 1 == parts { right } else { from + step }, bottom])
        })
    }

    fn words(&self, cmd: &DrawCmd, page: &mut Page) -> Option<()> {
        let DrawKind::Text { font_id, font_size, scale_x_percent, letter_spacing, text, visual, .. } = &cmd.kind else { return Some(()) };
        let (baseline, band) = band(cmd)?;
        let measured = text.len() <= MEASURED;
        // Whole pixels would tear words in small type apart.
        let fine = *scale_x_percent == 100 && !crate::is_ahem_font_id(*font_id);
        let place = |at: usize| f64::from(cmd.src_x) + if !measured {
            f64::from(cmd.src_w) * at as f64 / text.len() as f64
        } else if fine {
            let (advance, _) = libfont_client::measure_fine(*font_id, font_size.face(), &text[..at]);
            f64::from(advance) / 256. + f64::from(crate::layout::letter_spacing_extent(*letter_spacing, &text[..at]))
        } else {
            f64::from(DisplayList::run_prefix_width(&cmd.kind, text, at))
        };
        let letters: Vec<(char, f64, f64)> = text.char_indices()
            .map(|(at, letter)| (letter, place(at), place(at + letter.len_utf8()))).collect();
        let whole = (visual.is_some() || !measured).then(|| self.all_seen(band));
        // Blanks, marks and low lines leave no trace: they go with their neighbours.
        let seen: Vec<Option<bool>> = letters.iter().map(|&(letter, x, next)| whole.or_else(|| {
            let (x, next) = (round(x), round(next));
            (!letter.is_whitespace() && !letter.is_control() && letter != '_' && next > x)
                .then(|| self.seen([x, band[1], next, band[3]]))
        })).collect();
        let mut after = alloc::vec![true; seen.len()];
        let mut state = true;
        for (slot, seen) in after.iter_mut().zip(&seen).rev() {
            state = seen.unwrap_or(state);
            *slot = state;
        }
        let (mut found, mut end, mut before) = (Vec::new(), 0., true);
        for ((&(letter, x, next), seen), after) in letters.iter().zip(&seen).zip(after) {
            before = seen.unwrap_or(before);
            if before && after {
                found.push((if letter.is_control() { ' ' } else { letter }, x));
                end = next;
            }
        }
        if found.is_empty() {
            return Some(());
        }
        page.words(*font_id, &found, end, baseline - f64::from(self.top), font_size.in_pixels())
    }
}

fn picture(list: &DisplayList, images: &ImageCache, width: u32, background: u32, (top, bottom): (i32, i32)) -> Vec<u32> {
    let mut pixels = alloc::vec![background; width as usize * (bottom - top) as usize];
    let mut y = top;
    while y < bottom {
        // tile_commands indexes by the row containing the first pixel.
        let rows = (bottom - y).min(256 - y % 256);
        let at = (y - top) as usize * width as usize;
        list.rasterize_tile(images, pixels[at..].as_mut_ptr(), width, rows as u32, y, y + rows);
        y += rows;
    }
    pixels
}

pub(crate) fn paint(
    root: &LayoutBox, images: &ImageCache, page: &mut Page, width: u32,
    background: u32, (top, bottom): (i32, i32),
) -> Option<()> {
    let mut list = DisplayList::new();
    list.headless = true;
    list.rebuild(root, Some((top, bottom)));
    let height = bottom - top;
    let visible = |cmd: &&DrawCmd| cmd.y < bottom && cmd.y.saturating_add(cmd.h) > top;
    let shown: Vec<&DrawCmd> = list.cmds.iter().filter(visible).collect();
    if !shown.iter().all(|cmd| simple(cmd, page)) || blackened(&shown) {
        let pixels = picture(&list, images, width, background, (top, bottom));
        for group in groups(&list.cmds, (top, bottom)) {
            // An empty clip leaves the text out.
            let clips: Vec<_> = group.iter().map(|&at| list.cmds[at].clip.replace((0, 0, 0, 0))).collect();
            let without = picture(&list, images, width, background, (top, bottom));
            for (&at, clip) in group.iter().zip(clips) {
                list.cmds[at].clip = clip;
            }
            let shot = Shot { with: &pixels, without: &without, width: width as i32, top };
            for at in group {
                shot.words(&list.cmds[at], page)?;
            }
        }
        return page.bitmap(&pixels, width as usize, height as usize);
    }
    page.rectangle(0, 0, width as i32, height, background)?;
    for cmd in list.cmds.iter().filter(visible) {
        match &cmd.kind {
            DrawKind::Rect { color } => {
                let start = cmd.y.max(top);
                page.rectangle(cmd.x, start - top, cmd.w, cmd.y.saturating_add(cmd.h).min(bottom) - start, *color)?;
            }
            DrawKind::Text { font_id, font_size, color, text, .. } => {
                let size = font_size.face();
                let baseline = f64::from(cmd.src_y) - f64::from(top) + f64::from(libfont_client::ascent(*font_id, size)?);
                let place = |to: usize| {
                    let (advance, _) = libfont_client::measure_fine(*font_id, size, &text[..to]);
                    f64::from(cmd.src_x) + f64::from(advance) / 256.
                };
                let letters: Vec<(char, f64)> = text.char_indices().map(|(at, letter)| (letter, place(at))).collect();
                page.words(*font_id, &letters, place(text.len()), baseline, font_size.in_pixels())?;
                for (letter, x) in letters.into_iter().filter(|l| l.0 != ' ') {
                    page.letter(*font_id, letter, font_size.in_pixels(), x, baseline, *color)?;
                }
            }
            _ => return None,
        }
    }
    Some(())
}
