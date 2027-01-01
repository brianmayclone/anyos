// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The six looks. Each has its own first slide and its own section slide, the layouts
//! between them share their places.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::length::POINT;
use libdocument::{Align, Length};

use super::parts::{body, fitting, layout, place, plain, text, title, Maker};
use crate::ink::{Ink, Slot, Theme};
use crate::model::{Layout, LayoutKind, Master};
use crate::shape::{Fill, Gradient, RoleKind};
use crate::text::{Anchor, Levels};

type Area = (Length, Length, Length, Length);

const TEXT: Ink = Ink::theme(Slot::Text);
const QUIET: Ink = TEXT.lighter(50, 50);
const GROUND: Ink = Ink::theme(Slot::Ground);
const GROUND2: Ink = Ink::theme(Slot::Ground2);
const ACCENT: Ink = Ink::theme(Slot::Accent1);
const SECOND: Ink = Ink::theme(Slot::Accent2);
const THIRD: Ink = Ink::theme(Slot::Accent3);

/// What makes one template different from the others.
struct Look {
    name: &'static str,
    /// In the order of [`Slot`].
    colours: [u32; 12],
    heading: &'static str,
    body: &'static str,
    ground: Fill,
    title: Levels,
    quiet: Ink,
    /// Behind every slide.
    master: Maker,
    /// Below the title of slides that have it at the top.
    under: fn(Maker) -> Maker,
    first: First,
    section: First,
}

/// A slide with few words: its design, and where title and subtitle stand.
struct First {
    ground: Option<Fill>,
    design: Maker,
    title: (Area, u16, Ink, Align),
    subtitle: (Area, u16, Ink, Align),
}

pub fn master(number: usize, list: usize) -> Master {
    let look = match number {
        1 => night(),
        2 => paper(),
        3 => colour(),
        4 => horizon(),
        5 => blueprint(),
        _ => clear(),
    };
    build(look, list)
}

const TITLE: Area = place(83, 50, 1167, 115);
const BODY: Area = place(83, 185, 1167, 470);

fn build(look: Look, list: usize) -> Master {
    let quiet = look.quiet;
    let shapes = look.master
        .hold("Title", RoleKind::Title, 0, Some(TITLE), fitting(Anchor::Bottom))
        .hold("Text", RoleKind::Body, 1, Some(BODY), fitting(Anchor::Top))
        .foot(quiet, 692);
    let few = |f: First, name: &str, kind: LayoutKind| {
        let (role, second) = if kind == LayoutKind::Title { (RoleKind::CentredTitle, RoleKind::Subtitle) } else { (RoleKind::Title, RoleKind::Body) };
        let big = text(Some(super::parts::first(f.title.1, Some(f.title.2), Some(f.title.3))), Some(Anchor::Bottom));
        let small = text(Some(plain(f.subtitle.1, Some(f.subtitle.2), Some(f.subtitle.3))), Some(Anchor::Top));
        layout(name, kind, f.ground, false, f.design.hold("Title", role, 0, Some(f.title.0), big).hold("Subtitle", second, 1, Some(f.subtitle.0), small))
    };
    let head = || (look.under)(Maker::new()).hold("Title", RoleKind::Title, 0, None, text(None, None));
    let side = |x: i64| Some(place(x, 185, 563, 470));
    let layouts: Vec<Rc<Layout>> = alloc::vec![
        few(look.first, "Title Slide", LayoutKind::Title),
        layout("Title and Content", LayoutKind::TitleBody, None, true, head().hold("Content", RoleKind::Object, 1, None, text(None, None))),
        few(look.section, "Section Header", LayoutKind::Section),
        layout("Two Content", LayoutKind::TwoBodies, None, true, head()
            .hold("Content left", RoleKind::Object, 1, side(83), text(None, None))
            .hold("Content right", RoleKind::Object, 2, side(687), text(None, None))),
        layout("Picture with Caption", LayoutKind::PictureText, None, true, Maker::new()
            .hold("Title", RoleKind::Title, 0, Some(place(83, 120, 480, 160)), text(Some(super::parts::first(32, None, None)), Some(Anchor::Bottom)))
            .hold("Text", RoleKind::Body, 2, Some(place(83, 295, 480, 340)), text(Some(plain(20, None, None)), None))
            .hold("Picture", RoleKind::Picture, 1, Some(place(633, 75, 617, 590)), text(Some(plain(18, Some(quiet), Some(Align::Centre))), Some(Anchor::Middle)))),
        layout("Title Only", LayoutKind::TitleOnly, None, true, head()),
        layout("Blank", LayoutKind::Blank, None, true, Maker::new()),
    ];
    Master {
        name: String::from(look.name),
        theme: Theme { name: String::from(look.name), colours: look.colours, heading: Rc::from(look.heading), body: Rc::from(look.body) },
        ground: look.ground,
        shapes: shapes.shapes,
        title: look.title,
        body: body(list),
        other: Levels::default(),
        layouts,
        kept: Vec::new(),
    }
}

