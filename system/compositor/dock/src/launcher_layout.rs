//! Places and search of the app launcher, in logical pixels. No drawing.
use alloc::string::String;
use alloc::vec::Vec;

use crate::fan_layout::{Edge, Rect, DOCK_GAP};

pub const PAD: i32 = 20;
pub const CELL: (i32, i32) = (116, 112);
pub const ICON: i32 = 56;
pub const SEARCH_H: i32 = 40;
pub const HEADER_H: i32 = 36;
const GAP: i32 = 12;
const EDGE: i32 = 12;
const MENU_BAR: i32 = 28;
const TALLEST: i32 = 720;
/// Room the pointer needs beside the rounded corner.
const CORNER: i32 = 50;

pub struct Frame {
    pub panel: Rect,
    /// Where the pointer to the icon sits on the side of the Dock, from the
    /// left or upper corner of the panel.
    pub pointer: Option<i32>,
    pub search: Rect,
    /// The part of the panel in which the programs scroll.
    pub view: Rect,
    pub columns: usize,
}

/// Only subfolders of the system catalog are launcher sections. Personal
/// apps appear at the top level, without their storage path as a heading.
pub fn bundle_parts(path: &str) -> (&str, &str) {
    if let Some(inner) = path.strip_prefix("/Applications/") {
        inner.rsplit_once('/').unwrap_or(("", inner))
    } else {
        ("", path.rsplit('/').next().unwrap_or(path))
    }
}

/// The titles of all programs. Where several have the same name, those made
/// for another system also say for which one.
pub fn tell_apart(programs: &[(&str, &str)]) -> Vec<String> {
    let same = |a: &str, b: &str| fold(a) == fold(b);
    programs.iter().map(|&(name, made_for)| {
        let shared = programs.iter().filter(|other| same(other.0, name)).count() > 1;
        if shared && !made_for.is_empty() { alloc::format!("{name} ({made_for})") } else { name.into() }
    }).collect()
}

pub fn columns(edge: Edge, inset: i32, screen: (i32, i32)) -> usize {
    let free = screen.0 - 2 * EDGE - if edge == Edge::Bottom { 0 } else { inset + DOCK_GAP - EDGE };
    ((free.min(screen.0 * 3 / 4) - 2 * PAD) / CELL.0).clamp(1, 7) as usize
}

/// The launcher covers a part of the screen next to the Dock. `content` is the
/// height of the complete list, so that searching never resizes the panel.
/// `icon` is the centre of the launcher along the Dock, if it is shown.
pub fn frame(edge: Edge, inset: i32, screen: (i32, i32), content: i32, icon: Option<i32>) -> Frame {
    let columns = columns(edge, inset, screen);
    let w = columns as i32 * CELL.0 + 2 * PAD;
    let room = screen.1 - MENU_BAR - 2 * EDGE - if edge == Edge::Bottom { inset + DOCK_GAP - EDGE } else { 0 };
    let head = PAD + SEARCH_H + GAP;
    let h = (head + content).min(room.min(screen.1 * 3 / 4).min(TALLEST)).max(head + CELL.1);
    // In the middle, unless the pointer would miss its icon.
    let near = |start: i32, length: i32, first: i32, last: i32| match icon {
        Some(at) => start.min(at - CORNER).max(at + CORNER - length).min(last - length).max(first),
        None => start,
    };
    let upright = near(MENU_BAR + (screen.1 - MENU_BAR - h) / 2, h, MENU_BAR + EDGE / 2, screen.1 - EDGE);
    let across = near((screen.0 - w) / 2, w, EDGE, screen.0 - EDGE);
    let (x, y) = match edge {
        Edge::Bottom => (across, (screen.1 - inset - DOCK_GAP - h).max(MENU_BAR)),
        Edge::Left => (inset + DOCK_GAP, upright),
        Edge::Right => (screen.0 - inset - DOCK_GAP - w, upright),
    };
    let (start, length) = if edge == Edge::Bottom { (x, w) } else { (y, h) };
    Frame {
        // An icon in the very corner of the screen gets none.
        pointer: icon.map(|at| at - start).filter(|at| (CORNER..=length - CORNER).contains(at)),
        panel: Rect::new(x, y, w, h),
        search: Rect::new(x + PAD, y + PAD, w - 2 * PAD, SEARCH_H),
        view: Rect::new(x, y + head, w, h - head),
        columns,
    }
}

/// Cells relative to the start of the scrolled content.
pub struct Page { pub cells: Vec<Rect>, pub headers: Vec<Option<i32>>, pub height: i32 }

