//! Optional graphics channel. MS-RDPEDYC (DRDYNVC), MS-RDPEGFX
//! (Graphics Pipeline 8.1) and MS-RDPEGFX 2.2.4.4 (AVC420).
//! Only the graphics channel we create may use this parser.
use super::*;

const GFX_ID: u8 = 1;
const SURFACE: u16 = 1;
const VERSION_81: u32 = 0x00080105;
const AVC420_ENABLED: u32 = 0x10;
// The largest client message is a cache offer (MS-RDPEGFX 2.2.2.16).
const MAX_CACHE_ENTRIES: usize = 5461;
const MAX_INBOUND: usize = 10 + 12 * MAX_CACHE_ENTRIES;
const MAX_FRAME: usize = 16 * 1024 * 1024;

#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Stage {
    #[default]
    Off,
    Version,
    Create,
    Advertise,
    Active,
}

#[derive(Default)]
pub(super) struct Channel {
    id: u16,
    stage: Stage,
    message: Vec<u8>,
    expected: usize,
    frame: u32,
}

fn dword(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn header(out: &mut Vec<u8>, cmd: u16, len: usize) {
    words(out, &[cmd, 0]);
    dword(out, len as u32);
}

fn variable(data: &mut Reader<'_>, kind: u8) -> Result<u32> {
    match kind {
        0 => Ok(data.byte()? as u32),
        1 => Ok(data.le16()? as u32),
        2 => data.le32(),
        _ => Err("invalid dynamic field size"),
    }
}

/// Emit one complete virtual channel chunk. Several TPKTs may be queued
/// in tx and written as one TLS record. The outer MCS payload length
/// includes the eight-byte CHANNEL_PDU_HEADER.
fn channel_header(out: &mut Vec<u8>, id: u16, size: usize) {
    let n = 8 + size;
    out.extend_from_slice(&[3, 0]);
    out.extend_from_slice(&((OUT_HEADER + n) as u16).to_be_bytes());
    out.extend_from_slice(&[2, 0xf0, 0x80, 0x68, 0, (SERVER - 1001) as u8]);
    out.extend_from_slice(&id.to_be_bytes());
    out.push(0x70);
    out.extend_from_slice(&(0x8000 | n as u16).to_be_bytes());
    dword(out, size as u32);
    dword(out, 3); // CHANNEL_FLAG_FIRST | CHANNEL_FLAG_LAST
}

fn control(link: &mut impl Link, tx: &mut Vec<u8>, id: u16, data: &[u8]) -> Result<()> {
    tx.clear();
    channel_header(tx, id, data.len());
    tx.extend_from_slice(data);
    write(link, tx)
}

/// Graphics data is already entropy-coded by the encoder. Wrap it in
/// uncompressed RDP8 ZGFX segments, then DRDYNVC chunks. Stream slices
/// directly into a single bounded TLS-sized buffer, even for large IDRs.
struct Writer<'a, L: Link> {
    link: &'a mut L,
    tx: &'a mut Vec<u8>,
    id: u16,
    left: usize,
    chunk: usize,
    first: bool,
}

impl<L: Link> Writer<'_, L> {
    fn put(&mut self, mut bytes: &[u8]) -> Result<()> {
        while !bytes.is_empty() {
            if self.chunk == 0 {
                require(self.left > 0, "invalid graphics length")?;
                let split = self.first && self.left > 1598;
                let prefix = if split { 6 } else { 2 };
                self.chunk = self.left.min(1600 - prefix);
                if self.tx.len() + OUT_HEADER + 8 + prefix + self.chunk > MAX_PACKET {
                    write(self.link, self.tx)?;
                    self.tx.clear();
                }
                channel_header(self.tx, self.id, prefix + self.chunk);
                if split {
                    self.tx.extend_from_slice(&[0x28, GFX_ID]); // DATA_FIRST, 32-bit total
                    dword(self.tx, self.left as u32);
                } else {
                    self.tx.extend_from_slice(&[0x30, GFX_ID]);
                }
                self.first = false;
            }
            let n = self.chunk.min(bytes.len());
            self.tx.extend_from_slice(&bytes[..n]);
            bytes = &bytes[n..];
            self.chunk -= n;
            self.left -= n;
        }
        Ok(())
    }
}

