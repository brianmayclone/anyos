//! Magic packet generation; transport remains a standard UDP broadcast.
pub fn packet(mac: [u8; 6]) -> Option<[u8; 102]> {
    if mac == [0; 6] || mac == [255; 6] || mac[0] & 1 != 0 {
        return None;
    }
    let mut out = [255u8; 102];
    for chunk in out[6..].chunks_mut(6) {
        chunk.copy_from_slice(&mac);
    }
    Some(out)
}
pub fn broadcast(ip: [u8; 4], mask: [u8; 4]) -> Option<[u8; 4]> {
    let mask = u32::from_be_bytes(mask);
    let inv = !mask;
    if mask == 0 || inv < 3 || inv & inv.wrapping_add(1) != 0 {
        return None;
    }
    Some((u32::from_be_bytes(ip) | inv).to_be_bytes())
}
