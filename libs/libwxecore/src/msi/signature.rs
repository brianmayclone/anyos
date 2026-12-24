//! Signed cabinets next to the package. A MsiDigitalSignature row names the
//! certificate that must have signed the cabinet of a medium. The caller
//! checks the signature itself, with the trust store of the system.
use super::{media, sequence::identifier, table_width, word, Streams};
use alloc::vec::Vec;

/// The cabinet name and the expected certificate of every signed medium.
/// None if a row asks for something that would not be checked.
pub(super) fn cabinets<'a>(db: &'a Streams, pool: &[&'a str]) -> Option<Vec<(&'a str, &'a [u8])>> {
    let Some(table) = db.get("!MsiDigitalSignature").filter(|t| !t.is_empty()) else {
        return Some(Vec::new());
    };
    // Table, SignObject, DigitalCertificate_ and the optional Hash.
    let n = table.len() / 8;
    if n > 512 || n * 8 != table.len() || table_width(db, pool, "MsiDigitalSignature")? != 8 {
        return None;
    }
    let text = |column: usize, row: usize| pool.get(word(table, 2 * (column * n + row))?).copied();
    let disks = db.get("!Media")?;
    let rows = disks.len() / table_width(db, pool, "Media")?;
    let media = media::table(db, pool)?;
    let mut result: Vec<(&str, &[u8])> = Vec::new();
    for r in 0..n {
        let (object, certificate) = (text(1, r)?, text(2, r)?);
        // A hash row would bind the exact signature, not just the signer.
        if text(0, r)? != "Media" || word(table, 2 * (3 * n + r))? != 0 || !identifier(certificate) {
            return None;
        }
        let disk: usize = object.parse().ok()?;
        // media::table sorts by disk number, so its index is the rank.
        let mut rank = 0;
        let mut found = false;
        for i in 0..rows {
            let id = word(disks, 2 * i)? ^ 0x8000;
            rank += (id < disk) as usize;
            found |= id == disk;
        }
        let cabinet = media.get(rank).filter(|_| found)?.cabinet;
        // Only cabinets outside the package can be signed.
        if cabinet.is_empty() || cabinet.starts_with('#') || result.iter().any(|c| c.0 == cabinet) {
            return None;
        }
        let data = db.get(&alloc::format!("MsiDigitalCertificate.{certificate}"))?;
        if !(64..=65536).contains(&data.len()) || data[0] != 0x30 {
            return None;
        }
        result.push((cabinet, data));
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn columns(tables: &[(usize, &[usize])]) -> Vec<u8> {
        let rows: Vec<_> = tables
            .iter()
            .flat_map(|(t, kinds)| kinds.iter().enumerate().map(move |(i, k)| (*t, i + 1, *k)))
            .collect();
        let mut out = Vec::new();
        for column in 0..4 {
            for &(table, number, kind) in &rows {
                let value = match column {
                    0 => table,
                    1 => number ^ 0x8000,
                    2 => 0,
                    _ => kind ^ 0x8000,
                };
                out.extend((value as u16).to_le_bytes());
            }
        }
        out
    }

    fn table(values: &[u16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn a_row_binds_the_cabinet_of_its_disk_to_a_certificate() {
        let pool = ["", "Media", "MsiDigitalSignature", "2", "Signer", "a.cab", "b.cab", "#c.cab", "3"];
        let mut db = Streams::from([
            ("!_Columns".into(), columns(&[(1, &[2, 2, 0x800, 0x800, 0x800, 0x800]), (2, &[0x800; 4])])),
            // Disk 2 is stored first.
            ("!Media".into(), table(&[0x8002, 0x8001, 0x8005, 0x8003, 0, 0, 6, 5, 0, 0, 0, 0])),
            ("!MsiDigitalSignature".into(), table(&[1, 3, 4, 0])),
            ("MsiDigitalCertificate.Signer".into(), vec![0x30; 100]),
        ]);
        assert_eq!(cabinets(&db, &pool), Some(vec![("b.cab", &[0x30; 100][..])]));
        for (at, bad) in [(0, 2), (2, 8), (4, 0), (6, 4)] {
            let mut row = table(&[1, 3, 4, 0]);
            row[at] = bad;
            db.insert("!MsiDigitalSignature".into(), row);
            assert_eq!(cabinets(&db, &pool), None, "{at}");
        }
        db.insert("!MsiDigitalSignature".into(), table(&[1, 3, 4, 0]));
        db.insert("!Media".into(), table(&[0x8002, 0x8001, 0x8005, 0x8003, 0, 0, 7, 5, 0, 0, 0, 0]));
        assert_eq!(cabinets(&db, &pool), None);
        db.remove("!MsiDigitalSignature");
        assert_eq!(cabinets(&db, &pool), Some(vec![]));
    }
}
