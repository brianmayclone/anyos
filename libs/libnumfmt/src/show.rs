//! Shows a number in a format.
use crate::{code::{parse, Part, Section}, date, digits::Digits, general, Locale};
use alloc::{format, string::String, vec::Vec};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub text: String,
    /// The format asks for a colour, such as `[Red]`
    pub colour: Option<u32>,
    /// The letter from this byte on repeats until the cell is full
    pub fill: Option<(usize, char)>,
}

/// Letters that `General` may use in a cell
const CELL: usize = 11;

/// `from_1904`: how the workbook counts days.
pub fn show(number: f64, code: &str, locale: &Locale, from_1904: bool) -> Shown {
    if code.eq_ignore_ascii_case("general") || code.is_empty() {
        return Shown { text: general(number, CELL, locale), ..Shown::default() };
    }
    let sections = parse(code);
    let (section, sign) = match choose(&sections, number) {
        Choice::Section(section, sign) => (section, sign),
        Choice::General => return Shown { text: general(number, CELL, locale), ..Shown::default() },
        Choice::Nothing => return Shown { text: String::from("#"), ..Shown::default() },
    };
    let mut shown = Shown { colour: section.colour, ..Shown::default() };
    if section.is_date() {
        let days = number + if from_1904 { 1462.0 } else { 0.0 };
        match dates(days, section, locale) {
            Some(text) => shown.text = text,
            // No such day: a cell shows ### then
            None => shown.fill = Some((0, '#')),
        }
        return shown;
    }
    if section.parts.is_empty() && code.contains(';') {
        return shown;
    }
    numeric(number.abs(), sign, section, locale, &mut shown);
    shown
}

enum Choice<'a> {
    /// And whether a minus has to be written
    Section(&'a Section, bool),
    General,
    /// No condition of the format is met
    Nothing,
}

/// The part of a format that is for this number.
fn choose(sections: &[Section], number: f64) -> Choice<'_> {
    // The fourth part is for texts, and so is one with `@` only
    let numbers: Vec<&Section> = sections.iter().take(3).filter(|s| !s.parts.contains(&Part::Text)).collect();
    let Some(&first) = numbers.first() else { return Choice::General };
    if numbers.iter().any(|s| s.test.is_some()) {
        let found = numbers.iter().enumerate().find(|(at, s)| match s.test {
            Some(test) => test.fits(number),
            None => *at > 0 || numbers.len() == 1,
        });
        return found.map_or(Choice::Nothing, |(_, section)| Choice::Section(section, number < 0.0));
    }
    match numbers.len() {
        1 => Choice::Section(first, number < 0.0),
        // The second part writes its own sign
        _ if number < 0.0 => Choice::Section(numbers[1], false),
        3 if number == 0.0 => Choice::Section(numbers[2], false),
        _ => Choice::Section(first, false),
    }
}

/// The number that somebody reads in the cell: 2.5 for 2.49 as `0.0`. Dates and
/// numbers without a fixed count of digits stay as they are.
pub fn as_shown(number: f64, code: &str) -> f64 {
    if code.eq_ignore_ascii_case("general") || code.is_empty() || number == 0.0 || !number.is_finite() {
        return number;
    }
    let sections = parse(code);
    let Choice::Section(section, _) = choose(&sections, number) else { return number };
    let parts = &section.parts;
    if section.is_date() || parts.contains(&Part::General) || !parts.iter().any(|p| matches!(p, Part::Digit(_))) {
        return number;
    }
    if let Some(slash) = line(parts) {
        let (_, whole, top, bottom) = split(number.abs(), parts, slash);
        let size = whole + top as f64 / bottom.max(1) as f64;
        return if number < 0.0 { -size } else { size };
    }
    let places = Places::of(parts);
    let digits = Digits::of(number.abs());
    let power = if places.exponent.is_some() {
        let step = places.whole.max(1) as i32;
        (digits.point - 1).div_euclid(step) * step
    } else {
        2 * -(places.percent as i32) + 3 * places.thousands as i32
    };
    crate::digits::round(number, places.decimals as i32 - power)
}

