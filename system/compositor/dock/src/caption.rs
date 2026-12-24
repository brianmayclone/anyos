//! The name of a program under its icon, on one or two lines.
use alloc::{format, string::String};

use crate::label;

/// Breaks between words. A single word that is too long gets a hyphen between
/// two syllables. This is for names of programs: a file name must not gain one.
pub fn lines(name: &str, fits: impl Fn(&str) -> bool) -> (String, Option<String>) {
    let name = name.trim();
    let word = name.split_inclusive([' ', '-', '_', '.']).next().unwrap_or("");
    if fits(name) || fits(word.trim_end()) {
        return label::lines(name, fits);
    }
    match syllables(word).take_while(|at| fits(&format!("{}-", &name[..*at]))).last() {
        Some(at) => (format!("{}-", &name[..at]), Some(label::shorten(&name[at..], fits))),
        None => label::lines(name, fits),
    }
}

/// Where a word may be divided: one consonant goes with the vowel behind it,
/// of several only the last. Three letters stay in front, five go on.
fn syllables(word: &str) -> impl Iterator<Item = usize> + '_ {
    let vowel = |c: char| "aeiouyäöüàáâèéêìíîòóôùúû".contains(c);
    word.char_indices().skip(3).map(|(at, _)| at).filter(move |&at| {
        let mut after = word[at..].chars().flat_map(char::to_lowercase);
        let mut before = word[..at].chars().rev().flat_map(char::to_lowercase);
        let (Some(first), Some(second)) = (after.next(), after.next()) else { return false };
        let Some(last) = before.next() else { return false };
        after.count() >= 3
            && !vowel(first) && first.is_alphabetic() && vowel(second)
            && last.is_alphabetic()
            // These letters are one sound.
            && !matches!((last, first), ('c', 'h' | 'k') | ('p' | 't' | 's', 'h') | ('q', _))
            && !(matches!(first, 'r' | 'l') && "bcdfgkptv".contains(last))
            && (vowel(last) || before.any(vowel))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(name: &str) -> (String, String) {
        let (first, second) = lines(name, |line| line.chars().count() <= 15);
        (first, second.unwrap_or_default())
    }

    #[test]
    fn names_break_between_words() {
        assert_eq!(split("Kalender"), ("Kalender".into(), "".into()));
        assert_eq!(split("Markdown-Betrachter"), ("Markdown-".into(), "Betrachter".into()));
        assert_eq!(split("Visualizzatore Markdown"), ("Visualizzatore".into(), "Markdown".into()));
    }

    #[test]
    fn a_long_word_breaks_between_syllables() {
        assert_eq!(split("Festplattendienstprogramm"), ("Festplatten-".into(), "dienstprogramm".into()));
        assert_eq!(split("Benachrichtigungen"), ("Benachrichti-".into(), "gungen".into()));
    }

    #[test]
    fn one_sound_stays_together() {
        let parts = |w: &'static str| syllables(w).map(|at| &w[at..]).collect::<alloc::vec::Vec<_>>();
        assert_eq!(parts("Übersicht"), ["sicht"]);
        assert_eq!(parts("Benachrichtigungen"), ["richtigungen", "tigungen", "gungen"]);
        assert!(parts("Bäcker").is_empty() && parts("").is_empty());
    }

    #[test]
    fn a_word_without_syllables_is_still_shown() {
        let (first, second) = split("XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX");
        assert!(first.len() == 15 && second.contains('…'));
    }
}
