//! Capability exchange and connection finalization (MS-RDPBCGR 2.2.1, 2.2.7).
use super::*;

fn confirm(mut packet: Reader<'_>) -> Result<(u16, bool)> {
    let (kind, mut pdu) = packet.share()?;
    packet.finish()?;
    require(
        kind == 0x13 && pdu.le32()? == SHARE && pdu.le16()? == SERVER,
        "expected Confirm Active",
    )?;
    let descriptor = pdu.le16()?;
    let length = pdu.le16()?;
    pdu.take(descriptor as usize)?;
    require(length as usize == pdu.0.len(), "bad capability length")?;
    let count = pdu.le16()?;
    pdu.take(2)?;
    let mut depth = None;
    let mut no_header = false;
    let mut compression = false;
    for _ in 0..count {
        let (kind, mut cap) = pdu.block()?;
        if kind == 1 {
            cap.take(10)?;
            no_header = cap.le16()? & 0x0400 != 0;
        } else if kind == 2 {
            require(
                depth.is_none() && cap.0.len() >= 24,
                "bad bitmap capabilities",
            )?;
            let bpp = cap.le16()?;
            require(matches!(bpp, 24 | 32), "unsupported bitmap depth")?;
            depth = Some(bpp);
            cap.take(14)?;
            compression = cap.le16()? == 1;
        }
    }
    pdu.finish()?;
    Ok((
        depth.ok_or("no bitmap capabilities")?,
        no_header && compression,
    ))
}

impl Session {
    fn demand(&mut self, link: &mut impl Link) -> Result<()> {
        let out = &mut self.tx;
        begin(out);
        words(out, &[0, 0x11, SERVER]);
        out.extend_from_slice(&SHARE.to_le_bytes());
        words(out, &[4, 0]);
        out.extend_from_slice(b"RDP\0");
        let caps = out.len();
        words(out, &[8, 0]);
        // General, Bitmap. Support client refresh requests and long credentials.
        words(out, &[1, 24, 1, 3, 0x200, 0, 0, 0x404, 0, 0, 0, 1]);
        words(
            out,
            &[
                2,
                28,
                self.bpp,
                1,
                1,
                1,
                self.width,
                self.height,
                0,
                1,
                1,
                0,
                1,
                0,
            ],
        );
        // Order capability is mandatory. No drawing orders are advertised.
        let order = out.len();
        words(out, &[3, 88]);
        out.resize(order + 24, 0);
        words(out, &[1, 20, 0, 1, 0, 2]);
        out.resize(order + 88, 0);
        words(out, &[8, 10, 1, 20, 20]); // Pointer

        // Scancodes, fast-path input v1/v2 and Unicode keyboard events.
        words(out, &[13, 88, 0x1d]);
        out.resize(out.len() + 82, 0);
        words(out, &[20, 12, 0, 0, 1600, 0]); // Virtual channels, uncompressed
        words(out, &[9, 8, SERVER, 0]); // Share
        words(out, &[14, 8, 1, 0]); // Font
        let len = (out.len() - caps) as u16;
        out[caps - 6..caps - 4].copy_from_slice(&len.to_le_bytes());
        words(out, &[0, 0]); // sessionId
        let len = (out.len() - OUT_HEADER) as u16;
        out[OUT_HEADER..OUT_HEADER + 2].copy_from_slice(&len.to_le_bytes());
        send(link, out)
    }

    pub(super) fn activate(&mut self, link: &mut impl Link) -> Result<()> {
        self.demand(link)?;
        (self.bpp, self.compress) = confirm(global(link, &mut self.rx)?)?;
        send_words(link, &mut self.tx, 31, &[1, USER])?; // Synchronize
        send_words(link, &mut self.tx, 20, &[4, 0, 0, 0])?; // Cooperate

        // Finalization PDUs may be batched. Bound optional cache list PDUs
        // and never accept input before the client has requested control.
        let mut stage = 0;
        for _ in 0..16 {
            let mut packet = global(link, &mut self.rx)?;
            while !packet.0.is_empty() {
                let (kind, pdu) = packet.share()?;
                require(kind == 0x17, "expected Share Data")?;
                let (code, mut data) = pdu.data()?;
                match (stage, code) {
                    (0, 31) if data.0.len() == 4 && data.le16()? == 1 => stage = 1,
                    (1, 20) if data.0.len() == 8 && data.le16()? == 4 => stage = 2,
                    (2, 20) if data.0.len() == 8 && data.le16()? == 1 => {
                        send_words(link, &mut self.tx, 20, &[2, USER, SERVER, 0])?;
                        stage = 3;
                    }
                    (3, 43) => {} // Client persistent bitmap cache list
                    (3, 39) if data.0.len() == 8 => {
                        packet.finish()?;
                        return send_words(link, &mut self.tx, 40, &[0, 0, 3, 4]);
                    }
                    _ => return Err("unexpected activation sequence"),
                }
            }
        }
        Err("too many activation packets")
    }
}