/// Shows a text: the fourth part of a format, or one with `@`, can add something.
pub fn show_text(text: &str, code: &str) -> Shown {
    if !code.contains(['@', ';']) {
        return Shown { text: String::from(text), ..Shown::default() };
    }
    let sections = parse(code);
    let section = sections.get(3).or_else(|| sections.iter().find(|s| s.parts.contains(&Part::Text)));
    let Some(section) = section else {
        return Shown { text: String::from(text), ..Shown::default() };
    };
    let mut shown = Shown { colour: section.colour, ..Shown::default() };
    for part in &section.parts {
        match part {
            Part::Text | Part::General => shown.text.push_str(text),
            Part::Letter(c) => shown.text.push(*c),
            Part::Fill(c) => shown.fill = Some((shown.text.len(), *c)),
            _ => {}
        }
    }
    shown
}

/// Where the digits of a number go.
struct Places {
    first_digit: Option<usize>,
    exponent: Option<usize>,
    /// The part behind the whole number
    end_whole: usize,
    whole: usize,
    decimals: usize,
    grouped: bool,
    /// How often the number is divided by 1000
    thousands: usize,
    percent: usize,
}

impl Places {
    fn of(parts: &[Part]) -> Places {
        let first_digit = parts.iter().position(|p| matches!(p, Part::Digit(_)));
        let last_digit = parts.iter().rposition(|p| matches!(p, Part::Digit(_)));
        let exponent = parts.iter().position(|p| matches!(p, Part::Exponent(_)));
        let point = parts.iter().position(|p| *p == Part::Point).filter(|at| exponent.is_none_or(|e| *at < e));
        let end_whole = point.or(exponent).unwrap_or(parts.len());
        let is_digit = |p: &&Part| matches!(p, Part::Digit(_));
        let whole = parts[..end_whole].iter().filter(is_digit).count();
        let decimals = point.map_or(0, |at| parts[at..exponent.unwrap_or(parts.len())].iter().filter(is_digit).count());
        // Commas between digits group, those behind the last digit of the number divide
        let last_whole = parts[..end_whole].iter().rposition(|p| matches!(p, Part::Digit(_)));
        let grouped = first_digit.zip(last_whole).is_some_and(|(a, b)| a < b && parts[a..b].contains(&Part::Comma));
        let last_of_number = match exponent {
            Some(at) => parts[..at].iter().rposition(|p| matches!(p, Part::Digit(_))),
            None => last_digit,
        };
        let behind = |from: Option<usize>| from.map_or(0, |at| parts[at + 1..].iter().take_while(|p| **p == Part::Comma).count());
        let thousands = if point.is_some_and(|p| last_whole.is_some_and(|w| w < p)) { behind(last_whole).max(behind(last_of_number)) } else { behind(last_of_number) };
        let percent = parts.iter().filter(|p| **p == Part::Percent).count();
        Places { first_digit, exponent, end_whole, whole, decimals, grouped, thousands, percent }
    }
}

fn numeric(size: f64, sign: bool, section: &Section, locale: &Locale, shown: &mut Shown) {
    let parts = &section.parts;
    if parts.contains(&Part::General) {
        let mut text = String::new();
        for part in parts {
            match part {
                Part::General => text.push_str(&general(size, CELL, locale)),
                Part::Letter(c) => text.push(*c),
                Part::Percent => text.push('%'),
                _ => {}
            }
        }
        shown.text = if sign && size != 0.0 { format!("-{text}") } else { text };
        return;
    }
    if let Some(slash) = line(parts) {
        shown.text = fraction(size, sign, parts, slash);
        return;
    }
    let Places { first_digit, exponent, end_whole, whole: whole_places, decimals, grouped, thousands, percent } = Places::of(parts);
    let is_digit = |p: &&Part| matches!(p, Part::Digit(_));

    let mut digits = Digits::of(size);
    if !digits.is_zero() {
        digits.point += 2 * percent as i32 - 3 * thousands as i32;
    }
    let mut power = 0;
    if exponent.is_some() {
        if !digits.is_zero() {
            // `##0.0E+0` moves in steps of three
            let step = whole_places.max(1) as i32;
            power = digits.point - 1;
            power = if step > 1 { power.div_euclid(step) * step } else { power };
            digits.point -= power;
            let before = digits.point;
            digits.round(decimals as i32);
            if step == 1 && digits.point > before {
                digits.point -= 1;
                power += 1;
            } else if digits.point > step {
                digits.point -= step;
                power += step;
            }
        }
    } else {
        digits.round(decimals as i32);
    }

    let mut text = String::new();
    if sign && !digits.is_zero() {
        text.push('-');
    }
    let needed = digits.point.max(0) as usize;
    let mut place = whole_places as i32 - 1;
    let mut decimal = 0;
    let mut in_exponent = false;
    let write_whole = |place: i32, wanted: char, text: &mut String| {
        let digit = digits.at(place);
        if (place as usize) < needed {
            text.push((b'0' + digit) as char);
        } else {
            match wanted {
                '0' => text.push('0'),
                '?' => text.push('\u{2007}'),
                _ => return,
            }
        }
        if grouped && place > 0 && place % 3 == 0 {
            text.push(if (place as usize) < needed || wanted == '0' { locale.group } else { '\u{2008}' });
        }
    };
    for (at, part) in parts.iter().enumerate() {
        match *part {
            Part::Digit(_) if in_exponent => {}
            Part::Digit(wanted) if at < end_whole => {
                if Some(at) == first_digit {
                    // More digits than places
                    for extra in (whole_places as i32..needed as i32).rev() {
                        write_whole(extra, '0', &mut text);
                    }
                }
                write_whole(place, wanted, &mut text);
                place -= 1;
            }
            Part::Digit(wanted) => {
                decimal += 1;
                let rest_is_empty = digits.decimals() < decimal;
                match wanted {
                    '#' if rest_is_empty => {}
                    '?' if rest_is_empty => text.push('\u{2007}'),
                    _ => text.push((b'0' + digits.at(-decimal)) as char),
                }
            }
            Part::Point => {
                if whole_places == 0 && needed > 0 {
                    for extra in (0..needed as i32).rev() {
                        write_whole(extra, '0', &mut text);
                    }
                }
                text.push(locale.decimal);
            }
            Part::Exponent(plus) => {
                in_exponent = true;
                text.push('E');
                if power < 0 {
                    text.push('-');
                } else if plus {
                    text.push('+');
                }
                let width = parts[at..].iter().filter(is_digit).count();
                text.push_str(&format!("{:0width$}", power.abs()));
            }
            Part::Percent => text.push('%'),
            Part::Slash => text.push('/'),
            Part::Letter(c) => text.push(c),
            Part::Fill(c) => shown.fill = Some((text.len(), c)),
            _ => {}
        }
    }
    shown.text = text;
}

