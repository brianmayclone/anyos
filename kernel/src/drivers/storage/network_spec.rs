extern crate alloc;
use alloc::string::String;
#[derive(Clone, PartialEq, Eq)]
pub struct Spec {
    pub ip: [u8; 4],
    pub port: u16,
    pub target: String,
    pub unit: u64,
    pub fs: Option<u32>,
    pub part: Option<u8>,
    pub nvme: bool,
}
pub fn parse(uri: &str, nvme: bool) -> Option<Spec> {
    let rest = uri.strip_prefix(if nvme { "nvme+tcp://" } else { "iscsi://" })?;
    let (base, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (authority, target) = base.split_once('/')?;
    if target.is_empty()
        || target.len() > 223
        || !target
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".:-_".contains(&b))
    {
        return None;
    }
    let (host, port) = authority
        .rsplit_once(':')
        .map(|(h, p)| Some((h, p.parse::<u16>().ok()?)))
        .unwrap_or(Some((authority, if nvme { 4420 } else { 3260 })))?;
    if port == 0 {
        return None;
    }
    let mut ip = [0; 4];
    let mut fields = host.split('.');
    for byte in &mut ip {
        let f = fields.next()?;
        if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *byte = f.parse().ok()?;
    }
    if fields.next().is_some() {
        return None;
    }
    let mut s = Spec {
        ip,
        port,
        target: target.into(),
        unit: if nvme { 1 } else { 0 },
        fs: None,
        part: None,
        nvme,
    };
    let mut seen = 0;
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=')?;
        let bit = match k {
            "fs" => 1,
            "part" => 2,
            "nsid" if nvme => 4,
            "lun" if !nvme => 4,
            _ => return None,
        };
        if seen & bit != 0 {
            return None;
        }
        seen |= bit;
        match k {
            "fs" => {
                s.fs = match v {
                    "auto" => None,
                    "exfat" => Some(0),
                    "corefs" => Some(6),
                    _ => return None,
                }
            }
            "part" => s.part = Some(v.parse().ok()?),
            _ => s.unit = v.parse().ok()?,
        }
    }
    if (nvme && (s.unit == 0 || s.unit > u32::MAX as u64)) || (!nvme && s.unit > 255) {
        return None;
    }
    Some(s)
}

/// Reject the complete request before the first chunk can reach a target.
pub fn transfer_fits(capacity:u64,lba:u64,count:u32,bytes:usize)->bool {
 let Some(size)=(count as usize).checked_mul(512)else{return false;};
 capacity>0 && bytes>=size && lba.checked_add(count as u64).is_some_and(|end|end<=capacity)
}
