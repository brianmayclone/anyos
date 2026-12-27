//! Native Android ABI for AArch64. Both PIEs and package DSOs use ET_DYN.
pub(super) const LIB_PREFIX: &str = "lib/arm64-v8a/lib";

pub(super) fn validate_header(h: &[u8]) -> Result<(), &'static str> {
    const EM_AARCH64: u16 = 183;
    if h.len() < 64
        || &h[..7] != b"\x7fELF\x02\x01\x01"
        || h[16..18] != 3u16.to_le_bytes()
        || h[18..20] != EM_AARCH64.to_le_bytes()
    {
        return Err("AXE: expected AArch64 PIE");
    }
    Ok(())
}
