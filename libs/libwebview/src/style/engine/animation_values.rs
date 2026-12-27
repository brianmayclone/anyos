// String helpers
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Transition / Animation helpers
// ---------------------------------------------------------------------------

/// https://www.w3.org/TR/css-easing-1/
pub(crate) fn parse_timing_function(s: &str) -> Option<TimingFunction> {
    let s = s.trim();
    let arguments = |name: &str| s.strip_prefix(name)?.trim_start().strip_prefix('(')?.strip_suffix(')');
    if let Some(points) = arguments("cubic-bezier") {
        let mut curve = [0; 4];
        let mut given = points.split(',');
        for point in &mut curve {
            *point = (given.next()?.trim().parse::<f32>().ok()?.clamp(-30., 30.) * 1000.) as i16;
        }
        let valid = given.next().is_none() && (0..=1000).contains(&curve[0]) && (0..=1000).contains(&curve[2]);
        return valid.then_some(TimingFunction::Bezier(curve));
    }
    if let Some(steps) = arguments("steps") {
        let (count, place) = steps.split_once(',').unwrap_or((steps, "end"));
        let count = count.trim().parse::<u16>().ok().filter(|&count| count > 0)?;
        return Some(TimingFunction::Steps(count, match place.trim() {
            "end" | "jump-end" => StepPlace::End,
            "start" | "jump-start" => StepPlace::Start,
            "jump-none" if count > 1 => StepPlace::None,
            "jump-both" => StepPlace::Both,
            _ => return None,
        }));
    }
    Some(match s {
        "linear" => TimingFunction::Linear,
        "ease" => TimingFunction::Ease,
        "ease-in" => TimingFunction::EaseIn,
        "ease-out" => TimingFunction::EaseOut,
        "ease-in-out" => TimingFunction::EaseInOut,
        "step-start" => TimingFunction::Steps(1, StepPlace::Start),
        "step-end" => TimingFunction::Steps(1, StepPlace::End),
        // Points between which to go in lines are not known.
        _ if arguments("linear").is_some() => TimingFunction::Linear,
        _ => return None,
    })
}

/// Apply a timing function: maps progress in thousandths to thousandths.
/// Curves may leave the range from 0 to 1000.
pub(crate) fn apply_timing(timing: TimingFunction, t: i32) -> i32 {
    let curve = match timing {
        TimingFunction::Linear => return t,
        TimingFunction::Steps(count, place) => {
            let count = i32::from(count);
            let (first, jumps) = match place {
                StepPlace::End => (0, count),
                StepPlace::Start => (1, count),
                StepPlace::None => (0, count - 1),
                StepPlace::Both => (1, count + 1),
            };
            return ((t * count / 1000 + first) * 1000 / jumps).clamp(0, 1000);
        }
        TimingFunction::Ease => [250, 100, 250, 1000],
        TimingFunction::EaseIn => [420, 0, 1000, 1000],
        TimingFunction::EaseOut => [0, 0, 580, 1000],
        TimingFunction::EaseInOut => [420, 0, 580, 1000],
        TimingFunction::Bezier(curve) => curve,
    };
    if t <= 0 || t >= 1000 {
        return t.clamp(0, 1000);
    }
    let [x1, y1, x2, y2] = curve.map(|point| f32::from(point) / 1000.);
    let at = |a: f32, b: f32, s: f32| {
        let r = 1. - s;
        3. * r * r * s * a + 3. * r * s * s * b + s * s * s
    };
    // The horizontal part only grows.
    let (mut low, mut high) = (0f32, 1f32);
    for _ in 0..14 {
        let middle = (low + high) / 2.;
        if at(x1, x2, middle) * 1000. < t as f32 {
            low = middle;
        } else {
            high = middle;
        }
    }
    let y = at(y1, y2, (low + high) / 2.) * 1000.;
    (if y < 0. { y - 0.5 } else { y + 0.5 }) as i32
}

/// Give the comma-separated values to the entries in turn. More values than
/// entries wait for the names, which decide about the number of entries.
fn set_each<D, T>(entries: &mut Vec<D>, list: &str, unnamed: impl Fn() -> D, parse: impl Fn(&str) -> T, set: impl Fn(&mut D, &T)) {
    let values: Vec<T> = split_comma_respecting_parens(list).into_iter().map(|value| parse(value.trim())).collect();
    if values.is_empty() {
        return;
    }
    if entries.len() < values.len() {
        entries.resize_with(values.len(), unnamed);
    }
    for (index, entry) in entries.iter_mut().enumerate() {
        set(entry, &values[index % values.len()]);
    }
}

/// As many entries as names. New ones repeat what the others have.
fn set_names<D: Clone>(entries: &mut Vec<D>, list: &str, unnamed: impl Fn() -> D, set: impl Fn(&mut D, String)) {
    if entries.is_empty() {
        entries.push(unnamed());
    }
    let names = split_comma_respecting_parens(list);
    let known = entries.len();
    for index in known..names.len() {
        entries.push(entries[index % known].clone());
    }
    entries.truncate(names.len().max(1));
    for (entry, name) in entries.iter_mut().zip(names) {
        set(entry, name.trim().trim_matches(['"', '\'']).to_string());
    }
}

