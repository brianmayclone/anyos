//! Component costing for Windows Installer previews and file transactions.
//! Never run a custom-action binary or assume an unknown condition is true.
use super::{folders, word, Streams};
use alloc::{borrow::Cow, collections::BTreeMap, string::String, vec::Vec};

pub(super) struct Step<'a> {
    pub name: &'a str,
    pub condition: &'a str,
    pub order: i16,
}

pub(super) fn no_odbc_tables(db: &Streams) -> bool {
    !db.keys().any(|key| key.starts_with("!ODBC"))
}

mod order;
mod feature_guard;
mod launch;
#[cfg(test)]
pub(super) use order::steps;
pub(super) use order::{same_inactive, transaction_steps};

pub(super) fn ordered_steps<'a>(db: &Streams, pool: &[&'a str]) -> Option<Vec<Step<'a>>> {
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
        steps.push(Step { name, condition, order });
    }
    // Tied sequence numbers occur in real MSI databases. The preview
    // preserves table order. Execution still rejects ambiguous ordering.
    steps.sort_by_key(|s| s.order);
    Some(steps)
}

pub(super) fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_'))
}

/// DLL actions that run at their place in the sequence: type 1, also with
/// Continue (64), Async (128) or FirstSequence (256).
pub(super) fn immediate_dll(kind: usize) -> bool {
    matches!(kind, 1 | 65 | 193 | 257 | 321)
}

type Props<'a> = BTreeMap<&'a str, Cow<'a, str>>;

fn public_inputs<'a>(expr: &'a str, props: &mut Props<'a>) {
    for word in expr.split([' ', '(', ')']) {
        if word.bytes().next().is_some_and(|b| b.is_ascii_uppercase())
            && word
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            && !matches!(word, "AND" | "OR" | "NOT")
        {
            props.entry(word).or_insert(Cow::Borrowed(""));
        }
    }
}

/// Whether a condition depends on the version of the system alone.
pub(super) fn version_only(text: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).all(|word| {
        matches!(word, "" | "VersionNT" | "VersionNT64") || word.bytes().all(|b| b.is_ascii_digit())
    })
}

/// Values of absent properties while a product is not installed.
fn absent_inputs<'a>(expr: &'a str, props: &mut Props<'a>) {
    for key in FRESH {
        props.entry(key).or_insert(Cow::Borrowed(""));
    }
    props.entry("ProductState").or_insert(Cow::Borrowed("-1"));
    public_inputs(expr, props);
}

fn atom(s: &str, props: &Props, launch: bool) -> Option<bool> {
    if let Ok(n) = s.parse::<i32>() {
        return Some(n != 0);
    }
    let Some(i) = s.find(['<', '>', '=', '~']) else {
        return props.get(s).map(|p| !p.is_empty());
    };
    let key = s[..i].trim();
    let left = props.get(key)?;
    let insensitive = s.as_bytes()[i] == b'~';
    let rhs = &s[i + usize::from(insensitive)..];
    let op = [">=", "<=", "<>", "=", ">", "<"]
        .into_iter()
        .find(|p| rhs.starts_with(p))?;
    let rhs = rhs[op.len()..].trim();
    let order = if let Some(value) = rhs.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        if value.contains('"') {
            return None;
        }
        if launch {
            launch::compare(left, value, insensitive)?
        } else if insensitive {
            left.to_ascii_uppercase().cmp(&value.to_ascii_uppercase())
        } else {
            left.as_ref().cmp(value)
        }
    } else if launch && launch::property(key) && launch::property(rhs) {
        launch::compare(left, props.get(rhs)?, insensitive)?
    } else {
        let number = rhs.parse::<i32>().ok()?;
        // MSI comparisons between an integer and a non-convertible
        // string are false except for inequality.
        let Ok(parsed) = left.parse::<i32>() else {
            return Some(op == "<>");
        };
        parsed.cmp(&number)
    };
    Some(match op {
        ">=" => order.is_ge(),
        "<=" => order.is_le(),
        "<>" => order.is_ne(),
        "=" => order.is_eq(),
        ">" => order.is_gt(),
        _ => order.is_lt(),
    })
}

/// Whether a fresh installation passes over an optional standard action.
/// Accepts only conditions on state that the installer itself determines.
pub(super) fn inactive(step: &Step, options: &super::options::Options) -> bool {
    let mut props: Props = [("Installed", ""), ("CCP_TEST", ""), ("CCP_SUCCESS", "")]
        .into_iter()
        .map(|(k, v)| (k, Cow::Borrowed(v)))
        .collect();
    for (key, value) in props.iter_mut() {
        if let Some(v) = options.get(key) {
            *value = Cow::Owned(v.into());
        }
    }
    condition(step.condition, &props) == Some(false)
}

/// Properties that only the installer sets. All are empty while a product is
/// installed for the first time.
const FRESH: [&str; 11] = [
    "Installed", "REMOVE", "REINSTALL", "PATCH", "MsiPatchRemovalList", "Version9X", "Preselected",
    "RESUME", "UPGRADINGPRODUCTCODE", "CCP_TEST", "CCP_SUCCESS",
];

/// The version that Windows Installer reports on Windows 10 (Microsoft KB
/// 3202260), here and in the live session of the PE side.
/// The level of the processor is its family, set on 64-bit systems alone.
fn system<'a>() -> [(&'a str, Cow<'a, str>); 4] {
    [
        ("VersionNT", Cow::Borrowed("603")),
        ("VersionNT64", Cow::Borrowed("603")),
        ("Msix64", Cow::Owned(alloc::format!("{}", processor_level()))),
        ("MsiAMD64", Cow::Owned(alloc::format!("{}", processor_level()))),
    ]
}

#[cfg(target_arch = "x86_64")]
fn processor_level() -> u32 {
    #[allow(unused_unsafe)] // CPUID exists on every 64-bit processor
    let id = unsafe { core::arch::x86_64::__cpuid(1) }.eax;
    let family = id >> 8 & 15;
    if family == 15 { family + (id >> 20 & 255) } else { family }
}
#[cfg(not(target_arch = "x86_64"))]
fn processor_level() -> u32 { 6 }

/// Conditions read the environment of the installer service, a 64-bit program.
const ARCHITECTURE: (&str, &str) = ("%PROCESSOR_ARCHITECTURE", "AMD64");

/// Result of a condition for a first installation. None if it reads anything
/// else, or a property that the package itself defines.
pub(super) fn fresh_condition(db: &Streams, pool: &[&str], text: &str) -> Option<bool> {
    let mut props: Props = FRESH.into_iter().map(|k| (k, Cow::Borrowed("")))
        .chain(system()).collect();
    let table = db.get("!Property").map_or(&[][..], |t| &t[..]);
    for row in 0..table.len() / 4 {
        props.remove(*pool.get(word(table, 2 * row)?)?);
    }
    condition(text, &props)
}

/// The same when the caller has found no related product. The properties of the
/// Upgrade table are empty then.
pub(super) fn first_condition(db: &Streams, pool: &[&str], text: &str) -> Option<bool> {
    let result = fresh_condition(db, pool, text);
    let Some(table) = db.get("!Upgrade").filter(|t| result.is_none() && !t.is_empty()) else {
        return result;
    };
    let mut props: Props = FRESH.into_iter().map(|k| (k, Cow::Borrowed("")))
        .chain(system()).collect();
    let rows = table.len() / 16;
    for r in 0..rows {
        props.insert(pool.get(word(table, 14 * rows + 2 * r)?)?, Cow::Borrowed(""));
    }
    let table = db.get("!Property").map_or(&[][..], |t| &t[..]);
    for row in 0..table.len() / 4 {
        props.remove(*pool.get(word(table, 2 * row)?)?);
    }
    condition(text, &props)
}

