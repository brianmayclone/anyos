//! Installations that decide while they run. Conditions of such a package name
//! what its own actions or a search have found, so no plan can exist before.
//! The live session runs every immediate step up to the script, and the planner
//! takes the values that it leaves behind.
use super::{
    folders,
    options::Options,
    sequence::{self, Preview},
    word, Streams,
};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};

/// Marks a value in the receipt that a removal cannot work out again. The mark
/// without a name tells that the live session made the decisions.
pub(super) const KEPT: char = '?';

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    /// Runs in the live session.
    Live,
    /// Belongs to the script when its condition holds at this place.
    Script(usize),
    /// Like `Live`; it moves the directory in this row of the actions.
    Folder(usize),
    /// The installation ends if this action would have to run.
    Refused,
}

#[derive(Debug, PartialEq)]
pub(super) struct Step<'a> {
    pub name: &'a str,
    pub condition: &'a str,
    pub kind: Kind,
    /// Whether components and features already have a state.
    pub costed: bool,
}

/// Every step in front of the place where the script runs. None for packages
/// that need another way.
pub(super) fn steps<'a>(db: &'a Streams, pool: &[&'a str]) -> Option<Vec<Step<'a>>> {
    use super::schedule::{index, validate_dll, writes_script};
    let empty = Vec::new();
    let table = db.get("!CustomAction").unwrap_or(&empty);
    let actions = index(db, pool, table)?;
    let ordered = sequence::ordered_steps(db, pool)?;
    let mut plan = Vec::new();
    let mut costed = false;
    let mut runs = false;
    for step in ordered.iter().filter(|s| s.order > 0) {
        let standard = !actions.contains_key(step.name);
        if standard && matches!(step.name, "InstallExecute" | "InstallExecuteAgain" | "InstallFinalize") {
            runs = true;
            break;
        }
        if super::lifecycle::hook(step.name) || super::native_image::action(step.name) {
            return None;
        }
        let kind = match actions.get(step.name) {
            None if writes_script(step.name) => continue,
            None => match step.name {
                "AppSearch" | "LaunchConditions" | "ValidateProductID" | "CostInitialize"
                | "FileCost" | "CostFinalize" => Kind::Live,
                // The worker has dealt with these, or the planner does. It also
                // refuses tables that would give one of them something to do.
                "FindRelatedProducts" | "RemoveExistingProducts" | "MigrateFeatureStates"
                | "ResolveSource" | "InstallValidate" | "InstallInitialize" | "IsolateComponents"
                | "AllocateRegistrySpace" | "CCPSearch" | "RMCCPSearch" | "SetODBCFolders"
                | "DisableRollback" => continue,
                _ => return None,
            },
            Some(&(kind, 0, _)) if kind & 1024 != 0 => Kind::Script(kind),
            Some(&(19 | 51, 0, _)) => Kind::Live,
            // Directories have no place before the costing.
            Some(&(35, 0, row)) if costed => Kind::Folder(row),
            Some(&(kind, 0, row)) if sequence::immediate_dll(kind) => {
                validate_dll(db, pool, table, actions.len(), row)?;
                Kind::Live
            }
            Some(_) => Kind::Refused,
        };
        plan.push(Step { name: step.name, condition: step.condition, kind, costed });
        costed |= standard && step.name == "CostFinalize";
    }
    (costed && runs && plan.len() <= 1024).then_some(plan)
}

/// States of components and features on a first installation, as text.
pub(super) struct States(BTreeMap<String, &'static str>);

impl States {
    pub fn new(preview: &Preview) -> Self {
        let mut states = BTreeMap::new();
        for (mark, old, rows) in [('$', '?', &preview.components), ('&', '!', &preview.features)] {
            for (id, active) in rows {
                states.insert(format!("{mark}{id}"), if *active == Some(true) { "3" } else { "-1" });
                states.insert(format!("{old}{id}"), "2");
            }
        }
        for id in &preview.advertised {
            states.insert(format!("&{id}"), "1");
        }
        Self(states)
    }

    /// Puts the numbers into a condition. The live session knows only
    /// properties. None if a component or feature does not exist.
    pub fn resolve(&self, text: &str) -> Option<String> {
        let mut out = String::new();
        let mut quoted = false;
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            quoted ^= c == '"';
            let len = if !quoted && matches!(c, '$' | '?' | '&' | '!') {
                let name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.');
                let len = 1 + rest[1..].find(|c| !name(c)).unwrap_or(rest.len() - 1);
                out.push_str(self.0.get(&rest[..len])?);
                len
            } else {
                out.push(c);
                c.len_utf8()
            };
            rest = &rest[len..];
        }
        Some(out)
    }
}

/// Whether a condition names a component or a feature.
pub(super) fn names_state(text: &str) -> bool {
    text.split('"').step_by(2).any(|part| part.contains(['$', '?', '&', '!']))
}

/// The value of a property after the live session. None for one that only the
/// installer itself could fill in.
pub(super) fn value<'a>(db: &'a Streams, pool: &[&'a str], options: &'a Options, name: &str) -> Option<&'a str> {
    if let Some(value) = options.values.get(name).or_else(|| options.kept.get(name)) {
        return Some(value);
    }
    if let Some(Some(found)) = options.search.as_ref().and_then(|s| s.values.get(name)) {
        return Some(found);
    }
    let table = db.get("!Property")?;
    let n = table.len() / 4;
    for r in 0..n {
        if *pool.get(word(table, 2 * r)?)? == name {
            return pool.get(word(table, 2 * (n + r))?).copied();
        }
    }
    let other = super::properties::installer(name) || name.starts_with("Version") || folders::canonical(name).is_some();
    (!other).then_some("")
}

