// SPDX-License-Identifier: MIT
//! PresentationML timing. One effect node may contain several behaviours for
//! the same shape. Only the effect goes into the slide's playback order.
use alloc::{collections::BTreeMap, string::ToString, vec::Vec};
use libopc::{
    xml::{Event, Reader, Tag, Writer},
    Error,
};
use libslides::{Build, Effect, Kind, Part, Slide, Start, Way};

const MAX_BUILDS: usize = 10000;

// Fly-in names the starting edge, fly-out the destination. Wipe names the
// starting edge. The editor always names the direction of motion.
fn edge(way: Way, out: bool) -> &'static str {
    match (way, out) {
        (Way::Up, true) | (Way::Down, false) => "1",
        (Way::Right, true) | (Way::Left, false) => "2",
        (Way::Down, true) | (Way::Up, false) => "4",
        (Way::Left, true) | (Way::Right, false) => "8",
    }
}

// The filter describes the edge revealed first.
fn wipe(way: Way) -> &'static str {
    match way {
        Way::Left => "wipe(right)",
        Way::Right => "wipe(left)",
        Way::Up => "wipe(down)",
        Way::Down => "wipe(up)",
    }
}

fn preset(b: &Build) -> Option<(&'static str, &'static str)> {
    if b.part == Part::Stress || b.paragraph.is_some_and(|p| p > u32::MAX as usize) {
        return None;
    }
    Some(match b.effect {
        Effect::None => ("1", "0"),
        Effect::Fly(way) => ("2", edge(way, b.part == Part::Out)),
        Effect::Fade { black: false } => ("10", "0"),
        Effect::Wipe(way) => ("22", edge(way, false)),
        Effect::Zoom => ("23", if b.part == Part::In { "16" } else { "32" }),
        _ => return None,
    })
}

fn effect(t: &Tag, part: Part) -> Option<Effect> {
    let sub = t.attr("", "presetSubtype").unwrap_or("0");
    let direction = |out| [Way::Left, Way::Right, Way::Up, Way::Down].into_iter().find(|&way| edge(way, out) == sub);
    Some(match t.attr("", "presetID")? {
        "1" if sub == "0" => Effect::None,
        "2" => Effect::Fly(direction(part == Part::Out)?),
        "10" if sub == "0" => Effect::Fade { black: false },
        "22" => Effect::Wipe(direction(false)?),
        "23" if sub == "0" || sub == if part == Part::In { "16" } else { "32" } => Effect::Zoom,
        _ => return None,
    })
}

fn read_build(r: &mut Reader, node: &Tag, start: Start) -> Result<Option<Build>, Error> {
    let part = match node.attr("", "presetClass") {
        Some("entr") => Part::In,
        Some("exit") => Part::Out,
        _ => return Ok(None),
    };
    let Some(effect) = effect(node, part) else { return Ok(None) };
    let (mut shape, mut paragraph) = (None, None);
    let mut time = node.attr("", "dur").and_then(|d| d.parse::<u32>().ok());
    let mut delay = None;
    let mut hide_at = None;
    let mut in_set = false;
    let depth = r.depth();
    while r.depth() >= depth {
        let t = match r.next()? {
            Event::Start(t) => t,
            Event::End(("p", "set")) => {
                in_set = false;
                continue;
            }
            _ => continue,
        };
        match t.key() {
            ("p", "set") => in_set = true,
            ("p", "stCondLst") => {
                let mut ms = None;
                let mut valid = true;
                r.children::<Error>(|r, cond| {
                    valid &= cond.key() == ("p", "cond") && cond.attr("", "evt").is_none() && ms.is_none();
                    ms = cond.attr("", "delay").unwrap_or("0").parse::<u32>().ok();
                    valid &= ms.is_some();
                    r.children::<Error>(|_, _| {
                        valid = false;
                        Ok(())
                    })
                })?;
                let Some(ms) = ms.filter(|_| valid) else { return Ok(None) };
                // A delayed visibility change belongs to its behaviour.
                if r.depth() == depth {
                    if delay.replace(ms).is_some() {
                        return Ok(None);
                    }
                } else if ms != 0 && in_set && part == Part::Out && hide_at.is_none() {
                    hide_at = Some(ms);
                } else if ms != 0 {
                    return Ok(None);
                }
            }
            ("p", "cTn") => {
                if t.attr("", "presetID").is_some() {
                    return Ok(None);
                }
                if let Some(ms) = t.attr("", "dur").and_then(|d| d.parse::<u32>().ok()) {
                    time = Some(ms.max(time.unwrap_or(0)));
                }
            }
            ("p", "spTgt") => {
                let Some(id) = t.attr("", "spid").and_then(|s| s.parse().ok()) else { return Ok(None) };
                if shape.replace(id).is_some_and(|old| old != id) {
                    return Ok(None);
                }
            }
            ("p", "pRg") => {
                let Some(i) = t.attr("", "st").and_then(|s| s.parse::<u32>().ok()) else { return Ok(None) };
                if t.attr("", "st") != t.attr("", "end")
                    || paragraph.replace(i as usize).is_some_and(|old| old != i as usize)
                {
                    return Ok(None);
                }
            }
            ("p", "animEffect") => {
                let expected = match effect {
                    Effect::Wipe(way) => wipe(way),
                    Effect::Fade { .. } | Effect::Zoom => "fade",
                    _ => return Ok(None),
                };
                if t.attr("", "filter") != Some(expected)
                    || t.attr("", "transition").is_some_and(|s| s != if part == Part::In { "in" } else { "out" })
                {
                    return Ok(None);
                }
            }
            ("p", "anim") if matches!(effect, Effect::Fly(_) | Effect::Zoom) => {}
            ("p", "animScale") if effect == Effect::Zoom => {}
            (
                "p",
                "childTnLst" | "cBhvr" | "tgtEl" | "txEl" | "attrNameLst" | "attrName" | "to" | "from" | "strVal"
                | "fltVal" | "tavLst" | "tav" | "val",
            ) => {}
            // In particular endCondLst and endSync cannot be represented.
            _ => return Ok(None),
        }
    }
    if let Some(at) = hide_at {
        let duration = at.saturating_add(1);
        if time.is_some_and(|t| t > duration) {
            return Ok(None);
        }
        time = Some(duration);
    }
    let delay = delay.unwrap_or(0);
    Ok(shape.map(|shape| Build { shape, paragraph, part, effect, start, delay, time: time.unwrap_or(0) }))
}