/// The same before any DLL action has run: the command line and the package
/// give the properties, and a public one that nothing sets is empty.
pub(super) fn given_condition(
    db: &Streams,
    pool: &[&str],
    options: &super::options::Options,
    text: &str,
) -> Option<bool> {
    let result = first_condition(db, pool, text);
    if result.is_some() {
        return result;
    }
    let mut props: Props = FRESH.into_iter().map(|k| (k, Cow::Borrowed("")))
        .chain(system()).collect();
    let table = db.get("!Upgrade").map_or(&[][..], |t| &t[..]);
    let rows = table.len() / 16;
    for r in 0..rows {
        props.insert(pool.get(word(table, 14 * rows + 2 * r)?)?, Cow::Borrowed(""));
    }
    let table = db.get("!Property").map_or(&[][..], |t| &t[..]);
    let rows = table.len() / 4;
    for r in 0..rows {
        let value = *pool.get(word(table, 2 * (rows + r))?)?;
        props.insert(pool.get(word(table, 2 * r)?)?, Cow::Borrowed(value));
    }
    for (key, value) in &options.values {
        props.insert(key, Cow::Borrowed(value));
    }
    public_inputs(text, &mut props);
    // What a search or an assignment sets is not known here.
    let table = db.get("!AppSearch").map_or(&[][..], |t| &t[..]);
    for r in 0..table.len() / 4 {
        props.remove(*pool.get(word(table, 2 * r)?)?);
    }
    if let Some(table) = db.get("!CustomAction") {
        let rows = table.len() / super::action_width(db, pool)?;
        for r in 0..rows {
            if matches!(super::schedule::execute_kind(table, 2 * (rows + r))?, 35 | 51) {
                props.remove(*pool.get(word(table, 2 * (2 * rows + r))?)?);
            }
        }
    }
    condition(text, &props)
}

pub(super) fn condition(s: &str, props: &Props) -> Option<bool> {
    if s.trim().is_empty() {
        return Some(true);
    }
    expr(s, props, 0, false)
}

// Split only at the outermost operator. A false conjunction or a true
// disjunction is decisive even if a separate property remains unresolved.
fn expr(s: &str, props: &Props, depth: usize, launch: bool) -> Option<bool> {
    let s = s.trim();
    if depth > 32 || s.is_empty() || s.len() > 4096 {
        return None;
    }
    let mut nested = 0usize;
    let mut quoted = false;
    let mut split_and = None;
    let mut split_or = None;
    let mut wrapped = s.starts_with('(');
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            _ if quoted => (),
            '(' => nested += 1,
            ')' => {
                nested = nested.checked_sub(1)?;
                if nested == 0 && i + 1 < s.len() {
                    wrapped = false;
                }
            }
            ' ' if nested == 0 => {
                if s[i..]
                    .get(..4)
                    .is_some_and(|p| p.eq_ignore_ascii_case(" OR "))
                {
                    split_or = Some(i);
                }
                if s[i..]
                    .get(..5)
                    .is_some_and(|p| p.eq_ignore_ascii_case(" AND "))
                {
                    split_and = Some(i);
                }
            }
            _ => (),
        }
    }
    if nested != 0 || quoted {
        return None;
    }
    if wrapped {
        return expr(&s[1..s.len() - 1], props, depth + 1, launch);
    }
    if let Some(i) = split_or.or(split_and) {
        let or = split_or.is_some();
        let a = expr(&s[..i], props, depth + 1, launch);
        let b = expr(&s[i + if or { 4 } else { 5 }..], props, depth + 1, launch);
        if launch {
            let (left, right) = (a?, b?);
            return Some(if or { left || right } else { left && right });
        }
        if a == Some(or) || b == Some(or) {
            return Some(or);
        }
        return Some(if or { a? || b? } else { a? && b? });
    }
    if s.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("NOT ") || p.eq_ignore_ascii_case("NOT(")) {
        return expr(&s[3..], props, depth + 1, launch).map(|v| !v);
    }
    atom(s, props, launch)
}

fn selected<'a>(
    db: &'a Streams,
    pool: &[&'a str],
    props: &Props,
) -> Option<Vec<(&'a str, Option<bool>)>> {
    let Some(table) = db.get("!Feature") else {
        return Some(Vec::new());
    };
    let rows = table.len() / 16;
    if rows > 4096 || table.len() != rows * 16 {
        return None;
    }
    let level = props
        .get("INSTALLLEVEL")
        .map_or("1", |v| v.as_ref())
        .parse::<i32>()
        .ok()?;
    let mut selections = BTreeMap::new();
    for r in 0..rows {
        let id = *pool.get(word(table, 2 * r)?)?;
        let initial = (word(table, 2 * (5 * rows + r))? ^ 0x8000) as i16;
        if initial < 0 || !identifier(id) || selections.insert(id, Some(initial)).is_some() {
            return None;
        }
    }
    let add = props.get("ADDLOCAL");
    let remove = props.get("REMOVE").filter(|v| !v.is_empty());
    let preselected = add.is_some()
        || remove.is_some()
        || ["REINSTALL", "ADVERTISE"]
            .iter()
            .any(|key| props.get(key).is_some_and(|s| !s.is_empty()));
    if let Some(table) = db.get("!Condition").filter(|_| !preselected) {
        let n = table.len() / 6;
        if n > 4096 || table.len() != n * 6 {
            return None;
        }
        let mut applied = BTreeMap::new();
        for r in 0..n {
            let id = *pool.get(word(table, 2 * r)?)?;
            let new = (word(table, 2 * (n + r))? ^ 0x8000) as i16;
            let value = selections.get_mut(id)?;
            let expr = pool.get(word(table, 2 * (2 * n + r))?)?;
            if new < 0 || expr.trim().is_empty() {
                return None;
            }
            match condition(expr, props) {
                Some(true) => {
                    // There is no ordering column in Condition. Conflicting
                    // matches must not depend on physical row order.
                    if applied.insert(id, new).is_some_and(|old| old != new) {
                        return None;
                    }
                    if value.is_some() {
                        *value = Some(new);
                    }
                }
                None if *value != Some(new) => *value = None,
                _ => (),
            }
        }
    }
    let mut result = Vec::new();
    for (id, l) in selections {
        let matches = |list: Option<&Cow<str>>| {
            list.is_some_and(|s| s.eq_ignore_ascii_case("ALL") || s.split(',').any(|v| v == id))
        };
        let state = if matches(remove) {
            Some(false)
        } else {
            l.map(|n| n > 0 && (matches(add) || (!preselected && i32::from(n) <= level)))
        };
        result.push((id, state));
    }
    let requested = add.is_some_and(|v| !v.is_empty());
    inherit(table, pool, rows, requested, &mut result)?;
    Some(result)
}