/// The line of a fraction, with digits on both sides.
fn line(parts: &[Part]) -> Option<usize> {
    let slash = parts.iter().position(|p| *p == Part::Slash)?;
    let around = parts[..slash].iter().any(|p| matches!(p, Part::Digit(_))) && parts[slash + 1..].iter().any(|p| matches!(p, Part::Digit(_)) || matches!(p, Part::Letter('1'..='9')));
    around.then_some(slash)
}

/// The whole number if it stands alone, and the numbers above and below the line.
fn split(size: f64, parts: &[Part], slash: usize) -> (Option<usize>, f64, u64, u64) {
    let fixed: String = parts[slash + 1..].iter().map_while(|p| match p {
        Part::Letter(c @ '0'..='9') => Some(*c),
        Part::Digit('0') => Some('0'),
        _ => None,
    }).collect();
    let fixed = fixed.parse::<u64>().ok().filter(|n| *n > 0 && *n < 1_000_000);
    let places = parts[slash + 1..].iter().filter(|p| matches!(p, Part::Digit(_))).count().clamp(1, 5) as u32;
    // The digits right before the slash are the upper number, those before a gap the whole one
    let upper = parts[..slash].iter().rposition(|p| !matches!(p, Part::Digit(_))).filter(|gap| parts[..*gap].iter().any(|p| matches!(p, Part::Digit(_))));
    let whole = if upper.is_some() { libm::floor(size + 1e-12) } else { 0.0 };
    let rest = (size - whole).max(0.0);
    let (mut top, bottom) = match fixed {
        Some(bottom) => (libm::floor(rest * bottom as f64 + 0.5) as u64, bottom),
        None => nearest(rest, 10u64.pow(places) - 1),
    };
    let mut whole = whole;
    if upper.is_some() && top == bottom {
        whole += 1.0;
        top = 0;
    }
    (upper, whole, top, bottom)
}

/// `# ?/?` and `# ?/8`
fn fraction(size: f64, sign: bool, parts: &[Part], slash: usize) -> String {
    let (upper, whole, top, bottom) = split(size, parts, slash);
    let mut text = String::new();
    if sign && (whole > 0.0 || top > 0) {
        text.push('-');
    }
    let forced = upper.is_some_and(|gap| parts[..gap].iter().any(|p| matches!(p, Part::Digit('0'))));
    if upper.is_some() && (whole > 0.0 || top == 0 || forced) {
        text.push_str(&Digits::of(whole).plain('.'));
    }
    if top == 0 && upper.is_some() {
        return text;
    }
    if upper.is_some() && (whole > 0.0 || forced) {
        text.push(' ');
    }
    text + &format!("{top}/{bottom}")
}

