//! The languages of the game. Its texts are written in German where they are
//! used, and other languages are looked up when a text is drawn. Sentences
//! with numbers or names in them are put together by `say!`.

mod seasons;
mod crops;
mod drones;
mod digger;
mod education;
mod maintenance;
mod observatory;
mod paper;
mod play;
mod rules;
mod council;
mod health;
mod security;
mod waste;
mod springs;

use alloc::string::{String, ToString};
use core::fmt::{Display, Write};
use core::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Tongue {
    German,
    English,
}

/// There is one screen and one reader, so this belongs to nobody else.
static TONGUE: AtomicU8 = AtomicU8::new(Tongue::German as u8);

pub fn speak(tongue: Tongue) {
    TONGUE.store(tongue as u8, Ordering::Relaxed);
}
pub fn tongue() -> Tongue {
    if TONGUE.load(Ordering::Relaxed) == Tongue::English as u8 { Tongue::English } else { Tongue::German }
}

/// German and English, in the order of the German texts.
pub static LISTS: [&[(&str, &str)]; 15] = [&rules::WORDS, &play::WORDS, &paper::WORDS, &seasons::WORDS, &crops::WORDS, &maintenance::WORDS, &observatory::WORDS, &drones::WORDS, &education::WORDS, &digger::WORDS, &council::WORDS, &health::WORDS, &security::WORDS, &waste::WORDS, &springs::WORDS];

/// The English words for a German text, if somebody wrote them down.
pub fn english(text: &str) -> Option<&'static str> {
    LISTS.iter().find_map(|list| list.binary_search_by(|w| w.0.cmp(text)).ok().map(|i| list[i].1))
}

/// This text in the language of the reader. Names that players gave and
/// numbers stay as they are.
pub fn t(text: &str) -> &str {
    match tongue() {
        Tongue::German => text,
        Tongue::English => english(text).unwrap_or(text),
    }
}

/// Fill the places `{}` of a sentence in turn. A translation may name them by
/// their number instead, as `{1}`, if its order is another one.
pub fn fill(sentence: &str, parts: &[&dyn Display]) -> String {
    let mut out = String::new();
    let mut rest = t(sentence);
    let mut turn = 0;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((number, after)) = after.split_once('}') else { break };
        let n = number.parse().unwrap_or(turn);
        turn += 1;
        if let Some(part) = parts.get(n) {
            // Many parts are words of the game themselves.
            let _ = out.write_str(t(&part.to_string()));
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// What stands between whole numbers and their parts.
pub fn comma() -> char {
    if tongue() == Tongue::German { ',' } else { '.' }
}
/// What stands between thousands.
pub fn thousands() -> char {
    if tongue() == Tongue::German { '.' } else { ',' }
}

/// A sentence in the language of the reader: `say!("{} von {}", a, b)`.
#[macro_export]
macro_rules! say {
    ($text:literal $(, $part:expr)* $(,)?) => {
        $crate::words::fill($text, &[$(&$part),*])
    };
}