// A feature needs its whole parent chain. A feature that the caller named
// brings its parents along. Otherwise an absent parent removes its children.
fn inherit<'a>(
    table: &[u8],
    pool: &[&'a str],
    rows: usize,
    requested: bool,
    states: &mut [(&'a str, Option<bool>)],
) -> Option<()> {
    let mut parents = BTreeMap::new();
    for r in 0..rows {
        let parent = *pool.get(word(table, 2 * (rows + r))?)?;
        if !parent.is_empty() {
            let id = *pool.get(word(table, 2 * r)?)?;
            parents.insert(id, states.binary_search_by_key(&parent, |s| s.0).ok()?);
        }
    }
    // The depth of a valid tree cannot exceed the number of its rows.
    for id in parents.keys() {
        let mut current = *id;
        let mut depth = 0;
        while let Some(&i) = parents.get(current) {
            depth += 1;
            if depth > 16 {
                return None;
            }
            current = states[i].0;
        }
    }
    for _ in 0..=16 {
        let mut changed = false;
        for i in 0..states.len() {
            let Some(&p) = parents.get(states[i].0) else {
                continue;
            };
            let (child, parent) = (states[i].1, states[p].1);
            let (child, parent) = match (child, parent) {
                (Some(true), Some(false)) if requested => (child, Some(true)),
                (_, Some(false)) => (Some(false), parent),
                (Some(true), None) => (None, parent),
                _ => continue,
            };
            changed |= states[i].1 != child || states[p].1 != parent;
            states[i].1 = child;
            states[p].1 = parent;
        }
        if !changed {
            return Some(());
        }
    }
    None
}

// Type 51 formats its value once. Replace property references only. File,
// environment and component references require a later phase and must not
// silently become empty strings. A replacement is never expanded again.
fn formatted<'a>(value: &'a str, props: &Props<'a>) -> Option<Cow<'a, str>> {
    template(value, |id| props.get(id).cloned())
}

fn template<'a>(
    value: &'a str,
    property: impl Fn(&str) -> Option<Cow<'a, str>>,
) -> Option<Cow<'a, str>> {
    if !value.contains(['[', ']', '{', '}']) {
        return Some(Cow::Borrowed(value));
    }
    if value.contains(['{', '}']) {
        return None;
    }
    let mut result = String::new();
    let mut rest = value;
    while let Some((literal, tail)) = rest.split_once('[') {
        let (id, tail) = tail.split_once(']')?;
        if literal.contains(']') || !identifier(id) {
            return None;
        }
        result.push_str(literal);
        result.push_str(&property(id)?);
        if result.len() > 32768 {
            return None;
        }
        rest = tail;
    }
    if rest.contains(']') {
        return None;
    }
    result.push_str(rest);
    Some(Cow::Owned(result))
}

// ADVERTISE is processed after ADDLOCAL. Keep the two states separate
// so an advertised-only component contributes no local files.
fn advertise<'a>(
    db: &'a Streams,
    pool: &[&'a str],
    props: &Props,
    features: &mut [(&'a str, Option<bool>)],
) -> Option<Vec<&'a str>> {
    let mut advertised = Vec::new();
    let list = props.get("ADVERTISE").map_or("", |v| v.as_ref());
    let default_selection = list.is_empty()
        && !props.contains_key("ADDLOCAL")
        && !props.contains_key("REINSTALL")
        && !props.get("REMOVE").is_some_and(|s| !s.is_empty());
    if features.is_empty() || (list.is_empty() && !default_selection) {
        return Some(advertised);
    }
    let table = db.get("!Feature")?;
    let rows = features.len();
    let names = list.split(',').collect::<alloc::collections::BTreeSet<_>>();
    for r in 0..rows {
        let id = *pool.get(word(table, 2 * r)?)?;
        if !default_selection && !list.eq_ignore_ascii_case("ALL") && !names.contains(id) {
            continue;
        }
        let level = word(table, 2 * (5 * rows + r))? ^ 0x8000;
        if level == 0 {
            continue;
        }
        let flags = word(table, 2 * (7 * rows + r))? ^ 0x8000;
        let i = features.binary_search_by_key(&id, |(name, _)| *name).ok()?;
        // FavorAdvertise influences default costing only. A requested local
        // feature remains local, even when it favors advertisement.
        if default_selection && (flags & 4 == 0 || features[i].1 != Some(true)) {
            continue;
        }
        let local = flags & 8 != 0;
        features[i].1 = Some(local);
        if !local {
            advertised.push(id);
        }
    }
    advertised.sort_unstable();
    Some(advertised)
}

pub(super) fn local_components<'a>(
    db: &Streams,
    pool: &[&'a str],
    selection: &Preview<'a>,
) -> Option<BTreeMap<&'a str, Option<bool>>> {
    let features: BTreeMap<_, _> = selection.features.iter().copied().collect();
    let links = db.get("!FeatureComponents")?;
    let n = links.len() / 4;
    if n > 16384 || n * 4 != links.len() {
        return None;
    }
    let mut local = BTreeMap::new();
    for i in 0..n {
        let feature = *pool.get(word(links, 2 * i)?)?;
        let component = *pool.get(word(links, 2 * (n + i))?)?;
        let active = local.entry(component).or_insert(Some(false));
        *active = match (*active, *features.get(feature)?) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (Some(false), Some(false)) => Some(false),
            _ => None,
        };
    }
    Some(local)
}

// The resolved guest path of a Directory row, with a closing backslash.
/// The command line of a program action, below a directory of the package.
/// Only files that this installation puts in place can be referred to.
fn command(db: &Streams, pool: &[&str], costed: &Preview, active: &BTreeMap<&str, Option<bool>>,
           directory: &str, target: &str) -> Option<String> {
    let text = |table: &[u8], at: usize| pool.get(word(table, at)?).copied();
    let owner = |table: &[u8], width: usize, column: usize, id: &str| {
        let n = table.len() / width;
        let row = (0..n).find(|&r| text(table, 2 * r) == Some(id))?;
        Some((n, row, text(table, 2 * (column * n + row))?))
    };
    let mut line = directory_path(db, pool, costed, directory)?;
    line.push('|');
    let mut rest = target;
    while let Some((literal, next)) = rest.split_once('[') {
        let (token, tail) = next.split_once(']')?;
        line.push_str(literal);
        if let Some(id) = token.strip_prefix(['#', '!']) {
            let files = db.get("!File")?;
            let count = super::media::sequences(db, pool)?.len();
            let (n, row, component) = owner(files, files.len().checked_div(count)?, 1, id)?;
            if active.get(component) != Some(&Some(true)) {
                return None;
            }
            let (_, _, dir) = owner(db.get("!Component")?, 12, 2, component)?;
            line.push_str(&directory_path(db, pool, costed, dir)?);
            line.push_str(super::target_name(text(files, 2 * (2 * n + row))?, false)?);
        } else {
            line.push_str(&directory_path(db, pool, costed, token)?);
        }
        rest = tail;
    }
    line.push_str(rest);
    (!rest.contains(']') && !target.contains(['{', '}', '|']) && !target.is_empty()).then_some(line)
}

mod location;
use location::directory_path;

#[derive(Default, Debug, PartialEq)]
pub(super) struct Deferred {
    pub execute: usize,
    pub rollback: usize,
    pub commit: usize,
    pub inactive: usize,
    pub unresolved: usize,
}

impl Deferred {
    fn record(&mut self, kind: usize, active: Option<bool>) {
        match (kind & !8192, active) {
            (_, Some(false)) => self.inactive += 1,
            (3073 | 3137, Some(true)) => self.execute += 1,
            (3329 | 3393, Some(true)) => self.rollback += 1,
            (3585 | 3649, Some(true)) => self.commit += 1,
            _ => self.unresolved += 1,
        }
    }
}