fn graphics(link: &mut impl Link, tx: &mut Vec<u8>, id: u16, parts: &[&[u8]]) -> Result<()> {
    const SEGMENT: usize = 65535;
    let mut remaining: usize = parts.iter().map(|p| p.len()).sum();
    let count = remaining.div_ceil(SEGMENT);
    let overhead = if count == 1 { 2 } else { 7 + 5 * count };
    tx.clear();
    let mut writer = Writer {
        link,
        tx,
        id,
        left: remaining + overhead,
        chunk: 0,
        first: true,
    };
    if count == 1 {
        writer.put(&[0xe0, 4])?;
    } else {
        writer.put(&[0xe1])?;
        writer.put(&(count as u16).to_le_bytes())?;
        writer.put(&(remaining as u32).to_le_bytes())?;
    }
    let mut segment = 0;
    for &part in parts {
        let mut data = part;
        while !data.is_empty() {
            if segment == 0 {
                segment = remaining.min(SEGMENT);
                if count > 1 {
                    writer.put(&((segment + 1) as u32).to_le_bytes())?;
                    writer.put(&[4])?;
                }
            }
            let n = data.len().min(segment);
            writer.put(&data[..n])?;
            data = &data[n..];
            remaining -= n;
            segment -= n;
        }
    }
    require(writer.left == 0, "short graphics update")?;
    write(writer.link, writer.tx)
}

impl Channel {
    pub(super) fn open(link: &mut impl Link, tx: &mut Vec<u8>, id: u16) -> Result<Self> {
        control(link, tx, id, &[0x50, 0, 1, 0])?; // DRDYNVC version 1 (no DVC compression)
        Ok(Self {
            id,
            stage: Stage::Version,
            ..Self::default()
        })
    }

    pub(super) fn owns(&self, id: u16) -> bool {
        self.stage != Stage::Off && id == self.id
    }

    /// Return true when the caller should schedule a full repaint.
    pub(super) fn receive<'a>(
        &'a mut self,
        link: &mut impl Link,
        tx: &mut Vec<u8>,
        mut data: Reader<'a>,
        width: u16,
        height: u16,
    ) -> Result<bool> {
        let len = data.le32()? as usize;
        let flags = data.le32()?;
        require(
            len == data.0.len() && len <= 1600 && flags & !0x10 == 3,
            "invalid DRDYNVC chunk",
        )?;
        let tag = data.byte()?;
        if self.stage == Stage::Version {
            require(tag == 0x50, "expected DRDYNVC capabilities")?;
            data.byte()?;
            require(data.le16()? == 1, "unsupported DRDYNVC version")?;
            data.finish()?;
            control(
                link,
                tx,
                self.id,
                b"\x10\x01Microsoft::Windows::RDS::Graphics\0",
            )?;
            self.stage = Stage::Create;
            return Ok(false);
        }
        let channel = variable(&mut data, tag & 3)?;
        require(channel == GFX_ID as u32, "unknown dynamic channel")?;
        match tag >> 4 {
            1 if self.stage == Stage::Create => {
                let status = data.le32()?;
                data.finish()?;
                self.stage = if status == 0 {
                    Stage::Advertise
                } else {
                    Stage::Off
                };
                return Ok(false);
            }
            4 => {
                data.finish()?;
                let refresh = self.stage == Stage::Active;
                control(link, tx, self.id, &[0x40, GFX_ID])?;
                *self = Self::default();
                return Ok(refresh);
            }
            2 => {
                require(self.expected == 0, "nested dynamic message")?;
                self.expected = variable(&mut data, (tag >> 2) & 3)? as usize;
                require(
                    self.expected > data.0.len() && self.expected <= MAX_INBOUND,
                    "oversize dynamic message",
                )?;
                self.message.clear();
                self.message
                    .try_reserve(self.expected)
                    .map_err(|_| "graphics buffer allocation")?;
            }
            3 => {}
            _ => return Err("unexpected dynamic message"),
        }
        require(!data.0.is_empty(), "empty dynamic message")?;
        if self.expected != 0 {
            require(
                self.message.len() + data.0.len() <= self.expected,
                "bad dynamic fragment",
            )?;
            self.message.extend_from_slice(data.0);
            if self.message.len() < self.expected {
                return Ok(false);
            }
            self.expected = 0;
            data = Reader(&self.message);
        }
        let cmd = data.le16()?;
        let flags = data.le16()?;
        let size = data.le32()? as usize;
        require(
            flags == 0 && size == data.0.len() + 8,
            "invalid graphics header",
        )?;
        match (self.stage, cmd) {
            (Stage::Advertise, 0x12) => {
                let count = data.le16()?;
                let mut avc = false;
                for _ in 0..count {
                    let version = data.le32()?;
                    let n = data.le32()? as usize;
                    let cap = data.take(n)?;
                    if version == VERSION_81 && n == 4 && Reader(cap).le32()? & AVC420_ENABLED != 0
                    {
                        avc = true;
                    }
                }
                data.finish()?;
                if !avc {
                    control(link, tx, self.id, &[0x40, GFX_ID])?;
                    self.stage = Stage::Off;
                    return Ok(false);
                }
                initialize(link, tx, self.id, width, height)?;
                self.stage = Stage::Active;
                Ok(true)
            }
            (Stage::Active, 0x0d) => {
                // FRAMEACKNOWLEDGE
                data.take(12)?;
                data.finish()?;
                Ok(false)
            }
            (Stage::Active, 0x10) => {
                let count = data.le16()? as usize;
                require(
                    count <= MAX_CACHE_ENTRIES && data.0.len() == count * 12,
                    "invalid graphics cache offer",
                )?;
                // CACHEIMPORTREPLY with no retained entries.
                graphics(link, tx, self.id, &[&[0x11, 0, 0, 0, 10, 0, 0, 0, 0, 0]])?;
                Ok(false)
            }
            _ => Err("unexpected graphics command"),
        }
    }
}

