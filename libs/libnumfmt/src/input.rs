//! Reads what somebody typed: numbers with separators, percent, currencies, dates and times.
//! In doubt it stays a text. A number that nobody meant would be worse.
use crate::{date, locale::Order, Locale};
use alloc::{string::String, vec::Vec};

#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub number: f64,
    /// A format that suits, in the English form of files. `None`: as it was
    pub format: Option<String>,
}

fn plain(number: f64) -> Option<Input> {
    number.is_finite().then_some(Input { number, format: None })
}

/// `today` gives the year of dates without one.
pub fn read(text: &str, locale: &Locale, today: i64) -> Option<Input> {
    let text = text.trim_matches([' ', '\t', '\u{a0}', '\u{202f}']);
    if text.is_empty() || text.len() > 100 || !text.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    number(text, locale).or_else(|| fraction(text, locale)).or_else(|| moment(text, locale, today))
}

/// Digits with the separators of the language, without anything else.
fn digits(text: &str, locale: &Locale) -> Option<(f64, usize, bool)> {
    let (body, power) = match text.find(['e', 'E']) {
        Some(at) => (&text[..at], Some(&text[at + 1..])),
        None => (text, None),
    };
    let (whole, part) = match body.split_once(locale.decimal) {
        Some((whole, part)) => (whole, Some(part)),
        None => (body, None),
    };
    let is_group = |c: char| c == locale.group || matches!(locale.group, '\u{a0}' | '’') && matches!(c, ' ' | '\u{202f}' | '\'');
    let groups: Vec<&str> = whole.split(is_group).collect();
    let grouped = groups.len() > 1;
    // `1.234.567`, but not `1.2` or `12.3456`
    if grouped && (!(1..=3).contains(&groups[0].len()) || groups[1..].iter().any(|g| g.len() != 3)) {
        return None;
    }
    let mut plain: String = groups.concat();
    let after = part.unwrap_or("");
    if plain.is_empty() && after.is_empty() || !plain.bytes().chain(after.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !after.is_empty() {
        plain.push('.');
        plain.push_str(after);
    }
    if let Some(power) = power {
        let bare = power.strip_prefix(['+', '-']).unwrap_or(power);
        if bare.is_empty() || bare.len() > 4 || !bare.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        plain.push('e');
        plain.push_str(power);
    }
    Some((plain.parse().ok()?, after.len(), grouped))
}

fn number(text: &str, locale: &Locale) -> Option<Input> {
    let mut rest = text;
    let (mut minus, mut percent, mut money) = (false, false, None);
    if let Some(inside) = rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        // Bookkeepers write negative numbers in brackets
        (minus, rest) = (true, inside.trim());
        if rest.starts_with(['+', '-', '(']) {
            return None;
        }
    }
    for _ in 0..3 {
        let before = rest;
        if let Some(after) = rest.strip_prefix(['-', '\u{2212}']) {
            if minus {
                return None;
            }
            (minus, rest) = (true, after.trim_start());
        } else if let Some(after) = rest.strip_prefix('+') {
            rest = after.trim_start();
        }
        if money.is_none() {
            for sign in ["€", "$", "£", "¥", "CHF", "EUR", "USD", "zł", "PLN"] {
                if let Some(after) = rest.strip_prefix(sign) {
                    (money, rest) = (Some((sign, true)), after.trim_start());
                    break;
                }
                if let Some(ahead) = rest.strip_suffix(sign) {
                    (money, rest) = (Some((sign, false)), ahead.trim_end());
                    break;
                }
            }
        }
        if !percent {
            if let Some(ahead) = rest.strip_suffix('%') {
                (percent, rest) = (true, ahead.trim_end());
            }
        }
        if rest == before {
            break;
        }
    }
    if percent && money.is_some() {
        return None;
    }
    let (mut value, decimals, grouped) = digits(rest, locale)?;
    if minus {
        value = -value;
    }
    let mut places = String::from(if decimals == 0 { "" } else { "." });
    (0..decimals.min(10)).for_each(|_| places.push('0'));
    let format = if percent {
        // 12.5 / 100 is not always the closest number
        value = alloc::format!("{value:e}").split_once('e').and_then(|(d, p)| alloc::format!("{d}e{}", p.parse::<i32>().ok()? - 2).parse().ok())?;
        Some(alloc::format!("0{places}%"))
    } else if let Some((sign, before)) = money {
        let places = if decimals == 0 { "" } else { ".00" };
        Some(if before { alloc::format!("\"{sign}\"{}#,##0{places}", if sign.len() > 3 || sign.is_ascii() && sign.len() > 1 { "\\ " } else { "" }) } else { alloc::format!("#,##0{places}\\ \"{sign}\"") })
    } else if grouped {
        Some(alloc::format!("#,##0{}", if decimals == 0 { "" } else { ".00" }))
    } else if rest.contains(['e', 'E']) {
        Some(String::from("0.00E+00"))
    } else {
        return plain(value);
    };
    value.is_finite().then_some(Input { number: value, format })
}