pub struct Preview<'a> {
    pub(super) deferred: Deferred,
    pub(super) script: Vec<super::deferred::Action>,
    pub(super) aliases: folders::Aliases<'a>,
    pub(super) assignments: folders::Aliases<'a>,
    pub(super) overrides: folders::Overrides<'a>,
    pub(super) handled_actions: Vec<&'a str>,
    pub(super) inactive_deferred: order::Inactive<'a>,
    /// A launch condition or an error action stops the installation.
    pub(super) refused: bool,
    pub actions: usize,
    pub custom_actions: usize,
    pub(super) advertised: Vec<&'a str>,
    pub features: Vec<(&'a str, Option<bool>)>,
    pub components: Vec<(&'a str, Option<bool>)>,
}

pub fn preview(db: &Streams) -> Option<Preview<'_>> {
    with_options(db, &super::options::Options::default())
}

pub(super) fn with_options<'a>(
    db: &'a Streams,
    options: &super::options::Options,
) -> Option<Preview<'a>> {
    cost(db, options, false)
}

// The WXE token provider maps root and the account of approved installations
// to BUILTIN\Administrators, see win32/administrator.h.
// Host tests model the administrator session, never the build host identity.
pub(super) fn privileged() -> bool {
    #[cfg(test)]
    {
        true
    }
    #[cfg(all(not(test), feature = "host"))]
    {
        false
    }
    #[cfg(not(any(test, feature = "host")))]
    {
        anyos_std::process::wxe_administrator()
    }
}

pub(super) fn cost<'a>(
    db: &'a Streams,
    options: &super::options::Options,
    strict: bool,
) -> Option<Preview<'a>> {
    cost_for_user(db, options, strict, privileged())
}

/// The part of the transaction that an action of the script belongs to.
fn script_phase(
    db: &Streams,
    actions: &[Step],
    order: i16,
    installed: bool,
    folders_created: bool,
) -> Option<super::deferred::Phase> {
    use super::deferred::Phase;
    // Registry and class writes form one atomic publication.
    // Never let a callback observe only part of that batch.
    let publication = |a: &&Step<'_>| {
        let table = match a.name {
            "WriteRegistryValues" => "!Registry",
            "RegisterClassInfo" => "!Class",
            "RegisterProgIdInfo" => "!ProgId",
            "MsiPublishAssemblies" => "!MsiAssembly",
            "SelfRegModules" => "!SelfReg",
            "InstallServices" => "!ServiceInstall",
            _ => return false,
        };
        db.get(table).is_some_and(|t| !t.is_empty())
    };
    let mut writes = actions.iter().filter(publication);
    Some(if !installed {
        if folders_created { Phase::BeforeFiles } else { Phase::BeforeFolders }
    } else if let Some(first) = writes.next() {
        if first.order > order {
            Phase::BeforeRegistry
        } else if writes.any(|a| a.order > order) {
            return None;
        } else {
            Phase::Late
        }
    } else {
        Phase::Late
    })
}

