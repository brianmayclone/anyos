//! A preceding DLL may set properties used only by the last call.
//! Keep these conditions for the live session, even without a later
//! unconditional action to pull them into the plan.
use super::super::sequence::Step;
use super::{continue_group::reserved, Actions};

pub(super) fn extend<'a>(
    steps: &[Step<'a>],
    actions: &Actions,
    cost: usize,
    mut last: usize,
    is_dll: impl Fn(&Step<'a>) -> bool,
    known: impl Fn(&Step<'a>) -> Option<bool>,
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
        || !matches!(
            actions.get(steps[last].name),
            Some((1 | 65 | 257 | 321, 0, _))
        )
    {
        return last;
    }
    for (i, s) in steps.iter().enumerate().skip(last + 1) {
        if s.order >= init.order
            || s.order == steps[last].order
            || steps.get(i + 1).is_some_and(|next| next.order == s.order)
            || !is_dll(s)
            || reserved(s.name)
            || matches!(actions.get(s.name), Some((193, _, _)))
            || known(s).is_some()
            || s.condition.contains(['&', '!', '$', '?'])
            || s.condition.encode_utf16().count() > 1024
        {
            break;
        }
        last = i;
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
}
