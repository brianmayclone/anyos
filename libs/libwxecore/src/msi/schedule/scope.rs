//! A FirstSequence assignment may repeat the existing machine scope.
//! A plan can omit the write only if the live session agrees.
use super::super::{action_width, long, options::Options, sequence::Step, word, Streams};
use super::continue_group::reserved;

// Only omit the write for the standard privileged first-install guard.
// Property names are case-sensitive, MSI operators are not.
fn first_install(text: &str) -> bool {
    let mut tokens = text
        .split([' ', '\t', '\r', '\n'])
        .filter(|s| !s.is_empty());
    tokens
        .next()
        .is_some_and(|op| op.eq_ignore_ascii_case("NOT"))
        && tokens.next() == Some("Installed")
        && tokens
            .next()
            .is_some_and(|op| op.eq_ignore_ascii_case("AND"))
        && tokens.next() == Some("Privileged")
        && tokens.next().is_none()
}

/// Return the unique matching action, never a request to change scope.
pub(in super::super) fn unchanged<'a>(
    db: &Streams,
    pool: &[&'a str],
    steps: &[Step<'a>],
    options: &Options,
) -> Option<&'a str> {
    if options.get("ALLUSERS").is_some_and(|s| s != "1") {
        return None;
    }
    let props = db.get("!Property")?;
    let n = props.len() / 4;
    if props.len() != n * 4 {
        return None;
    }
    let mut found = false;
    for i in 0..n {
        if *pool.get(word(props, 2 * i)?)? == "ALLUSERS" {
            if found || *pool.get(word(props, 2 * (n + i))?)? != "1" {
                return None;
            }
            found = true;
        }
    }
    if !found {
        return None;
    }
    let table = db.get("!CustomAction")?;
    let width = action_width(db, pool)?;
    let count = table.len() / width;
    if count > 4096 || table.len() != count * width {
        return None;
    }
    let field = |r: usize, c: usize| pool.get(word(table, 2 * (count * c + r))?).copied();
    let mut assignment = None;
    for r in 0..count {
        if field(r, 2)? != "ALLUSERS" {
            continue;
        }
        let name = field(r, 0)?;
        if assignment.is_some()
            || reserved(name)
            || word(table, 2 * (count + r))? ^ 0x8000 != 307
            || field(r, 3)? != "1"
            || (width == 12 && long(table, 8 * count + 4 * r)? != 0)
        {
            return None;
        }
        assignment = Some(name);
    }
    let name = assignment?;
    let action = steps.iter().find(|s| s.name == name)?;
    let boundary = |id| {
        steps
            .iter()
            .find(|s| s.name == id && s.order > 0 && s.condition.is_empty())
            .map(|s| s.order)
    };
    if !first_install(action.condition)
        || action.order <= boundary("CostFinalize")?
        || action.order >= boundary("InstallInitialize")?
        || steps.iter().filter(|s| s.order == action.order).count() != 1
    {
        return None;
    }
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::super::super::sequence::ordered_steps;
    use super::super::{live_steps, strings, tests::sample};
    use super::*;

    #[test]
    fn unchanged_scope_rejects_malformed_or_other_conditions() {
        assert!(first_install("NOT Installed AND Privileged"));
        for text in [
            "Flag =",
            "NOT\x0cInstalled AND Privileged",
            "Not Installed And privileged",
            "Not Installed And Privileged OR X",
            "Privileged",
            "",
        ] {
            assert!(!first_install(text));
        }
    }

    #[test]
    fn unchanged_scope_requires_one_literal_first_sequence_write_and_matching_inputs() {
        let check = |property, other, kind, value, order, command, expected: bool| {
            let db = sample(&[
                (
                    "Property",
                    &[
                        &["ProductCode", "ALLUSERS", other],
                        &["{11111111-2222-3333-4444-555555555555}", property, "1"],
                    ],
                ),
                ("Binary", &[&["Lib"], &[""]]),
                (
                    "CustomAction",
                    &[
                        &["Set", "Scope", "Verify"],
                        &["#65", kind, "#1"],
                        &["Lib", "ALLUSERS", "Lib"],
                        &["Set", value, "Verify"],
                        &["", "", "", "", "", ""],
                    ],
                ),
                (
                    "InstallExecuteSequence",
                    &[
                        &[
                            "CostFinalize",
                            "Set",
                            "Scope",
                            "SetODBCFolders",
                            "Verify",
                            "InstallInitialize",
                            "InstallFinalize",
                        ],
                        &["", "", "Not Installed And Privileged", "", "Flag", "", ""],
                        &["#500", "#502", order, "#550", "#598", "#700", "#800"],
                    ],
                ),
            ]);
            let pool = strings(&db).unwrap();
            let steps = ordered_steps(&db, &pool).unwrap();
            let options = Options::parse(command).unwrap();
            assert_eq!(
                unchanged(&db, &pool, &steps, &options),
                expected.then_some("Scope")
            );
            if expected {
                let (plan, names) = live_steps(&db, &options, &[], &|_| Some(true), true).unwrap();
                assert_eq!(names, ["Set", "Verify"]);
                assert_eq!(
                    plan.iter().map(|s| s.name).collect::<Vec<_>>(),
                    ["CostFinalize", "Set", "Scope", "Verify"]
                );
                assert_eq!(plan.iter().filter(|s| s.check_scope).count(), 1);
                assert!(plan[2].check_scope);
            }
        };
        for command in ["", "ALLUSERS=1"] {
            check("1", "Other", "#307", "1", "#525", command, true);
        }
        for command in ["ALLUSERS=2", "ALLUSERS=\"\""] {
            check("1", "Other", "#307", "1", "#525", command, false);
        }
        check("2", "Other", "#307", "1", "#525", "", false);
        check("1", "ALLUSERS", "#307", "1", "#525", "", false);
        check("1", "Other", "#51", "1", "#525", "", false);
        check("1", "Other", "#307", "[Other]", "#525", "", false);
        for order in ["#499", "#550", "#701"] {
            check("1", "Other", "#307", "1", order, "", false);
        }
    }
}
