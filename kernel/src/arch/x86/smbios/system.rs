//! Names from the SMBIOS structure of the computer itself, type 1.

/// Maker and model, without spaces around them. `table` are the unchanged
/// structures: a part with a fixed layout, then strings that it counts from 1.
pub(crate) fn names(mut table: &[u8]) -> Option<(&[u8], &[u8])> {
    loop {
        let length = usize::from(*table.get(1)?);
        let strings = table.get(length..).filter(|_| length >= 4)?;
        let end = strings.windows(2).position(|w| w == [0, 0])?;
        match table[0] {
            1 if length > 5 => {
                let name = |n: u8| {
                    let mut all = strings[..end].split(|b| *b == 0);
                    all.nth(usize::from(n).checked_sub(1)?).map(|s| s.trim_ascii())
                };
                return Some((name(table[4])?, name(table[5])?));
            }
            127 => return None,
            _ => table = &strings[end + 2..],
        }
    }
}