/// `sections` holds the number of programs and whether a title stands above.
pub fn page(sections: &[(usize, bool)], columns: usize) -> Page {
    let (mut cells, mut headers, mut y) = (Vec::new(), Vec::new(), 0);
    for &(count, titled) in sections {
        headers.push(titled.then_some(y));
        if titled { y += HEADER_H; }
        for i in 0..count {
            let (column, row) = ((i % columns) as i32, (i / columns) as i32);
            cells.push(Rect::new(PAD + column * CELL.0, y + row * CELL.1, CELL.0, CELL.1));
        }
        y += count.div_ceil(columns) as i32 * CELL.1;
    }
    Page { cells, headers, height: y + PAD / 2 }
}

/// The program an arrow key leads to. Rows can have different lengths.
pub fn step(from: Option<usize>, cells: &[Rect], dx: i32, dy: i32) -> Option<usize> {
    let last = cells.len().checked_sub(1)?;
    let Some(from) = from.filter(|i| *i <= last) else { return Some(0) };
    if dx != 0 {
        return Some((from as i32 + dx).clamp(0, last as i32) as usize);
    }
    let here = cells[from];
    let ahead = |c: &&Rect| (c.y - here.y) * dy > 0;
    let row = cells.iter().filter(ahead).map(|c| (c.y - here.y).abs()).min();
    let Some(row) = row else { return Some(from) };
    cells.iter().enumerate().filter(|(_, c)| c.y - here.y == row * dy)
        .min_by_key(|(_, c)| (c.x - here.x).abs()).map(|(i, _)| i)
}

/// The scroll position closest to the current one that shows this cell.
pub fn reveal(cell: Rect, scroll: i32, view: i32, height: i32) -> i32 {
    // The first row brings its title along.
    let top = if cell.y <= HEADER_H { 0 } else { cell.y - 8 };
    let low = cell.y + cell.h + PAD / 2 - view;
    scroll.min(top).max(low.min(top)).clamp(0, (height - view).max(0))
}

/// Lower case without accents, for comparing and sorting.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.trim().chars().flat_map(char::to_lowercase) {
        match c {
            'ä' | 'à' | 'á' | 'â' => out.push('a'),
            'ö' | 'ò' | 'ó' | 'ô' => out.push('o'),
            'ü' | 'ù' | 'ú' | 'û' => out.push('u'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'î' | 'ï' | 'ì' | 'í' => out.push('i'),
            'ç' => out.push('c'),
            'ß' => out.push_str("ss"),
            c => out.push(c),
        }
    }
    out
}

