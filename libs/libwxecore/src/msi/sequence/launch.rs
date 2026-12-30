//! Additional operands for the worker's LaunchCondition check.
//! Keep property comparisons out of the static ordering and feature passes.
use super::{condition, expr, identifier, Props};
use core::cmp::Ordering;

pub(super) fn evaluate(text: &str, props: &Props) -> Option<bool> {
    // A non-ASCII literal can decide an AND or OR before the general
    // evaluator reaches the other operand. Use PE text ordering throughout.
    if text.is_ascii() {
        if let Some(result) = condition(text, props) {
            return Some(result);
        }
    }
    if text.bytes().any(|b| b.is_ascii_control()) {
        return None;
    }
    expr(text, props, 0, true)
}

fn keyword(s: &str, words: &[&str]) -> bool {
    words.iter().any(|word| s.eq_ignore_ascii_case(word))
}

pub(super) fn property(s: &str) -> bool {
    identifier(s)
        && matches!(s.as_bytes()[0], b'A'..=b'Z' | b'a'..=b'z' | b'_')
        && !keyword(s, &["AND", "OR", "NOT", "XOR", "EQV", "IMP"])
}

// Both operands are strings, even if they look like numbers.
// Match the UTF-16 ordering and limited case fold of msi_condition.h.
pub(super) fn compare(left: &str, right: &str, insensitive: bool) -> Option<Ordering> {
    if left.encode_utf16().count() > 32767 || right.encode_utf16().count() > 32767 {
        return None;
    }
    let fold = |ch| {
        if insensitive && matches!(ch, 0x61..=0x7a | 0xe0..=0xf6 | 0xf8..=0xfe) {
            ch - 32
        } else {
            ch
        }
    };
    Some(
        left.encode_utf16()
            .map(fold)
            .cmp(right.encode_utf16().map(fold)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::borrow::Cow;

    #[test]
    fn version_search_separates_requirements_from_unresolved_stops() {
        use super::super::super::{appsearch, options::Options, schedule::tests::sample};
        use super::super::cost_for_user;
        let db = sample(&[
            ("Directory", &[&["TARGETDIR"], &[""], &["SourceDir"]]),
            ("Component", &[&["Test"], &[""], &["TARGETDIR"], &["#0"], &[""], &[""]]),
            ("RegLocator", &[&["Version"], &["#2"], &[r"Software\Demo"], &["Major"], &["#18"]]),
            ("AppSearch", &[&["CURRENT"], &["Version"]]),
            ("LaunchCondition", &[
                &["Privileged", "Installed Or (CURRENT >= MinVersion)"],
                &["Account", "Version"],
            ]),
            ("CustomAction", &[
                &["StopA", "StopB"], &["#19", "#19"], &["", ""], &["A", "B"], &[""; 4],
            ]),
            ("InstallExecuteSequence", &[
                &["AppSearch", "LaunchConditions", "StopA", "StopB", "CostFinalize"],
                &["", "", "0", "PrivateStop", ""], &["#25", "#50", "#60", "#70", "#1000"],
            ]),
        ]);
        for (root, admin, stop, version) in [
            (2, true, Some(""), false),
            (18, false, Some(""), true),
            (18, true, None, true),
            (18, true, Some("yes"), true),
            (18, true, Some(""), true),
        ] {
            let mut options = Options::default();
            options.registry = true;
            options.values.insert("MinVersion".into(), "#10".into());
            if let Some(value) = stop {
                options.values.insert("PrivateStop".into(), value.into());
            }
            options.search = Some(appsearch::query(&db, &options, |view, _, _| {
                assert_eq!(view, 18);
                Ok((root == view).then(|| (4, 10u32.to_le_bytes().to_vec())))
            }).unwrap());
            let preview = cost_for_user(&db, &options, false, admin).unwrap();
            assert_eq!(preview.checks.required, [Some(admin), Some(version)]);
            assert_eq!(preview.checks.stops, [Some(false), stop.map(|s| !s.is_empty())]);
            assert_eq!(preview.refused, !admin || !version || stop == Some("yes"));
            assert_eq!(cost_for_user(&db, &options, true, admin).is_some(),
                       admin && version && stop == Some(""));
        }
    }

    #[test]
    fn launch_property_and_literal_use_the_same_text_order() {
        let mut props = Props::from([
            ("Label", Cow::Borrowed("ä")),
            ("CURRENT", Cow::Borrowed("#10")),
            ("MinVersion", Cow::Borrowed("#10")),
        ]);
        for (text, expected) in [
            (r#"Label ~<> "Ä" AND CURRENT = MinVersion"#, false),
            (r#"Label ~= "Ä" OR CURRENT <> MinVersion"#, true),
        ] {
            assert_eq!(condition(text, &props), None);
            assert_eq!(evaluate(text, &props), Some(expected));
        }
        assert_eq!(
            evaluate(r#"1XOR 0 OR Label ~= "Ä" OR CURRENT <> MinVersion"#, &props),
            None
        );
        props.insert("Label", Cow::Borrowed("𐀀"));
        assert_eq!(
            evaluate("Label < \"\u{e000}\" AND CURRENT = MinVersion", &props),
            Some(true)
        );
    }

    #[test]
    fn launch_property_comparison_uses_known_text() {
        let mut props = Props::from([
            ("Installed", Cow::Borrowed("")),
            ("CURRENT", Cow::Borrowed("#10")),
            ("MinVersion", Cow::Borrowed("#10")),
        ]);
        let guard = "Installed Or (CURRENT >= MinVersion)";
        assert_eq!(condition(guard, &props), None);
        for unknown in ["1XOR 0", "1 EQV 0", "1IMP 0", "Missing"] {
            let text = alloc::format!("{unknown} OR CURRENT = MinVersion");
            assert_eq!(evaluate(&text, &props), None);
        }
        props.insert("Label", Cow::Borrowed("A XOR B"));
        assert_eq!(
            evaluate(r#"Label = "A XOR B" AND CURRENT = MinVersion"#, &props),
            Some(true)
        );
        assert_eq!(evaluate(guard, &props), Some(true));
        props.insert("MinVersion", Cow::Borrowed("#11"));
        assert_eq!(evaluate(guard, &props), Some(false));
        props.insert("CURRENT", Cow::Borrowed("9"));
        props.insert("MinVersion", Cow::Borrowed("10"));
        assert_eq!(evaluate(guard, &props), Some(true));
        assert_eq!(evaluate("CURRENT >= 10", &props), Some(false));
        assert_eq!(evaluate("CURRENT = Missing", &props), None);
        assert_eq!(evaluate("CURRENT >= minversion", &props), None);
        assert_eq!(evaluate("1 XOR 0 AND CURRENT = MinVersion", &props), None);
        assert_eq!(compare("ä", "Ä", true), Some(Ordering::Equal));
        assert_eq!(compare("𐀀", "\u{e000}", false), Some(Ordering::Less));
    }
}

#[cfg(test)]
#[derive(Default)]
pub(super) struct Checks {
    pub(super) required: alloc::vec::Vec<Option<bool>>,
    pub(super) stops: alloc::vec::Vec<Option<bool>>,
}

#[cfg(test)]
impl Checks {
    fn report(&self, refused: bool) {
        let states = |rows: &[Option<bool>]| rows.iter().map(|value| match value {
            Some(true) => '1',
            Some(false) => '0',
            None => '?',
        }).collect::<alloc::string::String>();
        assert_eq!(refused, self.required.contains(&Some(false)) || self.stops.contains(&Some(true)));
        std::println!("conditions required={} stops={}", states(&self.required), states(&self.stops));
    }
}

#[test]
#[ignore = "WXE_TEST_STORAGES_MSI with a raw Windows major version registry search"]
fn preview_version_search() {
    use super::super::{appsearch, compound, options::Options};
    use std::os::unix::fs::FileExt;

    let file = std::fs::File::open(std::env::var("WXE_TEST_STORAGES_MSI").unwrap()).unwrap();
    let size = file.metadata().unwrap().len() as usize;
    let db = compound::decode_metadata(size, |at, out| {
        file.read_exact_at(out, at as u64).ok()
    }).unwrap();
    for (view, major) in [(2, 10u32), (18, 1), (18, 9), (18, 10), (18, 11)] {
        let mut options = Options::default();
        options.registry = true;
        let mut requested = Vec::new();
        let search = appsearch::query(&db, &options, |root, path, name| {
            if matches!(root, 2 | 18)
                && path.eq_ignore_ascii_case(r"Software\Microsoft\Windows NT\CurrentVersion")
                && name.eq_ignore_ascii_case("CurrentMajorVersionNumber")
            {
                requested.push(root);
                if view == root {
                    return Ok(Some((4, major.to_le_bytes().to_vec())));
                }
            }
            Ok(None)
        }).unwrap();
        assert!(!requested.is_empty());
        assert_eq!(search.unsupported, 0);
        let raw = alloc::format!("#{major}");
        assert!(search.values.values().flatten().all(|value| value == &raw));
        let found = search.values.values().flatten().count();
        assert_eq!(found != 0, requested.contains(&view));
        options.search = Some(search);
        for admin in [false, true] {
            let preview = super::cost_for_user(&db, &options, false, admin).unwrap();
            std::println!(
                "version search requested={requested:?} supplied={view} major={major} \
                 found={found} admin={admin} refused={}", preview.refused
            );
            preview.checks.report(preview.refused);
        }
    }
}
