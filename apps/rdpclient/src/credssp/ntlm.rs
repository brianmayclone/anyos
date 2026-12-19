//! MS-NLMP client for CredSSP. Only NTLMv2 with extended session security,
//! server timestamp, MIC, signing, sealing and 128-bit key exchange.
use super::{utf16, Result, BAD};
use alloc::{format, vec, vec::Vec};
use hmac::{Hmac, KeyInit, Mac};
use md4::Md4;
use md5::Md5;
use rc4::{Rc4, StreamCipher};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;
const FLAGS: u32 = 0xe288_8235;
const REQUIRED: u32 = 0x6088_0231;
const VERSION: [u8; 8] = [10, 0, 0x65, 0x4a, 0, 0, 0, 15];
fn mac(key: &[u8], parts: &[&[u8]]) -> Zeroizing<[u8; 16]> {
    let mut m = Hmac::<Md5>::new_from_slice(key).unwrap();
    for p in parts {
        m.update(p)
    }
    Zeroizing::new(m.finalize().into_bytes().into())
}
fn cipher(key: &[u8; 16]) -> Rc4 {
    Rc4::new_from_slice(key).unwrap()
}
pub(super) struct Direction {
    sign: Zeroizing<[u8; 16]>,
    cipher: Rc4,
    seq: u32,
}
impl Direction {
    fn new(secret: &[u8], direction: &str) -> Self {
        let derive = |usage: &str| -> Zeroizing<[u8; 16]> {
            let salt = format!("session key to {direction} {usage} key magic constant\0");
            Zeroizing::new(
                Md5::new()
                    .chain_update(secret)
                    .chain_update(salt.as_bytes())
                    .finalize()
                    .into(),
            )
        };
        Self {
            sign: derive("signing"),
            cipher: cipher(&derive("sealing")),
            seq: 0,
        }
    }
    pub(super) fn seal(&mut self, plain: &[u8]) -> Vec<u8> {
        let seq = self.seq.to_le_bytes();
        let sum = mac(&self.sign[..], &[&seq, plain]);
        let mut out = Vec::with_capacity(16 + plain.len());
        out.extend(1u32.to_le_bytes());
        out.extend(&sum[..8]);
        out.extend(seq);
        out.extend(plain);
        self.cipher.apply_keystream(&mut out[16..]);
        self.cipher.apply_keystream(&mut out[4..12]);
        self.seq += 1;
        out
    }
}
pub(super) fn negotiate() -> Vec<u8> {
    let mut t = b"NTLMSSP\0\x01\0\0\0".to_vec();
    t.extend(FLAGS.to_le_bytes());
    t.resize(32, 0);
    t.extend(VERSION);
    t
}
fn number(p: &[u8], i: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        p.get(i..i + 4).ok_or(BAD)?.try_into().unwrap(),
    ))
}
fn pair(dst: &mut Vec<u8>, kind: u16, value: &[u8]) {
    dst.extend(kind.to_le_bytes());
    dst.extend((value.len() as u16).to_le_bytes());
    dst.extend(value);
}
fn target_info(challenge: &[u8], host: &str, cert: &[u8]) -> Result<([u8; 8], Vec<u8>)> {
    let len = number(challenge, 40)? as u16 as usize;
    let offset = number(challenge, 44)? as usize;
    if !(48..=challenge.len()).contains(&offset) || len > 8192 {
        return Err(BAD);
    }
    let mut info = challenge.get(offset..offset + len).ok_or(BAD)?;
    let mut timestamp = None;
    let mut flags = 2u32;
    let mut av = Vec::new();
    loop {
        let header = number(info, 0)?;
        let n = (header >> 16) as usize;
        let kind = header as u16;
        let val = info.get(4..4 + n).ok_or(BAD)?;
        info = &info[4 + n..];
        match kind {
            0 if n == 0 && info.is_empty() => break,
            0 => return Err(BAD),
            6 if n == 4 => flags |= number(val, 0)?,
            6 => return Err(BAD),
            7 => {
                if timestamp.is_some() {
                    return Err(BAD);
                }
                timestamp = Some(val.try_into().map_err(|_| BAD)?);
                pair(&mut av, 7, val)
            }
            9 | 10 => (),
            _ => pair(&mut av, kind, val),
        }
    }
    pair(&mut av, 6, &flags.to_le_bytes());
    // SEC_CHANNEL_BINDINGS in GSS channel-binding form.
    let mut binding = vec![0; 16];
    binding.extend(53u32.to_le_bytes());
    binding.extend(b"tls-server-end-point:");
    binding.extend(Sha256::digest(cert));
    pair(&mut av, 10, &Md5::digest(binding));
    pair(&mut av, 9, &utf16(&format!("TERMSRV/{host}")));
    pair(&mut av, 0, &[]);
    Ok((timestamp.ok_or(BAD)?, av))
}
pub(super) fn authenticate(
    challenge: &[u8],
    domain: &str,
    user: &str,
    password: &str,
    host: &str,
    cert: &[u8],
    random: &[u8; 56],
) -> Result<(Zeroizing<Vec<u8>>, Direction, Direction)> {
    if !challenge.starts_with(b"NTLMSSP\0\x02\0\0\0") {
        return Err("NLA-Authentifizierungsverfahren nicht unterstützt.");
    }
    let flags = number(challenge, 20)? & FLAGS;
    if flags & REQUIRED != REQUIRED {
        return Err(BAD);
    }
    let (time, av) = target_info(challenge, host, cert)?;
    let mut blob = vec![1, 1, 0, 0, 0, 0, 0, 0];
    blob.extend(time);
    blob.extend(&random[32..40]);
    blob.extend([0; 4]);
    blob.extend(av);
    blob.extend([0; 4]);
    let password = Zeroizing::new(utf16(password));
    let hash: Zeroizing<[u8; 16]> = Zeroizing::new(Md4::digest(&*password).into());
    let domain = utf16(domain);
    let response_key = mac(&hash[..], &[&utf16(&user.to_uppercase()), &domain]);
    let proof = mac(&response_key[..], &[&challenge[24..32], &blob]);
    let base = mac(&response_key[..], &[&proof[..]]);
    let secret = &random[40..];
    let mut encrypted = secret.to_vec();
    cipher(&base).apply_keystream(&mut encrypted);
    let response = Zeroizing::new([&proof[..], &blob].concat());
    let mut msg = Zeroizing::new(Vec::with_capacity(
        128 + response.len() + domain.len() + user.len() * 2,
    ));
    msg.extend(b"NTLMSSP\0\x03\0\0\0");
    msg.resize(60, 0);
    msg.extend(flags.to_le_bytes());
    msg.extend(VERSION);
    msg.resize(88, 0);
    let name = utf16(user);
    for (i, p) in [&[0; 24][..], &response, &domain, &name, &[][..], &encrypted]
        .iter()
        .enumerate()
    {
        let pos = 12 + i * 8;
        let n = (p.len() as u16).to_le_bytes();
        let off = (msg.len() as u32).to_le_bytes();
        msg[pos..pos + 2].copy_from_slice(&n);
        msg[pos + 2..pos + 4].copy_from_slice(&n);
        msg[pos + 4..pos + 8].copy_from_slice(&off);
        msg.extend_from_slice(p);
    }
    let mic = mac(secret, &[&negotiate(), challenge, &msg]);
    msg[72..88].copy_from_slice(&mic[..]);
    Ok((
        msg,
        Direction::new(secret, "client-to-server"),
        Direction::new(secret, "server-to-client"),
    ))
}
