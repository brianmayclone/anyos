//! X.224, MCS/GCC and authenticated connection sequence (MS-RDPBCGR 2.2.1).
use super::*;
use core::sync::atomic::{compiler_fence, Ordering};

const PROTOCOL_SSL: u32 = 1;
const T124_OID: &[u8] = &[0, 5, 0, 0x14, 0x7c, 0, 1];

/// Buffers containing TS_INFO_PACKET or decoded credentials. Do not grow
/// these buffers after populating them with confidential bytes.
struct Sensitive(Vec<u8>);

impl Drop for Sensitive {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            // SAFETY: each byte is exclusively borrowed from this live buffer.
            unsafe { core::ptr::write_volatile(byte, 0) }
        }
        compiler_fence(Ordering::SeqCst);
    }
}

fn negotiate(link: &mut impl Link, rx: &mut Vec<u8>, avc: bool) -> Result<u32> {
    require(
        receive(link, rx)?.is_none() && rx.len() >= 7,
        "expected X.224 request",
    )?;
    let mut request = Reader(rx);
    require(request.byte()? as usize + 1 == rx.len(), "bad X.224 length")?;
    request.expect(&[0xe0, 0, 0])?;
    let reference = request.take(2)?;
    request.expect(&[0])?;
    // The optional cookie/routing token is opaque and carries no authority.
    if request.0.first().is_some_and(|&b| b != 1) {
        let n = request
            .0
            .windows(2)
            .position(|s| s == b"\r\n")
            .ok_or("bad routing token")?;
        request.take(n + 2)?;
    }
    let protocols = if request.0.is_empty() {
        0
    } else {
        request.expect(&[1])?;
        let flags = request.byte()?;
        require(flags & !8 == 0, "unsupported authentication mode")?;
        request.expect(&[8, 0])?;
        let protocols = request.le32()?;
        if flags & 8 != 0 {
            request.expect(&[6, 0, 36, 0])?;
            request.take(32)?;
        }
        request.finish()?;
        protocols
    };
    // 0x02 = RDP_NEG_RSP(PROTOCOL_SSL), 0x03 = RDP_NEG_FAILURE(SSL_REQUIRED_BY_SERVER).
    let ssl = protocols & PROTOCOL_SSL != 0;
    let kind = if ssl { 2 } else { 3 };
    write(
        link,
        &[
            3,
            0,
            0,
            19,
            14,
            0xd0,
            reference[0],
            reference[1],
            0,
            0,
            0,
            kind,
            if ssl && avc { 2 } else { 0 }, // DYNVC_GFX_PROTOCOL_SUPPORTED
            8,
            0,
            1,
            0,
            0,
            0,
        ],
    )?;
    require(ssl, "TLS required")?;
    require(link.start_tls(), "TLS handshake failed")?;
    Ok(protocols)
}

fn receive_mcs<'a>(link: &mut impl Link, rx: &'a mut Vec<u8>) -> Result<Reader<'a>> {
    require(receive(link, rx)?.is_none(), "expected MCS TPKT")?;
    x224(rx)
}

fn send_mcs(link: &mut impl Link, tx: &mut Vec<u8>, body: &[u8]) -> Result<()> {
    tx.clear();
    tx.extend_from_slice(&[3, 0]);
    tx.extend_from_slice(&((body.len() + 7) as u16).to_be_bytes());
    tx.extend_from_slice(&[2, 0xf0, 0x80]);
    tx.extend_from_slice(body);
    write(link, tx)
}

fn ber<'a>(r: &mut Reader<'a>, tag: &[u8]) -> Result<Reader<'a>> {
    r.expect(tag)?;
    let len = match r.byte()? {
        n @ 0..=127 => n as usize,
        0x81 => r.byte()? as usize,
        0x82 => r.be16()? as usize,
        _ => return Err("unsupported BER length"),
    };
    Ok(Reader(r.take(len)?))
}

