//! Server-side RDP, MS-RDPBCGR sections 2.2, 3.3 and 4.
//! https://learn.microsoft.com/openspecs/windows_protocols/ms-rdpbcgr/
//! The only security protocol is PROTOCOL_SSL (TLS). No Standard RDP
//! Security, CredSSP or UDP transport. The optional Graphics Pipeline
//! uses only a server-initiated channel and a caller-provided AVC encoder.

extern crate alloc;
use alloc::vec::Vec;

#[path = "protocol/activate.rs"]
mod activate;
#[path = "protocol/bitmap.rs"]
mod bitmap;
#[path = "protocol/connect.rs"]
mod connect;
#[path = "protocol/gfx.rs"]
mod gfx;
#[path = "protocol/input.rs"]
mod input;

pub use input::Input;
type Result<T> = core::result::Result<T, &'static str>;

/// Reads and writes must complete in full within the caller's deadline.
/// Any false return or protocol error is terminal for this connection.
pub trait Link {
    fn read_exact(&mut self, data: &mut [u8]) -> bool;
    fn write_all(&mut self, data: &[u8]) -> bool;
    /// Finish a server TLS handshake. All subsequent I/O must use TLS.
    fn start_tls(&mut self) -> bool;
}

// MS-RDPBCGR fixes the server channel. Keep the assigned client ID
// separate from both this channel and the global I/O channel. Static
// virtual channels use the IDs immediately after USER.
const SERVER: u16 = 1002;
const GLOBAL: u16 = 1003;
const USER: u16 = 1004;
const CLIENT_ID: u8 = (USER - 1001) as u8; // PER integer, lower bound 1001
const SHARE: u32 = 0x10000 + SERVER as u32;
const MAX_PACKET: usize = 0x3fff;
const OUT_HEADER: usize = 15; // TPKT + X.224 + MCS Send Data Indication

pub struct Session {
    width: u16,
    height: u16,
    bpp: u16,
    channels: u16,
    compress: bool,
    gfx: gfx::Channel,
    scratch: Vec<u8>,
    rx: Vec<u8>,
    tx: Vec<u8>,
}

fn require(condition: bool, error: &'static str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(error)
    }
}

/// Checked cursor for untrusted packet contents.
#[derive(Clone, Copy)]
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let bytes = self.0.get(..len).ok_or("short packet")?;
        self.0 = &self.0[len..];
        Ok(bytes)
    }

    fn expect(&mut self, bytes: &[u8]) -> Result<()> {
        require(self.take(bytes.len())? == bytes, "unexpected packet")
    }

    fn finish(self) -> Result<()> {
        require(self.0.is_empty(), "unexpected trailing data")
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn le16(&mut self) -> Result<u16> {
        let a = self.take(2)?;
        Ok(u16::from_le_bytes([a[0], a[1]]))
    }

    fn be16(&mut self) -> Result<u16> {
        let a = self.take(2)?;
        Ok(u16::from_be_bytes([a[0], a[1]]))
    }

    fn le32(&mut self) -> Result<u32> {
        let a = self.take(4)?;
        Ok(u32::from_le_bytes([a[0], a[1], a[2], a[3]]))
    }

    fn per_length(&mut self) -> Result<usize> {
        let hi = self.byte()? as usize;
        if hi < 128 {
            Ok(hi)
        } else {
            Ok(((hi & 127) << 8) | self.byte()? as usize)
        }
    }

    /// GCC blocks and capability sets both include their four-byte header.
    fn block(&mut self) -> Result<(u16, Reader<'a>)> {
        let kind = self.le16()?;
        let size = self.le16()?.checked_sub(4).ok_or("bad block size")?;
        Ok((kind, Reader(self.take(size as usize)?)))
    }

    /// MS-RDPBCGR 2.2.6.1.1.1, Share Control Header.
    fn share(&mut self) -> Result<(u16, Reader<'a>)> {
        let size = self.le16()?.checked_sub(6).ok_or("bad share length")?;
        let kind = self.le16()?;
        require(self.le16()? == USER, "bad share source")?;
        Ok((kind, Reader(self.take(size as usize)?)))
    }

    fn data(mut self) -> Result<(u8, Reader<'a>)> {
        require(self.le32()? == SHARE, "bad share id")?;
        self.take(4)?; // pad, stream, advisory uncompressed length
        let kind = self.byte()?;
        self.expect(&[0, 0, 0])?; // no bulk compression
        Ok((kind, self))
    }
}

