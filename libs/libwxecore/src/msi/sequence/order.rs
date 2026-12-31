//! Compare sequence positions after the transaction has evaluated conditions.
use super::super::schedule;
use super::{folders, no_odbc_tables, ordered_steps, Step, Streams};
use alloc::{collections::BTreeSet, vec::Vec};

pub(in super::super) type Inactive<'a> = BTreeSet<&'a str>;

pub(in super::super) fn same_inactive(live: &Inactive, replay: &Inactive) -> bool {
    let same = live == replay;
    #[cfg(feature = "msi-snapshot-trace")]
    if !same {
        let (lost, added) = changes(live, replay);
        let line = alloc::format!("[wxe-msi] inactive replay lost={lost} added={added}\n");
        anyos_std::fs::write(2, line.as_bytes());
    }
    same
}

#[cfg(any(test, feature = "msi-snapshot-trace"))]
fn changes(live: &Inactive, replay: &Inactive) -> (usize, usize) {
    (live.difference(replay).count(), replay.difference(live).count())
}

// A live observation applies only to this one condition. The removal
// action alone must still resolve the ordering tie during receipt replay.
pub(super) fn live_pair(step: &Step, props: &super::Props, options: &super::super::options::Options) -> bool {
    let inactive = step.name == step.condition && !props.contains_key(step.name)
        && props.get("REMOVE").is_some_and(|v| v.is_empty())
        && options.inactive_pairs.iter().any(|name| name == step.name);
    #[cfg(feature = "msi-snapshot-trace")]
    if inactive {
        let line = alloc::format!("[wxe-msi] inactive live pair position={}\n", step.order);
        anyos_std::fs::write(2, line.as_bytes());
    }
    inactive
}

// The transaction and receipt replay must both see the action disabled.
// Require an empty removal selection alone to rule out the condition.
pub(super) fn removal_only(text: &str, active: Option<bool>) -> bool {
    active == Some(false) && removal_guard(text)
}

pub(in super::super) fn removal_guard(text: &str) -> bool {
    if text.len() > 4096 {
        return false;
    }
    let Some(prefix) = text.trim().strip_suffix(r#"REMOVE="ALL""#) else {
        return false;
    };
    if prefix.is_empty() {
        return true;
    }
    let Some((group, op)) = prefix.trim_end().rsplit_once(' ') else {
        return false;
    };
    if !op.eq_ignore_ascii_case("AND") || !prefix.ends_with(' ') {
        return false;
    }
    super::feature_guard::group_valid(group, |_, _| true)
}

// Costing visits each row with its current session properties. Only the
// property row can prove that its independent call is disabled. Neither
// feature branch writes properties, so both see the same costed selection.
pub(super) fn record_inactive<'a>(
    preview: &mut super::Preview<'a>,
    steps: &[Step<'a>],
    step: &Step<'a>,
    props: &super::Props,
    active: Option<bool>,
) {
    if active != Some(false) || !props.get("REMOVE").is_some_and(|s| s.is_empty()) {
        return;
    }
    let start = steps.partition_point(|s| s.order < step.order);
    let len = steps[start..].partition_point(|s| s.order == step.order);
    let group = &steps[start..start + len];
    if len == 2 && removal_only(step.condition, active) {
        preview.inactive_deferred.insert(step.name);
    } else if len == 3 {
        if let Some(other) =
            inactive_branch(group, step, props, &preview.features, &preview.advertised)
        {
            preview.inactive_deferred.extend([step.name, other]);
        }
    }
}

fn inactive_branch<'a>(
    group: &[Step<'a>],
    step: &Step<'a>,
    props: &super::Props,
    features: &[(&str, Option<bool>)],
    advertised: &[&str],
) -> Option<&'a str> {
    let key = step.condition;
    if !super::identifier(key)
        || !key.as_bytes()[0].is_ascii_alphabetic()
        || !props.get(key)?.is_empty()
    {
        return None;
    }
    let mut peers = group.iter().filter(|s| s.name != step.name);
    let (a, b) = (peers.next()?, peers.next()?);
    let negates = |left: &str, right: &str| {
        left.split_once(' ')
            .is_some_and(|(op, body)| op.eq_ignore_ascii_case("NOT") && body == right)
    };
    if !negates(a.condition, b.condition) && !negates(b.condition, a.condition) {
        return None;
    }
    let enabled = |s: &Step| {
        let value = super::feature_guard::evaluate(s.condition, props, features, advertised)?;
        // An existing session value must not contradict the computed state.
        (!super::condition(s.condition, props).is_some_and(|v| v != value)).then_some(value)
    };
    match (enabled(a)?, enabled(b)?) {
        (true, false) => Some(b.name),
        (false, true) => Some(a.name),
        _ => None,
    }
}

#[cfg(test)]
pub(in super::super) fn steps<'a>(
    db: &Streams,
    pool: &[&'a str],
    aliases: &folders::Aliases,
) -> Option<Vec<Step<'a>>> {
    transaction_steps(db, pool, aliases, &Inactive::new())
}

pub(in super::super) fn transaction_steps<'a>(
    db: &Streams,
    pool: &[&'a str],
    aliases: &folders::Aliases,
    inactive: &Inactive,
) -> Option<Vec<Step<'a>>> {
    let steps = ordered_steps(db, pool)?;
    if schedule::for_order(db, pool, &steps, inactive)?
        .windows(2)
        .any(|p| {
            p[0].order > 0
            && p[0].order == p[1].order
            // A table-free ODBC setup has no output that could affect
            // validation. No other ties between standard actions qualify.
            && !(matches!((p[0].name, p[1].name),
                ("SetODBCFolders", "ValidateProductID") | ("ValidateProductID", "SetODBCFolders"))
                && no_odbc_tables(db))
            && !(aliases.contains_key(p[0].name) && aliases.contains_key(p[1].name))
        })
    {
        return None;
    }
    Some(steps)
}

