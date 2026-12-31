//! What a receipt tells about an installed product.

use super::{cache_name, property, store, FAILED};
use alloc::{format, string::String, vec::Vec};

/// The choices of the installation that wrote this receipt
pub(super) fn restore_options(options: &mut super::super::options::Options, selected: &str) -> Result<(), u32> {
    options.values.clear();
    let mut fields = selected.split(';');
    let local = fields.next().unwrap_or("");
    let advertised = fields.next().unwrap_or("");
    for field in fields {
        let (id, path) = field.split_once('=').ok_or(FAILED)?;
        if id == "ALLUSERS" {
            options.values.insert(id.into(), path.into());
            continue;
        }
        if id == "SourceDir" {
            options.source = Some(path.into());
            continue;
        }
        if id.starts_with(super::super::session::KEPT) {
            continue;
        }
        if id.starts_with(super::super::registry::Row::RECEIPT) || super::super::folders::is_receipt(field)
            || field == super::super::class_receipt::MARK || field.starts_with(super::super::ini::MARK) {
            continue;
        }
        options
            .values
            .insert(id.into(), format!("C:\\{}", path.replace('/', "\\")));
    }
    if !local.is_empty() {
        options.values.insert("ADDLOCAL".into(), local.into());
    }
    if !advertised.is_empty() {
        options.values.insert("ADVERTISE".into(), advertised.into());
    }
    options.rows = stored_rows(selected).ok_or(FAILED)?;
    super::super::live::recall(options, selected).ok_or(FAILED)?;
    Ok(())
}

// The rows that package actions added when the product was installed.
pub(super) fn stored_rows(selection: &str) -> Option<Vec<super::super::registry::Row>> {
    use super::super::registry::Row;
    selection
        .split(';')
        .filter_map(|field| field.strip_prefix(Row::RECEIPT)?.split_once('='))
        .map(|(id, hex)| Row::from_receipt(id, hex))
        .collect()
}

/// Whom an installed product belongs to, as MSIINSTALLCONTEXT. The command line
/// of the installation counts before the package.
pub(super) fn context(db: &super::super::Streams, receipt: &str) -> Result<u8, u32> {
    const USER: u8 = 2;
    const MACHINE: u8 = 4;
    if store::personal() {
        return Ok(USER);
    }
    let pool = super::super::strings(db).ok_or(FAILED)?;
    let given = receipt.split(';').find_map(|field| field.strip_prefix("ALLUSERS="));
    Ok(match given.or(property(db, &pool, "ALLUSERS")) {
        None | Some("") => USER,
        Some("2") if property(db, &pool, "MSIINSTALLPERUSER") == Some("1") => USER,
        _ => MACHINE,
    })
}

/// Answers with the Windows path of the cached package.
/// Byte 254 of the answer is the context.
pub(super) fn package_path(directory: &str, code: &str, context: u8, response: &mut Vec<u8>) -> Result<(), u32> {
    let path = format!("C:\\{}\\{directory}\\{}", store::current().replace('/', "\\"), cache_name(code));
    if path.len() >= 254 {
        return Err(FAILED);
    }
    response.resize(256, 0);
    response[254] = context;
    response[..path.len()].copy_from_slice(path.as_bytes());
    Ok(())
}
