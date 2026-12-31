//! Finds the installed product that a file came with.
use super::{cache_name, each_product, installed_code, property, store};
use crate::msi::{compound::long, install, word};
use alloc::{format, string::String};
use anyos_std::fs;

/// Name and code of the only product with a file of this name and size, and
/// the Windows Installer of the right width below drive C.
pub(crate) fn owner_of_file(drive: &str, file: &str, size: u32) -> Option<(String, String, &'static str)> {
    let mut found = None;
    let mut several = false;
    for place in store::all() {
        each_product(drive, place, |db, pool| {
            let table = db.get("!File").map_or(&[][..], |table| &table[..]);
            // Four columns of two bytes, one of four, then the rest
            let rows = super::super::table_rows(db, "File").unwrap_or(0);
            let owns = (0..rows).any(|row| {
                let name = word(table, 2 * (2 * rows + row)).and_then(|at| pool.get(at)).map_or("", |name| name.rsplit('|').next().unwrap_or(""));
                name.eq_ignore_ascii_case(file) && long(table, 6 * rows + 4 * row).is_some_and(|len| len ^ 0x8000_0000 == size as usize)
            });
            if let (true, Some(code)) = (owns, installed_code(db, pool)) {
                several |= found.is_some();
                found = Some((place, String::from(property(db, pool, "ProductName").unwrap_or(file)), String::from(code)));
            }
            Ok(())
        })
        .ok()?;
    }
    let (place, name, code) = found.filter(|_| !several)?;
    let base = format!("{drive}/{place}");
    let cache = cache_name(&code);
    let fd = fs::read_dir(&base).ok()?.filter(|entry| entry.is_dir() && !entry.is_symlink)
        .map(|entry| fs::open(&format!("{base}/{}/{cache}", entry.name), 0)).find(|fd| *fd != u32::MAX)?;
    let engine = install::engine(fd);
    fs::close(fd);
    Some((name, code, engine))
}
