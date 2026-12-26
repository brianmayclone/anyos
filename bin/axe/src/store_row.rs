//! One app of the finished list, so that installing or removing it does not
//! need every catalog.
use super::stamp::{self, Listed};
use super::{publish, read, repo, stored_catalog, Package};
use anyos_std::{format, println, String, Vec};

const LIMIT: usize = 8 * 1024 * 1024;
/// Columns of `catalog.tsv`, see `render`.
const ID: usize = 0;
const STATE: usize = 4;
const SOURCE: usize = 6;

fn columns(line: &str) -> Vec<&str> {
    line.split('\t').collect()
}

fn list(dir: &str) -> Option<String> {
    String::from_utf8(read(&format!("{dir}/catalog.tsv"), LIMIT).ok()?).ok()
}

/// The package that the list shows. The row only says which source to look at.
/// Everything about the package comes from the signed catalog of that source.
pub(super) fn package(dir: &str, id: &str) -> Option<(Listed, Package)> {
    let listed = stamp::current(dir)?;
    let text = list(dir)?;
    let row = text.lines().map(columns).find(|row| row[ID] == id)?;
    let source = libaxe::source(row.get(SOURCE)?)?;
    println!("AXE-PROGRESS 5 Verifying Android catalog");
    let p = repo::find(&stored_catalog(dir, source).ok()?, source, id)?;
    Some((listed, p))
}

/// Write the new state of an app that was just installed or removed. `listed`
/// was right before. None if the whole list has to be made again.
pub(super) fn change(dir: &str, id: &str, present: bool, mut listed: Listed) -> Option<()> {
    if !present && listed.moved.iter().any(|moved| moved == id) {
        return None;
    }
    let text = list(dir)?;
    let mut out = String::with_capacity(text.len());
    let mut found = false;
    for line in text.lines() {
        let mut row = columns(line);
        if row[ID] == id {
            found = true;
            if *row.get(STATE)? == "2" {
                listed.updates = listed.updates.checked_sub(1)?;
            }
            row[STATE] = if present { "1" } else { "0" };
            out.push_str(&row.join("\t"));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    // An app from a file is not in the list, and nothing changes there.
    if found {
        publish(&format!("{dir}/catalog.tsv"), out.as_bytes()).ok()?;
    }
    stamp::set(dir, &listed);
    Some(())
}
