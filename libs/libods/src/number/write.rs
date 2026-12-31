use super::{country::{self, Signs, MARK}, SHORT_DATE};
use alloc::{format, string::{String, ToString}};
use libnumfmt::code::{parse, Part, Section, Test};
use libopc::xml::Writer;

/// Writes the style `name` for a format code, and in front of it the parts that it needs for
/// positive and negative numbers.
pub fn write(out: &mut Writer, name: &str, code: &str) {
    if code == SHORT_DATE {
        out.start("number:date-style");
        out.attr("style:name", name);
        out.attr("number:automatic-order", "true");
        parts(out, &parse("dd.mm.yyyy")[0], &Signs::default(), &mut 0);
        return out.end();
    }
    // A mark that was there before would be taken for one of ours.
    let (code, signs) = if code.contains(MARK) { (code.into(), Signs::default()) } else { country::take(code) };
    let mut used = 0;
    let sections = parse(&code);
    // A fourth part is for texts; ODF would need a style of another kind for it.
    let numbers = &sections[..sections.len().min(3)];
    let (last, first) = match numbers.split_last() {
        Some(split) => split,
        None => return,
    };
    let mut maps = first.len();
    let mut tests = [String::new(), String::new()];
    for (place, section) in first.iter().enumerate().take(2) {
        tests[place] = match (&section.test, first.len(), place) {
            (Some(test), ..) => condition(test),
            (None, 1, _) => ">=0".into(),
            (None, _, 0) => ">0".into(),
            _ => "<0".into(),
        };
        style(out, &format!("{name}P{place}"), section, &[], &signs, &mut used);
    }
    let mut last = last.clone();
    // `[<5]0.0` alone: Excel shows other numbers in the general format.
    if let (Some(test), true) = (&last.test, first.is_empty()) {
        tests[0] = condition(test);
        maps = 1;
        style(out, &format!("{name}P0"), &last, &[], &signs, &mut used);
        last = parse("General").remove(0);
    }
    style(out, name, &last, &tests[..maps.min(2)], &signs, &mut used);
}

fn condition(test: &Test) -> String {
    let (sign, number) = match test {
        Test::Less(n) => ("<", n),
        Test::LessEqual(n) => ("<=", n),
        Test::Equal(n) => ("=", n),
        Test::Not(n) => ("!=", n),
        Test::Greater(n) => (">", n),
        Test::GreaterEqual(n) => (">=", n),
    };
    format!("{sign}{number}")
}

fn style(out: &mut Writer, name: &str, section: &Section, tests: &[String], signs: &Signs, used: &mut usize) {
    let has = |part: fn(&Part) -> bool| section.parts.iter().any(part);
    let element = if has(|p| matches!(p, Part::Year(_) | Part::Month(_) | Part::Day(_))) {
        "number:date-style"
    } else if section.is_date() {
        "number:time-style"
    } else if has(|p| *p == Part::Percent) {
        "number:percentage-style"
    } else if has(|p| *p == Part::Text) && !has(|p| matches!(p, Part::Digit(_) | Part::General)) {
        "number:text-style"
    } else if !signs.signs.is_empty() && has(|p| *p == Part::Letter(MARK)) {
        "number:currency-style"
    } else {
        "number:number-style"
    };
    out.start(element);
    out.attr("style:name", name);
    if let Some((language, country)) = signs.language.filter(|_| section.is_date()) {
        out.attr("number:language", language);
        out.attr("number:country", country);
    }
    if has(|p| matches!(p, Part::AllHours(_) | Part::AllMinutes(_) | Part::AllSeconds(_))) {
        out.attr("number:truncate-on-overflow", "false");
    }
    if let Some(colour) = section.colour {
        out.empty("style:text-properties", &[("fo:color", &format!("#{colour:06x}"))]);
    }
    parts(out, section, signs, used);
    for (place, test) in tests.iter().enumerate() {
        out.empty("style:map", &[("style:condition", &format!("value(){test}")), ("style:apply-style-name", &format!("{name}P{place}"))]);
    }
    out.end();
}