fn gradient(turn: Option<i32>, stops: &[(u16, Ink)]) -> Fill {
    Fill::Gradient(Gradient { stops: stops.to_vec(), turn: turn.map(|t| t * 60_000) })
}

/// White, large black titles, one short line in the first colour.
fn clear() -> Look {
    Look {
        name: "Plain White",
        colours: [0x1D1D1F, 0xFFFFFF, 0x3A3F47, 0xF4F5F7, 0x257DE0, 0xF47230, 0x00B894, 0xF2A600, 0x6A4CE2, 0xEC4647, 0x0B57D0, 0x6A4CE2],
        heading: "Inter",
        body: "Inter",
        ground: Fill::Even(GROUND),
        title: title(40, true),
        quiet: QUIET,
        master: Maker::new(),
        under: |design| design,
        first: First {
            ground: None,
            design: Maker::new().form("roundRect", place(93, 222, 70, 8), Fill::Even(ACCENT)),
            title: (place(83, 240, 1100, 175), 66, TEXT, Align::Left),
            subtitle: (place(83, 430, 1000, 110), 26, QUIET, Align::Left),
        },
        section: First {
            ground: Some(Fill::Even(GROUND2)),
            design: Maker::new().form("roundRect", place(93, 272, 70, 8), Fill::Even(ACCENT)),
            title: (place(83, 290, 1100, 125), 52, TEXT, Align::Left),
            subtitle: (place(83, 425, 1000, 100), 22, QUIET, Align::Left),
        },
    }
}

/// Nearly black with a glow in the corner.
fn night() -> Look {
    let glow = gradient(Some(60), &[(0, Ink::rgb(0x0B0D14)), (600, Ink::rgb(0x11142A)), (1000, Ink::rgb(0x2A1F5C))]);
    let bright = |design: Maker| design
        .form("ellipse", place(900, -260, 720, 720), Fill::Even(ACCENT.clear(40)))
        .form("ellipse", place(1010, -150, 500, 500), Fill::Even(SECOND.clear(56)));
    Look {
        name: "Night",
        colours: [0xF5F6FA, 0x0F111A, 0xC5C9DA, 0x1C2033, 0x8B7BFF, 0x3DC8F5, 0xFF7AB6, 0xFFC857, 0x5BE0A6, 0xFF7B72, 0x8AB4FF, 0xB9A5FF],
        heading: "Inter",
        body: "Inter",
        ground: Fill::Even(GROUND),
        title: title(38, true),
        quiet: Ink::theme(Slot::Text2).lighter(75, 0),
        master: Maker::new(),
        under: |design| design,
        first: First {
            ground: Some(glow.clone()),
            design: bright(Maker::new()),
            title: (place(83, 215, 1000, 190), 64, TEXT, Align::Left),
            subtitle: (place(83, 420, 900, 110), 26, Ink::theme(Slot::Text2), Align::Left),
        },
        section: First {
            ground: Some(glow),
            design: Maker::new().form("roundRect", place(83, 300, 9, 150), Fill::Even(ACCENT)),
            title: (place(115, 285, 1050, 95), 48, TEXT, Align::Left),
            subtitle: (place(115, 385, 1000, 90), 22, Ink::theme(Slot::Text2), Align::Left),
        },
    }
}

/// Warm paper and a book font.
fn paper() -> Look {
    let frame = |design: Maker| design
        .rule(place(583, 250, 167, 0), ACCENT, 2 * POINT)
        .rule(place(50, 50, 1233, 0), TEXT.clear(90), POINT / 2)
        .rule(place(50, 700, 1233, 0), TEXT.clear(90), POINT / 2);
    Look {
        name: "Paper",
        colours: [0x2B2622, 0xFBF7F0, 0x5C5148, 0xF1E9DC, 0xB4532A, 0x2F5D62, 0xC89B3C, 0x7A8450, 0x8C4A5B, 0x4A6FA5, 0x8A3B12, 0x6B4E71],
        heading: "EB Garamond",
        body: "EB Garamond",
        ground: Fill::Even(GROUND),
        title: title(46, false),
        quiet: Ink::theme(Slot::Text2),
        master: Maker::new(),
        under: |design| design.rule(place(93, 172, 1147, 0), ACCENT, POINT),
        first: First {
            ground: None,
            design: frame(Maker::new()),
            title: (place(133, 270, 1067, 130), 72, TEXT, Align::Centre),
            subtitle: (place(200, 415, 933, 100), 28, Ink::theme(Slot::Text2), Align::Centre),
        },
        section: First {
            ground: Some(Fill::Even(GROUND2)),
            design: Maker::new().rule(place(583, 400, 167, 0), ACCENT, 2 * POINT),
            title: (place(133, 255, 1067, 125), 58, TEXT, Align::Centre),
            subtitle: (place(200, 420, 933, 100), 26, Ink::theme(Slot::Text2), Align::Centre),
        },
    }
}

