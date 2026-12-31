//! Texts. Places count letters from 1.
use super::{num, of};
use crate::{calc::{self, Answer, Arg, Machine}, value::{Error, Value}};
use alloc::{format, string::String, sync::Arc, vec::Vec};

/// As long as a cell may be.
const LONGEST: usize = 32_767;

pub(super) fn say(text: &str) -> Answer {
    if text.len() > LONGEST && text.chars().count() > LONGEST { Err(Error::Value.into()) } else { Ok(Value::text(text)) }
}

/// A count of letters: not negative, `other` when left out.
fn letters(m: &Machine, v: &[Value], at: usize, other: f64) -> Answer<usize> {
    let count = v.get(at).map_or(Ok(other), |v| m.number(v))?;
    if count < 0.0 { Err(Error::Value.into()) } else { Ok(count.min(1e9) as usize) }
}

pub(super) fn left(m: &mut Machine, v: &[Value]) -> Answer {
    let count = letters(m, v, 1, 1.0)?;
    say(&m.text(&v[0])?.chars().take(count).collect::<String>())
}

pub(super) fn right(m: &mut Machine, v: &[Value]) -> Answer {
    let (text, count) = (m.text(&v[0])?, letters(m, v, 1, 1.0)?);
    let all = text.chars().count();
    say(&text.chars().skip(all.saturating_sub(count)).collect::<String>())
}

pub(super) fn mid(m: &mut Machine, v: &[Value]) -> Answer {
    let (start, count) = (letters(m, v, 1, 1.0)?, letters(m, v, 2, 0.0)?);
    if start == 0 {
        return Err(Error::Value.into());
    }
    say(&m.text(&v[0])?.chars().skip(start - 1).take(count).collect::<String>())
}

/// Letters without a partner of the same length stay, such as ß.
pub(super) fn with_case(text: &str, upper: bool) -> String {
    let one = |c: char, other: &mut dyn Iterator<Item = char>| match (other.next(), other.next()) {
        (Some(new), None) => new,
        _ => c,
    };
    text.chars().map(|c| if upper { one(c, &mut c.to_uppercase()) } else { one(c, &mut c.to_lowercase()) }).collect()
}

pub(super) fn proper(m: &mut Machine, v: &[Value]) -> Answer {
    let mut result = String::new();
    let mut inside = false;
    for c in m.text(&v[0])?.chars() {
        if inside {
            result.extend(c.to_lowercase());
        } else {
            result.extend(c.to_uppercase());
        }
        inside = c.is_alphabetic();
    }
    say(&result)
}

