//! Feature conditions on deferred DLLs after the first installation's costing.
use super::{condition, identifier, Props};
use alloc::borrow::Cow;

pub(super) fn group_valid<'a>(
    group: &'a str,
    mut accept: impl FnMut(&'a str, &str) -> bool,
) -> bool {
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
            || !accept(feature, state)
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

fn operator<'a>(s: &'a str, op: &str) -> Option<&'a str> {
    let (left, word) = s.rsplit_once(' ')?;
    word.eq_ignore_ascii_case(op).then_some(left.trim_end())
}

pub(super) fn evaluate(
    text: &str,
    props: &Props,
    features: &[(&str, Option<bool>)],
    advertised: &[&str],
) -> Option<bool> {
    // condition() recognizes logical operators between literal spaces.
    if text.len() > 4096
        || text.bytes().any(|b| b.is_ascii_control())
        || !props.get("REMOVE")?.is_empty()
        || ["Installed", "REINSTALL", "PATCH"]
            .iter()
            .any(|key| props.get(key).is_some_and(|s| !s.is_empty()))
    {
        return None;
    }
    let prefix = text.trim().strip_suffix(r#" REMOVE="ALL""#)?;
    let expr = operator(operator(prefix, "NOT")?, "AND")?;
    let group = match expr.split_once(' ') {
        Some((op, rest)) if op.eq_ignore_ascii_case("NOT") => rest.trim_start(),
        _ => expr,
    };
    // Only the fresh install request is known. A local request does not
    // imply that the feature was already installed before this transaction.
    let mut states = Props::new();
    if !group_valid(group, |token, rhs| {
        let id = &token[1..];
        let Ok(i) = features.binary_search_by_key(&id, |(key, _)| *key) else {
            return false;
        };
        let value = match (token.as_bytes()[0], rhs, features[i].1) {
            (b'!', "3", _) => "-1",
            (b'&', "3" | "-1", Some(true)) => "3",
            (b'&', "3" | "-1", Some(false)) if !advertised.contains(&id) => "-1",
            _ => return false,
        };
        states.insert(token, Cow::Borrowed(value));
        true
    }) {
        return None;
    }
    condition(expr, &states)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deferred_feature_guards_use_costed_selection() {
        let mut props = Props::from([("REMOVE", Cow::Borrowed(""))]);
        let guard = r#"(&Extra=3 Or (!Extra=3 And &Extra=-1)) And Not REMOVE="ALL""#;
        let inverse = alloc::format!("Not {guard}");
        for local in [Some(false), Some(true), None] {
            let features = [("Extra", local)];
            assert_eq!(evaluate(guard, &props, &features, &[]), local);
            assert_eq!(
                evaluate(&inverse, &props, &features, &[]),
                local.map(|v| !v)
            );
        }
        let features = [("Extra", Some(false))];
        assert_eq!(evaluate(guard, &props, &features, &["Extra"]), None);
        assert_eq!(evaluate(guard, &props, &[], &[]), None);
        for bad in [
            "(&Extra=3) XOR (&Extra=-1)",
            "(!Extra=-1)",
            "(&Extra=2)",
            "(&Extra=3 Or UNKNOWN)",
        ] {
            let text = alloc::format!(r#"{bad} And Not REMOVE="ALL""#);
            assert_eq!(evaluate(&text, &props, &features, &[]), None);
        }
        let mixed = [("Extra", Some(false)), ("Main", Some(true))];
        let spaced = r#"(&Main=3 OR &Extra=3 AND &Extra=3) AND NOT REMOVE="ALL""#;
        assert_eq!(evaluate(spaced, &props, &mixed, &[]), Some(true));
        let tabs = spaced.replace(" OR ", "\tOR\t");
        assert_eq!(evaluate(&tabs, &props, &mixed, &[]), None);
        props.insert("REMOVE", Cow::Borrowed("ALL"));
        assert_eq!(evaluate(guard, &props, &features, &[]), None);
    }
}