/// Large plain areas in strong colours.
fn colour() -> Look {
    Look {
        name: "Vivid",
        colours: [0x1B1B2F, 0xFFFFFF, 0x46465E, 0xFFF4E8, 0xFF5A5F, 0x1B9AAA, 0xFFC43D, 0x06A77D, 0x5F4BB6, 0xEF476F, 0xC8323A, 0x5F4BB6],
        heading: "Inter",
        body: "Inter",
        ground: Fill::Even(GROUND),
        title: title(40, true),
        quiet: QUIET,
        master: Maker::new().block(place(0, 0, 28, 750), Fill::Even(ACCENT)),
        under: |design| design,
        first: First {
            ground: Some(Fill::Even(ACCENT)),
            design: Maker::new()
                .form("ellipse", place(930, 330, 560, 560), Fill::Even(THIRD))
                .form("rtTriangle", place(700, 470, 280, 280), Fill::Even(SECOND))
                .form("ellipse", place(1120, 90, 130, 130), Fill::Even(GROUND)),
            title: (place(83, 110, 950, 215), 70, GROUND, Align::Left),
            subtitle: (place(83, 340, 700, 120), 26, GROUND, Align::Left),
        },
        section: First {
            ground: Some(Fill::Even(SECOND)),
            design: Maker::new().form("ellipse", place(1010, 440, 480, 480), Fill::Even(THIRD)),
            title: (place(83, 260, 1000, 140), 54, GROUND, Align::Left),
            subtitle: (place(83, 410, 850, 100), 24, GROUND, Align::Left),
        },
    }
}

/// A sky in the evening, with hills.
fn horizon() -> Look {
    let sky = gradient(Some(90), &[(0, Ink::rgb(0x16325C)), (550, Ink::rgb(0x2F7FB5)), (1000, Ink::rgb(0xF6C177))]);
    Look {
        name: "Horizon",
        colours: [0x16263D, 0xFFFFFF, 0x40556E, 0xEEF5FA, 0x1F77B4, 0xF2994A, 0x2A9D8F, 0xE9C46A, 0x7B6FC9, 0xD9534F, 0x1463A0, 0x7B6FC9],
        heading: "Inter",
        body: "Inter",
        ground: Fill::Even(GROUND),
        title: title(38, true),
        quiet: QUIET,
        master: Maker::new().block(place(0, 0, 1334, 16), gradient(Some(0), &[(0, Ink::rgb(0x16325C)), (600, ACCENT), (1000, SECOND)])),
        under: |design| design,
        first: First {
            ground: Some(sky.clone()),
            design: Maker::new()
                .form("ellipse", place(-250, 560, 1000, 480), Fill::Even(Ink::rgb(0x1D4468)))
                .form("ellipse", place(430, 590, 1250, 520), Fill::Even(Ink::rgb(0x12304E))),
            title: (place(133, 130, 1067, 175), 64, GROUND, Align::Centre),
            subtitle: (place(200, 320, 933, 110), 26, GROUND, Align::Centre),
        },
        section: First {
            ground: Some(gradient(Some(0), &[(0, Ink::rgb(0x16325C)), (1000, ACCENT)])),
            design: Maker::new(),
            title: (place(83, 260, 1167, 135), 52, GROUND, Align::Left),
            subtitle: (place(83, 405, 1000, 100), 24, GROUND.clear(255), Align::Left),
        },
    }
}

/// Lines of a drawing board and letters of a typewriter.
fn blueprint() -> Look {
    let grid = |mut design: Maker| {
        let ink = TEXT.clear(20);
        for n in 1..14 {
            design = design.rule(place(n * 95 + 2, 0, 0, 750), ink, POINT / 2);
        }
        for n in 1..8 {
            design = design.rule(place(0, n * 95 - 5, 1334, 0), ink, POINT / 2);
        }
        design
    };
    Look {
        name: "Blueprint",
        colours: [0xEAF2FB, 0x12355B, 0xB7CBE0, 0x1B4677, 0xFFD166, 0x7FDBFF, 0xFF8C61, 0x9BE28A, 0xC7B8FF, 0xFF9AA2, 0xA8D8FF, 0xC7B8FF],
        heading: "JetBrains Mono",
        body: "Inter",
        ground: Fill::Even(GROUND),
        title: title(34, true),
        quiet: Ink::theme(Slot::Text2),
        master: grid(Maker::new()),
        under: |design| design.block(place(93, 168, 190, 4), Fill::Even(ACCENT)),
        first: First {
            ground: None,
            design: grid(Maker::new()).form("plus", place(1150, 80, 70, 70), Fill::Even(ACCENT)).block(place(93, 422, 380, 5), Fill::Even(ACCENT)),
            title: (place(83, 215, 1150, 195), 56, TEXT, Align::Left),
            subtitle: (place(83, 440, 1000, 110), 24, Ink::theme(Slot::Text2), Align::Left),
        },
        section: First {
            ground: Some(Fill::Even(GROUND2)),
            design: grid(Maker::new()).block(place(93, 402, 380, 5), Fill::Even(ACCENT)),
            title: (place(83, 265, 1150, 125), 46, TEXT, Align::Left),
            subtitle: (place(83, 420, 1000, 100), 22, Ink::theme(Slot::Text2), Align::Left),
        },
    }
}