pub(super) fn trim(m: &mut Machine, v: &[Value]) -> Answer {
    let text = m.text(&v[0])?;
    say(&text.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "))
}

pub(super) fn clean(m: &mut Machine, v: &[Value]) -> Answer {
    say(&m.text(&v[0])?.chars().filter(|c| *c as u32 >= 32).collect::<String>())
}

/// Letters 128 to 159 of the code page of Windows.
const WINDOWS: [u16; 32] = [
    0x20AC, 0x81, 0x201A, 0x192, 0x201E, 0x2026, 0x2020, 0x2021, 0x2C6, 0x2030, 0x160, 0x2039, 0x152, 0x8D, 0x17D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x2DC, 0x2122, 0x161, 0x203A, 0x153, 0x9D, 0x17E, 0x178,
];

pub(super) fn char_(m: &mut Machine, v: &[Value]) -> Answer {
    let code = libm::trunc(m.number(&v[0])?);
    if !(1.0..256.0).contains(&code) {
        return Err(Error::Value.into());
    }
    let code = code as u32;
    let letter = if (128..160).contains(&code) { WINDOWS[code as usize - 128] as u32 } else { code };
    say(char::from_u32(letter).unwrap_or('?').encode_utf8(&mut [0; 4]))
}

pub(super) fn code(m: &mut Machine, v: &[Value]) -> Answer {
    let first = m.text(&v[0])?.chars().next().ok_or(Error::Value)? as u32;
    num(match WINDOWS.iter().position(|w| *w as u32 == first) {
        Some(at) => at as f64 + 128.0,
        None if first < 256 => first as f64,
        None => 63.0,
    })
}

pub(super) fn unichar(m: &mut Machine, v: &[Value]) -> Answer {
    let code = libm::trunc(m.number(&v[0])?);
    if !(1.0..1_114_112.0).contains(&code) {
        return Err(Error::Value.into());
    }
    say(char::from_u32(code as u32).ok_or(Error::NotAvailable)?.encode_utf8(&mut [0; 4]))
}

pub(super) fn unicode(m: &mut Machine, v: &[Value]) -> Answer {
    num(m.text(&v[0])?.chars().next().ok_or(Error::Value)? as u32 as f64)
}

pub(super) fn exact(m: &mut Machine, v: &[Value]) -> Answer {
    Ok(Value::Bool(m.text(&v[0])? == m.text(&v[1])?))
}

/// The place of the first letter to look at, from 0.
fn start(m: &Machine, v: &[Value], text: &str) -> Answer<usize> {
    let from = letters(m, v, 2, 1.0)?;
    if from == 0 || from > text.chars().count() + 1 { Err(Error::Value.into()) } else { Ok(from - 1) }
}

fn find_in(text: &str, wanted: &str, from: usize) -> Option<usize> {
    let skip: usize = text.chars().take(from).map(char::len_utf8).sum();
    text[skip..].find(wanted).map(|at| from + text[skip..skip + at].chars().count())
}

pub(super) fn find(m: &mut Machine, v: &[Value]) -> Answer {
    let (wanted, text) = (m.text(&v[0])?, m.text(&v[1])?);
    let from = start(m, v, &text)?;
    num(find_in(&text, &wanted, from).ok_or(Error::Value)? as f64 + 1.0)
}

pub(super) fn search(m: &mut Machine, v: &[Value]) -> Answer {
    let (wanted, text) = (m.text(&v[0])?, m.text(&v[1])?);
    let from = start(m, v, &text)?;
    let found = if calc::has_pattern(&wanted) {
        calc::search(&wanted, &text, from)
    } else {
        // Letters that change their length are rare, then the slow way is right
        let (low, wanted_low) = (text.to_lowercase(), wanted.to_lowercase());
        if low.chars().count() == text.chars().count() { find_in(&low, &wanted_low, from) } else { calc::search(&wanted, &text, from) }
    };
    num(found.ok_or(Error::Value)? as f64 + 1.0)
}

pub(super) fn replace(m: &mut Machine, v: &[Value]) -> Answer {
    let (text, start, count, new) = (m.text(&v[0])?, letters(m, v, 1, 1.0)?, letters(m, v, 2, 0.0)?, m.text(&v[3])?);
    if start == 0 {
        return Err(Error::Value.into());
    }
    let before: String = text.chars().take(start - 1).collect();
    say(&(before + &new + &text.chars().skip(start - 1 + count).collect::<String>()))
}

pub(super) fn substitute(m: &mut Machine, v: &[Value]) -> Answer {
    let (text, old, new) = (m.text(&v[0])?, m.text(&v[1])?, m.text(&v[2])?);
    if old.is_empty() {
        return say(&text);
    }
    match v.get(3) {
        None => {
            if text.len() / old.len() * new.len() > LONGEST * 8 {
                return Err(Error::Value.into());
            }
            say(&text.replace(&*old, &new))
        }
        Some(which) => {
            let which = libm::trunc(m.number(which)?);
            if which < 1.0 {
                return Err(Error::Value.into());
            }
            match text.match_indices(&*old).nth(which as usize - 1) {
                Some((at, _)) => say(&(String::from(&text[..at]) + &new + &text[at + old.len()..])),
                None => say(&text),
            }
        }
    }
}

pub(super) fn repeat(m: &mut Machine, v: &[Value]) -> Answer {
    let (text, count) = (m.text(&v[0])?, letters(m, v, 1, 0.0)?);
    if text.len().saturating_mul(count) > LONGEST * 4 {
        return Err(Error::Value.into());
    }
    say(&text.repeat(count))
}

pub(super) fn value(m: &mut Machine, v: &[Value]) -> Answer {
    match &v[0] {
        Value::Bool(_) => Err(Error::Value.into()),
        value => num(m.number(value)?),
    }
}

pub(super) fn number_value(m: &mut Machine, v: &[Value]) -> Answer {
    let text = m.text(&v[0])?;
    let sign = |at: usize, usual: char| -> Answer<Option<char>> { Ok(match v.get(at) { Some(v) => m.text(v)?.chars().next(), None => Some(usual) }) };
    let (decimal, group) = (sign(1, m.book.locale.decimal)?, sign(2, m.book.locale.group)?);
    let mut plain: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if plain.is_empty() {
        return num(0.0);
    }
    let percent = plain.chars().rev().take_while(|c| *c == '%').count();
    plain.truncate(plain.len() - percent);
    let (whole, part) = match decimal.and_then(|d| plain.split_once(d)) {
        Some((whole, part)) => (whole, Some(part)),
        None => (plain.as_str(), None),
    };
    let mut digits: String = whole.chars().filter(|c| Some(*c) != group).collect();
    if let Some(part) = part {
        digits.push('.');
        digits.push_str(part);
    }
    if !digits.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'+' | b'-' | b'e' | b'E')) {
        return Err(Error::Value.into());
    }
    let number: f64 = digits.parse().map_err(|_| Error::Value)?;
    num(number / libm::pow(100.0, percent as f64))
}

pub(super) fn text(m: &mut Machine, v: &[Value]) -> Answer {
    let code = m.text(&v[1])?;
    let code = libnumfmt::code::from_local(&code, m.book.locale);
    match &v[0] {
        Value::Text(text) => match m.number(&v[0]) {
            // Excel turns texts that are numbers into numbers here
            Ok(number) => shown(m, number, &code),
            Err(_) => say(&libnumfmt::show_text(text, &code).text),
        },
        Value::Bool(_) => say(&m.text(&v[0])?),
        value => shown(m, m.number(value)?, &code),
    }
}