#[cfg(test)]
mod tests {
    use super::super::super::{schedule::tests::sample, strings};
    use super::*;

    #[test]
    fn table_free_odbc_tie_does_not_relax_other_ordering() {
        let pool = ["", "SetODBCFolders", "ValidateProductID"];
        let seq: Vec<u8> = [1u16, 2, 0, 0, 700 ^ 0x8000, 700 ^ 0x8000]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect();
        let mut db = Streams::from([("!InstallExecuteSequence".into(), seq)]);
        let aliases = folders::Aliases::new();
        assert!(steps(&db, &pool, &aliases).is_some());
        assert!(steps(&db, &["", "InstallFiles", "ValidateProductID"], &aliases).is_none());
        db.insert("!ODBCDriver".into(), alloc::vec![1]);
        assert!(steps(&db, &pool, &aliases).is_none());
    }

    #[test]
    fn replay_changes_count_replacements_even_at_equal_size() {
        let live = Inactive::from(["Kept", "Lost"]);
        let replay = Inactive::from(["Added", "Kept"]);
        assert_eq!(changes(&live, &live), (0, 0));
        assert_eq!(changes(&live, &replay), (1, 1));
        assert_eq!(changes(&live, &Inactive::new()), (2, 0));
        assert_eq!(changes(&Inactive::new(), &live), (0, 2));
    }

    #[test]
    fn deferred_tie_needs_both_the_removal_guard_and_the_cost_result() {
        let guard = r#"(&Extra=3 Or (!Extra=3 And &Extra=-1)) And REMOVE="ALL""#;
        assert!(removal_only(guard, Some(false)));
        assert!(!removal_only(guard, None));
        assert!(!removal_only(guard, Some(true)));
        for other in [
            "0",
            "FLAG",
            r#"1 XOR 0 AND REMOVE="ALL""#,
            r#"(&A=3) OR (&B=2) AND REMOVE="ALL""#,
            r#"(&A=3 OR ) AND REMOVE="ALL""#,
            r#"(&A=3) ANDREMOVE="ALL""#,
            r#"FLAG OR REMOVE="ALL""#,
            r#"REMOVE="ALL" AND 0"#,
        ] {
            assert!(!removal_only(other, Some(false)));
        }
    }

    #[test]
    fn deferred_tie_keeps_both_rows_and_rejects_an_unproven_pair() {
        let check = |kind, order, source, reverse, third, ok| {
            let (left, right) = if reverse {
                ("Remove", "Run")
            } else {
                ("Run", "Remove")
            };
            let db = sample(&[
                ("Binary", &[&["Lib"], &[""]]),
                (
                    "CustomAction",
                    &[
                        &["Run", "Remove", "Other"],
                        &["#3137", kind, "#3137"],
                        &["Lib", source, "Lib"],
                        &["Run", "Remove", "Other"],
                        &["", "", "", "", "", ""],
                    ],
                ),
                (
                    "InstallExecuteSequence",
                    &[
                        &["InstallInitialize", left, right, "Other", "InstallFinalize"],
                        &["", "", "", "", ""],
                        &["#700", order, order, third, "#1000"],
                    ],
                ),
            ]);
            let pool = strings(&db).unwrap();
            let aliases = Default::default();
            assert!(steps(&db, &pool, &aliases).is_none());
            let rows = transaction_steps(&db, &pool, &aliases, &Inactive::from(["Remove"]));
            assert_eq!(rows.is_some(), ok);
            if let Some(rows) = rows {
                assert_eq!(rows.len(), 5);
                assert_eq!((rows[1].name, rows[2].name), (left, right));
            }
        };
        for reverse in [false, true] {
            check("#3137", "#848", "Lib", reverse, "#900", true);
            check("#3073", "#848", "Lib", reverse, "#900", false);
            check("#3137", "#848", "Missing", reverse, "#900", false);
            check("#3137", "#848", "Lib", reverse, "#848", false);
            check("#3137", "#688", "Lib", reverse, "#900", false);
            check("#3137", "#1100", "Lib", reverse, "#900", false);
        }
    }
}

#[cfg(test)]
mod branch_tests {
    use super::*;
    use alloc::borrow::Cow;
    #[test]
    fn deferred_triple_needs_an_empty_property_and_opposite_costed_guards() {
        let row = |name, condition| Step {
            name,
            condition,
            order: 6410,
        };
        let mut group = [
            row("Local", r#"(&Extra=3) And Not REMOVE="ALL""#),
            row("Flag", "FLAG"),
            row("Other", r#"Not (&Extra=3) And Not REMOVE="ALL""#),
        ];
        let mut props = super::super::Props::from([("REMOVE", Cow::Borrowed(""))]);
        let check = |group: &[Step], props: &super::super::Props, state, expected: Option<&str>| {
            let flag = group.iter().find(|s| s.name == "Flag").unwrap();
            assert_eq!(
                inactive_branch(group, flag, props, &[("Extra", state)], &[]),
                expected
            );
        };
        check(&group, &props, Some(true), None);
        props.insert("FLAG", Cow::Borrowed("1"));
        check(&group, &props, Some(false), None);
        props.insert("FLAG", Cow::Borrowed(""));
        for _ in 0..3 {
            check(&group, &props, Some(true), Some("Other"));
            check(&group, &props, Some(false), Some("Local"));
            check(&group, &props, None, None);
            group.rotate_left(1);
        }
        group[2].condition = group[0].condition;
        check(&group, &props, Some(true), None);
    }
}