fn connect_initial(mut pdu: Reader<'_>) -> Result<(u16, u16, Option<u16>)> {
    let mut initial = ber(&mut pdu, &[0x7f, 0x65])?;
    pdu.finish()?;
    // Calling/called selectors, upwardFlag, three domain parameter sets.
    for tag in [4, 4, 1, 0x30, 0x30, 0x30] {
        ber(&mut initial, &[tag])?;
    }
    let mut gcc = ber(&mut initial, &[4])?;
    initial.finish()?;
    gcc.expect(T124_OID)?;
    gcc.per_length()?; // advisory connectPDU length
    gcc.expect(&[0, 8, 0, 0x10, 0, 1, 0xc0, 0])?;
    gcc.expect(b"Duca")?;
    let len = gcc.per_length()?;
    require(len == gcc.0.len(), "bad GCC length")?;
    let mut drdynvc = None;
    let mut supports_gfx = false;
    let (mut depth, mut channels, mut security) = (None, None, false);
    while !gcc.0.is_empty() {
        let (tag, mut block) = gcc.block()?;
        match tag {
            0xc001 => {
                // TS_UD_CS_CORE
                require(depth.is_none(), "duplicate client core")?;
                block.take(136)?;
                let high = block.le16()?;
                let supported = block.le16()?;
                let flags = block.le16()?;
                supports_gfx = flags & 0x0100 != 0;
                depth = Some(if flags & 2 != 0 && supported & 8 != 0 {
                    32
                } else if high == 24 || supported & 1 != 0 {
                    24
                } else {
                    return Err("client requires unsupported color depth");
                });
                if block.0.len() >= 70 {
                    block.take(66)?;
                    require(block.le32()? == PROTOCOL_SSL, "security protocol mismatch")?;
                }
            }
            0xc002 => {
                require(!security && block.0.len() == 8, "bad client security data")?;
                security = true;
            }
            0xc003 => {
                let count = block.le32()?;
                require(
                    channels.is_none() && count <= 31 && block.0.len() == count as usize * 12,
                    "bad static channel list",
                )?;
                for (i, channel) in block.0.chunks_exact(12).enumerate() {
                    if &channel[..8] == b"drdynvc\0" {
                        require(drdynvc.is_none(), "duplicate DRDYNVC")?;
                        drdynvc = Some(USER + 1 + i as u16);
                    }
                }
                channels = Some(count as u16);
            }
            _ => {} // Optional client extensions have no server-side effect.
        }
    }
    require(security, "missing client security data")?;
    Ok((
        depth.ok_or("missing client core")?,
        channels.unwrap_or(0),
        if supports_gfx { drdynvc } else { None },
    ))
}

fn ber_length(out: &mut Vec<u8>, length: usize) {
    if length < 128 {
        out.push(length as u8);
    } else {
        out.push(0x82);
        out.extend_from_slice(&(length as u16).to_be_bytes());
    }
}

fn connect_response(
    link: &mut impl Link,
    tx: &mut Vec<u8>,
    protocols: u32,
    count: u16,
) -> Result<()> {
    // MCS Connect Response containing the T.124 Conference Create Response.
    let mut gcc = Vec::with_capacity(128);
    gcc.extend_from_slice(T124_OID);
    gcc.extend_from_slice(&[0x2a, 0x14, 0x76, 0x0a, 1, 1, 0, 1, 0xc0, 0]);
    gcc.extend_from_slice(b"McDn");
    let net_len = 8 + (count + count % 2) * 2;
    gcc.push((16 + net_len + 12) as u8);
    words(&mut gcc, &[0x0c01, 16, 4, 8]); // SC_CORE, RDP 5+
    gcc.extend_from_slice(&protocols.to_le_bytes());
    words(&mut gcc, &[0, 0, 0x0c03, net_len, GLOBAL, count]);
    for i in 1..=count {
        words(&mut gcc, &[USER + i]);
    }
    if count % 2 != 0 {
        words(&mut gcc, &[0]);
    }
    // Enhanced RDP Security. Encryption is provided exclusively by TLS.
    words(&mut gcc, &[0x0c02, 12, 0, 0, 0, 0]);

    let mut response = Vec::with_capacity(176);
    response.extend_from_slice(&[0x7f, 0x66]);
    // result, connect ID, domain parameters (34 channels, two users).
    let params = [
        10, 1, 0, 2, 1, 0, 0x30, 26, 2, 1, 34, 2, 1, 2, 2, 1, 0, 2, 1, 1, 2, 1, 0, 2, 1, 1, 2, 3,
        0, 0xff, 0xf8, 2, 1, 2, 4,
    ];
    // gcc.len() <= 122, so its BER OCTET STRING length occupies one byte.
    ber_length(&mut response, params.len() + 1 + gcc.len());
    response.extend_from_slice(&params);
    ber_length(&mut response, gcc.len());
    response.extend_from_slice(&gcc);
    send_mcs(link, tx, &response)
}

fn join(link: &mut impl Link, rx: &mut Vec<u8>, tx: &mut Vec<u8>, channels: u16) -> Result<()> {
    let mut erect = receive_mcs(link, rx)?;
    erect.expect(&[4])?;
    for _ in 0..2 {
        let n = erect.per_length()?;
        require((1..=4).contains(&n), "bad domain parameter")?;
        erect.take(n)?;
    }
    erect.finish()?;
    require(receive_mcs(link, rx)?.0 == [0x28], "expected Attach User")?;
    send_mcs(link, tx, &[0x2e, 0, 0, CLIENT_ID])?;
    let mut joined = 0u64;
    for _ in 0..channels + 2 {
        let mut req = receive_mcs(link, rx)?;
        req.expect(&[0x38, 0, CLIENT_ID])?;
        let id = req.be16()?;
        req.finish()?;
        require((GLOBAL..=USER + channels).contains(&id), "unknown channel")?;
        let bit = 1u64 << (id - GLOBAL);
        require(joined & bit == 0, "duplicate channel")?;
        joined |= bit;
        let [hi, lo] = id.to_be_bytes();
        send_mcs(link, tx, &[0x3e, 0, 0, CLIENT_ID, hi, lo, hi, lo])?;
    }
    Ok(())
}