/// Consumes the children of p:timing. Unsupported triggers and effects are
/// losses rather than clicks inserted into the main sequence.
pub fn read(r: &mut Reader, builds: &mut Vec<Build>) -> Result<bool, Error> {
    let mut loss = false;
    let depth = r.depth();
    while r.depth() >= depth {
        let Event::Start(t) = r.next()? else { continue };
        match t.key() {
            ("p", "cTn") => {
                let start = match t.attr("", "nodeType") {
                    Some("clickEffect") => Start::Click,
                    Some("withEffect") => Start::With,
                    Some("afterEffect") => Start::After,
                    Some("tmRoot" | "mainSeq") | None if t.attr("", "presetID").is_none() => continue,
                    _ => {
                        loss = true;
                        r.skip()?;
                        continue;
                    }
                };
                if builds.len() >= MAX_BUILDS {
                    return Err(Error::TooLarge);
                }
                let before = r.depth();
                match read_build(r, &t, start)? {
                    Some(b) => builds.push(b),
                    None => {
                        loss = true;
                        while r.depth() >= before {
                            r.skip()?;
                        }
                    }
                }
            }
            (
                "p",
                "seq" | "tnLst" | "par" | "childTnLst" | "stCondLst" | "cond" | "prevCondLst" | "nextCondLst" | "tgtEl"
                | "sldTgt" | "bldLst" | "bldP",
            ) => {}
            _ => loss = true,
        }
    }
    Ok(loss)
}

// emit::Tree assigns IDs in preorder, starting after the slide's root group.
// Never point a build at an unrelated shape when an ID is absent or ambiguous.
fn targets(slide: &Slide) -> BTreeMap<u32, u32> {
    let mut ids = BTreeMap::new();
    let mut next = 2;
    for shape in &slide.shapes {
        shape.each(&mut |s| {
            let id = match s.kind {
                Kind::Group { .. } | Kind::Form(_) | Kind::Line(_) | Kind::Picture { .. } => next,
                _ => 0,
            };
            ids.entry(s.id).and_modify(|old| *old = 0).or_insert(id);
            next += 1;
        });
    }
    ids
}

pub fn lossy(slide: &Slide) -> bool {
    if slide.builds.is_empty() {
        return false;
    }
    let ids = targets(slide);
    slide.builds.iter().any(|b| preset(b).is_none() || ids.get(&b.shape).copied().unwrap_or(0) == 0)
}

fn node(w: &mut Writer, next: &mut u32) {
    w.start("p:cTn");
    w.attr("id", &next.to_string());
    *next += 1;
}

fn start(w: &mut Writer, delay: &str) {
    w.start("p:stCondLst");
    w.empty("p:cond", &[("delay", delay)]);
    w.end();
    w.start("p:childTnLst");
}

fn parallel(w: &mut Writer, next: &mut u32, delay: &str) {
    w.start("p:par");
    node(w, next);
    w.attr("fill", "hold");
    start(w, delay);
}

fn end_parallel(w: &mut Writer) {
    w.end(); // childTnLst
    w.end(); // cTn
    w.end(); // par
}

