//! Texts: letters of one or two bytes, some with several fonts.
use crate::{record::Data, Error};
use alloc::{string::String, sync::Arc, vec::Vec};

/// Letters after their flags. In a `CONTINUE` record the flags come again.
pub fn letters(data: &mut Data, count: usize, flags: u8) -> Result<String, Error> {
    let (mut wide, mut left) = (flags & 1 != 0, count);
    let mut units: Vec<u16> = Vec::with_capacity(count.min(data.left()));
    while left > 0 {
        if data.left() == 0 {
            data.next_part()?;
            wide = data.u8()? & 1 != 0;
        }
        let size = 1 + usize::from(wide);
        let now = left.min(data.left() / size);
        if now == 0 && data.left() > 0 {
            return Err(Error::Damaged);
        }
        let bytes = data.take(now * size)?;
        if wide {
            units.extend(bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])));
        } else {
            units.extend(bytes.iter().map(|b| u16::from(*b)));
        }
        left -= now;
    }
    Ok(String::from_utf16_lossy(&units))
}

/// A text whose length has one byte.
pub fn short(data: &mut Data) -> Result<String, Error> {
    let (count, flags) = (data.u8()?, data.u8()?);
    letters(data, count.into(), flags)
}

/// A text whose length has two bytes.
pub fn long(data: &mut Data) -> Result<String, Error> {
    Ok(rich(data)?.text.as_ref().into())
}

pub struct Rich {
    pub text: Arc<str>,
    /// From which byte on which font counts
    pub runs: Vec<(u32, u16)>,
}

/// A text that can have several fonts.
pub fn rich(data: &mut Data) -> Result<Rich, Error> {
    let (count, flags) = (data.u16()?, data.u8()?);
    let runs = if flags & 8 != 0 { data.u16()? } else { 0 };
    let extra = if flags & 4 != 0 { data.u32()? } else { 0 };
    let text = letters(data, count.into(), flags)?;
    let mut found = Vec::new();
    for _ in 0..runs {
        found.push((data.u16()?, data.u16()?));
    }
    data.skip(extra as usize)?;
    let runs = in_bytes(&text, &found);
    Ok(Rich { text: Arc::from(text), runs })
}

/// The file counts in UTF-16 units.
fn in_bytes(text: &str, runs: &[(u16, u16)]) -> Vec<(u32, u16)> {
    let (mut found, mut runs) = (Vec::new(), runs.iter().peekable());
    let mut unit = 0;
    for (at, letter) in text.char_indices() {
        while let Some((_, font)) = runs.next_if(|(from, _)| usize::from(*from) <= unit) {
            if found.last().is_some_and(|(last, _)| *last == at as u32) {
                found.pop();
            }
            found.push((at as u32, *font));
        }
        unit += letter.len_utf16();
    }
    found
}