fn credential(bytes: &[u8]) -> Result<Sensitive> {
    require(
        !bytes.is_empty() && bytes.len() <= 1024 && bytes.len() % 2 == 0,
        "bad credential length",
    )?;
    let mut utf8 = Sensitive(Vec::with_capacity(bytes.len() * 2));
    let units = bytes
        .chunks_exact(2)
        .map(|p| u16::from_le_bytes([p[0], p[1]]));
    for unit in char::decode_utf16(units) {
        let ch = unit.map_err(|_| "invalid credential encoding")?;
        require(ch != '\0', "embedded null")?;
        // Write directly to the allocation wiped by Drop. Three bytes per
        // UTF-16 code unit is the maximum, so this never reallocates.
        let at = utf8.0.len();
        utf8.0.resize(at + ch.len_utf8(), 0);
        ch.encode_utf8(&mut utf8.0[at..]);
    }
    Ok(utf8)
}

fn client_info(mut info: Reader<'_>, authenticate: impl FnOnce(&str, &str) -> bool) -> Result<()> {
    info.expect(&[0x40, 0, 0, 0])?; // SEC_INFO_PKT, no legacy encryption
    info.take(4)?; // code page
    let flags = info.le32()?;
    require(
        flags & 0x18 == 0x18 && flags & 0x0004_0000 == 0,
        "Unicode autologon required",
    )?;
    let mut lengths = [0; 5];
    for n in &mut lengths {
        *n = info.le16()? as usize;
        require(*n % 2 == 0, "invalid field length")?;
    }
    let mut fields: [&[u8]; 5] = [&[]; 5];
    for (field, n) in fields.iter_mut().zip(lengths) {
        *field = info.take(n)?;
        info.expect(&[0, 0])?;
    }
    // Only local anyOS accounts are supported. Domain and optional shell,
    // directory, and extended info fields are never used as instructions.
    let user = credential(fields[1])?;
    let password = credential(fields[2])?;
    let ok = authenticate(
        core::str::from_utf8(&user.0).map_err(|_| "invalid user")?,
        core::str::from_utf8(&password.0).map_err(|_| "invalid password")?,
    );
    require(ok, "access denied")
}

impl Session {
    /// Complete TLS negotiation, authenticate exactly once and activate
    /// the desktop. No frame or user input is exposed before this returns.
    pub fn accept(
        link: &mut impl Link,
        width: u16,
        height: u16,
        authenticate: impl FnOnce(&str, &str) -> bool,
    ) -> Result<Self> {
        Self::open(link, width, height, authenticate, false)
    }

    /// Use only when the caller has initialized and verified an AVC420
    /// encoder. The client must still explicitly advertise the codec.
    pub fn accept_with_avc420(
        link: &mut impl Link,
        width: u16,
        height: u16,
        authenticate: impl FnOnce(&str, &str) -> bool,
    ) -> Result<Self> {
        Self::open(link, width, height, authenticate, true)
    }

    fn open(
        link: &mut impl Link,
        width: u16,
        height: u16,
        authenticate: impl FnOnce(&str, &str) -> bool,
        avc: bool,
    ) -> Result<Self> {
        require(
            (1..=8192).contains(&width) && (1..=8192).contains(&height),
            "unsupported desktop size",
        )?;
        let mut rx = Vec::with_capacity(2048);
        let mut tx = Vec::with_capacity(MAX_PACKET);
        let protocols = negotiate(link, &mut rx, avc)?;
        let (bpp, channels, drdynvc) = connect_initial(receive_mcs(link, &mut rx)?)?;
        connect_response(link, &mut tx, protocols, channels)?;
        join(link, &mut rx, &mut tx, channels)?;
        {
            // Use a separate, wiped allocation even on partial read errors.
            let mut secret = Sensitive(Vec::new());
            client_info(global(link, &mut secret.0)?, authenticate)?;
        }
        // MS-RDPELE: STATUS_VALID_CLIENT, ST_NO_TRANSITION, empty error blob.
        begin(&mut tx);
        words(&mut tx, &[0x80, 0, 0x03ff, 16, 7, 0, 2, 0, 4, 0]);
        send(link, &mut tx)?;
        let mut session = Self {
            width,
            height,
            bpp,
            channels,
            compress: false,
            gfx: gfx::Channel::default(),
            scratch: Vec::with_capacity(MAX_PACKET),
            rx,
            tx,
        };
        session.activate(link)?;
        if avc && session.bpp == 32 {
            if let Some(id) = drdynvc {
                session.gfx = gfx::Channel::open(link, &mut session.tx, id)?;
            }
        }
        Ok(session)
    }
}
