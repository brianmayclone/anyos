// SPDX-License-Identifier: MIT
//! Passive ACPI TPM2 discovery. Return only the start method. Never expose
//! the physical address of the control area or issue TPM commands.
pub fn start_method(table: &[u8]) -> Option<u32> {
    if table.len() < 52 || &table[..4] != b"TPM2"
        || u32::from_le_bytes(table[4..8].try_into().ok()?) as usize != table.len()
        || table.iter().fold(0u8, |a, b| a.wrapping_add(*b)) != 0
    {
        return None;
    }
    let method = u32::from_le_bytes(table[48..52].try_into().ok()?);
    (method != 0 && method != u32::MAX).then_some(method)
}
