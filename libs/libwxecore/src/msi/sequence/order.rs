//! Compare sequence positions after the transaction has evaluated conditions.
use super::super::schedule;
use super::{folders, identifier, no_odbc_tables, ordered_steps, Step, Streams};
use alloc::{collections::BTreeSet, vec::Vec};

pub(in super::super) type Inactive<'a> = BTreeSet<&'a str>;

// The transaction and receipt replay must both see the action disabled.
// Require an empty removal selection alone to rule out the condition.
pub(super) fn removal_only(text: &str, active: Option<bool>) -> bool {
    if active != Some(false) || text.len() > 4096 {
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
    // A lower-precedence operator outside this group could bypass REMOVE.
    // The general evaluator can short-circuit even on unrecognized terms.
    let mut depth = 0usize;
    let mut need_term = true;
    for word in group.split_ascii_whitespace() {
        if !need_term {
            if depth == 0 || !(word.eq_ignore_ascii_case("AND") || word.eq_ignore_ascii_case("OR"))
            {
                return false;
            }
            need_term = true;
            continue;
        }
        let term = word.trim_start_matches('(');
        depth += word.len() - term.len();
        if depth == 0 || depth > 30 {
            return false;
        }
        let test = term.trim_end_matches(')');
        let Some((feature, state)) = test.split_once('=') else {
            return false;
        };
        if !feature.strip_prefix(['!', '&']).is_some_and(identifier)
            || !matches!(state, "-1" | "2" | "3")
        {
            return false;
        }
        let Some(rest) = depth.checked_sub(term.len() - test.len()) else {
            return false;
        };
        depth = rest;
        need_term = false;
    }
    !need_term && depth == 0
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
