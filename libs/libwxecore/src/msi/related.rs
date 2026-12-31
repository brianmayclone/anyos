// SPDX-License-Identifier: MIT
//! Installed products that the Upgrade table of a package names.
use alloc::{collections::BTreeMap, string::String, vec::Vec};

/// The row only wants to know about the product, it does not replace it.
pub(super) const ONLY_DETECT: usize = 2;

/// Code, upgrade code and version
pub(super) type Product = [String; 3];

// The first three fields of a product version take part in comparisons.
pub(super) fn version(text: &str) -> Option<[u32; 3]> {
    let mut fields = [0; 3];
    for (field, part) in fields.iter_mut().zip(text.split('.')) {
        *field = part.parse().ok()?;
    }
    Some(fields)
}

/// Whether a row of the Upgrade table covers an installed version.
pub(super) fn covers(found: &str, min: &str, max: &str, flags: usize) -> Option<bool> {
    let found = version(found)?;
    let above = min.is_empty() || {
        let min = version(min)?;
        found > min || (flags & 0x100 != 0 && found == min)
    };
    let below = max.is_empty() || {
        let max = version(max)?;
        found < max || (flags & 0x200 != 0 && found == max)
    };
    Some(above && below)
}

/// What the package learns about installed products: the property of each row
/// that covers some, with their codes. Rows that replace a product are for
/// `worker::upgrade`.
pub(super) fn detect(
    db: &super::Streams,
    pool: &[&str],
    own: &str,
    installed: &[Product],
) -> Option<BTreeMap<String, String>> {
    let table = db.get("!Upgrade")?;
    // Four texts, long attributes and two more texts.
    let rows = table.len() / 16;
    if rows > 64 || table.len() != rows * 16 {
        return None;
    }
    let mut result = BTreeMap::<String, String>::new();
    for row in 0..rows {
        let text = |start: usize| pool.get(super::word(table, start * rows + 2 * row)?).copied();
        let id = text(0).filter(|id| super::product_code(id))?;
        let (min, max, name) = (text(2)?, text(4)?, text(14)?);
        let flags = super::long(table, 8 * rows + 4 * row)?;
        for [code, upgrade, found] in installed {
            if flags & ONLY_DETECT == 0
                || !upgrade.eq_ignore_ascii_case(id)
                || code.eq_ignore_ascii_case(own)
                || !covers(found, min, max, flags)?
            {
                continue;
            }
            let codes = result.entry(name.into()).or_default();
            if !codes.is_empty() {
                codes.push(';');
            }
            codes.push_str(code);
        }
    }
    Some(result)
}

#[test]
fn upgrade_rows_select_versions() {
    assert_eq!(covers("8.0.50727.42", "8.0.50727", "", 0x100), Some(true));
    assert_eq!(covers("8.0.50727.42", "8.0.50727", "", 0), Some(false));
    assert_eq!(covers("1.2.3", "", "1.2.3", 0x200), Some(true));
    assert_eq!(covers("1.2.3", "", "1.2.3", 0), Some(false));
    assert_eq!(covers("2.0", "1.0", "3.0", 0), Some(true));
    assert_eq!(covers("text", "1.0", "", 0), None);
}

#[test]
fn a_row_that_only_detects_names_the_products() {
    const OWN: &str = "{00000000-0000-0000-0000-000000000001}";
    const OTHER: &str = "{00000000-0000-0000-0000-000000000002}";
    const THIRD: &str = "{00000000-0000-0000-0000-000000000003}";
    const FAMILY: &str = "{00000000-0000-0000-0000-00000000000A}";
    let pool = ["", FAMILY, "2.0.0", "FOUND"];
    let run = |flags: u32, version: &str| {
        let mut table = Vec::new();
        for column in [1u16, 2, 0, 0] {
            table.extend_from_slice(&column.to_le_bytes());
        }
        table.extend_from_slice(&(flags ^ 0x8000_0000).to_le_bytes());
        for column in [0u16, 3] {
            table.extend_from_slice(&column.to_le_bytes());
        }
        let mut db = super::Streams::new();
        db.insert("!Upgrade".into(), table.into());
        let product = |code: &str| [code.into(), FAMILY.into(), version.into()];
        detect(&db, &pool, OWN, &[product(OTHER), product(OWN), product(THIRD)]).unwrap()
    };
    let found = run(0x102, "2.0.0");
    assert_eq!(found.len(), 1);
    assert_eq!(found["FOUND"], alloc::format!("{OTHER};{THIRD}"));
    assert!(run(0x102, "1.9").is_empty());
    assert!(run(0x100, "2.0.0").is_empty());
}