fn initialize(
    link: &mut impl Link,
    tx: &mut Vec<u8>,
    id: u16,
    width: u16,
    height: u16,
) -> Result<()> {
    let mut out = Vec::with_capacity(400);
    header(&mut out, 0x13, 20); // CAPS_CONFIRM
    dword(&mut out, VERSION_81);
    dword(&mut out, 4);
    dword(&mut out, AVC420_ENABLED);
    header(&mut out, 0x0e, 340); // RESET_GRAPHICS: one primary monitor
    for v in [
        width as u32,
        height as u32,
        1,
        0,
        0,
        width as u32 - 1,
        height as u32 - 1,
        1,
    ] {
        dword(&mut out, v);
    }
    out.resize(20 + 340, 0);
    header(&mut out, 9, 15); // CREATE_SURFACE
    words(&mut out, &[SURFACE, width, height]);
    out.push(0x20); // XRGB8888
    header(&mut out, 0x0f, 20); // MAP_SURFACE_TO_OUTPUT
    words(&mut out, &[SURFACE, 0, 0, 0, 0, 0]);
    graphics(link, tx, id, &[&out])
}

/// MS-RDPEGFX 2.2.2.11, UTC time of day, or zero when unavailable.
fn timestamp(ms: u32) -> u32 {
    ms % 1000 | ((ms / 1000 % 60) << 10) | ((ms / 60000 % 60) << 16) | ((ms / 3600000 % 24) << 22)
}

impl Session {
    pub fn avc420_ready(&self) -> bool {
        self.gfx.stage == Stage::Active
    }

    /// Send a complete encoded desktop in Annex B representation. First
    /// access unit must contain SPS, PPS and an IDR. utc_ms is UTC time of
    /// day in milliseconds, or zero if there is no wall clock.
    pub fn send_avc420(
        &mut self,
        link: &mut impl Link,
        access_unit: &[u8],
        utc_ms: u32,
    ) -> Result<()> {
        require(self.avc420_ready(), "AVC420 not negotiated")?;
        require(
            access_unit.len() <= MAX_FRAME
                && access_unit.len() > 4
                && (access_unit.starts_with(&[0, 0, 1]) || access_unit.starts_with(&[0, 0, 0, 1])),
            "invalid AVC access unit",
        )?;
        if self.gfx.frame == 0 {
            let mut parameter_sets = 0;
            for nal in access_unit.windows(4) {
                if nal[..3] == [0, 0, 1] {
                    match nal[3] & 31 {
                        7 => parameter_sets |= 1,
                        8 => parameter_sets |= 2,
                        5 if parameter_sets == 3 => {
                            parameter_sets = 7;
                            break;
                        }
                        _ => {}
                    }
                }
            }
            require(parameter_sets == 7, "missing initial AVC keyframe")?;
        }
        let frame = self.gfx.frame.wrapping_add(1).max(1);
        let head = &mut self.scratch;
        head.clear();
        header(head, 0x0b, 16); // START_FRAME
        dword(head, timestamp(utc_ms));
        dword(head, frame);
        header(head, 1, 39 + access_unit.len()); // WIRE_TO_SURFACE_1
        words(head, &[SURFACE, 0x0b]); // CODECID_AVC420
        head.push(0x20);
        words(head, &[0, 0, self.width, self.height]);
        dword(head, 14 + access_unit.len() as u32);
        dword(head, 1); // one visible region, excluding macroblock padding
        words(head, &[0, 0, self.width, self.height]);
        head.extend_from_slice(&[26, 49]); // encoder QP and estimated quality
        let mut end = [0x0c, 0, 0, 0, 12, 0, 0, 0, 0, 0, 0, 0];
        end[8..].copy_from_slice(&frame.to_le_bytes());
        graphics(link, &mut self.tx, self.gfx.id, &[head, access_unit, &end])?;
        self.gfx.frame = frame;
        Ok(())
    }
}