fn parts(out: &mut Writer, section: &Section, signs: &Signs, used: &mut usize) {
    let list = &section.parts;
    let mut text = String::new();
    let mut at = 0;
    while at < list.len() {
        let mut next = at + 1;
        if let (Part::Letter(MARK), Some((sign, country))) = (&list[at], signs.signs.get(*used)) {
            *used += 1;
            at = next;
            // Only a style for currencies may have it as an element.
            if section.is_date() || list.contains(&Part::Percent) {
                text.push_str(sign);
                continue;
            }
            if !text.is_empty() {
                element(out, "number:text", &text);
                text.clear();
            }
            out.start("number:currency-symbol");
            if let Some((language, country)) = country {
                out.attr("number:language", language);
                out.attr("number:country", country);
            }
            out.text(sign);
            out.end();
            continue;
        }
        if let Part::Letter(letter) = list[at] {
            text.push(letter);
            at = next;
            continue;
        }
        if matches!(list[at], Part::Percent) {
            text.push('%');
            at = next;
            continue;
        }
        // Between the parts of a date they are only signs, not a part of a number.
        if let (true, Some(sign)) = (section.is_date(), match list[at] { Part::Point => Some('.'), Part::Comma => Some(','), Part::Slash => Some('/'), _ => None }) {
            text.push(sign);
            at = next;
            continue;
        }
        if !text.is_empty() {
            element(out, "number:text", &text);
            text.clear();
        }
        let long = |count: usize| if count > 1 { "long" } else { "short" };
        let styled = |out: &mut Writer, name: &str, style: &str| out.empty(name, &[("number:style", style)]);
        match list[at] {
            Part::Digit(_) | Part::Point | Part::Comma | Part::Slash => {
                next = at + list[at..].iter().take_while(|p| matches!(p, Part::Digit(_) | Part::Point | Part::Comma | Part::Slash | Part::Exponent(_) | Part::Letter(' '))).count();
                while next > at + 1 && matches!(list[next - 1], Part::Letter(_)) {
                    next -= 1;
                }
                // A space only belongs to the number in `# ?/?`.
                if !list[at..next].contains(&Part::Slash) {
                    next = at + list[at..next].iter().take_while(|p| !matches!(p, Part::Letter(_))).count();
                }
                digits(out, &list[at..next]);
            }
            Part::General => out.empty("number:number", &[("number:min-integer-digits", "1")]),
            Part::Text => out.empty("number:text-content", &[]),
            Part::Fill(letter) => element(out, "number:fill-character", &letter.to_string()),
            Part::Year(count) => styled(out, "number:year", if count > 2 { "long" } else { "short" }),
            Part::Month(count @ 0..=2) => styled(out, "number:month", long(count)),
            Part::Month(count) => out.empty("number:month", &[("number:style", if count == 3 { "short" } else { "long" }), ("number:textual", "true")]),
            Part::Day(count @ 0..=2) => styled(out, "number:day", long(count)),
            Part::Day(count) => styled(out, "number:day-of-week", if count == 3 { "short" } else { "long" }),
            Part::Hour(count) | Part::AllHours(count) => styled(out, "number:hours", long(count)),
            Part::Minute(count) | Part::AllMinutes(count) => styled(out, "number:minutes", long(count)),
            Part::Second(count) | Part::AllSeconds(count) => {
                out.start("number:seconds");
                out.attr("number:style", long(count));
                if let Some(Part::Parts(places)) = list.get(next) {
                    out.attr("number:decimal-places", &places.to_string());
                    next += 1;
                }
                out.end();
            }
            Part::Half(_) => out.empty("number:am-pm", &[]),
            Part::Letter(_) | Part::Percent | Part::Parts(_) | Part::Exponent(_) => {}
        }
        at = next;
    }
    if !text.is_empty() {
        element(out, "number:text", &text);
    }
}

fn element(out: &mut Writer, name: &str, text: &str) {
    out.start(name);
    out.text(text);
    out.end();
}

fn digits(out: &mut Writer, parts: &[Part]) {
    let count = |parts: &[Part], what: &[char]| parts.iter().filter(|p| matches!(p, Part::Digit(d) if what.contains(d))).count();
    if let Some(slash) = parts.iter().position(|p| *p == Part::Slash) {
        let gap = parts[..slash].iter().rposition(|p| matches!(p, Part::Letter(_)));
        out.start("number:fraction");
        if let Some(gap) = gap {
            out.attr("number:min-integer-digits", &count(&parts[..gap], &['0']).to_string());
        }
        let digits = |parts: &[Part]| count(parts, &['0', '#', '?']).max(1).to_string();
        out.attr("number:min-numerator-digits", &digits(&parts[gap.map_or(0, |g| g + 1)..slash]));
        out.attr("number:min-denominator-digits", &digits(&parts[slash + 1..]));
        return out.end();
    }
    let exponent = parts.iter().position(|p| matches!(p, Part::Exponent(_)));
    let mantissa = &parts[..exponent.unwrap_or(parts.len())];
    let point = mantissa.iter().position(|p| *p == Part::Point);
    let (whole, places) = mantissa.split_at(point.unwrap_or(mantissa.len()));
    // Commas behind the last digit divide by 1000.
    let last = mantissa.iter().rposition(|p| matches!(p, Part::Digit(_))).map_or(0, |at| at + 1);
    let thousands = mantissa[last..].iter().filter(|p| **p == Part::Comma).count();
    let last_whole = whole.iter().rposition(|p| matches!(p, Part::Digit(_))).unwrap_or(0);
    let grouping = whole[..last_whole].contains(&Part::Comma);
    out.start(if exponent.is_some() { "number:scientific-number" } else { "number:number" });
    out.attr("number:decimal-places", &count(places, &['0', '#', '?']).to_string());
    out.attr("number:min-decimal-places", &count(places, &['0']).to_string());
    out.attr("number:min-integer-digits", &count(whole, &['0']).to_string());
    if grouping {
        out.attr("number:grouping", "true");
    }
    if let Some(at) = exponent {
        out.attr("number:min-exponent-digits", &count(&parts[at..], &['0', '#', '?']).max(1).to_string());
        if parts[at] == Part::Exponent(false) {
            out.attr("number:forced-exponent-sign", "false");
        }
    } else if thousands > 0 {
        out.attr("number:display-factor", &1000u64.pow(thousands.min(4) as u32).to_string());
    }
    out.end();
}