const UNNAMED_TRANSITION: TransitionDef =
    TransitionDef { property: String::new(), duration_ms: 0, timing: TimingFunction::Ease, delay_ms: 0 };

/// The properties of a transition apply to all others if none is named.
fn set_transitions<T>(entries: &mut Vec<TransitionDef>, list: &str, parse: impl Fn(&str) -> T, set: impl Fn(&mut TransitionDef, &T)) {
    if entries.is_empty() {
        entries.push(TransitionDef { property: "all".into(), ..UNNAMED_TRANSITION });
    }
    set_each(entries, list, || UNNAMED_TRANSITION, parse, set);
}

const UNNAMED_ANIMATION: AnimationDef = AnimationDef {
    name: String::new(),
    duration_ms: 0,
    timing: TimingFunction::Ease,
    delay_ms: 0,
    iteration_count: 1,
    alternate: false,
    reverse: false,
    fill_backwards: false,
    fill_forwards: false,
};

/// Parse a CSS time value (`"0.3s"`, `"300ms"`) to milliseconds.
fn parse_time_ms(s: &str) -> u32 {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("ms") {
        return v.trim().parse::<f32>().map(|f| f as u32).unwrap_or(0);
    }
    if let Some(v) = s.strip_suffix('s') {
        return v
            .trim()
            .parse::<f32>()
            .map(|f| (f * 1000.0 + 0.5) as u32)
            .unwrap_or(0);
    }
    // Pure number — assume seconds if ≤ 10, milliseconds otherwise.
    if let Ok(v) = s.parse::<f32>() {
        return if v <= 10.0 {
            (v * 1000.0) as u32
        } else {
            v as u32
        };
    }
    0
}

/// Parse a `transition` shorthand: `property duration timing delay`.
///
/// Comma-separated layers are each parsed into a `TransitionDef`.
fn parse_transition_shorthand(s: &str) -> Vec<TransitionDef> {
    let mut defs = Vec::new();
    for layer in split_comma_respecting_parens(s) {
        let tokens: Vec<&str> = split_whitespace_respecting_parens(layer);
        if tokens.is_empty() {
            continue;
        }
        let mut def = TransitionDef { property: String::from("all"), ..UNNAMED_TRANSITION };
        let mut time_count = 0u32;
        for tok in &tokens {
            if tok.strip_suffix("ms").or_else(|| tok.strip_suffix('s'))
                .is_some_and(|number| number.parse::<f32>().is_ok())
            {
                let ms = parse_time_ms(tok);
                if time_count == 0 {
                    def.duration_ms = ms;
                } else {
                    def.delay_ms = ms;
                }
                time_count += 1;
            } else if let Some(timing) = parse_timing_function(tok) {
                def.timing = timing;
            } else if *tok != "none" {
                def.property = tok.to_ascii_lowercase();
            }
        }
        defs.push(def);
    }
    defs
}

/// Parse an `animation` shorthand: `name duration timing delay iterations direction fill-mode`.
///
/// Comma-separated layers each become an `AnimationDef`.
fn parse_animation_shorthand(s: &str) -> Vec<AnimationDef> {
    let mut defs = Vec::new();
    for layer in split_comma_respecting_parens(s) {
        let tokens: Vec<&str> = split_whitespace_respecting_parens(layer);
        if tokens.is_empty() {
            continue;
        }
        let mut def = UNNAMED_ANIMATION;
        let mut time_count = 0u32;
        for word in &tokens {
            // Only the name depends on the case.
            let lower = word.to_ascii_lowercase();
            let tok = &lower.as_str();
            if tok.strip_suffix("ms").or_else(|| tok.strip_suffix('s'))
                .is_some_and(|number| number.parse::<f32>().is_ok())
            {
                let ms = parse_time_ms(tok);
                if time_count == 0 {
                    def.duration_ms = ms;
                } else {
                    def.delay_ms = ms;
                }
                time_count += 1;
            } else if let Some(timing) = parse_timing_function(tok) {
                def.timing = timing;
            } else if *tok == "infinite" {
                def.iteration_count = 0;
            } else if matches!(*tok, "normal" | "alternate" | "alternate-reverse" | "reverse") {
                def.alternate = tok.starts_with("alternate");
                def.reverse = tok.ends_with("reverse");
            } else if matches!(*tok, "none" | "both" | "forwards" | "backwards") {
                def.fill_forwards = matches!(*tok, "both" | "forwards");
                def.fill_backwards = matches!(*tok, "both" | "backwards");
            } else if matches!(*tok, "running" | "paused") {
                // Play state is not yet tracked.
            } else if let Ok(n) = tok.parse::<u32>() {
                def.iteration_count = n;
            } else if !tok.is_empty() && def.name.is_empty() {
                def.name = word.trim_matches(['"', '\'']).to_string();
            }
        }
        if !def.name.is_empty() {
            defs.push(def);
        }
    }
    defs
}

fn eq_ignore_ascii_case(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    for i in 0..ab.len() {
        let ca = if ab[i] >= b'A' && ab[i] <= b'Z' {
            ab[i] + 32
        } else {
            ab[i]
        };
        let cb = if bb[i] >= b'A' && bb[i] <= b'Z' {
            bb[i] + 32
        } else {
            bb[i]
        };
        if ca != cb {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------------------
