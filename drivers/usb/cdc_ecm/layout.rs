//! Select a CDC function by its Union descriptor. A composite device may
//! expose additional, unrelated CDC data interfaces (e.g. serial ports).
#[derive(Debug, PartialEq)]
pub(crate) struct Function {
    pub line_control: bool,
    pub mac_index: u8,
    pub ncm_capabilities: Option<u8>,
    pub data: u8,
    pub alternate: u8,
}

pub(crate) fn select(raw: &[u8], control: u8) -> Option<Function> {
    select_function(raw, control, 6)
}

pub(crate) fn ncm(raw: &[u8], control: u8) -> Option<Function> {
    select_function(raw, control, 13)
}

pub(crate) fn serial(raw: &[u8], control: u8) -> Option<Function> {
    select_function(raw, control, 2)
}

const RNDIS: u8 = 0xff;

pub(crate) fn rndis(raw: &[u8], control: u8) -> Option<Function> {
    select_function(raw, control, RNDIS)
}

fn select_function(raw: &[u8], control: u8, subclass: u8) -> Option<Function> {
    let mut mac = if matches!(subclass, 2 | RNDIS) { Some(0) } else { None };
    let mut ncm_capabilities = None;
    let mut fallback = None;
    let mut matched = false;
    let mut line_control = false;
    let mut functions = 0;
    let mut data_count = 0;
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
            4 => {
                if n < 9 {
                    return None;
                }
                if d[3] == 0 && d[5] == 10 {
                    fallback = Some(d[2]);
                    data_count += 1;
                }
                if d[3] == 0 && d[5] == 2 {
                    functions += 1;
                }
                current = d[2] == control
                    && d[3] == 0
                    && match subclass {
                        RNDIS => matches!(&d[5..8], [2, 2, 255] | [0xe0, 1, 3]),
                        2 => d[5..7] == [2, 2] && d[7] <= 6,
                        13 => d[5..8] == [2, 13, 0],
                        _ => d[5..7] == [2, subclass],
                    };
                matched |= current;
            }
            0x24 if subclass == 2 && current && n >= 4 && d[2] == 2 => {
                line_control = d[3] & 2 != 0;
            }
            0x24 if current && n >= 3 && d[2] == 6 => {
                if n != 5 || d[3] != control || d[4] == control {
                    return None;
                }
                if slave.replace(d[4]).is_some() {
                    return None;
                }
            }
            0x24 if subclass == 13 && current && n >= 6 && d[2] == 0x1a => {
                if d[4] != 1 || ncm_capabilities.replace(d[5]).is_some() {
                    return None;
                }
            }
            0x24 if matches!(subclass, 6 | 13) && current && n >= 13 && d[2] == 15 && d[3] != 0 => {
                if subclass == 13 && u16::from_le_bytes([d[8], d[9]]) < 1514 {
                    return None;
                }
                if mac.replace(d[3]).is_some() {
                    return None;
                }
            }
            _ => {}
        }
        buf = &buf[n..];
    }
    if !matched || (subclass == 13 && ncm_capabilities.is_none()) {
        return None;
    }
    let data = match slave {
        Some(id) => id,
        None if subclass == 2
            && functions == 1
            && data_count == 1
            && fallback == control.checked_add(1) =>
        {
            fallback?
        }
        _ => return None,
    };
    let mut alternate = None;
    let mut mask = 0;
    buf = raw;
    while !buf.is_empty() {
        let n = usize::from(buf[0]);
        let d = &buf[..n]; // descriptor boundaries checked above
        match d[1] {
            4 => {
                current = n >= 9 && d[2] == data && d[5] == 10
                    && (subclass != 13 || d[6..8] == [0, 1]);
                mask = 0;
                if current {
                    alternate = Some(d[3]);
                }
            }
            5 if current && n >= 7 && d[3] & 3 == 2 => {
                if d[2] & 0x70 != 0 || d[2] & 15 == 0 {
                    return None;
                }
                let mps = u16::from_le_bytes([d[4], d[5]]);
                if !(1..=1024).contains(&mps) {
                    return None;
                }
                mask |= 1 << (d[2] >> 7);
                if mask == 3 {
                    return Some(Function {
                        line_control,
                        ncm_capabilities,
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
                line_control: false,
                ncm_capabilities: None,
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
