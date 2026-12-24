//! The name under an icon, on one or two lines.
use alloc::{format, string::String};

/// Breaks at the last space or dash that fits. What does not fit on the second
/// line is left out in its middle: the end tells drives and files apart.
pub fn lines(name: &str, fits: impl Fn(&str) -> bool) -> (String, Option<String>) {
    let name = name.trim();
    if fits(name) {
        return (name.into(), None);
    }
    let ends = || name.char_indices().map(|(at, c)| (at + c.len_utf8(), c));
    let breaks = ends().filter(|(_, c)| matches!(c, ' ' | '-' | '_' | '.')).map(|(end, _)| end);
    let whole = breaks.take_while(|end| fits(name[..*end].trim_end())).last();
    let any = || ends().map(|(end, _)| end).take_while(|end| fits(&name[..*end])).last();
    let Some(end) = whole.or_else(any) else { return (String::new(), None) };
    (name[..end].trim_end().into(), Some(shorten(name[end..].trim_start(), fits)))
}

/// Leaves out the middle, so the end stays readable.
pub fn shorten(text: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(text) {
        return text.into();
    }
    let start = text.char_indices().rev().map(|(at, _)| at).nth(4).unwrap_or(0);
    let (head, tail) = (text[..start].trim_end(), text[start..].trim_start());
    head.char_indices()
        .rev()
        .map(|(at, _)| format!("{}…{}", head[..at].trim_end(), tail))
        .find(|line| fits(line))
        .unwrap_or_else(|| "…".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(name: &str) -> (String, Option<String>) {
        lines(name, |line| line.chars().count() <= 13)
    }

    #[test]
    fn short_names_stay_on_one_line() {
        assert_eq!(split("anyOS HD"), ("anyOS HD".into(), None));
        assert_eq!(split(""), ("".into(), None));
    }

    #[test]
    fn long_names_break_between_words() {
        assert_eq!(split("SD/SDHC Card Reader"), ("SD/SDHC Card".into(), Some("Reader".into())));
        assert_eq!(split("Steuer-Unterlagen"), ("Steuer-".into(), Some("Unterlagen".into())));
        assert_eq!(split("Donaudampfschifffahrt"), ("Donaudampfsch".into(), Some("ifffahrt".into())));
    }

    #[test]
    fn the_end_stays_readable() {
        assert_eq!(split("QEMU QEMU HARDDISK QM00001 10.1"), ("QEMU QEMU".into(), Some("HARDDISK…10.1".into())));
        assert_eq!(split("Übersicht über alle Größen.txt"), ("Übersicht".into(), Some("über al…n.txt".into())));
    }

    #[test]
    fn nothing_fits() {
        assert_eq!(lines("abc", |_| false), (String::new(), None));
    }
}
