//! Bounded decoding of ICMPv6 traceroute replies and quoted echo requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reply {
    pub id: u16,
    pub sequence: u16,
    pub kind: u8,
    pub source: Option<[u8; 16]>,
    pub target: Option<[u8; 16]>,
}
pub fn decode(data: &[u8]) -> Option<Reply> {
    if data.len() < 8 {
        return None;
    }
    if data[0] == 129 && data[1] == 0 {
        return Some(Reply {
            id: u16::from_be_bytes([data[4], data[5]]),
            sequence: u16::from_be_bytes([data[6], data[7]]),
            kind: 0,
            source: None,
            target: None,
        });
    }
    let kind = match (data[0], data[1]) {
        (3, 0) => 1,
        (1, 0..=6) | (2, 0) => 2,
        _ => return None,
    };
    let quoted = data.get(8..56)?;
    // Our probes have no extension headers. Reject unrelated or fragmented quotes.
    if quoted[0] >> 4 != 6
        || quoted[6] != 58
        || quoted[40] != 128
        || quoted[41] != 0
        || u16::from_be_bytes([quoted[4], quoted[5]]) < 8
    {
        return None;
    }
    Some(Reply {
        id: u16::from_be_bytes([quoted[44], quoted[45]]),
        sequence: u16::from_be_bytes([quoted[46], quoted[47]]),
        kind,
        source: Some(quoted[8..24].try_into().ok()?),
        target: Some(quoted[24..40].try_into().ok()?),
    })
}