fn shown(m: &Machine, number: f64, code: &str) -> Answer {
    if code.is_empty() {
        return say("");
    }
    let shown = libnumfmt::show(number, code, m.book.locale, m.book.from_1904);
    // A date that does not exist
    if shown.text.is_empty() && shown.fill.is_some() {
        return Err(Error::Value.into());
    }
    say(&shown.text.replace(['\u{2007}', '\u{2008}'], " "))
}

pub(super) fn fixed(m: &mut Machine, v: &[Value]) -> Answer {
    let number = m.number(&v[0])?;
    let decimals = v.get(1).map_or(Ok(2.0), |v| m.number(v))?.clamp(-127.0, 127.0) as i32;
    let plain = v.get(2).map_or(Ok(false), |v| m.truth(v))?;
    let zeros = "0".repeat(decimals.max(0) as usize);
    let code = format!("{}{}{zeros}", if plain { "0" } else { "#,##0" }, if decimals > 0 { "." } else { "" });
    say(&libnumfmt::show(libnumfmt::digits::round(number, decimals), &code, m.book.locale, false).text)
}

/// The usual currency of the language. A negative amount in dollars stands in brackets.
pub(super) fn dollar(m: &mut Machine, v: &[Value]) -> Answer {
    let number = m.number(&v[0])?;
    let decimals = v.get(1).map_or(Ok(2.0), |v| m.number(v))?.clamp(-127.0, 127.0) as i32;
    let digits = format!("{}{}", if decimals > 0 { "." } else { "" }, "0".repeat(decimals.max(0) as usize));
    let mut code = m.book.locale.currency_format().replace(".00", &digits);
    if m.book.locale.language == "en" {
        code = format!("{code};({code})");
    }
    say(&libnumfmt::show(libnumfmt::digits::round(number, decimals), &code, m.book.locale, false).text)
}

/// All values of some arguments as texts, empty cells as well.
fn texts(m: &mut Machine, args: &[Arg], visit: &mut dyn FnMut(&str) -> Answer<()>) -> Answer<()> {
    for arg in args {
        let areas = match arg {
            Arg::Areas(list) => list.iter().map(|(id, area)| Arg::Area(*id, *area)).collect(),
            other => alloc::vec![other.clone()],
        };
        for arg in areas {
            match arg {
                Arg::Area(..) | Arg::Many(_) => {
                    for value in &m.array(&arg)?.values {
                        visit(&m.text(value)?)?;
                    }
                }
                _ => {
                    let value = m.value(&arg)?;
                    visit(&m.text(&value)?)?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn concat(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let mut result = String::new();
    texts(m, args, &mut |text| {
        result.push_str(text);
        if result.len() > LONGEST * 4 { Err(Error::Value.into()) } else { Ok(()) }
    })?;
    of(say(&result))
}

pub(super) fn concatenate(m: &mut Machine, v: &[Value]) -> Answer {
    let parts = v.iter().map(|v| m.text(v)).collect::<Answer<Vec<Arc<str>>>>()?;
    say(&parts.concat())
}

pub(super) fn join(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let between = m.array(&args[0])?.values.iter().map(|v| m.text(v)).collect::<Answer<Vec<_>>>()?;
    let skip = match &args[1] {
        Arg::Missing => true,
        arg => m.value(arg).and_then(|v| m.truth(&v))?,
    };
    let (mut result, mut count) = (String::new(), 0);
    texts(m, &args[2..], &mut |text| {
        if skip && text.is_empty() {
            return Ok(());
        }
        if count > 0 && !between.is_empty() {
            result.push_str(&between[(count - 1) % between.len()]);
        }
        count += 1;
        result.push_str(text);
        if result.len() > LONGEST * 4 { Err(Error::Value.into()) } else { Ok(()) }
    })?;
    of(say(&result))
}

const ROMAN: [(u32, &str); 13] = [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];

pub(super) fn roman(m: &mut Machine, v: &[Value]) -> Answer {
    let mut number = libm::trunc(m.number(&v[0])?);
    // The shortened forms 1 to 4 are not made
    let classic = match v.get(1) {
        None | Some(Value::Bool(true)) => true,
        Some(form) => m.number(form)? == 0.0,
    };
    if !(0.0..4000.0).contains(&number) || !classic {
        return Err(Error::Value.into());
    }
    let mut text = String::new();
    for (value, letters) in ROMAN {
        while number >= value as f64 {
            text.push_str(letters);
            number -= value as f64;
        }
    }
    say(&text)
}

pub(super) fn arabic(m: &mut Machine, v: &[Value]) -> Answer {
    let text = m.text(&v[0])?.trim().to_uppercase();
    let (minus, text) = text.strip_prefix('-').map_or((false, text.as_str()), |t| (true, t));
    if text.len() > 255 {
        return Err(Error::Value.into());
    }
    let digits = text.chars().map(|c| ROMAN.iter().find(|r| r.1.len() == 1 && r.1.starts_with(c)).map(|r| r.0 as f64)).collect::<Option<Vec<_>>>().ok_or(Error::Value)?;
    let sum: f64 = digits.iter().enumerate().map(|(at, d)| if digits.get(at + 1).is_some_and(|next| next > d) { -d } else { *d }).sum();
    num(if minus { -sum } else { sum })
}
