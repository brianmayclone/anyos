// SPDX-License-Identifier: MIT
//! Slide changes. Office 2010 durations give exact milliseconds alongside
//! the three speed classes understood by earlier readers.
use alloc::string::ToString;
use libopc::{
    xml::{Reader, Tag, Writer},
    Error,
};
use libslides::{Effect, Transition, Way};

pub const P14: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
pub const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

fn flag(value: Option<&str>, default: bool, lost: &mut bool) -> bool {
    match value {
        Some("true" | "1") => true,
        Some("false" | "0") => false,
        None => default,
        _ => {
            *lost = true;
            default
        }
    }
}

fn ms(value: Option<&str>, lost: &mut bool) -> Option<u32> {
    let n = value?.parse().ok();
    *lost |= n.is_none();
    n
}

fn effect(t: &Tag, lost: &mut bool) -> Option<Effect> {
    let way = || match t.attr("", "dir").unwrap_or("l") {
        "l" => Some(Way::Left),
        "r" => Some(Way::Right),
        "u" => Some(Way::Up),
        "d" => Some(Way::Down),
        _ => None,
    };
    Some(match t.key() {
        ("p", "push") => Effect::Push(way()?),
        ("p", "wipe") => Effect::Wipe(way()?),
        ("p", "cover") => Effect::Cover(way()?),
        ("p", "pull") => Effect::Uncover(way()?),
        ("p", "fade") => Effect::Fade { black: flag(t.attr("", "thruBlk"), false, lost) },
        ("p", "cut") => {
            if flag(t.attr("", "thruBlk"), false, lost) {
                *lost = true;
            }
            Effect::None
        }
        ("p", "zoom") if t.attr("", "dir").unwrap_or("out") == "out" => Effect::Zoom,
        _ => return None,
    })
}

pub fn read(r: &mut Reader, tag: &Tag, lost: &mut bool) -> Result<Transition, Error> {
    let speed = match tag.attr("", "spd").unwrap_or("fast") {
        "slow" => 2000,
        "med" => 1000,
        "fast" => 500,
        _ => {
            *lost = true;
            500
        }
    };
    let mut change = Transition {
        time: ms(tag.attr("p14", "dur"), lost).unwrap_or(speed),
        after: ms(tag.attr("", "advTm"), lost),
        on_click: flag(tag.attr("", "advClick"), true, lost),
        ..Transition::default()
    };
    let mut seen = false;
    r.children::<Error>(|_, t| {
        if let Some(e) = effect(&t, lost) {
            if !seen {
                change.effect = e;
            }
            *lost |= seen;
            seen = true;
        } else {
            // Includes sound actions and unsupported extension effects.
            *lost = true;
        }
        Ok(())
    })?;
    Ok(change)
}

pub fn write(w: &mut Writer, change: Transition) {
    if change == Transition::default() {
        return;
    }
    w.start("p:transition");
    w.attr("xmlns:mc", MC);
    w.attr("xmlns:p14", P14);
    w.attr("mc:Ignorable", "p14");
    w.attr(
        "spd",
        match change.time {
            0..=749 => "fast",
            750..=1499 => "med",
            _ => "slow",
        },
    );
    w.attr("p14:dur", &change.time.to_string());
    if !change.on_click {
        w.attr("advClick", "0");
    }
    if let Some(ms) = change.after {
        w.attr("advTm", &ms.to_string());
    }
    let mut directional = |name, way| {
        let dir = match way {
            Way::Left => "l",
            Way::Right => "r",
            Way::Up => "u",
            Way::Down => "d",
        };
        w.empty(name, &[("dir", dir)]);
    };
    match change.effect {
        Effect::Push(d) => directional("p:push", d),
        Effect::Wipe(d) => directional("p:wipe", d),
        Effect::Cover(d) => directional("p:cover", d),
        Effect::Uncover(d) => directional("p:pull", d),
        Effect::Fade { black } => w.empty("p:fade", &[("thruBlk", if black { "1" } else { "0" })]),
        Effect::Zoom => w.empty("p:zoom", &[("dir", "out")]),
        Effect::None | Effect::Fly(_) => {}
    }
    w.end();
}

/// PowerPoint wraps newer effects with a traditional fallback. Only select a
/// choice whose transition we can model, never apply both branches.
pub fn alternate(r: &mut Reader, lost: &mut bool) -> Result<Option<Transition>, Error> {
    let mut choice = None;
    let mut fallback = None;
    let mut partial = None;
    r.children::<Error>(|r, branch| {
        let is_fallback = match branch.key() {
            ("mc", "Choice") => false,
            ("mc", "Fallback") => true,
            _ => return Ok(()),
        };
        let requires = branch.attr("", "Requires").unwrap_or("").trim();
        let supported = is_fallback
            || (!requires.is_empty()
                && requires.split_ascii_whitespace().all(|prefix| r.namespace(prefix) == Some(P14)));
        r.children::<Error>(|r, t| {
            if t.key() == ("p", "transition") {
                if !supported {
                    *lost = true;
                    return Ok(());
                }
                let mut unsupported = false;
                let transition = read(r, &t, &mut unsupported)?;
                if is_fallback {
                    fallback = Some(transition);
                } else if unsupported {
                    partial.get_or_insert(transition);
                } else {
                    choice.get_or_insert(transition);
                }
                *lost |= unsupported;
            }
            Ok(())
        })
    })?;
    Ok(choice.or(fallback).or(partial))
}
