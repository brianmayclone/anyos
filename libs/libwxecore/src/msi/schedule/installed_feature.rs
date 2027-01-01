//! An action that requires a previously local feature cannot run during
//! the original install. Receipt validation reconstructs that same plan.
use super::super::{lifecycle, native_image, sequence::Step};
use super::{continue_group::reserved, identifier, validate_dll, word, Actions, Streams};
use alloc::collections::BTreeSet;

// Recognize only conjunctions of feature state tests and a patch guard.
// !Feature is installed state. &Feature is a request and never proves
// prior installation, even when ADDLOCAL selects every feature.
fn requires_local(text: &str, features: &BTreeSet<&str>) -> bool {
    if text.len() > 4096 {
        return false;
    }
    let mut parts = text
        .split([' ', '\t', '\r', '\n'])
        .filter(|s| !s.is_empty());
    let mut local = false;
    loop {
        let Some(term) = parts.next() else {
            return false;
        };
        if term.eq_ignore_ascii_case("NOT") {
            if parts.next() != Some("PATCH") {
                return false;
            }
        } else {
            let Some((key, state)) = term.split_once('=') else {
                return false;
            };
            let Some(id) = key.strip_prefix(['!', '&']) else {
                return false;
            };
            if !features.contains(id) || !matches!(state, "2" | "3") {
                return false;
            }
            local |= key.starts_with('!') && state == "3";
        }
        match parts.next() {
            None => return local,
            Some(op) if op.eq_ignore_ascii_case("AND") => (),
            _ => return false,
        }
    }
}

// Only mark inactive calls after the validated live prefix. No additional
// call is dispatched and the full sequence still undergoes order checks.
pub(super) fn record<'a>(
    db: &Streams,
    pool: &[&'a str],
    table: &[u8],
    actions: &Actions,
    steps: &[Step<'a>],
    last: usize,
    names: &mut alloc::vec::Vec<&'a str>,
) -> Option<()> {
    let Some(init) = steps.iter().position(|s| {
        s.name == "InstallInitialize"
            && s.order > 0
            && s.condition.is_empty()
            && !actions.contains_key(s.name)
    }) else {
        return Some(());
    };
    if init <= last + 1
        || !steps[last + 1..init]
            .iter()
            .any(|s| s.condition.contains('!'))
    {
        return Some(());
    }
    let Some(data) = db.get("!Feature") else {
        return Some(());
    };
    let n = data.len() / 16;
    if n > 4096 || n * 16 != data.len() {
        return None;
    }
    let mut features = BTreeSet::new();
    for row in 0..n {
        let name = *pool.get(word(data, 2 * row)?)?;
        if !identifier(name) || !features.insert(name) {
            return None;
        }
    }
    for i in last + 1..init {
        let s = &steps[i];
        let Some(&(1 | 65 | 257 | 321, 0, row)) = actions.get(s.name) else {
            continue;
        };
        if steps[i - 1].order == s.order
            || steps[i + 1].order == s.order
            || reserved(s.name)
            || lifecycle::hook(s.name)
            || native_image::action(s.name)
            || !requires_local(s.condition, &features)
        {
            continue;
        }
        if names.len() >= 128 {
            return None;
        }
        validate_dll(db, pool, table, actions.len(), row)?;
        names.push(s.name);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::super::{live_steps, tests::sample};
    use super::*;

    #[test]
    fn installed_feature_needs_positive_installed_state() {
        let features = BTreeSet::from(["Extra"]);
        for condition in [
            "!Extra=3",
            "&Extra=2 And !Extra=3 And Not PATCH",
            "NOT PATCH AND !Extra=3 AND &Extra=3",
        ] {
            assert!(requires_local(condition, &features), "{condition}");
        }
        for condition in [
            "!Extra=2",
            "&Extra=3",
            "!Missing=3",
            "!Extra=3 OR FLAG",
            "NOT !Extra=3",
            "!Extra=3 AND",
            "!Extra=3 AND &X=2",
            "!Extra=3 AND NOT PATCH OR X",
            "!Extra=30",
            "!Extra=3 AND !Extra=",
        ] {
            assert!(!requires_local(condition, &features), "{condition}");
        }
    }

    #[test]
    fn installed_feature_records_only_a_unique_validated_call_after_cost() {
        let make = |kind, order, source| {
            sample(&[
                (
                    "Property",
                    &[
                        &["ProductCode"],
                        &["{11111111-2222-3333-4444-555555555555}"],
                    ],
                ),
                ("Feature", &[&["Extra"], &["", "", "", "", "#1", "", "#0"]]),
                ("Binary", &[&["Lib"], &[""]]),
                (
                    "CustomAction",
                    &[
                        &["Set", "Remove"],
                        &["#65", kind],
                        &["Lib", source],
                        &["Set", "Cancel"],
                        &["", "", "", ""],
                    ],
                ),
                (
                    "InstallExecuteSequence",
                    &[
                        &[
                            "CostFinalize",
                            "Set",
                            "InstallValidate",
                            "Remove",
                            "InstallInitialize",
                            "InstallFinalize",
                        ],
                        &["", "", "", "&Extra=2 And !Extra=3 And Not PATCH", "", ""],
                        &["#500", "#502", "#650", order, "#700", "#800"],
                    ],
                ),
            ])
        };
        let db = make("#65", "#673", "Lib");
        let options = super::super::super::options::Options::parse("ADDLOCAL=ALL").unwrap();
        let (plan, names) = live_steps(&db, &options, &[], &|_| Some(true), true).unwrap();
        assert_eq!(names, ["Set", "Remove"]);
        assert_eq!(
            plan.iter().map(|s| s.name).collect::<alloc::vec::Vec<_>>(),
            ["CostFinalize", "Set"]
        );
        assert!(live_steps(&db, &options, &[], &|_| Some(false), true).is_none());
        for other in [
            make("#193", "#673", "Lib"),
            make("#65", "#650", "Lib"),
            make("#65", "#701", "Lib"),
        ] {
            assert_eq!(
                live_steps(&other, &options, &[], &|_| Some(true), true)
                    .unwrap()
                    .1,
                ["Set"]
            );
        }
        let bad = make("#65", "#673", "Missing");
        assert!(live_steps(&bad, &options, &[], &|_| Some(true), true).is_none());
    }
}
