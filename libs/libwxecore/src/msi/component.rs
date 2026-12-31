// SPDX-License-Identifier: MIT
//! Where the components of an installed product are.
use super::{options::Options, sequence, strings, word, Streams};
use alloc::string::String;

/// Key paths in the registry and in ODBC are none in the file system.
const REGISTRY: usize = 4;
const ODBC: usize = 32;

/// The key path of the component with this code: its file, or its directory
/// with a backslash at the end. `options` are those of the installation.
pub(super) fn key_path(db: &Streams, options: &Options, code: &str) -> Option<String> {
    let pool = strings(db)?;
    let table = db.get("!Component")?;
    let rows = table.len() / 12;
    let text = |column: usize, row: usize| pool.get(word(table, 2 * (column * rows + row))?).copied();
    let row = (0..rows).find(|&r| text(1, r).is_some_and(|id| id.eq_ignore_ascii_case(code)))?;
    if (word(table, 2 * (3 * rows + row))? ^ 0x8000) & (REGISTRY | ODBC) != 0 {
        return None;
    }
    let costed = sequence::with_options(db, options)?;
    let mut path = sequence::directories(db, &pool, &costed)?.remove(text(2, row)?)?;
    let key = text(5, row)?;
    if !key.is_empty() {
        let files = db.get("!File")?;
        let rows = super::media::sequences(db, &pool)?.len();
        let text = |column: usize, row: usize| pool.get(word(files, 2 * (column * rows + row))?).copied();
        let row = (0..rows).find(|&r| text(0, r) == Some(key))?;
        path.push_str(super::target_name(text(2, row)?, false)?);
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    // Tables hold numbers of strings, column after column. "=" marks a number,
    // "#" one with four bytes.
    fn table(pool: &mut Vec<&'static str>, rows: &[&[&'static str]]) -> Vec<u8> {
        let mut out = Vec::new();
        for column in 0..rows[0].len() {
            for row in rows {
                let text = row[column];
                if let Some(number) = text.strip_prefix('#') {
                    out.extend((number.parse::<u32>().unwrap() ^ 0x80000000).to_le_bytes());
                    continue;
                }
                let value = match text.strip_prefix('=') {
                    Some(number) => number.parse::<u16>().unwrap() ^ 0x8000,
                    None if text.is_empty() => 0,
                    None => {
                        let at = pool.iter().position(|s| *s == text).unwrap_or_else(|| {
                            pool.push(text);
                            pool.len() - 1
                        });
                        at as u16 + 1
                    }
                };
                out.extend(value.to_le_bytes());
            }
        }
        out
    }

    const FILE: &str = "{11111111-1111-1111-1111-111111111111}";
    const FOLDER: &str = "{22222222-2222-2222-2222-222222222222}";
    const KEY: &str = "{33333333-3333-3333-3333-333333333333}";

    fn package() -> Streams {
        let mut pool = Vec::new();
        let tables: &[(&str, &[&[&'static str]])] = &[
            ("!Directory", &[
                &["TARGETDIR", "", "SourceDir"],
                &["ProgramFilesFolder", "TARGETDIR", "."],
                &["INSTALLDIR", "ProgramFilesFolder", "Demo"],
                &["Bin", "INSTALLDIR", "bin"],
            ]),
            ("!Component", &[
                &["Program", FILE, "Bin", "=0", "", "demo.exe"],
                &["Data", FOLDER, "INSTALLDIR", "=0", "", ""],
                &["Settings", KEY, "INSTALLDIR", "=4", "", "row"],
            ]),
            ("!Feature", &[&["Main", "", "", "", "=0", "=1", "", "=0"]]),
            ("!FeatureComponents", &[&["Main", "Program"], &["Main", "Data"], &["Main", "Settings"]]),
            ("!File", &[&["demo.exe", "Program", "DEMO~1.EXE|Demo Program.exe", "#1", "", "", "=0", "=1"]]),
            ("!Media", &[&["=1", "=1", "", "", "", ""]]),
            ("!Property", &[&["INSTALLLEVEL", "1"]]),
            ("!InstallExecuteSequence", &[
                &["CostInitialize", "", "=800"],
                &["FileCost", "", "=900"],
                &["CostFinalize", "", "=1000"],
            ]),
        ];
        let mut db = Streams::new();
        for (name, rows) in tables {
            db.insert((*name).into(), table(&mut pool, rows));
        }
        let (mut index, mut data) = (alloc::vec![0; 4], Vec::new());
        for text in &pool {
            index.extend((text.len() as u16).to_le_bytes());
            index.extend(1u16.to_le_bytes());
            data.extend(text.as_bytes());
        }
        db.insert("!_StringPool".into(), index);
        db.insert("!_StringData".into(), data);
        db
    }

    #[test]
    fn the_place_of_a_component_follows_the_choices_of_its_installation() {
        let db = package();
        let mut options = Options::default();
        let find = |options: &Options, code| key_path(&db, options, code);
        assert_eq!(find(&options, FILE).as_deref(), Some(r"C:\Program Files (x86)\Demo\bin\Demo Program.exe"));
        assert_eq!(find(&options, FOLDER).as_deref(), Some(r"C:\Program Files (x86)\Demo\"));
        assert_eq!(find(&options, KEY), None);
        assert_eq!(find(&options, "{44444444-4444-4444-4444-444444444444}"), None);
        options.values.insert("INSTALLDIR".into(), r"C:\Tools\Demo\".into());
        assert_eq!(find(&options, FILE).as_deref(), Some(r"C:\Tools\Demo\bin\Demo Program.exe"));
    }
}