/// Names in a condition that can be properties.
pub(super) fn condition_names(text: &str) -> impl Iterator<Item = &str> {
    text.split('"').step_by(2).flat_map(|part| {
        part.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '$' | '?' | '&' | '!' | '%')))
            .filter(|word| word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'))
            .filter(|word| !["AND", "OR", "NOT", "XOR", "EQV", "IMP"].iter().any(|k| k.eq_ignore_ascii_case(word)))
    })
}

/// Evaluates a condition with the values and states after the live session.
pub(super) fn holds(db: &Streams, pool: &[&str], options: &Options, states: &States, text: &str) -> Option<bool> {
    let text = states.resolve(text)?;
    let mut props: sequence::Props = sequence::system().into_iter().collect();
    for name in condition_names(&text) {
        // A removal evaluates what held for the installation.
        let value = match name {
            "Installed" | "REMOVE" | "REINSTALL" => Some(""),
            _ => value(db, pool, options, name),
        };
        if let Some(value) = value {
            props.entry(name).or_insert(value.into());
        }
    }
    sequence::condition(&text, &props)
}

/// The directory that an action of type 35 moves
pub(super) fn folder<'a>(db: &Streams, pool: &[&'a str], row: usize) -> Option<&'a str> {
    let table = db.get("!CustomAction")?;
    let rows = table.len() / super::action_width(db, pool)?;
    pool.get(word(table, 2 * (2 * rows + row))?).copied()
}

fn column<'a>(db: &Streams, pool: &[&'a str], name: &str, width: usize, column: usize) -> Option<Vec<&'a str>> {
    let table = db.get(name).map_or(&[][..], |t| &t[..]);
    let n = table.len() / width;
    (0..n).map(|r| pool.get(word(table, 2 * (column * n + r))?).copied()).collect()
}

/// Properties that decide which components a product has, and which steps run.
pub(super) fn deciding<'a>(db: &Streams, pool: &[&'a str]) -> Option<BTreeSet<&'a str>> {
    let mut names = BTreeSet::new();
    let conditions = column(db, pool, "!Component", 12, 4)?.into_iter()
        .chain(column(db, pool, "!Condition", 6, 2)?)
        .chain(sequence::ordered_steps(db, pool)?.into_iter().map(|step| step.condition));
    for text in conditions {
        names.extend(condition_names(text));
    }
    Some(names)
}

/// Values of the installer itself that a text of the package names.
pub(super) fn wanted<'a>(db: &Streams, pool: &[&'a str]) -> Option<BTreeSet<&'a str>> {
    let mut names = formatted(db, pool)?;
    if db.get("!CustomAction").is_some_and(|t| !t.is_empty()) {
        for text in column(db, pool, "!CustomAction", super::action_width(db, pool)?, 3)? {
            names.extend(references(text));
        }
    }
    names.retain(|name| super::properties::installer(name));
    Some(names)
}

fn references(text: &str) -> impl Iterator<Item = &str> {
    text.split('[').skip(1).filter_map(|part| Some(part.split_once(']')?.0)).filter(|name| sequence::identifier(name))
}

/// Properties in the texts that become a part of the installation.
pub(super) fn formatted<'a>(db: &Streams, pool: &[&'a str]) -> Option<BTreeSet<&'a str>> {
    Some(super::properties::texts(db, pool)?.into_iter().flat_map(references).collect())
}

/// The values that a removal needs and cannot find in the package.
pub(super) fn kept(db: &Streams, pool: &[&str], options: &Options) -> Option<BTreeMap<String, String>> {
    let given = Options::default();
    let hidden = value(db, pool, &given, "MsiHiddenProperties")?;
    let directories: BTreeSet<_> = column(db, pool, "!Directory", 6, 0)?.into_iter().collect();
    let mut result = BTreeMap::from([(String::new(), String::new())]);
    let texts = formatted(db, pool)?;
    for name in deciding(db, pool)?.union(&texts) {
        let now = value(db, pool, options, name);
        if directories.contains(name) || now == value(db, pool, &given, name) {
            continue;
        }
        // The receipt is an ordinary file. A password does not belong there.
        // Without it the planner notices when a removal would differ.
        if hidden.split(';').any(|h| h == *name) {
            if texts.contains(name) {
                return None;
            }
            continue;
        }
        result.insert((*name).into(), now?.into());
    }
    Some(result)
}

/// Whether the planner can work out everything before an action runs.
/// `options` describe the installation and serve as scratch space.
pub(super) fn foreseeable(db: &Streams, options: &mut Options) -> bool {
    use super::schedule;
    let done = |options: &mut Options| {
        let actions = schedule::early_plan(db, options, |_| Some(true))?.0;
        let mut done = actions.clone();
        if let Some(last) = actions.last() {
            let cost = schedule::cost_prefix(db, last, |_| Some(true))?;
            options.cost_action = cost.last().map(|name| String::from(*name));
            done.extend(cost);
        }
        let (late, names) = schedule::before_files(db, options, &done, |_| Some(true))?;
        let after = schedule::after_commit(db)?;
        options.immediate = !(done.is_empty() && late.is_empty() && after.is_empty());
        options.script_actions = names.into_iter().chain(after).map(String::from).collect();
        Some(())
    };
    if done(options).is_none() {
        return false;
    }
    options.registry = true;
    options.deferred = true;
    sequence::cost(db, options, true).is_some()
}