struct Target<'a> {
    build: &'a Build,
    id: u32,
}

impl Target<'_> {
    fn behaviour(&self, w: &mut Writer, next: &mut u32, attr: Option<&str>, duration: u32) {
        w.start("p:cBhvr");
        node(w, next);
        w.attr("dur", &duration.to_string());
        w.attr("fill", "hold");
        if attr == Some("style.visibility") && self.build.part == Part::Out {
            w.start("p:stCondLst");
            w.empty("p:cond", &[("delay", &self.build.time.saturating_sub(1).to_string())]);
            w.end();
        }
        w.end();
        w.start("p:tgtEl");
        w.start("p:spTgt");
        w.attr("spid", &self.id.to_string());
        if let Some(idx) = self.build.paragraph {
            let at = idx.to_string();
            w.start("p:txEl");
            w.empty("p:pRg", &[("st", &at), ("end", &at)]);
            w.end();
        }
        w.end();
        w.end();
        if let Some(name) = attr {
            w.start("p:attrNameLst");
            w.start("p:attrName");
            w.text(name);
            w.end();
            w.end();
        }
        w.end();
    }

    fn visibility(&self, w: &mut Writer, next: &mut u32, visible: bool) {
        w.start("p:set");
        self.behaviour(w, next, Some("style.visibility"), self.build.time.min(1));
        w.start("p:to");
        w.empty("p:strVal", &[("val", if visible { "visible" } else { "hidden" })]);
        w.end();
        w.end();
    }

    fn animate(&self, w: &mut Writer, next: &mut u32) {
        let b = self.build;
        let enter = b.part == Part::In;
        self.visibility(w, next, enter);
        match b.effect {
            Effect::Fly(way) => {
                let (attr, edge, rest) = match edge(way, !enter) {
                    "1" => ("ppt_y", "0-#ppt_h/2", "#ppt_y"),
                    "2" => ("ppt_x", "1+#ppt_w/2", "#ppt_x"),
                    "4" => ("ppt_y", "1+#ppt_h/2", "#ppt_y"),
                    _ => ("ppt_x", "0-#ppt_w/2", "#ppt_x"),
                };
                w.start("p:anim");
                w.attr("calcmode", "lin");
                w.attr("valueType", "num");
                self.behaviour(w, next, Some(attr), b.time);
                w.start("p:tavLst");
                for (tm, value) in [("0", if enter { edge } else { rest }), ("100000", if enter { rest } else { edge })]
                {
                    w.start("p:tav");
                    w.attr("tm", tm);
                    w.start("p:val");
                    w.empty("p:strVal", &[("val", value)]);
                    w.end();
                    w.end();
                }
                w.end();
                w.end();
            }
            Effect::Zoom => {
                w.start("p:animScale");
                self.behaviour(w, next, None, b.time);
                for (name, scale) in
                    [("p:from", if enter { "0" } else { "100000" }), ("p:to", if enter { "100000" } else { "0" })]
                {
                    w.empty(name, &[("x", scale), ("y", scale)]);
                }
                w.end();
            }
            Effect::Fade { .. } | Effect::Wipe(_) => {
                w.start("p:animEffect");
                w.attr("transition", if enter { "in" } else { "out" });
                w.attr(
                    "filter",
                    match b.effect {
                        Effect::Wipe(way) => wipe(way),
                        _ => "fade",
                    },
                );
                self.behaviour(w, next, None, b.time);
                w.end();
            }
            _ => {}
        }
    }
}

