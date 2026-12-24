//! Computed values of transitions and animations. Frameworks read them to
//! know when an element has finished moving.
use alloc::{format, string::String, vec::Vec};

use crate::style::{AnimationDef, StepPlace, TimingFunction, TransitionDef};

/// Thousandths as a decimal number.
fn number(value: i32) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let digits = format!("{sign}{}.{:03}", value.unsigned_abs() / 1000, value.unsigned_abs() % 1000);
    digits.trim_end_matches('0').trim_end_matches('.').into()
}

fn seconds(ms: u32) -> String {
    format!("{}s", number(ms as i32))
}

fn curve(timing: TimingFunction) -> String {
    match timing {
        TimingFunction::Linear => "linear".into(),
        TimingFunction::Ease => "ease".into(),
        TimingFunction::EaseIn => "ease-in".into(),
        TimingFunction::EaseOut => "ease-out".into(),
        TimingFunction::EaseInOut => "ease-in-out".into(),
        TimingFunction::Bezier(points) => {
            let [a, b, c, d] = points.map(|point| number(point.into()));
            format!("cubic-bezier({a}, {b}, {c}, {d})")
        }
        TimingFunction::Steps(count, StepPlace::End) => format!("steps({count})"),
        TimingFunction::Steps(count, StepPlace::Start) => format!("steps({count}, start)"),
        TimingFunction::Steps(count, StepPlace::None) => format!("steps({count}, jump-none)"),
        TimingFunction::Steps(count, StepPlace::Both) => format!("steps({count}, jump-both)"),
    }
}

/// The parts that differ from the initial value.
fn timing(duration: u32, timing: TimingFunction, delay: u32) -> Vec<String> {
    let mut parts = Vec::new();
    if duration != 0 || delay != 0 {
        parts.push(seconds(duration));
    }
    if timing != TimingFunction::Ease {
        parts.push(curve(timing));
    }
    if delay != 0 {
        parts.push(seconds(delay));
    }
    parts
}

pub(super) fn expose(transitions: &[TransitionDef], animations: &[AnimationDef], set: &mut impl FnMut(&str, String)) {
    let mut list = |key: &str, values: Vec<String>, initial: &str| {
        set(key, if values.is_empty() { initial.into() } else { values.join(", ") });
    };
    let each = |value: fn(&TransitionDef) -> String| transitions.iter().map(value).collect::<Vec<_>>();
    list("transitionProperty", each(|known| known.property.clone()), "all");
    list("transitionDuration", each(|known| seconds(known.duration_ms)), "0s");
    list("transitionDelay", each(|known| seconds(known.delay_ms)), "0s");
    list("transitionTimingFunction", each(|known| curve(known.timing)), "ease");
    list("transition", each(|known| {
        let mut parts = timing(known.duration_ms, known.timing, known.delay_ms);
        if known.property != "all" || parts.is_empty() {
            parts.insert(0, known.property.clone());
        }
        parts.join(" ")
    }), "all");

    let each = |value: fn(&AnimationDef) -> String| animations.iter().map(value).collect::<Vec<_>>();
    let count = |known: &AnimationDef| if known.iteration_count == 0 { "infinite".into() } else { format!("{}", known.iteration_count) };
    let direction = |known: &AnimationDef| match (known.alternate, known.reverse) {
        (false, false) => "normal",
        (false, true) => "reverse",
        (true, false) => "alternate",
        (true, true) => "alternate-reverse",
    };
    let fill = |known: &AnimationDef| match (known.fill_backwards, known.fill_forwards) {
        (false, false) => "none",
        (false, true) => "forwards",
        (true, false) => "backwards",
        (true, true) => "both",
    };
    list("animationName", each(|known| known.name.clone()), "none");
    list("animationDuration", each(|known| seconds(known.duration_ms)), "0s");
    list("animationDelay", each(|known| seconds(known.delay_ms)), "0s");
    list("animationTimingFunction", each(|known| curve(known.timing)), "ease");
    list("animationIterationCount", animations.iter().map(count).collect(), "1");
    list("animationDirection", animations.iter().map(|known| direction(known).into()).collect(), "normal");
    list("animationFillMode", animations.iter().map(|known| fill(known).into()).collect(), "none");
    list("animationPlayState", each(|_| "running".into()), "running");
    list("animation", animations.iter().map(|known| {
        let mut parts = timing(known.duration_ms, known.timing, known.delay_ms);
        if known.iteration_count != 1 {
            parts.push(count(known));
        }
        for (value, initial) in [(direction(known), "normal"), (fill(known), "none")] {
            if value != initial {
                parts.push(value.into());
            }
        }
        parts.push(known.name.clone());
        parts.join(" ")
    }).collect(), "none");
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::{style::{apply_timing, parse_timing_function}, WebView};

    #[test]
    fn effects_are_reported_like_they_were_given() {
        for (css, wanted) in [
            ("transition:all .3s cubic-bezier(0.4, 0, 0.2, 1)", "all|0.3s|0s|cubic-bezier(0.4, 0, 0.2, 1)|none"),
            ("transition:opacity .3s ease-in 50ms,height 1s", "opacity, height|0.3s, 1s|0.05s, 0s|ease-in, ease|none"),
            ("transition-duration:.2s", "all|0.2s|0s|ease|none"),
            ("transition-duration:.2s,1s;transition-property:top,left,opacity", "top, left, opacity|0.2s, 1s, 0.2s|0s, 0s, 0s|ease, ease, ease|none"),
            ("transition-property:top,left;transition-duration:.2s", "top, left|0.2s, 0.2s|0s, 0s|ease, ease|none"),
            ("animation:k 2s linear .1s 3 alternate both", "all|0s|0s|ease|2s linear 0.1s 3 alternate both k"),
            ("animation-name:k;animation-duration:1s;animation-timing-function:steps(4, end);animation-iteration-count:infinite",
                "all|0s|0s|ease|1s steps(4) infinite k"),
        ] {
            let mut view = WebView::new_headless(300, 200);
            view.set_html(&alloc::format!("<!doctype html><style>#a{{{css}}}</style><div id=a></div><script>var s=getComputedStyle(a);\
                console.log([s.transitionProperty,s.transitionDuration,s.transitionDelay,s.transitionTimingFunction,s.animation].join('|'))</script>"));
            assert_eq!(view.js_console().join(""), wanted, "{css}");
        }
    }

    #[test]
    fn curves_follow_their_points() {
        for (name, at, wanted) in [
            ("ease", 500, 802), ("ease-in", 500, 315), ("ease-out", 500, 685), ("ease-in-out", 500, 500),
            ("cubic-bezier(.4,0,.2,1)", 500, 776), ("cubic-bezier(0,0,1,1)", 250, 250), ("cubic-bezier(.5,1.5,.5,1.5)", 500, 1249),
            ("steps(4)", 499, 250), ("steps(4, start)", 1, 250), ("steps(3, jump-none)", 400, 500), ("step-end", 999, 0),
        ] {
            let value = apply_timing(parse_timing_function(name).unwrap(), at);
            assert!((value - wanted).abs() <= 2, "{name}: {value}");
        }
        for name in ["cubic-bezier(2,0,1,1)", "cubic-bezier(0,0,1)", "steps(0)", "opacity"] {
            assert!(parse_timing_function(name).is_none(), "{name}");
        }
    }
}
