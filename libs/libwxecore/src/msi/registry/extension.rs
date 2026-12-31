//! File types: the tables Extension, Verb and MIME, and the class names that
//! belong to an extension instead of a COM class.
use super::super::product_code;
use super::com::{prog_id, Classes};
use super::{word, BTreeMap, BTreeSet, Streams, String, Vec};
use alloc::format;

fn table<'a, const N: usize>(db: &Streams, name: &str, pool: &[&'a str], number: usize) -> Option<Vec<([&'a str; N], usize)>> {
    let Some(table) = db.get(name) else {
        return Some(Vec::new());
    };
    let n = table.len() / (2 * N);
    if n > 4096 || table.len() != 2 * N * n {
        return None;
    }
    let mut rows = Vec::with_capacity(n);
    for r in 0..n {
        let mut row = [""; N];
        let mut value = 0;
        for (c, field) in row.iter_mut().enumerate() {
            let raw = word(table, 2 * (c * n + r))?;
            if c == number {
                value = raw;
            } else {
                *field = pool.get(raw)?;
            }
        }
        rows.push((row, value));
    }
    Some(rows)
}

/// A name that becomes one key below the classes.
fn key_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 255 && !name.contains(['\\', '\0', '[', ']']) && !name.chars().any(char::is_control)
}

/// The text of a verb. Only `[#file]` and `[~]` would need the formatter.
fn plain(text: &str) -> bool {
    !text.contains(['\0', '[', ']'])
}

pub(super) struct Owners<'a, 'b> {
    pub paths: &'b super::super::ComponentPaths<'a>,
    pub keys: &'b BTreeMap<&'a str, &'a str>,
    pub files: &'b BTreeMap<&'a str, String>,
    pub features: &'b BTreeMap<&'a str, bool>,
    pub membership: &'b BTreeSet<(&'a str, &'a str)>,
}

/// `names` are the class names without a COM class, with their description and
/// icon. Every one of them has to belong to an extension.
pub(super) fn plan<'a>(
    db: &Streams,
    pool: &[&'a str],
    root: u32,
    owners: &Owners<'a, '_>,
    mut names: BTreeMap<&'a str, (&'a str, String)>,
    classes: &mut Classes,
) -> Option<()> {
    const NONE: usize = usize::MAX;
    let mut verbs: BTreeMap<&str, Vec<(usize, [&str; 5])>> = BTreeMap::new();
    for (row, sequence) in table::<5>(db, "!Verb", pool, 2)? {
        let [extension, verb, _, command, argument] = row;
        if !key_name(verb) || !plain(command) || !plain(argument) {
            return None;
        }
        verbs.entry(extension).or_default().push((sequence, row));
    }
    let mut types: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
    for ([content, extension, class], _) in table::<3>(db, "!MIME", pool, NONE)? {
        if !key_name(content) || !(class.is_empty() || product_code(class)) {
            return None;
        }
        types.entry(extension).or_default().push((content, class));
    }
    let extensions = table::<5>(db, "!Extension", pool, NONE)?;
    let known: BTreeSet<_> = extensions.iter().map(|(row, _)| row[0]).collect();
    if verbs.keys().chain(types.keys()).any(|extension| !known.contains(extension)) {
        return None;
    }
    let mut published = BTreeSet::new();
    for ([extension, component, name, mime, feature], _) in extensions {
        let details = names.get(name).cloned();
        if !key_name(extension)
            || extension.starts_with('.')
            || !(name.is_empty() || prog_id(name))
            || !(mime.is_empty() || types.get(extension).is_some_and(|t| t.iter().any(|(content, _)| *content == mime)))
            || !owners.membership.contains(&(feature, component))
        {
            return None;
        }
        let (_, _, active, flags) = owners.paths.get(component)?;
        if !*owners.features.get(feature)? || !active {
            names.remove(name);
            continue;
        }
        // Two components with one extension, for example for two processors.
        if !published.insert(extension.to_ascii_lowercase()) {
            return None;
        }
        let root = if root != 1 && flags & super::super::WIN64 != 0 { root | 16 } else { root };
        let program = owners.files.get(owners.keys.get(component)?)?;
        let ending = format!(".{extension}");
        // Without a class name the extension itself has the verbs.
        let class = if name.is_empty() { ending.as_str() } else { name };
        if !name.is_empty() {
            classes.publish(root, &ending, "", name)?;
        }
        if !mime.is_empty() {
            classes.publish(root, &ending, "Content Type", mime)?;
        }
        if let Some((description, icon)) = details {
            names.remove(name);
            if !description.is_empty() {
                classes.publish(root, name, "", description)?;
            }
            if !icon.is_empty() {
                classes.publish(root, &format!(r"{name}\DefaultIcon"), "", &icon)?;
            }
        }
        let mut verbs = verbs.remove(extension).unwrap_or_default();
        // A sequence makes a verb the default one, the lowest comes first.
        verbs.sort_by_key(|(sequence, _)| if *sequence == 0 { NONE } else { *sequence });
        let order: Vec<_> = verbs.iter().filter(|(sequence, _)| *sequence != 0).map(|(_, row)| row[1]).collect();
        if !order.is_empty() {
            classes.publish(root, &format!(r"{class}\shell"), "", &order.join(","))?;
        }
        for (_, [_, verb, _, command, argument]) in verbs {
            let key = format!(r"{class}\shell\{verb}");
            if !command.is_empty() {
                classes.publish(root, &key, "", command)?;
            }
            let mut line = format!("\"{program}\"");
            if !argument.is_empty() {
                line.push(' ');
                line.push_str(argument);
            }
            classes.publish(root, &format!(r"{key}\command"), "", &line)?;
        }
        for (content, class) in types.remove(extension).unwrap_or_default() {
            let key = format!(r"MIME\Database\Content Type\{content}");
            classes.publish(root, &key, "Extension", &ending)?;
            if !class.is_empty() {
                classes.publish(root, &key, "CLSID", class)?;
            }
        }
    }
    names.is_empty().then_some(())
}

