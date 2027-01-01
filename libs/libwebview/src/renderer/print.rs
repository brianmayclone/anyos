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

type Edges = [f64; 4];

fn edges((x, y, w, h): (i32, i32, i32, i32)) -> Edges {
    [f64::from(x), f64::from(y), f64::from(x.saturating_add(w)), f64::from(y.saturating_add(h))]
}

/// Opaque areas and when they are painted. Text below them must not be found,
/// as somebody may have blackened it.
fn covers<'a>(cmds: impl Iterator<Item = &'a DrawCmd>) -> Vec<(usize, Edges)> {
    cmds.enumerate().filter_map(|(at, cmd)| {
        let DrawKind::Rect { color } = &cmd.kind else { return None };
        if color >> 24 != 255 || cmd.opacity != 255 || cmd.rotation.is_some()
            || !cmd.masks.is_empty() || !cmd.rounded_clips.is_empty() {
            return None;
        }
        let own = edges((cmd.x, cmd.y, cmd.w, cmd.h));
        let clip = cmd.clip.map_or(own, edges);
        Some((at, [own[0].max(clip[0]), own[1].max(clip[1]), own[2].min(clip[2]), own[3].min(clip[3])]))
    }).collect()
}

/// Whether a letter from `x` to `next` is below something painted after `at`.
fn covered(covers: &[(usize, Edges)], at: usize, (x, next): (f64, f64), baseline: f64, size: f64) -> bool {
    let first = covers.partition_point(|c| c.0 <= at);
    covers[first..].iter().any(|(_, c)| c[0] <= x && next <= c[2] && c[1] <= baseline - size * 0.7 && baseline <= c[3])
}

/// The text of a page that is printed as a picture, so that it is still found.
fn words(cmd: &DrawCmd, page: &mut Page, (top, bottom): (i32, i32), hidden: impl Fn((f64, f64), f64) -> bool) -> Option<()> {
    let DrawKind::Text { color, font_id, font_size, text, .. } = &cmd.kind else { return Some(()) };
    if color >> 24 == 0 || cmd.opacity == 0 || cmd.rotation.is_some() || text.is_empty() {
        return Some(());
    }
    let ascent = libfont_client::ascent(*font_id, font_size.face()).map_or(font_size.in_pixels() * 0.8, f64::from);
    let baseline = f64::from(cmd.src_y) + ascent;
    // A line between two pages belongs to one of them.
    if baseline < f64::from(top) || baseline >= f64::from(bottom) {
        return Some(());
    }
    // Masks and round clips that lie elsewhere leave nothing of it.
    let own = edges((cmd.x, cmd.y, cmd.w, cmd.h));
    let apart = |rect| {
        let other = edges(rect);
        other[2] <= own[0] || own[2] <= other[0] || other[3] <= own[1] || own[3] <= other[1]
    };
    if cmd.masks.iter().any(|m| m.joins.is_none() && apart(m.clip_rect))
        || cmd.rounded_clips.iter().any(|c| !c.exclude && c.inverse.is_none() && apart(c.rect)) {
        return Some(());
    }
    let (left, right) = match cmd.clip {
        Some((_, y, _, h)) if cmd.y.saturating_add(cmd.h) <= y || cmd.y >= y.saturating_add(h) => return Some(()),
        Some((x, _, w, _)) => (f64::from(x), f64::from(x.saturating_add(w))),
        None => (f64::MIN, f64::MAX),
    };
    let place = |at: usize| f64::from(cmd.src_x) + if text.len() <= MEASURED {
        f64::from(DisplayList::run_prefix_width(&cmd.kind, text, at))
    } else {
        f64::from(cmd.src_w) * at as f64 / text.len() as f64
    };
    let mut letters = Vec::new();
    let mut end = 0.;
    for (at, letter) in text.char_indices() {
        let (x, next) = (place(at), place(at + letter.len_utf8()));
        if x >= left && x < right && !hidden((x, next), baseline) {
            letters.push((if letter.is_control() { ' ' } else { letter }, x));
            end = next;
        }
    }
    page.words(*font_id, &letters, end, baseline - f64::from(top), font_size.in_pixels())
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
    if !list.cmds.iter().filter(visible).all(|cmd| simple(cmd, page)) {
        let mut pixels = alloc::vec![background; width as usize * height as usize];
        let mut y = top;
        while y < bottom {
            // tile_commands indexes by the row containing the first pixel.
            let rows = (bottom - y).min(256 - y % 256);
            let at = (y - top) as usize * width as usize;
            list.rasterize_tile(images, pixels[at..].as_mut_ptr(), width, rows as u32, y, y + rows);
            y += rows;
        }
        let covers = covers(list.cmds.iter());
        for (at, cmd) in list.cmds.iter().enumerate().filter(|(_, cmd)| visible(cmd)) {
            words(cmd, page, (top, bottom), |ends, baseline| match &cmd.kind {
                DrawKind::Text { font_size, .. } => covered(&covers, at, ends, baseline, font_size.in_pixels()),
                _ => false,
            })?;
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
