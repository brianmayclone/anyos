//! Fast and slow-path input (MS-RDPBCGR 2.2.8.1).
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Input {
    Key {
        scancode: u16,
        extended: bool,
        down: bool,
    },
    Unicode {
        unit: u16,
        down: bool,
    },
    /// RDP PTRFLAGS, including signed wheel rotation when present.
    Mouse {
        x: u16,
        y: u16,
        flags: u16,
    },
    Refresh,
}

fn mouse(data: &mut Reader<'_>) -> Result<Input> {
    let flags = data.le16()?;
    Ok(Input::Mouse {
        x: data.le16()?,
        y: data.le16()?,
        flags,
    })
}

fn fast_path(header: u8, mut data: Reader<'_>, emit: &mut impl FnMut(Input)) -> Result<()> {
    let mut count = header >> 2;
    if count == 0 {
        count = data.byte()?;
    }
    require(count > 0, "missing fast-path events")?;
    for _ in 0..count {
        let control = data.byte()?;
        let down = control & 1 == 0;
        match control >> 5 {
            0 => emit(Input::Key {
                scancode: data.byte()? as u16,
                extended: control & 2 != 0,
                down,
            }),
            1 => emit(mouse(&mut data)?),
            2 => {
                data.take(6)?;
            } // extra buttons, not advertised
            3 => {} // toggle-key synchronization
            4 => emit(Input::Unicode {
                unit: data.le16()?,
                down,
            }),
            _ => return Err("unsupported fast-path event"),
        }
    }
    data.finish()
}

fn slow_events(mut data: Reader<'_>, emit: &mut impl FnMut(Input)) -> Result<()> {
    let count = data.le16()?;
    data.take(2)?;
    require(
        count > 0 && data.0.len() == count as usize * 12,
        "invalid input count",
    )?;
    for _ in 0..count {
        data.take(4)?; // event time
        let kind = data.le16()?;
        let mut event = Reader(data.take(6)?);
        match kind {
            0 | 2 | 0x8002 => {} // synchronize, unused or extended buttons
            4 | 5 => {
                let flags = event.le16()?;
                let key = event.le16()?;
                let down = flags & 0x8000 == 0;
                if kind == 4 {
                    require(key < 256, "invalid scancode")?;
                    emit(Input::Key {
                        scancode: key,
                        extended: flags & 0x100 != 0,
                        down,
                    });
                } else {
                    emit(Input::Unicode { unit: key, down });
                }
            }
            0x8001 => emit(mouse(&mut event)?),
            _ => return Err("unsupported input event"),
        }
    }
    Ok(())
}

fn slow_path(mut packet: Reader<'_>, emit: &mut impl FnMut(Input)) -> Result<()> {
    while !packet.0.is_empty() {
        let (kind, pdu) = packet.share()?;
        require(kind == 0x17, "unexpected share PDU")?;
        let (code, mut data) = pdu.data()?;
        match code {
            28 => slow_events(data, emit)?,
            33 => {
                let n = data.byte()? as usize;
                require(n > 0 && data.0.len() == 3 + n * 8, "bad refresh request")?;
                emit(Input::Refresh);
            }
            36 => return Err("client shutdown"),
            _ => {} // Unsupported optional PDUs have no side effects.
        }
    }
    Ok(())
}

impl Session {
    /// Read one complete transport packet. Parse the entire packet before
    /// delivering any events to avoid injecting a partial malformed sequence.
    pub fn read_input(&mut self, link: &mut impl Link, mut emit: impl FnMut(Input)) -> Result<()> {
        if let Some(header) = receive(link, &mut self.rx)? {
            let data = Reader(&self.rx);
            fast_path(header, data, &mut |_| {})?;
            fast_path(header, data, &mut emit)
        } else {
            let (channel, data) = mcs_data(&self.rx)?;
            if self.gfx.owns(channel) {
                if self
                    .gfx
                    .receive(link, &mut self.tx, data, self.width, self.height)?
                {
                    emit(Input::Refresh);
                }
                return Ok(());
            }
            if channel != GLOBAL {
                return require(
                    channel > USER && channel <= USER + self.channels,
                    "invalid MCS channel",
                );
            }
            slow_path(data, &mut |_| {})?;
            slow_path(data, &mut emit)
        }
    }
}
