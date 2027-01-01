//! Links of cells ([MS-OSHARED] 2.3.7).
use crate::{record::Data, Error};
use alloc::{format, string::String, vec::Vec};

const ADDRESS: [u8; 16] = [0xE0, 0xC9, 0xEA, 0x79, 0xF9, 0xBA, 0xCE, 0x11, 0x8C, 0x82, 0, 0xAA, 0, 0x4B, 0xA9, 0x0B];
const FILE: [u8; 16] = [3, 3, 0, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];

/// UTF-16 up to the zero at its end.
fn wide(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|unit| *unit != 0).collect();
    String::from_utf16_lossy(&units)
}

fn counted(data: &mut Data) -> Result<String, Error> {
    let count = data.u32()? as usize;
    Ok(wide(data.take(count.checked_mul(2).ok_or(Error::Damaged)?)?))
}

/// The address, places in the workbook begin with `#`. After the cells of the record.
pub fn read(data: &mut Data) -> Result<Option<String>, Error> {
    data.skip(20)?;
    let flags = data.u32()?;
    if flags & 0x10 != 0 {
        counted(data)?;
    }
    if flags & 0x80 != 0 {
        counted(data)?;
    }
    let mut address = String::new();
    if flags & 1 != 0 {
        if flags & 0x100 != 0 {
            address = counted(data)?;
        } else {
            let kind = data.take(16)?;
            if kind == ADDRESS {
                let size = data.u32()? as usize;
                address = wide(data.take(size)?);
            } else if kind == FILE {
                let up = data.u16()?;
                let size = data.u32()? as usize;
                let plain = data.take(size)?;
                data.skip(24)?;
                let size = data.u32()?;
                let name = if size > 0 {
                    let size = data.u32()? as usize;
                    data.skip(2)?;
                    wide(data.take(size)?)
                } else {
                    plain.iter().take_while(|b| **b != 0).map(|b| char::from(*b)).collect()
                };
                address = "../".repeat(up.min(64).into()) + &name.replace('\\', "/");
            } else {
                return Ok(None);
            }
        }
    }
    if flags & 8 != 0 {
        let place = counted(data)?;
        address = format!("{address}#{place}");
    }
    Ok(Some(address).filter(|address| !address.is_empty()))
}