/// The fraction closest to a number, by its continued fraction.
fn nearest(number: f64, most: u64) -> (u64, u64) {
    if number > 1e15 {
        return (number as u64, 1);
    }
    let (mut before, mut now) = ((0u64, 1u64), (1u64, 0u64));
    let mut rest = number;
    for _ in 0..40 {
        let whole = libm::floor(rest);
        if whole > 1e15 {
            break;
        }
        let part = whole as u64;
        let next = (part.saturating_mul(now.0).saturating_add(before.0), part.saturating_mul(now.1).saturating_add(before.1));
        if next.1 > most {
            // The best one between the last two
            let part = if now.1 == 0 { 0 } else { (most - before.1) / now.1 };
            let between = (part * now.0 + before.0, part * now.1 + before.1);
            let distance = |f: (u64, u64)| if f.1 == 0 { f64::MAX } else { libm::fabs(number - f.0 as f64 / f.1 as f64) };
            return if distance(between) < distance(now) { between } else { now };
        }
        (before, now) = (now, next);
        if rest - whole < 1e-11 {
            break;
        }
        rest = 1.0 / (rest - whole);
    }
    now
}

fn dates(number: f64, section: &Section, locale: &Locale) -> Option<String> {
    if !(0.0..date::LAST + 1.0).contains(&number) {
        return None;
    }
    let parts = section.parts.iter().filter_map(|p| if let Part::Parts(n) = p { Some(*n as u32) } else { None }).max().unwrap_or(0);
    let per_second = 10u64.pow(parts);
    let (mut day, units) = date::clock(number, per_second);
    let timed = |p: &Part| matches!(p, Part::Hour(_) | Part::Minute(_) | Part::Second(_) | Part::Parts(_) | Part::AllHours(_) | Part::AllMinutes(_) | Part::AllSeconds(_) | Part::Half(_));
    if !section.parts.iter().any(timed) {
        // Just before midnight only a time that is shown rounds up to the next day
        day = libm::floor(number) as i64;
    }
    let seconds = units / per_second;
    let date = date::date(day);
    let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    let half = section.parts.iter().any(|p| matches!(p, Part::Half(_)));
    let all = day as u64 * 86_400 + seconds;
    let mut text = String::new();
    let padded = |value: u64, width: usize, text: &mut String| text.push_str(&format!("{value:0width$}"));
    for part in &section.parts {
        match *part {
            Part::Year(n) if n <= 2 => padded(date.year as u64 % 100, 2, &mut text),
            Part::Year(_) => padded(date.year as u64, 4, &mut text),
            Part::Month(n @ 1..=2) => padded(date.month as u64, n, &mut text),
            Part::Month(3) => text.push_str(locale.short_months[date.month as usize - 1]),
            Part::Month(5) => text.extend(locale.months[date.month as usize - 1].chars().next()),
            Part::Month(_) => text.push_str(locale.months[date.month as usize - 1]),
            Part::Day(n @ 1..=2) => padded(date.day as u64, n, &mut text),
            Part::Day(3) => text.push_str(locale.short_days[date::weekday(day) as usize]),
            Part::Day(_) => text.push_str(locale.days[date::weekday(day) as usize]),
            Part::Hour(n) => padded(if half { (hour + 11) % 12 + 1 } else { hour }, n.min(2), &mut text),
            Part::Minute(n) => padded(minute, n.min(2), &mut text),
            Part::Second(n) => padded(second, n.min(2), &mut text),
            Part::Parts(n) => {
                text.push(locale.decimal);
                padded(units % per_second / 10u64.pow(parts - n as u32), n, &mut text);
            }
            Part::AllHours(n) => padded(all / 3600, n, &mut text),
            Part::AllMinutes(n) => padded(all / 60, n, &mut text),
            Part::AllSeconds(n) => padded(all, n, &mut text),
            Part::Half(short) => text.push_str(match (short, hour < 12) {
                (false, true) => "AM",
                (false, false) => "PM",
                (true, true) => "A",
                (true, false) => "P",
            }),
            // In files `/` stands for the separator of the language
            Part::Slash => text.push(locale.date),
            Part::Letter(c) => text.push(c),
            Part::Point => text.push('.'),
            Part::Comma => text.push(','),
            Part::Percent => text.push('%'),
            Part::Digit(c) => text.push(c),
            _ => {}
        }
    }
    Some(text)
}