fn cost_for_user<'a>(
    db: &'a Streams,
    options: &super::options::Options,
    strict: bool,
    admin: bool,
) -> Option<Preview<'a>> {
    let pool = super::strings(db)?;
    let actions = ordered_steps(db, &pool)?;
    let mut props: Props = [
        ("WindowsVolume", r"C:\"),
        ("WindowsFolder", r"C:\Windows\"),
        ("ProgramFilesFolder", r"C:\Program Files (x86)\"),
        ("CommonFilesFolder", r"C:\Program Files (x86)\Common Files\"),
        ("ProgramFiles64Folder", r"C:\Program Files\"),
        ("CommonFiles64Folder", r"C:\Program Files\Common Files\"),
    ].into_iter().chain([ARCHITECTURE]).map(|(k, v)| (k, Cow::Borrowed(v))).chain(system()).collect();
    if let Some(data) = db.get("!Property") {
        let n = data.len() / 4;
        if data.len() != n * 4 {
            return None;
        }
        for i in 0..n {
            let key = *pool.get(word(data, 2 * i)?)?;
            let value = *pool.get(word(data, 2 * (n + i))?)?;
            props.entry(key).or_insert(Cow::Borrowed(value));
        }
    }
    let overrides = match folders::overrides(db, &pool, &options.values) {
        Some(overrides) => overrides,
        None if strict => return None,
        None => folders::Overrides::new(),
    };
    for (key, value) in &options.values {
        props.insert(key.as_str(), Cow::Borrowed(value.as_str()));
    }
    // Do not infer identity from package properties or caller overrides.
    props.insert("Version9X", Cow::Borrowed(""));
    for key in ["AdminUser", "Privileged"] {
        props.insert(key, Cow::Borrowed(if admin { "1" } else { "" }));
    }
    if props.get("ALLUSERS").is_some_and(|v| v == "2") {
        let machine = admin && !props.get("MSIINSTALLPERUSER").is_some_and(|v| v == "1");
        props.insert("ALLUSERS", Cow::Borrowed(if machine { "1" } else { "" }));
    }
    // A fresh install has no removal selection, including in packages
    // whose feature levels test REMOVE~<>"ALL" during CostFinalize.
    props.entry("REMOVE").or_insert(Cow::Borrowed(""));
    // DLL actions that a first installation never reaches, such as the check
    // of dependent products before a removal.
    let dormant = |name: &str| {
        actions.iter().any(|a| {
            a.name == name
                && Some(false) == if options.unrelated {
                    first_condition(db, &pool, a.condition)
                } else {
                    fresh_condition(db, &pool, a.condition)
                }
        })
    };
    let mut custom = BTreeMap::new();
    if let Some(table) = db.get("!CustomAction") {
        let width = super::action_width(db, &pool)?;
        let rows = table.len() / width;
        if rows > 4096 || rows * width != table.len() {
            return None;
        }
        for r in 0..rows {
            let name = *pool.get(word(table, r * 2)?)?;
            if strict && options.empty_native_schedule && super::native_image::action(name) {
                continue;
            }
            let ty = super::schedule::execute_kind(table, 2 * (rows + r))?;
            let source = *pool.get(word(table, 2 * (2 * rows + r))?)?;
            let target = *pool.get(word(table, 2 * (3 * rows + r))?)?;
            // Availability of an immediate DLL host is relevant only when
            // the action occurs in this execution sequence. A declaration
            // used exclusively by the UI sequence does not run here.
            if strict
                && actions.iter().any(|a| a.name == name)
                && ((!matches!(ty, 19 | 35 | 51)
                    && !(immediate_dll(ty) && (options.immediate || dormant(name)))
                    && !super::resources::empty_scheduler(db, name, ty, source, target)
                    && !(options.deferred && super::deferred::supported(ty)))
                    || (width == 12 && super::long(table, 8 * rows + r * 4)? != 0))
            {
                return None;
            }
            if !identifier(name) || custom.insert(name, (ty, source, target)).is_some() {
                return None;
            }
        }
    }
    let mut aliases = folders::Aliases::new();
    let mut assignments = folders::Aliases::new();
    let mut handled_actions = Vec::new();
    // Assignments that are proven not to run
    let mut skipped = alloc::collections::BTreeSet::new();
    let mut searched = false;
    let mut refused = false;
    if options.unrelated {
        // Keep the match supplied by the worker and default unmatched rows to empty.
        if let Some(table) = db.get("!Upgrade") {
            let rows = table.len() / 16;
            for r in 0..rows {
                let key = *pool.get(word(table, 14 * rows + 2 * r)?)?;
                props.entry(key).or_insert(Cow::Borrowed(""));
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
        if action.name == "AppSearch" {
            if let Some(search) = options.search.as_ref() {
                if strict && (search.unsupported != 0 || !action.condition.is_empty()) {
                    return None;
                }
                for (key, value) in &search.values {
                    if let Some(v) = value {
                        props.insert(key.as_str(), Cow::Borrowed(v.as_str()));
                    } else {
                        // An unsuccessful lookup leaves an existing property alone.
                        props.entry(key.as_str()).or_insert(Cow::Borrowed(""));
                    }
                }
                searched = true;
            }
            continue;
        }
        if action.name == "LaunchConditions" && !options.replay && !options.launch_checked {
            let table = db.get("!LaunchCondition").map_or(&[][..], |t| &t[..]);
            for r in 0..table.len() / 4 {
                let text = *pool.get(word(table, 2 * r)?)?;
                let mut input = props.clone();
                absent_inputs(text, &mut input);
                match launch::evaluate(text, &input) {
                    Some(true) => (),
                    Some(false) => refused = true,
                    None if strict => return None,
                    None => (),
                }
            }
            continue;
        }
        let Some(&(ty, key, value)) = custom.get(action.name) else {
            continue;
        };
        if ty == 19 {
            // Display a message and end the installation. Removal and
            // recovery replay a session that has already passed this point.
            if !options.replay && !options.checked_stops.iter().any(|name| name == action.name) {
                let mut input = props.clone();
                absent_inputs(action.condition, &mut input);
                match condition(action.condition, &input) {
                    Some(false) => (),
                    Some(true) => refused = true,
                    None if strict => return None,
                    None => (),
                }
            }
            handled_actions.push(action.name);
            continue;
        }
        if immediate_dll(ty) && (options.immediate || dormant(action.name)) {
            handled_actions.push(action.name);
            continue;
        }
        if ty != 51 || !identifier(key) || matches!(key, "VersionNT" | "VersionNT64") {
            continue;
        }
        // Every earlier action has delivered its values here, so a public
        // property without one is empty. What does not run may name anything.
        if strict && options.registry && (searched || !db.contains_key("!AppSearch")) {
            let mut input = props.clone();
            absent_inputs(action.condition, &mut input);
            if condition(action.condition, &input) == Some(false) {
                skipped.insert(action.name);
                handled_actions.push(action.name);
                continue;
            }
        }
        if let Some(folder) = folders::reference(value) {
            if key == "TARGETDIR"
                || key == "INSTALLDIR"
                || (folders::resolve(key).is_some() && key != folder)
                || matches!(
                    key,
                    "ADDLOCAL"
                        | "ADVERTISE"
                        | "REMOVE"
                        | "REINSTALL"
                        | "INSTALLLEVEL"
                        | "ALLUSERS"
                        | "REBOOT"
                )
            {
                if strict {
                    return None;
                }
                continue;
            }
            match condition(action.condition, &props) {
                Some(true) => {
                    if strict && aliases.contains_key(key) {
                        return None;
                    }
                    aliases.insert(key, folder);
                    if action.condition.is_empty() {
                        assignments.insert(action.name, folder);
                    }
                    props.insert(key, Cow::Borrowed(folders::resolve(folder)?));
                }
                Some(false) => (),
                None if strict => return None,
                None => {
                    props.remove(key);
                }
            }
            handled_actions.push(action.name);
            continue;
        }
        if strict {
            // The file transaction can use auxiliary properties in conditions.
            // Changing an install directory or feature selection is not a
            // property-only operation and must never be treated as one.
            let dirs = db.get("!Directory")?;
            if super::properties::installer(key)
                || folders::resolve(key).is_some()
                || matches!(
                    key,
                    "ADDLOCAL"
                        | "ADVERTISE"
                        | "INSTALLLEVEL"
                        | "REMOVE"
                        | "REINSTALL"
                        | "ALLUSERS"
                        | "REBOOT"
                )
                || (0..dirs.len() / 6)
                    .any(|i| word(dirs, 2 * i).and_then(|k| pool.get(k)).copied() == Some(key))
            {
                return None;
            }
        }
        let value = formatted(value, &props);
        match (condition(action.condition, &props), value) {
            (Some(false), _) => {
                skipped.insert(action.name);
            }
            (Some(true), Some(v)) => {
                props.insert(key, v);
            }
            _ if strict => return None,
            _ => {
                props.remove(key);
            }
        }
        handled_actions.push(action.name);
    }
    if strict && refused {
        return None;
    }
    if strict && !searched && db.get("!AppSearch").is_some_and(|table| !table.is_empty()) {
        return None;
    }
    // After AppSearch and immediate actions, absent public properties
    // are empty. Only use this for actual registry-backed transactions,
    // including the native-image preflight using the same options.
    if options.registry {
        // WXE does not provide a Fusion runtime version.
        props.entry("MsiNetAssemblySupport").or_insert(Cow::Borrowed(""));
        for key in FRESH {
            props.entry(key).or_insert(Cow::Borrowed(""));
        }
        // Some merge modules use the absent property named "false"
        // to disable a component. An explicit property value still wins.
        props.entry("false").or_insert(Cow::Borrowed(""));
        if let Some(table) = db.get("!Condition") {
            let n = table.len() / 6;
            if n > 4096 || table.len() != 6 * n {
                return None;
            }
            for r in 0..n {
                public_inputs(pool.get(word(table, 2 * (2 * n + r))?)?, &mut props);
            }
        }
    }
    let table = db.get("!Component")?;
    let rows = table.len() / 12;
    if rows > super::MAX_ROWS || rows * 12 != table.len() {
        return None;
    }
    let mut components = Vec::new();
    for r in 0..rows {
        let key = *pool.get(word(table, r * 2)?)?;
        let expr = *pool.get(word(table, 2 * (4 * rows + r))?)?;
        if !identifier(key) {
            return None;
        }
        if options.registry {
            public_inputs(expr, &mut props);
        }
        components.push((key, condition(expr, &props)));
    }
    if strict {
        for step in &actions {
            if step.condition.is_empty() || !matches!(step.name, "InstallFiles" | "ResolveSource") {
                continue;
            }
            // Standard actions must actually be enabled. Only default
            // missing identifiers used in string comparisons, never component,
            // feature or environment state tokens.
            let mut input = props.clone();
            for clause in step.condition.split([' ', '(']) {
                if let Some((id, _)) = clause.split_once("=\"") {
                    if identifier(id) && !id.as_bytes()[0].is_ascii_digit() {
                        input.entry(id).or_insert(Cow::Borrowed(""));
                    }
                }
            }
            if condition(step.condition, &input) != Some(true)
                && fresh_condition(db, &pool, step.condition) != Some(true)
            {
                return None;
            }
        }
    }
    let mut features = selected(db, &pool, &props)?;
    let advertised = advertise(db, &pool, &props, &mut features)?;
    let mut result = Preview {
        deferred: Deferred::default(),
        script: Vec::new(),
        aliases,
        assignments,
        overrides,
        advertised,
        handled_actions,
        inactive_deferred: order::Inactive::new(),
        refused,
        actions: actions.len(),
        custom_actions: custom.len(),
        features,
        components,
    };
    let local = local_components(db, &pool, &result).unwrap_or_default();
    let mut owners = BTreeMap::new();
    for &(id, enabled) in &result.components {
        let active = match (enabled, local.get(id).copied().flatten()) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (Some(true), Some(true)) => Some(true),
            _ => None,
        };
        if owners.insert(id, active).is_some() {
            return None;
        }
    }
    if strict {
        super::resources::inactive(db, &pool, &owners)?;
    }
    if options.cost_action.is_some()
        || custom
            .values()
            .any(|(ty, _, _)| *ty == 35 || ((!strict || options.deferred) && ty & 1024 != 0))
        // Late DLL actions are acceptable once proven inactive.
        || (strict && actions.iter().skip_while(|s| s.name != "CostFinalize")
            .any(|s| matches!(custom.get(s.name), Some((kind, _, _)) if immediate_dll(*kind))))
    {
        let states = owners
            .iter()
            .filter_map(|(id, active)| {
                let state = match active {
                    Some(true) => "3",
                    // No action on a fresh install, not a removal.
                    Some(false) if strict && options.registry => "-1",
                    _ => return None,
                };
                Some((alloc::format!("${id}"), state))
            })
            .collect::<Vec<_>>();
        let same_scope = super::schedule::scope::unchanged(db, &pool, &actions, options);
        let mut after = props;
        // An inactive first assignment leaves an unset property empty.
        // Keep unknown search results and earlier unresolved writes distinct.
        let mut known_inputs = !db.contains_key("!AppSearch")
            || options
                .search
                .as_ref()
                .is_some_and(|s| searched && s.unsupported == 0);
        let mut written = alloc::collections::BTreeSet::new();
        for step in actions
            .iter()
            .take_while(|s| s.name != "CostFinalize")
            .filter(|s| !skipped.contains(s.name))
        {
            if let Some(&(51, key, _)) = custom.get(step.name) {
                written.insert(key);
            }
        }
        for (key, state) in &states {
            after.insert(key.as_str(), Cow::Borrowed(*state));
        }
        let callbacks = if strict && options.immediate && options.cost_action.is_some() {
            super::lifecycle::callbacks(db, &pool)?
        } else {
            [Vec::new(), Vec::new()]
        };
        let mut initialized = false;
        let mut paths_in_use = false;
        let mut folders_created = false;
        let mut installed = false;
        let mut finished = false;
        for step in actions.iter().skip_while(|s| s.name != "CostFinalize").skip(1) {
            // Only allow a proven inactive reboot action. Reject unresolved
            // writes as well as late property and AppSearch assignments.
            if strict && step.name == "ScheduleReboot" && options.cost_action.is_some() {
                let key = "ISSCHEDULEREBOOT";
                if step.condition != key || written.contains(key)
                    || after.get(key).is_some_and(|v| !v.is_empty())
                    || options.search.as_ref().is_some_and(|s| s.values.contains_key(key))
                {
                    return None;
                }
            }
            paths_in_use |= matches!(
                step.name,
                "CreateFolders"
                    | "RemoveFolders"
                    | "InstallFiles"
                    | "RemoveFiles"
                    | "MoveFiles"
                    | "DuplicateFiles"
                    | "WriteRegistryValues"
            );
            match step.name {
                "InstallInitialize" => initialized = true,
                "CreateFolders" => folders_created = true,
                "InstallFiles" => installed = true,
                "InstallFinalize" => finished = true,
                _ => (),
            }
            let Some(&(ty, key, value)) = custom.get(step.name) else {
                continue;
            };
            if options.empty_native_schedule && super::native_image::action(step.name) {
                continue;
            }
            if callbacks.iter().any(|names| names.contains(&step.name)) {
                result.handled_actions.push(step.name);
                continue;
            }
            if strict
                && (options.script_actions.iter().any(|name| name == step.name)
                    || super::resources::empty_scheduler(db, step.name, ty, key, value))
            {
                result.handled_actions.push(step.name);
                for item in options.scheduled.iter().filter(|s| s.caller == step.name && !options.replay) {
                    if !initialized
                        || result.script.len() >= 128
                        || !matches!(custom.get(item.name.as_str()), Some((kind, _, _)) if *kind == item.kind)
                    {
                        return None;
                    }
                    let phase = script_phase(db, &actions, step.order, installed, folders_created)?;
                    if result.script.last().is_some_and(|prev| prev.phase > phase) {
                        return None;
                    }
                    result.deferred.record(item.kind, Some(true));
                    let mut action = super::deferred::Action::new(&item.name, item.kind, &item.data)?;
                    action.phase = phase;
                    result.script.push(action);
                }
                continue;
            }
            if strict && options.registry && known_inputs {
                for part in step.condition.split([' ', '(', ')']) {
                    let id = part.split(['=', '~', '<', '>']).next()?;
                    if !written.contains(id) {
                        public_inputs(id, &mut after);
                    }
                }
            }
            let active = condition(step.condition, &after).or_else(|| {
                if ty != 3137 || !strict || !initialized || finished { return None; }
                feature_guard::evaluate(step.condition, &after, &result.features, &result.advertised)
            });
            if ty == 35 {
                match active {
                    Some(true) if super::schedule::unused_directory(db, &pool, key)? => {
                        after.remove(key);
                    }
                    Some(true) => {
                        let folder = super::schedule::directory_target(db, &pool, key, value);
                        if paths_in_use
                            || finished
                            || result.aliases.contains_key(key)
                            || folder.is_none()
                        {
                            if strict {
                                return None;
                            }
                            after.remove(key);
                            continue;
                        }
                        let folder = folder?;
                        result.aliases.insert(key, folder);
                        after.insert(key, Cow::Borrowed(folders::resolve(folder)?));
                    }
                    Some(false) => (),
                    None if strict => return None,
                    None => {
                        after.remove(key);
                        continue;
                    }
                }
                result.handled_actions.push(step.name);
            } else if ty == 51 {
                if same_scope == Some(step.name) && after.get(key).is_some_and(|v| v == "1") {
                    result.handled_actions.push(step.name);
                    continue;
                }
                // The live host has already resolved this property against
                // the Directory table. Cross-check it with the file planner.
                if strict && key == "ARPINSTALLLOCATION"
                    && options.late_location.as_ref().is_some_and(|live| live.action == step.name)
                {
                    if initialized { return None; }
                    let path = location::verify(db, &pool, &result, options, &actions, &custom, step)?;
                    after.insert(key, Cow::Owned(path));
                    written.insert(key);
                    result.handled_actions.push(step.name);
                    continue;
                }
                if strict && options.cost_action.as_deref() == Some(step.name) {
                    if key != "ARPINSTALLLOCATION" || !options.immediate {
                        return None;
                    }
                    if !options.replay {
                        let id = value.strip_prefix('[')?.strip_suffix(']')?;
                        let expected = directory_path(db, &pool, &result, id)?;
                        if options.get(key)? != expected {
                            return None;
                        }
                    }
                    result.handled_actions.push(step.name);
                    continue;
                }
                if strict {
                    // Other active writes must supply a later DLL. Never
                    // turn an unresolved template into empty CustomActionData.
                    if active?
                        && !custom.get(key).is_some_and(|(kind, _, _)| {
                            super::deferred::supported(*kind)
                                && actions
                                    .iter()
                                    .any(|a| a.name == key && a.order > step.order)
                        })
                    {
                        return None;
                    }
                    result.handled_actions.push(step.name);
                }
                let first = written.insert(key);
                let text = template(value, |id| {
                    if let Some(v) = after.get(id) {
                        return Some(v.clone());
                    }
                    if written.contains(id) {
                        return None;
                    }
                    if let Some(path) = directory_path(db, &pool, &result, id) {
                        return Some(Cow::Owned(path));
                    }
                    // An absent public property is empty once the search and
                    // every earlier action have delivered their values.
                    (strict && options.registry && known_inputs
                        && id.bytes().all(|c| {
                            c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_'
                        }))
                    .then_some(Cow::Borrowed(""))
                });
                match (active, text) {
                    (Some(false), _) if known_inputs && first => {
                        after.entry(key).or_insert(Cow::Borrowed(""));
                    }
                    (Some(false), _) => (),
                    (Some(true), Some(v)) => {
                        after.insert(key, v);
                    }
                    _ => {
                        after.remove(key);
                    }
                }
            } else if ty & 1024 != 0 {
                result.deferred.record(ty, active);
                if strict {
                    if !initialized || finished || !super::deferred::supported(ty) {
                        return None;
                    }
                    result.handled_actions.push(step.name);
                    if ty == 3137 {
                        order::record_inactive(&mut result, &actions, step, &after, active);
                    }
                    if !options.replay && active? {
                        let phase = script_phase(db, &actions, step.order, installed, folders_created)?;
                        // DuplicateFile rows share the file write batch.
                        if result.script.len() >= 128
                            || result.script.last().is_some_and(|prev| prev.phase > phase)
                            || (installed
                                && db.get("!DuplicateFile").is_some_and(|t| !t.is_empty())
                                && actions
                                    .iter()
                                    .any(|a| a.name == "DuplicateFiles" && a.order > step.order))
                        {
                            return None;
                        }
                        if written.contains(step.name) && !after.contains_key(step.name) {
                            return None;
                        }
                        let program;
                        let data = if super::deferred::program(ty) {
                            program = command(db, &pool, &result, &owners, key, value)?;
                            program.as_str()
                        } else {
                            after.get(step.name).map_or("", |v| v.as_ref())
                        };
                        let mut action = super::deferred::Action::new(step.name, ty, data)?;
                        action.phase = phase;
                        result.script.push(action);
                    }
                }
            } else if active == Some(false) {
                // A proven inactive action, usually one for removal only.
                if strict {
                    result.handled_actions.push(step.name);
                }
            } else {
                // A later immediate DLL can change arbitrary properties.
                known_inputs = false;
                after.clear();
            }
        }
    }
    if strict && options.immediate {
        let terminal = super::schedule::terminals(db, &pool, &actions)?;
        result
            .handled_actions
            .extend(terminal.into_iter().flatten());
    }
    if strict
        && (result.handled_actions.len()
            != actions
                .iter()
                .filter(|s| custom.contains_key(s.name))
                .count()
            || (!result.script.is_empty() && !actions.iter().any(|s| s.name == "InstallFinalize")))
    {
        return None;
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn set<const N: usize>(items: [(&'static str, &'static str); N]) -> Props<'static> {
        items.into_iter().map(|(k, v)| (k, Cow::Borrowed(v))).collect()
    }

    #[test]
    fn deferred_stages_and_unknown_conditions() {
        let mut d = Deferred::default();
        let properties = set([("VersionNT", "603"), ("$Local", "3")]);
        for (kind, expr) in [
            (3073, "VersionNT<600 AND $Unknown=2"),
            (3137, "$Local > 2"),
            (11521, "$Local > 2"),
            (3649, "1"),
            (3393, "$Unknown=2"),
            (1024, "1"),
        ] {
            d.record(kind, condition(expr, &properties));
        }
        assert_eq!(
            (d.execute, d.rollback, d.commit, d.inactive, d.unresolved),
            (1, 1, 1, 1, 2)
        );
    }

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
    fn favor_advertise_only_applies_to_default_selection() {
        let table = [1u16, 0, 0, 0, 0, 0x8001, 0, 0x8004]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        let pool = ["", "Feature"];
        let db = Streams::from([("!Feature".into(), table)]);
        for (props, local, advertised) in [
            (Props::new(), false, true),
            (set([("ADDLOCAL", "ALL")]), true, false),
            (set([("REMOVE", "ALL")]), false, false),
            (set([("ADVERTISE", "Feature")]), false, true),
        ] {
            let mut selected = selected(&db, &pool, &props).unwrap();
            let names = advertise(&db, &pool, &props, &mut selected).unwrap();
            assert_eq!(names.contains(&"Feature"), advertised);
            assert_eq!(selected[0].1, Some(local));
        }
    }

    #[test]
    fn transaction_properties_leave_non_property_state_unresolved() {
        let mut p = set([("PUBLIC", "1")]);
        let expr = "OTHER OR (PUBLIC AND NOT EXTRA)";
        public_inputs(expr, &mut p);
        assert_eq!(condition(expr, &p), Some(true));
        public_inputs("$Component OR %ENV OR Private", &mut p);
        assert_eq!(condition("$Component OR %ENV OR Private", &p), None);
    }

    #[test]
    fn negated_groups_and_state_of_a_new_product() {
        let text = "NOT( (ADDEPLOY = 1 OR NOVSUI = 1 OR ADVERTISED =1 OR ProductState >= 1) )";
        for (value, result) in [("1", false), ("", true)] {
            let mut props = set([("NOVSUI", value)]);
            absent_inputs(text, &mut props);
            assert_eq!(condition(text, &props), Some(result));
        }
        let mut props = set([("VersionNT", "603")]);
        absent_inputs("VersionNT >= 501", &mut props);
        assert_eq!(condition("VersionNT >= 501", &props), Some(true));
    }

    #[test]
    fn version_and_constant_properties() {
        let p = set([
            ("VersionNT", "603"),
            ("VersionNT64", "603"),
            ("OPTION", "TRUE"),
        ]);
        assert_eq!(condition("VersionNT>=602", &p), Some(true));
        assert_eq!(condition("OPTION=1", &p), Some(false));
        assert_eq!(condition("OPTION<>1", &p), Some(true));
        assert_eq!(condition("UNRESOLVED<>1", &p), None);
        assert_eq!(condition("VersionNT64 AND NOT OPTION", &p), Some(false));
        assert_eq!(condition("VersionNT < 600", &p), Some(false));
        assert_eq!(condition("UNKNOWN", &p), None);
        assert_eq!(condition("VersionNT>=602 OR X", &p), Some(true));
        assert_eq!(condition("VersionNT64 AND X", &p), None);
        assert_eq!(
            condition("X OR (OPTION~=\"true\" AND NOT UNKNOWN)", &p),
            None
        );
        assert_eq!(
            condition("X OR (OPTION~=\"true\" AND NOT 0)", &p),
            Some(true)
        );
        assert_eq!(condition("NOT (OPTION AND 1)", &p), Some(false));
        assert_eq!(condition("(X OR OPTION", &p), None);
    }

    #[test]
    fn conditions_of_a_first_installation() {
        let words = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
        let pool = ["", "NEWER", "OWN", "text"];
        let mut db = Streams::new();
        assert_eq!(fresh_condition(&db, &pool, "VersionNT64 AND Msix64 AND MsiAMD64 > 5"), Some(true));
        assert_eq!(fresh_condition(&db, &pool, "NOT NEWER"), None);
        assert_eq!(first_condition(&db, &pool, "NOT NEWER"), None);
        // Without a related product the properties of the Upgrade table are empty.
        let mut row = [0u16; 8];
        row[7] = 1;
        db.insert("!Upgrade".into(), words(&row));
        assert_eq!(fresh_condition(&db, &pool, "NOT NEWER"), None);
        assert_eq!(first_condition(&db, &pool, "NOT NEWER"), Some(true));
        assert_eq!(first_condition(&db, &pool, "NEWER OR OWN"), None);
        // A default of the package takes part in its own way.
        db.insert("!Property".into(), words(&[1, 3]));
        assert_eq!(first_condition(&db, &pool, "NOT NEWER"), None);
    }

    #[test]
    fn copy_property_without_expanding_twice() {
        let p = set([("Source", "[Nested]"), ("Nested", "text")]);
        assert_eq!(formatted("[Source]", &p).as_deref(), Some("[Nested]"));
        assert_eq!(formatted("[Nested]", &p).as_deref(), Some("text"));
        assert_eq!(formatted("/a=[Nested] [Source]", &p).as_deref(), Some("/a=text [Nested]"));
        for invalid in [
            "[Unknown]",
            "[#File]",
            "[%TEMP]",
            "[~]",
            "[]",
        ] {
            assert_eq!(formatted(invalid, &p), None);
        }
    }

    #[test]
    fn feature_levels_respect_preselection_and_reject_ambiguous_matches() {
        let words = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
        let mut db = Streams::new();
        let pool = ["", "Extra", r#"REMOVE~<>"ALL""#, "1", "UNKNOWN"];
        db.insert(
            "!Feature".into(),
            words(&[1, 0, 0, 0, 0, 0x8014, 0, 0x8018]),
        );
        db.insert("!Condition".into(), words(&[1, 0x8001, 2]));
        let mut props = set([("REMOVE", "")]);
        assert_eq!(
            selected(&db, &pool, &props).unwrap(),
            [("Extra", Some(true))]
        );
        props.insert("ADDLOCAL", Cow::Borrowed("Main"));
        assert_eq!(
            selected(&db, &pool, &props).unwrap(),
            [("Extra", Some(false))]
        );
        props.remove("ADDLOCAL");
        db.insert("!Condition".into(), words(&[1, 0x8001, 4]));
        assert_eq!(selected(&db, &pool, &props).unwrap(), [("Extra", None)]);
        db.insert("!Condition".into(), words(&[1, 1, 0x8001, 0x8000, 2, 3]));
        assert!(selected(&db, &pool, &props).is_none());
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
            "CustomAction",
            "Action",
            "Type",
            "Source",
            "Target",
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

        // A pre-ExtendedType schema has four fields, all two bytes wide.
        db.insert(
            "!_Columns".into(),
            words(&[
                8, 8, 8, 8, 0x8001, 0x8002, 0x8003, 0x8004, 9, 10, 11, 12, 0xad48, 0x8502, 0x9d40,
                0x9dff,
            ]),
        );
        db.get_mut("!CustomAction").unwrap().truncate(8);
        assert_eq!(super::super::table_rows(&db, "CustomAction"), Some(1));
        assert_eq!(preview(&db).unwrap().components, [("Test", None)]);
        assert!(super::super::schedule::early(&db).unwrap().is_empty());
        db.get_mut("!_Columns").unwrap()[10] = 1;
        assert!(preview(&db).is_none());
        assert!(super::super::schedule::early(&db).is_none());
    }

    #[test]
    fn set_target_path_uses_guest_identity_and_known_directories() {
        let mut db = Streams::new();
        let mut pool = vec![0; 4];
        let mut data = Vec::new();
        for s in [
            "CostFinalize",
            "SetDir",
            "INSTALLDIR",
            "[AppDataFolder]",
            "TARGETDIR",
            "NOT Privileged AND NOT AdminUser AND NOT Version9X",
            "Test",
            "ALLUSERS",
            "2",
            "VersionNT AND Privileged AND ALLUSERS",
            "InstallFiles",
            "ExternalState",
            "C:\\Temp",
            "Version9X",
            "Privileged",
            "AdminUser",
        ] {
            pool.extend_from_slice(&(s.len() as u16).to_le_bytes());
            pool.extend_from_slice(&1u16.to_le_bytes());
            data.extend_from_slice(s.as_bytes());
        }
        let words = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
        db.insert("!_StringPool".into(), pool);
        db.insert("!_StringData".into(), data);
        db.insert("!Directory".into(), words(&[3, 5, 0]));
        db.insert("!Property".into(), words(&[8, 14, 15, 16, 9, 9, 9, 9]));
        db.insert("!CustomAction".into(), words(&[2, 0x8023, 3, 4, 0, 0]));
        db.insert("!Component".into(), words(&[7, 0, 3, 0x8000, 10, 0]));
        let order = |cond, at| words(&[1, 2, 11, 0, cond, 0, 0x8001, at, 0x8003]);
        db.insert("!InstallExecuteSequence".into(), order(6, 0x8002));
        let options = Default::default();
        for admin in [false, true] {
            let p = cost_for_user(&db, &options, true, admin).unwrap();
            assert_eq!(p.components, [("Test", Some(admin))]);
            assert_eq!(
                p.aliases.get("INSTALLDIR").copied(),
                (!admin).then_some("AppDataFolder")
            );
            assert_eq!(p.handled_actions, ["SetDir"]);
        }
        for (cond, at) in [(12, 0x8002), (6, 0x8004)] {
            db.insert("!InstallExecuteSequence".into(), order(cond, at));
            assert!(cost_for_user(&db, &options, true, false).is_none());
        }
        db.insert("!InstallExecuteSequence".into(), order(6, 0x8002));
        for (key, value) in [(3, 13), (5, 4), (7, 4)] {
            db.insert(
                "!CustomAction".into(),
                words(&[2, 0x8023, key, value, 0, 0]),
            );
            assert!(cost_for_user(&db, &options, true, false).is_none());
        }
    }

    #[test]
    #[ignore = "WXE_TEST_ISSCRIPT points at a private ISScript11 installer"]
    fn installscript_user_and_machine_schedules() {
        let bytes = std::fs::read(std::env::var("WXE_TEST_ISSCRIPT").unwrap()).unwrap();
        let db = super::super::compound::decode(&bytes).unwrap();
        assert!(super::super::schedule::early(&db).unwrap().is_empty());
        let opts = super::super::options::Options {
            registry: true,
            deferred: true,
            ..Default::default()
        };
        for admin in [false, true] {
            let preview = cost_for_user(&db, &opts, false, admin).unwrap();
            assert!(cost_for_user(&db, &opts, true, admin).is_some());
            let owners =
                local_components(&db, &super::super::strings(&db).unwrap(), &preview).unwrap();
            for component in ["ISBEW64.exe", "ISBEW64A.exe"] {
                assert_eq!(owners[component], Some(true));
            }
            for (id, expected) in [
                ("IDriverT.exe", admin),
                ("PerUser", !admin),
                ("PerMachine", admin),
            ] {
                assert!(preview.components.contains(&(id, Some(expected))));
            }
            assert_eq!(
                preview.aliases.get("INSTALLDIR").copied(),
                (!admin).then_some("AppDataFolder")
            );
            assert!(preview.handled_actions.contains(&"SetBaseToUserFolder"));
        }
    }
}