/// `1 1/2`. Without the whole number it could be a date.
fn fraction(text: &str, locale: &Locale) -> Option<Input> {
    let (whole, part) = text.split_once(' ')?;
    let (top, bottom) = part.trim_start().split_once('/')?;
    let small = |t: &str| (1..=3).contains(&t.len()).then(|| t.parse::<u32>().ok()).flatten();
    let (top, bottom) = (small(top)?, small(bottom)?);
    let (minus, bare) = whole.strip_prefix('-').map_or((false, whole), |w| (true, w));
    if !bare.bytes().all(|b| b.is_ascii_digit()) || bottom == 0 || top >= bottom {
        return None;
    }
    let value = digits(bare, locale)?.0 + top as f64 / bottom as f64;
    Some(Input { number: if minus { -value } else { value }, format: Some(String::from(if bottom < 10 { "# ?/?" } else { "# ??/??" })) })
}

fn moment(text: &str, locale: &Locale, today: i64) -> Option<Input> {
    if let Some((time, format)) = clock(text, locale) {
        return Some(Input { number: time, format: Some(String::from(format)) });
    }
    if let Some((day, format)) = day(text, locale, today) {
        return Some(Input { number: day as f64, format: Some(format) });
    }
    // The time follows the date after a space or the T of ISO 8601
    for (at, c) in text.char_indices().filter(|(_, c)| matches!(c, ' ' | 'T')) {
        if let (Some((day, format)), Some((time, _))) = (day(text[..at].trim_end().trim_end_matches(','), locale, today), clock(text[at + c.len_utf8()..].trim_start(), locale)) {
            if time < 1.0 {
                return Some(Input { number: day as f64 + time, format: Some(alloc::format!("{format} hh:mm")) });
            }
        }
    }
    None
}

/// `12:30`, `12:30:15,5`, `3:05 PM`; hours may be more than a day.
fn clock(text: &str, locale: &Locale) -> Option<(f64, &'static str)> {
    let upper = text.to_ascii_uppercase();
    let (body, half) = if let Some(body) = upper.strip_suffix("AM") {
        (body.trim_end(), Some(false))
    } else if let Some(body) = upper.strip_suffix("PM") {
        (body.trim_end(), Some(true))
    } else {
        (upper.trim_end_matches('Z'), None)
    };
    let parts: Vec<&str> = body.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let whole = |t: &str, most: usize| (!t.is_empty() && t.len() <= most && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse::<u32>().ok()).flatten();
    let mut hours = whole(parts[0], 4)?;
    let minutes = whole(parts[1], 2).filter(|m| *m < 60)?;
    let seconds = match parts.get(2) {
        Some(text) => {
            let (seconds, part) = text.split_once([locale.decimal, '.']).unwrap_or((text, ""));
            let part = if part.is_empty() { 0.0 } else { whole(part, 6)? as f64 / libm::pow(10.0, part.len() as f64) };
            whole(seconds, 2).filter(|s| *s < 60)? as f64 + part
        }
        None => 0.0,
    };
    if let Some(afternoon) = half {
        if !(1..=12).contains(&hours) {
            return None;
        }
        hours = hours % 12 + 12 * afternoon as u32;
    }
    let format = match (half.is_some(), hours >= 24, parts.len() == 3) {
        (true, _, false) => "h:mm AM/PM",
        (true, _, true) => "h:mm:ss AM/PM",
        (_, true, _) => "[h]:mm:ss",
        (_, _, false) => "hh:mm",
        _ => "hh:mm:ss",
    };
    Some(((hours as f64 * 3600.0 + minutes as f64 * 60.0 + seconds) / 86_400.0, format))
}

