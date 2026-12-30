//! A preceding DLL may set properties used only by the last call.
//! Keep these conditions for the live session, even without a later
//! unconditional action to pull them into the plan.
use super::super::sequence::Step;
use super::super::{lifecycle, native_image, sequence};
use super::{continue_group::reserved, Actions, Streams};
use alloc::collections::BTreeSet;

fn synchronous(actions: &Actions, s: &Step) -> bool {
    matches!(actions.get(s.name), Some((1 | 65 | 257 | 321, 0, _)))
}

fn supported(s: &Step) -> bool {
    !s.condition.contains(['&', '!', '$', '?']) && s.condition.encode_utf16().count() <= 1024
}

// Do not depend on upgrade detection or on mutable session properties
// to prove that the two calls cannot both run on a fresh install.
pub(super) fn pair(db: &Streams, pool: &[&str], actions: &Actions, group: &[Step]) -> bool {
    let [a, b] = group else {
        return false;
    };
    if !group
        .iter()
        .all(|s| synchronous(actions, s) && supported(s))
    {
        return false;
    }
    let fresh = |s: &Step| sequence::fresh_condition(db, pool, s.condition);
    let inactive = match (fresh(a), fresh(b)) {
        (None, Some(false)) => b,
        (Some(false), None) => a,
        _ => return false,
    };
    // Public properties such as RESUME can override an empty default.
    // Require the absence of a removal selection alone to decide the row.
    let props = [("REMOVE", alloc::borrow::Cow::Borrowed(""))]
        .into_iter()
        .collect();
    sequence::condition(inactive.condition, &props) == Some(false)
}

pub(super) fn conflict(
    steps: &[Step],
    groups: &BTreeSet<i16>,
    options: &super::super::options::Options,
) -> bool {
    options.values.get("REMOVE").is_some_and(|v| !v.is_empty())
        && steps
            .iter()
            .any(|s| groups.contains(&s.order) && !s.condition.is_empty())
}

pub(super) fn live<'a>(
    step: &Step<'a>,
    active: Option<bool>,
    groups: &BTreeSet<i16>,
    same_scope: Option<&str>,
) -> super::Live<'a> {
    super::Live {
        name: step.name,
        check_scope: same_scope == Some(step.name),
        condition: active.is_none().then_some(step.condition),
        require_no_remove: !step.condition.is_empty() && groups.contains(&step.order),
    }
}