fn words(out: &mut Vec<u8>, values: &[u16]) {
    for word in values {
        out.extend_from_slice(&word.to_le_bytes());
    }
}

fn read(link: &mut impl Link, data: &mut [u8]) -> Result<()> {
    require(link.read_exact(data), "transport read failed")
}

fn write(link: &mut impl Link, data: &[u8]) -> Result<()> {
    require(link.write_all(data), "transport write failed")
}

/// Return the fast-path header for TS_FP_INPUT_PDU, or None for TPKT.
/// In either case the framing bytes have been consumed.
fn receive(link: &mut impl Link, buf: &mut Vec<u8>) -> Result<Option<u8>> {
    let mut head = [0; 2];
    read(link, &mut head)?;
    let (fast, size) = match head {
        [3, 0] => {
            read(link, &mut head)?;
            (None, (u16::from_be_bytes(head) as usize).checked_sub(4))
        }
        [flags, len] if flags & 0xc3 == 0 => {
            let size = if len < 128 {
                (len as usize).checked_sub(2)
            } else {
                read(link, &mut head[..1])?;
                (u16::from_be_bytes([len & 127, head[0]]) as usize).checked_sub(3)
            };
            (Some(flags), size)
        }
        _ => return Err("unsupported transport header"),
    };
    let size = size.filter(|n| *n > 0).ok_or("bad packet length")?;
    buf.resize(size, 0);
    read(link, buf)?;
    Ok(fast)
}

fn x224(buf: &[u8]) -> Result<Reader<'_>> {
    let mut packet = Reader(buf);
    packet.expect(&[2, 0xf0, 0x80])?;
    Ok(packet)
}

fn mcs_data(buf: &[u8]) -> Result<(u16, Reader<'_>)> {
    let mut data = x224(buf)?;
    if data.0.first() == Some(&0x21) {
        return Err("client disconnected");
    }
    data.expect(&[0x64, 0, CLIENT_ID])?; // SendDataRequest, initiator USER - 1001
    let channel = data.be16()?;
    require(data.byte()? & 0x3f == 0x30, "segmented MCS data")?;
    let size = data.per_length()?;
    require(size == data.0.len(), "bad MCS data length")?;
    Ok((channel, data))
}

fn global<'a>(link: &mut impl Link, rx: &'a mut Vec<u8>) -> Result<Reader<'a>> {
    require(receive(link, rx)?.is_none(), "expected TPKT")?;
    let (channel, body) = mcs_data(rx)?;
    require(channel == GLOBAL, "unexpected channel")?;
    Ok(body)
}

/// Begin an MCS Send Data Indication. Reserve the framing bytes so even
/// large updates go through TLS in one write without another body copy.
fn begin(out: &mut Vec<u8>) {
    out.clear();
    out.extend_from_slice(&[3, 0, 0, 0, 2, 0xf0, 0x80, 0x68, 0, (SERVER - 1001) as u8]);
    out.extend_from_slice(&GLOBAL.to_be_bytes());
    out.extend_from_slice(&[0x70, 0, 0]);
}

fn send(link: &mut impl Link, out: &mut [u8]) -> Result<()> {
    let len = out.len();
    require(len <= MAX_PACKET, "oversize packet")?;
    out[2..4].copy_from_slice(&(len as u16).to_be_bytes());
    out[13..15].copy_from_slice(&(0x8000 | (len - OUT_HEADER) as u16).to_be_bytes());
    write(link, out)
}

fn begin_data(out: &mut Vec<u8>, kind: u8, size: usize) {
    begin(out);
    words(out, &[(size + 18) as u16, 0x17, SERVER]);
    out.extend_from_slice(&SHARE.to_le_bytes());
    words(out, &[0x0100, (size + 18) as u16]);
    out.extend_from_slice(&[kind, 0, 0, 0]);
}

fn send_words(link: &mut impl Link, tx: &mut Vec<u8>, kind: u8, values: &[u16]) -> Result<()> {
    begin_data(tx, kind, values.len() * 2);
    words(tx, values);
    send(link, tx)
}

#[cfg(test)]
#[path = "protocol/tests.rs"]
mod tests;