fn day(text: &str, locale: &Locale, today: i64) -> Option<(i64, String)> {
    let whole = |t: &str, most: usize| (!t.is_empty() && t.len() <= most && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse::<i32>().ok()).flatten();
    let year_of = |t: &str| match t.len() {
        2 => whole(t, 2).map(date::full_year),
        4 => whole(t, 4).filter(|y| *y >= 1000),
        _ => None,
    };
    let this_year = date::date(today).year;
    // 2026-12-31 everywhere
    let iso: Vec<&str> = text.split('-').collect();
    if let [year, month, day] = iso[..] {
        if year.len() == 4 {
            return Some((date::checked(whole(year, 4)?, whole(month, 2)? as u32, whole(day, 2)? as u32)?, String::from("yyyy-mm-dd")));
        }
    }
    let ends = locale.date == '.' && text.ends_with('.');
    let separator = [locale.date, '-', '/'].into_iter().find(|s| text.contains(*s));
    if let Some(separator) = separator {
        let parts: Vec<&str> = text.strip_suffix('.').filter(|_| ends && separator == '.').unwrap_or(text).split(separator).map(str::trim).collect();
        if parts.len() == 2 || parts.len() == 3 {
            let (first, second) = (whole(parts[0], 2), whole(parts[1], 2));
            if let (Some(first), Some(second)) = (first, second) {
                let (day, month) = if locale.order == Order::MonthFirst { (second, first) } else { (first, second) };
                let year = match parts.get(2) {
                    Some(year) => year_of(year)?,
                    // `1.5` is no date, `1.5.` is one
                    None if separator == '.' && !ends => return None,
                    None => this_year,
                };
                return Some((date::checked(year, month as u32, day as u32)?, String::from(locale.date_format())));
            }
        }
    }
    // 31. Dezember 2026, Dec 31, 2026, 31-Dec-26
    let words: Vec<&str> = text.split([' ', ',', '-', '/']).filter(|w| !w.is_empty()).collect();
    if !(2..=3).contains(&words.len()) {
        return None;
    }
    let month_at = words.iter().take(2).position(|w| month(w, locale).is_some())?;
    let month = month(words[month_at], locale)?;
    let others: Vec<&str> = words.iter().enumerate().filter(|(at, _)| *at != month_at).map(|(_, w)| *w).collect();
    let short = words[month_at].chars().count() <= 5 && !locale.months.iter().any(|m| m.to_lowercase() == words[month_at].to_lowercase());
    let name = if short { "mmm" } else { "mmmm" };
    match others[..] {
        [day] if day.trim_end_matches('.').len() <= 2 => {
            let day = whole(day.trim_end_matches('.'), 2)?;
            Some((date::checked(this_year, month, day as u32)?, alloc::format!("d{} {name}", if locale.date == '.' { "." } else { "" })))
        }
        [year] => Some((date::checked(year_of(year)?, month, 1)?, alloc::format!("{name} yyyy"))),
        [day, year] => {
            let day = whole(day.trim_end_matches('.'), 2)?;
            let format = match (locale.order, locale.date) {
                (Order::MonthFirst, _) => alloc::format!("{name} d, yyyy"),
                (_, '.') => alloc::format!("d. {name} yyyy"),
                _ => alloc::format!("d {name} yyyy"),
            };
            Some((date::checked(year_of(year)?, month, day as u32)?, format))
        }
        _ => None,
    }
}

/// The number of a month by its name, English is understood everywhere.
fn month(word: &str, locale: &Locale) -> Option<u32> {
    let word = word.trim_end_matches('.').to_lowercase();
    if word.chars().count() < 3 {
        return None;
    }
    [locale, Locale::of("en")].into_iter().find_map(|l| (0..12).find(|&m| word == l.months[m].to_lowercase() || word == l.short_months[m].trim_end_matches('.').to_lowercase()).map(|m| m as u32 + 1))
}