pub(super) fn extend<'a>(
    db: &Streams,
    steps: &[Step<'a>],
    actions: &Actions,
    cost: usize,
    mut last: usize,
    groups: &BTreeSet<i16>,
    known: impl Fn(&Step<'a>) -> Option<bool>,
    same_scope: Option<&str>,
) -> usize {
    let boundary = |s: &Step| s.condition.is_empty() && !actions.contains_key(s.name);
    let Some(init) = steps
        .iter()
        .find(|s| s.order > 0 && s.name == "InstallInitialize")
    else {
        return last;
    };
    if !boundary(init)
        || !boundary(&steps[cost])
        || steps[last].order <= steps[cost].order
        || !synchronous(actions, &steps[last])
    {
        return last;
    }
    let mut through = last;
    for group in steps[last + 1..].chunk_by(|a, b| a.order == b.order) {
        let order = group[0].order;
        if order >= init.order
            || order == steps[last].order
            || (group.len() > 1 && !groups.contains(&order))
        {
            break;
        }
        through += group.len();
        if same_scope == Some(group[0].name) {
            continue;
        }
        // This standard action has no work without ODBC tables. Keep it
        // in the original sequence and only extend up to an actual call.
        if group.len() == 1
            && group[0].name == "SetODBCFolders"
            && boundary(&group[0])
            && sequence::no_odbc_tables(db)
        {
            continue;
        }
        let Some(s) = group.iter().find(|s| known(s) != Some(false)) else {
            break;
        };
        if !synchronous(actions, s)
            || reserved(s.name)
            || lifecycle::hook(s.name)
            || native_image::action(s.name)
            || known(s).is_some()
            || !supported(s)
        {
            break;
        }
        last = through;
    }
    last
}

#[cfg(test)]
mod tests {
    use super::super::{live_steps, tests::sample};

    #[test]
    fn conditional_tail_keeps_live_property_checks_between_cost_and_init() {
        let condition = "Flag = 7 AND NOT SKIP_VERIFY";
        let check = |kind, order, text, include| {
            let db = sample(&[
                (
                    "Property",
                    &[
                        &["ProductCode"],
                        &["{11111111-2222-3333-4444-555555555555}"],
                    ],
                ),
                ("Binary", &[&["Lib"], &[""]]),
                (
                    "CustomAction",
                    &[
                        &["Set", "Verify"],
                        &["#65", kind],
                        &["Lib", "Lib"],
                        &["Set", "Verify"],
                        &["", "", "", ""],
                    ],
                ),
                (
                    "InstallExecuteSequence",
                    &[
                        &[
                            "CostFinalize",
                            "Set",
                            "Verify",
                            "InstallInitialize",
                            "InstallFinalize",
                        ],
                        &["", "", text, "", ""],
                        &["#500", "#502", order, "#700", "#800"],
                    ],
                ),
            ]);
            let (live, names) =
                live_steps(&db, &Default::default(), &[], &|_| Some(true), true).unwrap();
            assert_eq!(names.contains(&"Verify"), include);
            if include {
                assert_eq!(names, ["Set", "Verify"]);
                assert_eq!(live.last().unwrap().condition, Some(text));
            }
        };
        for kind in ["#1", "#321"] {
            check(kind, "#503", condition, true);
        }
        check("#193", "#503", condition, false);
        check("#1", "#701", condition, false);
        check("#1", "#700", condition, false);
        check("#1", "#503", "&Feature = 3", false);
        check("#1", "#503", "0", false);
    }

    #[test]
    fn conditional_tail_excludes_one_inactive_peer_only_on_fresh_install() {
        use super::super::strings;
        use super::sequence;
        let check = |peer, kind, property, reverse, ok| {
            let names = if reverse {
                ["Remove", "Verify"]
            } else {
                ["Verify", "Remove"]
            };
            let conditions = if reverse {
                [peer, "Flag"]
            } else {
                ["Flag", peer]
            };
            let db = sample(&[
                (
                    "Property",
                    &[
                        &["ProductCode", property],
                        &["{11111111-2222-3333-4444-555555555555}", "ALL"],
                    ],
                ),
                ("Binary", &[&["Lib"], &[""]]),
                (
                    "CustomAction",
                    &[
                        &["Set", "Verify", "Remove"],
                        &["#65", "#321", kind],
                        &["Lib", "Lib", "Lib"],
                        &["Set", "Verify", "Remove"],
                        &["", "", "", "", "", ""],
                    ],
                ),
                (
                    "InstallExecuteSequence",
                    &[
                        &[
                            "CostFinalize",
                            "Set",
                            names[0],
                            names[1],
                            "InstallInitialize",
                            "InstallFinalize",
                        ],
                        &["", "", conditions[0], conditions[1], "", ""],
                        &["#500", "#502", "#598", "#598", "#700", "#800"],
                    ],
                ),
            ]);
            let rows = sequence::steps(&db, &strings(&db).unwrap(), &Default::default());
            assert_eq!(rows.is_some(), ok);
            if ok {
                assert_eq!(rows.unwrap().len(), 6);
                let options = super::super::super::options::Options::parse("REMOVE=ALL").unwrap();
                assert!(live_steps(&db, &options, &[], &|_| Some(true), true).is_none());
                let (live, names) =
                    live_steps(&db, &Default::default(), &[], &|_| Some(true), true).unwrap();
                assert_eq!(names, ["Set", "Verify"]);
                assert_eq!(live.last().unwrap().condition, Some("Flag"));
                assert!(live.last().unwrap().require_no_remove);
            }
        };
        let remove = r#"REMOVE="ALL" And Not PATCH"#;
        for reverse in [true, false] {
            check(remove, "#65", "Other", reverse, true);
            check(remove, "#65", "REMOVE", reverse, false);
            check(remove, "#193", "Other", reverse, false);
            check("RESUME", "#65", "Other", reverse, false);
            check("CCP_TEST", "#65", "Other", reverse, false);
            check("UNKNOWN", "#65", "Other", reverse, false);
            check("1", "#65", "Other", reverse, false);
        }
    }

    #[test]
    fn conditional_tail_crosses_only_table_free_standard_odbc_setup() {
        let check = |condition, order, custom, table: Option<&str>, include| {
            let mut db = sample(&[
                (
                    "Property",
                    &[
                        &["ProductCode"],
                        &["{11111111-2222-3333-4444-555555555555}"],
                    ],
                ),
                ("Binary", &[&["Lib"], &[""]]),
                (
                    "CustomAction",
                    &[
                        &["Set", "Verify", custom],
                        &["#65", "#1", "#51"],
                        &["Lib", "Lib", "Flag"],
                        &["Set", "Verify", "0"],
                        &["", "", "", "", "", ""],
                    ],
                ),
                (
                    "InstallExecuteSequence",
                    &[
                        &[
                            "CostFinalize",
                            "Set",
                            "SetODBCFolders",
                            "Verify",
                            "InstallInitialize",
                            "InstallFinalize",
                        ],
                        &["", "", condition, "Flag", "", ""],
                        &["#500", "#502", order, "#598", "#700", "#800"],
                    ],
                ),
            ]);
            if let Some(key) = table {
                db.insert(key.into(), alloc::vec![1]);
            }
            let (live, names) =
                live_steps(&db, &Default::default(), &[], &|_| Some(true), true).unwrap();
            assert_eq!(names.contains(&"Verify"), include);
            assert!(!live.iter().any(|s| s.name == "SetODBCFolders"));
            if include {
                assert_eq!(live.last().unwrap().condition, Some("Flag"));
            }
        };
        check("", "#550", "Unused", None, true);
        check("Flag", "#550", "Unused", None, false);
        check("", "#550", "SetODBCFolders", None, false);
        check("", "#598", "Unused", None, false);
        for table in [
            "!ODBCDriver",
            "!ODBCDataSource",
            "!ODBCTranslator",
            "!ODBCAttribute",
        ] {
            check("", "#550", "Unused", Some(table), false);
        }
    }
}
