//! Host-only envelope for the 2FAS profile. Validate the frame before replacing
//! the last authenticated archive. Android writes big-endian data streams
//! inside a length-prefixed little-endian pipe record.
use libtls::crypto::gcm::AesGcm;

pub const MAX: usize = 9 << 20;
pub const HEADER: usize = 28;
fn complete(data: &[u8]) -> bool {
    (10..=MAX).contains(&data.len())
        && data.starts_with(b"AXE1")
        && u32::from_be_bytes(data[4..8].try_into().unwrap()) <= 16
        && data.ends_with(&[0, 0])
}

pub fn seal(
    key: &[u8; 32],
    aad: &[u8],
    nonce: &[u8; 12],
    frame: &mut [u8],
) -> Result<[u8; HEADER], &'static str> {
    if frame.len() < 4
        || u32::from_le_bytes(frame[..4].try_into().unwrap()) as usize != frame.len() - 4
        || !complete(&frame[4..])
    {
        return Err("Incomplete 2FAS save");
    }
    let mut header = [0; HEADER];
    header[..12].copy_from_slice(nonce);
    AesGcm::new_256(key).encrypt(
        nonce,
        aad,
        &mut frame[4..],
        (&mut header[12..]).try_into().unwrap(),
    );
    Ok(header)
}

pub fn open<'a>(
    key: &[u8; 32],
    aad: &[u8],
    record: &'a mut [u8],
) -> Result<&'a mut [u8], &'static str> {
    if !(HEADER + 10..=HEADER + MAX).contains(&record.len()) {
        return Err("Invalid 2FAS profile length");
    }
    let (header, data) = record.split_at_mut(HEADER);
    if !AesGcm::new_256(key).decrypt(
        header[..12].try_into().unwrap(),
        aad,
        data,
        header[12..].try_into().unwrap(),
    ) {
        return Err("2FAS profile authentication failed");
    }
    if !complete(data) {
        data.fill(0);
        return Err("Invalid 2FAS archive");
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: [u8; 32] = [3; 32];
    const AAD: &[u8] = b"test-profile/1000";
    // A public, empty AXE v1 archive without keys or files.
    const FRAME: &[u8] = b"\x0a\0\0\0AXE1\0\0\0\0\0\0";

    #[test]
    fn rejects_bad_frames() {
        for n in 0..FRAME.len() {
            assert!(seal(&KEY, AAD, &[1; 12], &mut FRAME[..n].to_vec()).is_err());
        }
        for i in [0, 4, 8, 12] {
            let mut frame = FRAME.to_vec();
            frame[i] ^= 1;
            assert!(seal(&KEY, AAD, &[1; 12], &mut frame).is_err());
        }
    }

    #[test]
    fn binds_header_body_and_user() {
        let mut frame = FRAME.to_vec();
        let mut record = seal(&KEY, AAD, &[2; 12], &mut frame).unwrap().to_vec();
        record.extend_from_slice(&frame[4..]);
        assert_ne!(&record[HEADER..], &FRAME[4..]);
        assert!(open(&KEY, b"test-profile/1001", &mut record.clone()).is_err());
        assert!(open(&[4; 32], AAD, &mut record.clone()).is_err());
        for i in 0..record.len() {
            let mut changed = record.clone();
            changed[i] ^= 1;
            assert!(open(&KEY, AAD, &mut changed).is_err());
            assert!(open(&KEY, AAD, &mut record[..i].to_vec()).is_err());
        }
        assert_eq!(open(&KEY, AAD, &mut record).unwrap(), &FRAME[4..]);
    }
}