pub fn write(w: &mut Writer, slide: &Slide) -> Result<(), Error> {
    if slide.builds.is_empty() {
        return Ok(());
    }
    if slide.builds.len() > MAX_BUILDS {
        return Err(Error::TooLarge);
    }
    let ids = targets(slide);
    let mut effects = slide
        .builds
        .iter()
        .filter_map(|b| {
            let &id = ids.get(&b.shape).filter(|&&id| id != 0)?;
            Some((Target { build: b, id }, preset(b)?))
        })
        .peekable();
    if effects.peek().is_none() {
        return Ok(());
    }
    let mut next = 1;
    w.start("p:timing");
    w.start("p:tnLst");
    w.start("p:par");
    node(w, &mut next);
    w.attr("dur", "indefinite");
    w.attr("restart", "never");
    w.attr("nodeType", "tmRoot");
    w.start("p:childTnLst");
    w.start("p:seq");
    w.attr("concurrent", "1");
    w.attr("nextAc", "seek");
    node(w, &mut next);
    w.attr("dur", "indefinite");
    w.attr("nodeType", "mainSeq");
    w.start("p:childTnLst");

    // One sequence child per click. Each parallel group of With effects
    // starts when the previous group has finished (as in play::Script).
    let (mut begin, mut end) = (0u32, 0u32);
    for (n, (target, (preset, subtype))) in effects.enumerate() {
        let b = target.build;
        if n == 0 || b.start == Start::Click {
            if n != 0 {
                end_parallel(w);
                end_parallel(w);
            }
            parallel(w, &mut next, if b.start == Start::Click { "indefinite" } else { "0" });
            parallel(w, &mut next, "0");
            (begin, end) = (0, 0);
        } else if b.start == Start::After {
            end_parallel(w);
            begin = end;
            parallel(w, &mut next, &begin.to_string());
        }
        end = end.max(begin.saturating_add(b.delay).saturating_add(b.time));
        w.start("p:par");
        node(w, &mut next);
        w.attr("presetID", preset);
        w.attr("presetClass", if b.part == Part::In { "entr" } else { "exit" });
        w.attr("presetSubtype", subtype);
        w.attr("dur", &b.time.to_string());
        w.attr("fill", "hold");
        w.attr(
            "nodeType",
            match b.start {
                Start::Click => "clickEffect",
                Start::With => "withEffect",
                Start::After => "afterEffect",
            },
        );
        start(w, &b.delay.to_string());
        target.animate(w, &mut next);
        end_parallel(w);
    }
    end_parallel(w);
    end_parallel(w);
    w.end(); // childTnLst
    w.end(); // mainSeq
    for (list, event) in [("p:prevCondLst", "onPrev"), ("p:nextCondLst", "onNext")] {
        w.start(list);
        w.start("p:cond");
        w.attr("evt", event);
        w.attr("delay", "0");
        w.start("p:tgtEl");
        w.empty("p:sldTgt", &[]);
        w.end();
        w.end();
        w.end();
    }
    w.end(); // seq
    end_parallel(w); // root
    w.end(); // tnLst
    w.end(); // timing
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    fn sample(conditions: &str, filter: &str) -> (bool, Vec<Build>) {
        let xml = format!(
            r#"<p:timing xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
            <p:tnLst><p:par><p:cTn nodeType="clickEffect" presetClass="entr" presetID="10">
            {conditions}<p:childTnLst><p:animEffect filter="{filter}" transition="in">
            <p:cBhvr><p:cTn dur="530"/><p:tgtEl><p:spTgt spid="12"/></p:tgtEl></p:cBhvr>
            </p:animEffect></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#
        );
        let mut r = Reader::new(&xml, crate::package::NAMES);
        r.root().unwrap();
        let mut builds = Vec::new();
        let lost = read(&mut r, &mut builds).unwrap();
        assert!(r.more().unwrap().is_none());
        (lost, builds)
    }

    #[test]
    fn only_a_single_start_delay_is_representable() {
        let start = r#"<p:stCondLst><p:cond delay="136"/></p:stCondLst>"#;
        let (lost, builds) = sample(start, "fade");
        assert!(!lost);
        assert_eq!(builds[0].delay, 136);
        for extra in [
            r#"<p:endCondLst><p:cond delay="2500"/></p:endCondLst>"#,
            r#"<p:endSync evt="end"/>"#,
            r#"<p:unknown/>"#,
            start,
        ] {
            assert_eq!(sample(&format!("{start}{extra}"), "fade"), (true, Vec::new()));
        }
        let two = r#"<p:stCondLst><p:cond delay="136"/><p:cond delay="2500"/></p:stCondLst>"#;
        assert_eq!(sample(two, "fade"), (true, Vec::new()));
    }

    #[test]
    fn disappear_at_the_end_does_not_delay_the_whole_effect() {
        let b = Build {
            shape: 7,
            paragraph: None,
            part: Part::Out,
            effect: Effect::None,
            start: Start::Click,
            delay: 136,
            time: 751,
        };
        let mut w = Writer::new();
        w.start("p:timing");
        w.attr("xmlns:p", crate::package::NAMES[0].1);
        w.start("p:cTn");
        w.attr("presetID", "1");
        w.attr("presetClass", "exit");
        w.attr("nodeType", "clickEffect");
        start(&mut w, "136");
        let mut next = 1;
        Target { build: &b, id: b.shape }.animate(&mut w, &mut next);
        let bytes = w.finish();
        let xml = core::str::from_utf8(&bytes).unwrap();
        assert!(xml.contains(r#"<p:cond delay="750"/>"#));
        let mut r = Reader::new(xml, crate::package::NAMES);
        r.root().unwrap();
        let mut builds = Vec::new();
        assert!(!read(&mut r, &mut builds).unwrap());
        assert_eq!(builds, [b]);
    }

    #[test]
    fn preset_does_not_override_an_unknown_filter() {
        assert_eq!(sample("", "unknown"), (true, Vec::new()));
    }
}