#[cfg(test)]
mod tests {
    use super::super::super::sample::database;
    use super::*;

    const CLASS: &str = "{11111111-2222-3333-4444-555555555555}";

    fn run(change: Option<(&str, usize, &str)>, active: bool) -> Option<Vec<(String, String, String)>> {
        let mut extension = ["ica", "Main", "Demo.File.1", "application/x-demo", "All"];
        let mut verb = ["ica", "open", "#1", "&Open", "\"%1\""];
        let mut mime = ["application/x-demo", "ica", CLASS];
        if let Some((name, column, text)) = change {
            match name {
                "Extension" => extension[column] = text,
                "Verb" => verb[column] = text,
                _ => mime[column] = text,
            }
        }
        fn split<'a>(row: &'a [&'a str]) -> Vec<&'a [&'a str]> {
            row.chunks(1).collect()
        }
        let db = database(&[
            ("Extension", &split(&extension)),
            ("Verb", &split(&verb)),
            ("MIME", &split(&mime)),
        ]);
        let pool = super::super::super::strings(&db)?;
        let paths = [("Main", (String::from("Demo"), "exe", active, 0))].into_iter().collect();
        let mut values = Vec::new();
        plan(
            &db,
            &pool,
            2,
            &Owners {
                paths: &paths,
                keys: &BTreeMap::from([("Main", "exe")]),
                files: &BTreeMap::from([("exe", String::from(r"C:\Demo\demo.exe"))]),
                features: &BTreeMap::from([("All", true)]),
                membership: &BTreeSet::from([("All", "Main")]),
            },
            BTreeMap::from([("Demo.File.1", ("A demo", String::from(r"C:\icon,0")))]),
            &mut Classes::new(&mut values)?,
        )?;
        let text = |data: &[u8]| {
            let units: Vec<_> = data.chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
            String::from_utf16(&units[..units.len() - 1]).unwrap()
        };
        Some(values.iter().map(|v| (v.key.replace(r"Software\Classes\", ""), v.name.clone(), text(&v.data))).collect())
    }

    #[test]
    fn an_extension_opens_its_program() {
        let expected = [
            (".ica", "", "Demo.File.1"),
            (".ica", "Content Type", "application/x-demo"),
            ("Demo.File.1", "", "A demo"),
            (r"Demo.File.1\DefaultIcon", "", r"C:\icon,0"),
            (r"Demo.File.1\shell", "", "open"),
            (r"Demo.File.1\shell\open", "", "&Open"),
            (r"Demo.File.1\shell\open\command", "", "\"C:\\Demo\\demo.exe\" \"%1\""),
            (r"MIME\Database\Content Type\application/x-demo", "Extension", ".ica"),
            (r"MIME\Database\Content Type\application/x-demo", "CLSID", CLASS),
        ];
        let found = run(None, true).unwrap();
        assert_eq!(found.iter().map(|(a, b, c)| (&a[..], &b[..], &c[..])).collect::<Vec<_>>(), expected);
        assert_eq!(run(None, false), Some(Vec::new()));
    }

    #[test]
    fn rows_that_name_something_else_are_refused() {
        for change in [
            ("Extension", 0, ".ica"),
            ("Extension", 2, "Other.File"),
            ("Extension", 3, "text/plain"),
            ("Extension", 4, "Main"),
            ("Verb", 0, "txt"),
            ("Verb", 1, r"open\other"),
            ("Verb", 4, "[#file]"),
            ("MIME", 1, "txt"),
            ("MIME", 2, "no class"),
        ] {
            assert!(run(Some(change), true).is_none(), "{change:?}");
        }
    }
}