/// How well a program matches, 0 is best. All texts have to be folded.
pub fn rank(query: &str, names: &[String], keywords: &str) -> Option<u8> {
    names.iter().filter_map(|name| {
        if name == query { Some(0) }
        else if name.starts_with(query) { Some(1) }
        else if name.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(query)) { Some(2) }
        else if name.contains(query) { Some(4) }
        else { None }
    }).chain(keywords.split(',').any(|k| k.trim().starts_with(query)).then_some(3)).min()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn programs_with_one_name_say_what_they_were_made_for() {
        let programs = [("Firefox", "Linux"), ("firefox", "Android"), ("Notepad", ""), ("Notepad", "Windows"),
                        ("Thunderbird (Mac)", "Mac"), ("Geany", "Linux")];
        assert_eq!(tell_apart(&programs), ["Firefox (Linux)", "firefox (Android)", "Notepad", "Notepad (Windows)",
                                           "Thunderbird (Mac)", "Geany"]);
    }

    #[test]
    fn launcher_sections_never_expose_personal_storage_paths() {
        for path in ["/Applications/Test.app", "/System/axe/Applications/Test.app",
                     "/Users/Test/Applications/Test.app", "/Users/Applications/Applications/Test.app"] {
            assert_eq!(bundle_parts(path), ("", "Test.app"));
        }
        assert_eq!(bundle_parts("/Applications/Management/Test.app"), ("Management", "Test.app"));
    }

    const SCREENS: [(i32, i32); 5] = [(640, 480), (1024, 768), (1366, 768), (1920, 1080), (3440, 1440)];

    #[test]
    fn the_panel_stays_between_menu_bar_and_dock_on_every_edge() {
        for screen in SCREENS {
            for edge in [Edge::Bottom, Edge::Left, Edge::Right] {
                for inset in [46, 74, 154] {
                    for content in [60, 500, 4000] {
                        let long = if edge == Edge::Bottom { screen.0 } else { screen.1 };
                        for icon in [None, Some(100), Some(long * 3 / 10), Some(long / 2)] {
                        let f = frame(edge, inset, screen, content, icon);
                        let p = f.panel;
                        let (l, r, b) = match edge {
                            Edge::Bottom => (0, screen.0, screen.1 - inset),
                            Edge::Left => (inset, screen.0, screen.1),
                            Edge::Right => (0, screen.0 - inset, screen.1),
                        };
                        assert!(p.x >= l && p.x + p.w <= r && p.y >= MENU_BAR && p.y + p.h <= b, "{screen:?} {edge:?} {p:?}");
                        assert!(p.w * p.h * 100 < screen.0 * screen.1 * 75, "covers too much of {screen:?}");
                        assert!(f.view.h >= CELL.1 && f.view.y + f.view.h == p.y + p.h);
                        assert!(f.search.y + f.search.h < f.view.y);
                        assert_eq!(f.columns as i32 * CELL.0 + 2 * PAD, p.w);
                        // The pointer ends exactly at the icon.
                        let start = if edge == Edge::Bottom { p.x } else { p.y };
                        assert_eq!(f.pointer.map(|at| start + at), icon, "{screen:?} {edge:?} {p:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn sections_follow_each_other_without_overlap() {
        let p = page(&[(8, false), (0, true), (3, true)], 6);
        assert_eq!(p.headers, [None, Some(2 * CELL.1), Some(2 * CELL.1 + HEADER_H)]);
        assert_eq!(p.cells.len(), 11);
        assert_eq!(p.cells[8].y, 2 * CELL.1 + 2 * HEADER_H);
        for (i, a) in p.cells.iter().enumerate() {
            assert!(a.y + a.h <= p.height);
            assert!(p.cells[i + 1..].iter().all(|b| a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y));
        }
    }

    #[test]
    fn arrow_keys_reach_every_program_across_short_rows() {
        let cells = page(&[(8, false), (3, true)], 6).cells;
        assert_eq!(step(None, &cells, 0, 1), Some(0));
        assert_eq!(step(None, &[], 0, 1), None);
        // From the end of a full row to the last of a short one, and back.
        assert_eq!(step(Some(5), &cells, 0, 1), Some(7));
        assert_eq!(step(Some(7), &cells, 0, 1), Some(9));
        assert_eq!(step(Some(10), &cells, 0, 1), Some(10));
        assert_eq!(step(Some(8), &cells, 0, -1), Some(6));
        assert_eq!(step(Some(0), &cells, 0, -1), Some(0));
        let mut at = Some(0);
        for i in 1..cells.len() {
            at = step(at, &cells, 1, 0);
            assert_eq!(at, Some(i));
        }
        assert_eq!(step(at, &cells, 1, 0), at);
    }

    #[test]
    fn the_selection_scrolls_into_view_and_no_further() {
        let p = page(&[(60, false)], 6);
        let view = 400;
        let mut scroll = 0;
        let mut at = Some(0);
        for _ in 0..12 {
            at = step(at, &p.cells, 0, 1);
            let c = p.cells[at.unwrap()];
            scroll = reveal(c, scroll, view, p.height);
            assert!(c.y >= scroll && c.y + c.h <= scroll + view);
        }
        assert_eq!(scroll, p.height - view);
        assert_eq!(reveal(p.cells[55], scroll, view, p.height), scroll);
        assert_eq!(reveal(p.cells[0], scroll, view, p.height), 0);
        assert_eq!(reveal(p.cells[0], 0, 4000, p.height), 0);
    }

    #[test]
    fn search_knows_both_names_and_ignores_case_and_accents() {
        let names = |a: &str, b: &str| [fold(a), fold(b)];
        let monitor = names("Aktivitätsanzeige", "Activity Monitor");
        assert_eq!(rank(&fold("AKTIVITAT"), &monitor, ""), Some(1));
        assert_eq!(rank("monitor", &monitor, ""), Some(2));
        assert_eq!(rank("anzeige", &monitor, ""), Some(4));
        assert_eq!(rank("task", &monitor, "cpu, task manager"), Some(3));
        assert_eq!(rank("surf", &monitor, "cpu"), None);
        // The exact name wins over names that only contain it.
        let (exact, partial) = (names("Settings", "Settings"), names("FTP Settings", "FTP Settings"));
        assert!(rank("settings", &exact, "") < rank("settings", &partial, ""));
        assert_eq!(fold(" Größe "), "grosse");
    }
}
