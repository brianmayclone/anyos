//! Synchronous DLL calls sharing a position after costing. Continue calls may
//! depend on earlier writes, so keep the table order from ordered_steps.
use super::super::{lifecycle, native_image, sequence::Step};
use super::{builtin, validate_dll, writes_script, Actions, Streams};
use alloc::collections::BTreeSet;

// Some standard actions are barriers in the transaction planner rather
// than commands in the PE session. Neither kind can be a custom DLL.
pub(super) fn reserved(name: &str) -> bool {
    builtin(name)
        || writes_script(name)
        || matches!(
            name,
            "InstallValidate"
                | "InstallInitialize"
                | "InstallExecute"
                | "InstallExecuteAgain"
                | "InstallFinalize"
                | "SetODBCFolders"
                | "RemoveExistingProducts"
                | "AllocateRegistrySpace"
                | "CCPSearch"
                | "RMCCPSearch"
                | "ScheduleReboot"
                | "DisableRollback"
                | "ForceReboot"
        )
}

pub(super) fn orders(
    db: &Streams,
    pool: &[&str],
    table: &[u8],
    actions: &Actions,
    steps: &[Step],
) -> Option<BTreeSet<i16>> {
    let mut result = BTreeSet::new();
    let boundary = |name| {
        steps
            .iter()
            .find(|s| {
                s.name == name
                    && s.order > 0
                    && s.condition.is_empty()
                    && !actions.contains_key(s.name)
            })
            .map(|s| s.order)
    };
    let (Some(cost), Some(init)) = (boundary("CostFinalize"), boundary("InstallInitialize")) else {
        return Some(result);
    };
    let mut count = 0;
    for group in steps.chunk_by(|a, b| a.order == b.order) {
        let order = group[0].order;
        if group.len() < 2 || order <= cost || order >= init {
            continue;
        }
        // A fresh install can also have one conditional call sharing
        // a position with an inactive peer. Validate both declarations.
        if group
            .iter()
            .any(|s| reserved(s.name) || lifecycle::hook(s.name) || native_image::action(s.name))
        {
            continue;
        }
        let unconditional = group
            .iter()
            .all(|s| s.condition.is_empty() && matches!(actions.get(s.name), Some((65, 0, _))));
        if !unconditional && !super::conditional_tail::pair(db, pool, actions, group) {
            continue;
        }
        count += group.len();
        if count > 128 {
            return None;
        }
        for step in group {
            validate_dll(db, pool, table, actions.len(), actions.get(step.name)?.2)?;
        }
        result.insert(order);
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::super::super::sequence;
    use super::super::{live_steps, strings, tests::sample};

    #[test]
    fn continue_group_preserves_both_calls_through_transaction_validation() {
        let named = |name: &str, kind: &str, condition: &str, order: &str, source: &str| {
            sample(&[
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
                        &["Z", name],
                        &["#65", kind],
                        &["Lib", source],
                        &["Set", "Advance"],
                        &["", "", "", ""],
                    ],
                ),
                (
                    "InstallExecuteSequence",
                    &[
                        &[
                            "CostFinalize",
                            "Z",
                            name,
                            "InstallInitialize",
                            "InstallFinalize",
                        ],
                        &["", "", condition, "", ""],
                        &["#500", order, order, "#700", "#800"],
                    ],
                ),
            ])
        };
        for name in ["InstallValidate", "InstallFiles", "AppSearch"] {
            let bad = named(name, "#65", "", "#502", "Lib");
            assert!(live_steps(&bad, &Default::default(), &[], &|_| Some(true), true).is_none());
        }
        let package = |kind, condition, order, source| named("A", kind, condition, order, source);
        let db = package("#65", "", "#502", "Lib");
        let (live, names) =
            live_steps(&db, &Default::default(), &[], &|_| Some(true), true).unwrap();
        assert_eq!(names, ["Z", "A"]);
        assert_eq!(
            live.iter().map(|s| s.name).collect::<Vec<_>>(),
            ["CostFinalize", "Z", "A"]
        );
        let rows = sequence::steps(&db, &strings(&db).unwrap(), &Default::default()).unwrap();
        assert_eq!(
            rows.iter().map(|s| s.name).collect::<Vec<_>>(),
            [
                "CostFinalize",
                "Z",
                "A",
                "InstallInitialize",
                "InstallFinalize"
            ]
        );
        for bad in [
            package("#1", "", "#502", "Lib"),
            package("#321", "", "#502", "Lib"),
            package("#65", "FLAG", "#502", "Lib"),
            package("#65", "", "#499", "Lib"),
            package("#65", "", "#701", "Lib"),
            package("#65", "", "#502", "Missing"),
        ] {
            assert!(sequence::steps(&bad, &strings(&bad).unwrap(), &Default::default()).is_none());
        }
    }
}
