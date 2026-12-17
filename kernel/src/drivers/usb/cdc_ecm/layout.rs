//! Select an ECM function by its Union descriptor. A composite device may
//! expose additional, unrelated CDC data interfaces (e.g. serial ports).
#[derive(Debug, PartialEq)]
pub(super) struct Function {
    pub mac_index: u8,
    pub data: u8,
    pub alternate: u8,
}

pub(super) fn select(raw: &[u8], control: u8) -> Option<Function> {
    let mut mac = None;
    let mut slave = None;
    let mut current = false;
    let mut buf = raw;
    while !buf.is_empty() {
        let n = usize::from(buf[0]);
        if n < 2 {
            return None;
        }
        let d = buf.get(..n)?;
        match d[1] {
            4 => current = n >= 9 && d[2] == control && d[3] == 0 && d[5..7] == [2, 6],
            0x24 if current && n >= 5 && d[2] == 6 && d[3] == control => {
                if slave.replace(d[4]).is_some() {
                    return None;
                }
            }
            0x24 if current && n >= 13 && d[2] == 15 && d[3] != 0 => {
                if mac.replace(d[3]).is_some() {
                    return None;
                }
            }
            _ => {}
        }
        buf = &buf[n..];
    }
    let data = slave?;
    let mut alternate = None;
    let mut mask = 0;
    buf = raw;
    while !buf.is_empty() {
        let n = usize::from(buf[0]);
        let d = &buf[..n]; // descriptor boundaries checked above
        match d[1] {
            4 => {
                current = n >= 9 && d[2] == data && d[5] == 10;
                mask = 0;
                if current {
                    alternate = Some(d[3]);
                }
            }
            5 if current && n >= 7 && d[3] & 3 == 2 && d[2] & 15 != 0 => {
                let mps = u16::from_le_bytes([d[4], d[5]]);
                if !(1..=1024).contains(&mps) {
                    return None;
                }
                mask |= 1 << (d[2] >> 7);
                if mask == 3 {
                    return Some(Function {
                        mac_index: mac?,
                        data,
                        alternate: alternate?,
                    });
                }
            }
            _ => {}
        }
        buf = &buf[n..];
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignore_serial_and_empty_alt_zero() {
        let raw = [
            9, 4, 0, 0, 0, 2, 6, 0, 0, 5, 0x24, 6, 0, 3, 13, 0x24, 15, 7, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 9, 4, 1, 0, 2, 10, 0, 0, 0, 7, 5, 0x81, 2, 64, 0, 0, 7, 5, 2, 2, 64, 0, 0, 9, 4, 3,
            0, 0, 10, 0, 0, 0, 9, 4, 3, 1, 2, 10, 0, 0, 0, 7, 5, 0x83, 2, 64, 0, 0, 7, 5, 4, 2, 64,
            0, 0,
        ];
        for i in 0..raw.len() {
            assert_eq!(select(&raw[..i], 0), None);
        }
        assert_eq!(
            select(&raw, 0),
            Some(Function {
                mac_index: 7,
                data: 3,
                alternate: 1
            })
        );
        assert_eq!(select(&raw, 1), None);
        let mut malformed = raw;
        malformed[9] = 0;
        assert_eq!(select(&malformed, 0), None);
    }
}
