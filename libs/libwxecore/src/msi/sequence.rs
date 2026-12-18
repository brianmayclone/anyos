//! Read-only costing preview for Windows Installer execute sequences.
//! Never run a custom-action binary or assume an unknown condition is true.
use super::{word, Streams};
use alloc::{collections::BTreeMap, vec::Vec};

pub(super) struct Step<'a> {
    pub name: &'a str,
    pub condition: &'a str,
    pub order: i16,
}

pub(super) fn steps<'a>(db: &Streams, pool: &[&'a str]) -> Option<Vec<Step<'a>>> {
    let seq = db.get("!InstallExecuteSequence")?;
    let rows = seq.len() / 6;
    if rows == 0 || rows > 4096 || rows * 6 != seq.len() {
        return None;
    }
    let mut seen = BTreeMap::new();
    let mut steps = Vec::new();
    for r in 0..rows {
        let name = *pool.get(word(seq, 2 * r)?)?;
        let condition = *pool.get(word(seq, 2 * (rows + r))?)?;
        let order = (word(seq, 2 * (2 * rows + r))? ^ 0x8000) as i16;
        if !identifier(name) || order == i16::MIN || seen.insert(name, ()).is_some() {
            return None;
        }
        steps.push(Step {
            name,
            condition,
            order,
        });
    }
    steps.sort_unstable_by_key(|s| s.order);
    if steps
        .windows(2)
        .any(|p| p[0].order > 0 && p[0].order == p[1].order)
    {
        return None;
    }
    Some(steps)
}

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_'))
}

type Props<'a> = BTreeMap<&'a str, &'a str>;

fn atom(s: &str, props: &Props) -> Option<bool> {
    let mut s = s.trim();
    let negate = s.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("NOT "));
    if negate {
        s = s[4..].trim();
    }
    let value = if let Some(i) = s.find(['<', '>', '=']) {
        let left = props.get(s[..i].trim())?.parse::<i32>().ok()?;
        let rhs = &s[i..];
        let op = [">=", "<=", "<>", "=", ">", "<"]
            .into_iter()
            .find(|p| rhs.starts_with(p))?;
        let right = rhs[op.len()..].trim().parse::<i32>().ok()?;
        match op {
            ">=" => left >= right,
            "<=" => left <= right,
            "<>" => left != right,
            "=" => left == right,
            ">" => left > right,
            _ => left < right,
        }
    } else {
        !props.get(s)?.is_empty()
    };
    Some(value != negate)
}

fn condition(s: &str, props: &Props) -> Option<bool> {
    if s.is_empty() {
        return Some(true);
    }
    // This subset accepts conjunctions of property tests and integer comparisons.
    // Property names remain case-sensitive. Unresolved expressions stay unknown.
    let mut result = Some(true);
    for term in s.split(" AND ") {
        match atom(term, props) {
            Some(false) => return Some(false),
            None => result = None,
            _ => {}
        }
    }
    result
}

pub struct Preview<'a> {
    pub actions: usize,
    pub custom_actions: usize,
    pub components: Vec<(&'a str, Option<bool>)>,
}

pub fn preview(db: &Streams) -> Option<Preview<'_>> {
    let pool = super::strings(db)?;
    let actions = steps(db, &pool)?;
    // Windows 10's Windows Installer compatibility value (Microsoft KB 3202260).
    let mut props = Props::from([("VersionNT", "603"), ("VersionNT64", "603")]);
    let mut custom = BTreeMap::new();
    if let Some(table) = db.get("!CustomAction") {
        // Type, Source, Target and ExtendedType. Older schemas without the
        // final column require a separate decoder.
        let rows = table.len() / 12;
        if rows > 4096 || rows * 12 != table.len() {
            return None;
        }
        for r in 0..rows {
            let name = *pool.get(word(table, r * 2)?)?;
            let ty = word(table, 2 * (rows + r))? ^ 0x8000;
            let source = *pool.get(word(table, 2 * (2 * rows + r))?)?;
            let target = *pool.get(word(table, 2 * (3 * rows + r))?)?;
            if !identifier(name) || custom.insert(name, (ty, source, target)).is_some() {
                return None;
            }
        }
    }
    for action in &actions {
        if action.order <= 0 {
            continue;
        }
        if action.name == "CostFinalize" {
            break;
        }
        let Some(&(ty, key, value)) = custom.get(action.name) else {
            continue;
        };
        if ty != 51 || !identifier(key) || matches!(key, "VersionNT" | "VersionNT64") {
            continue;
        }
        match condition(action.condition, &props) {
            Some(false) => {}
            Some(true) if !value.contains(['[', ']']) => {
                props.insert(key, value);
            }
            _ => {
                props.remove(key);
            }
        }
    }
    let table = db.get("!Component")?;
    let rows = table.len() / 12;
    if rows > 4096 || rows * 12 != table.len() {
        return None;
    }
    let mut components = Vec::new();
    for r in 0..rows {
        let key = *pool.get(word(table, r * 2)?)?;
        let expr = *pool.get(word(table, 2 * (4 * rows + r))?)?;
        if !identifier(key) {
            return None;
        }
        components.push((key, condition(expr, &props)));
    }
    Some(Preview {
        actions: actions.len(),
        custom_actions: custom.len(),
        components,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_and_constant_properties() {
        let p = Props::from([
            ("VersionNT", "603"),
            ("VersionNT64", "603"),
            ("OPTION", "TRUE"),
        ]);
        assert_eq!(condition("VersionNT>=602", &p), Some(true));
        assert_eq!(condition("VersionNT64 AND NOT OPTION", &p), Some(false));
        assert_eq!(condition("VersionNT < 600", &p), Some(false));
        assert_eq!(condition("UNKNOWN", &p), None);
        assert_eq!(condition("VersionNT>=602 OR X", &p), None);
        assert_eq!(condition("VersionNT64 AND X", &p), None);
    }
    #[test]
    fn immediate_property_precedes_costing() {
        let mut db = Streams::new();
        let mut pool = vec![0u8; 4];
        let mut data = Vec::new();
        for s in [
            "CostFinalize",
            "SelectMode",
            "VersionNT>=602",
            "MODERN",
            "TRUE",
            "Test",
            "NOT MODERN",
        ] {
            pool.extend_from_slice(&(s.len() as u16).to_le_bytes());
            pool.extend_from_slice(&[1, 0]);
            data.extend_from_slice(s.as_bytes());
        }
        let words = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
        db.insert("!_StringPool".into(), pool);
        db.insert("!_StringData".into(), data);
        db.insert(
            "!InstallExecuteSequence".into(),
            words(&[1, 2, 0, 3, 0x8000 + 1000, 0x8000 + 797]),
        );
        db.insert("!CustomAction".into(), words(&[2, 0x8000 + 51, 4, 5, 0, 0]));
        db.insert("!Component".into(), words(&[6, 0, 0, 0x8000, 7, 0]));
        assert_eq!(preview(&db).unwrap().components, [("Test", Some(false))]);
        db.insert(
            "!InstallExecuteSequence".into(),
            words(&[1, 2, 0, 3, 0x8000 + 1000, 0x8000 + 1001]),
        );
        assert_eq!(preview(&db).unwrap().components, [("Test", None)]);
    }
}
