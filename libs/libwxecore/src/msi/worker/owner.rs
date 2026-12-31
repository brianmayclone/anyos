//! Finds the installed product that a file came with.
use super::{cache_name, each_product, installed_code, product_component, property, store, FAILED};
use crate::msi::{compound::long, install, word};
use alloc::{format, string::String, vec::Vec};
use anyos_std::fs;

/// Name and code of the product that installed the file with this native path,
/// and the Windows Installer of the right width below drive C. None if no
/// product did, an error if several did or the place cannot be told.
pub(crate) fn owner_of_file(drive: &str, path: &str, size: u32) -> Result<Option<(String, String, &'static str)>, u32> {
    let (folder, file) = path.rsplit_once('/').ok_or(FAILED)?;
    // A copy elsewhere has the same name and size, so the folder counts too.
    let mut alike = Vec::new();
    for place in store::all() {
        each_product(drive, place, |db, pool| {
            let table = db.get("!File").map_or(&[][..], |table| &table[..]);
            // Four columns of two bytes, one of four, then the rest
            let rows = super::super::table_rows(db, "File").unwrap_or(0);
            let text = |column: usize, row: usize| word(table, 2 * (column * rows + row)).and_then(|at| pool.get(at)).copied().unwrap_or("");
            for row in 0..rows {
                let name = text(2, row).rsplit('|').next().unwrap_or("");
                if !name.eq_ignore_ascii_case(file) || long(table, 6 * rows + 4 * row).is_none_or(|len| len ^ 0x8000_0000 != size as usize) {
                    continue;
                }
                let code = installed_code(db, pool).ok_or(FAILED)?;
                let component = component(db, pool, text(1, row)).ok_or(FAILED)?;
                alike.push((place, String::from(property(db, pool, "ProductName").unwrap_or(file)), String::from(code), component));
            }
            Ok(())
        })?;
    }
    let mut found: Option<(&str, String, String)> = None;
    for (place, name, code, component) in alike {
        let Some(at) = product_component(place, drive, &code, &component, true)? else { continue };
        let at = at.strip_prefix(r"C:\").ok_or(FAILED)?.replace('\\', "/");
        if !format!("{drive}/{}", at.trim_end_matches('/')).eq_ignore_ascii_case(folder) {
            continue;
        }
        if found.as_ref().is_some_and(|(_, _, other)| *other != code) {
            return Err(FAILED);
        }
        found = Some((place, name, code));
    }
    let Some((place, name, code)) = found else { return Ok(None) };
    let base = format!("{drive}/{place}");
    let cache = cache_name(&code);
    let fd = fs::read_dir(&base).map_err(|_| FAILED)?.filter(|entry| entry.is_dir() && !entry.is_symlink)
        .map(|entry| fs::open(&format!("{base}/{}/{cache}", entry.name), 0)).find(|fd| *fd != u32::MAX).ok_or(FAILED)?;
    let engine = install::engine(fd);
    fs::close(fd);
    Ok(Some((name, code, engine)))
}

/// The code of the component with this name in the package
fn component(db: &crate::msi::Streams, pool: &[&str], name: &str) -> Option<String> {
    let table = db.get("!Component")?;
    let rows = table.len() / 12;
    let text = |column: usize, row: usize| pool.get(word(table, 2 * (column * rows + row))?).copied();
    let row = (0..rows).find(|&row| text(0, row) == Some(name))?;
    text(1, row).filter(|code| !code.is_empty()).map(String::from)
}
