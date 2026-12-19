//! Single-realm Kerberos V5 for CredSSP. No ticket cache or NTLM fallback.
use super::*;
use alloc::{format, string::String};
mod profile;
pub(crate) mod srv;
use profile::*;
const INVALID: &str = "Ungültige Kerberos-Antwort";
const AES: &str = "Kerberos benötigt AES256-CTS-HMAC-SHA1-96";
const NAME: &str = "Vollständigen DNS-Namen und Benutzer@Domäne eingeben.";
pub(crate) trait Realm {
    fn exchange(&mut self, domain: &str, msg: &[u8]) -> Result<Vec<u8>>;
    fn random(&mut self, out: &mut [u8]) -> Result<()>;
    fn utc(&self) -> Result<String>;
}
fn seq(v: &[Vec<u8>]) -> Vec<u8> {
    der(48, &v.concat())
}
fn field(i: u8, p: &[u8]) -> Vec<u8> {
    der(160 + i, p)
}
fn int(n: u32) -> Vec<u8> {
    let b = n.to_be_bytes();
    let i = (n.leading_zeros() / 8).min(3) as usize;
    let mut p = vec![];
    if b[i] >= 128 {
        p.push(0)
    }
    p.extend(&b[i..]);
    der(2, &p)
}
fn num(i: u8, n: u32) -> Vec<u8> {
    field(i, &int(n))
}
fn string(s: &str) -> Vec<u8> {
    der(27, s.as_bytes())
}
fn principal(kind: u32, names: &[&str]) -> Vec<u8> {
    seq(&[
        num(0, kind),
        field(
            1,
            &seq(&names.iter().map(|s| string(s)).collect::<Vec<_>>()),
        ),
    ])
}
fn get(mut p: &[u8], i: u8) -> Result<&[u8]> {
    for t in 160..160 + i {
        if p.first() == Some(&t) {
            tlv(&mut p, t)?;
        }
    }
    tlv(&mut p, 160 + i)
}
fn number(p: &[u8], i: u8) -> Result<u32> {
    let s = only(get(p, i)?, 2)?;
    if s.is_empty() || s[0] >= 128 || s.len() > 5 || (s.len() == 5 && s[0] != 0) {
        return Err(INVALID);
    }
    Ok(s.iter().fold(0, |n, &b| n << 8 | b as u32))
}
fn app(p: &[u8], id: u8) -> Result<&[u8]> {
    only(only(p, 96 + id)?, 48)
}
fn encrypted(cipher: &[u8]) -> Vec<u8> {
    seq(&[num(0, 18), explicit(2, cipher)])
}
fn decrypt(key: &Key, usage: u8, p: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let e = only(p, 48)?;
    if number(e, 0)? != 18 {
        return Err(AES);
    }
    open(key, usage, only(get(e, 2)?, 4)?)
}
fn read_key(p: &[u8]) -> Result<Key> {
    let s = only(p, 48)?;
    if number(s, 0)? != 18 {
        return Err(AES);
    }
    Ok(Key::new(
        only(get(s, 1)?, 4)?.try_into().map_err(|_| INVALID)?,
    ))
}
fn pa(kind: u32, v: &[u8]) -> Vec<u8> {
    seq(&[num(1, kind), explicit(2, v)])
}
fn error(p: &[u8]) -> &'static str {
    match number(p, 6) {
        Ok(6 | 24) => DENIED,
        Ok(7) => "Kerberos kennt den TERMSRV-Dienst nicht.",
        Ok(14) => AES,
        Ok(37) => "Kerberos erfordert eine synchronisierte Uhr.",
        _ => "Kerberos-Anfrage abgelehnt.",
    }
}
fn hints<'a>(p: &'a [u8], default: &'a [u8]) -> Result<(&'a [u8], u32)> {
    let err = app(p, 30)?;
    if number(err, 6)? != 25 {
        return Err(error(err));
    }
    let mut data = only(only(get(err, 12)?, 4)?, 48)?;
    while !data.is_empty() {
        let item = tlv(&mut data, 48)?;
        if number(item, 1)? != 19 {
            continue;
        }
        let mut list = only(only(get(item, 2)?, 4)?, 48)?;
        while !list.is_empty() {
            let info = tlv(&mut list, 48)?;
            if number(info, 0)? != 18 {
                continue;
            }
            let salt = match get(info, 1) {
                Ok(v) => only(v, 27)?,
                _ => default,
            };
            let rounds = match get(info, 2) {
                Ok(v) => u32::from_be_bytes(only(v, 4)?.try_into().map_err(|_| INVALID)?),
                _ => 4096,
            };
            return Ok((salt, rounds));
        }
    }
    Err(AES)
}
struct Ticket {
    referral: Option<String>,
    raw: Vec<u8>,
    key: Key,
}
struct Login<'a> {
    realm: &'a str,
    user: Vec<u8>,
    time: Vec<u8>,
    usec: u32,
}
fn random_u31(r: &mut impl Realm) -> Result<u32> {
    let mut b = [0; 4];
    r.random(&mut b)?;
    Ok(u32::from_be_bytes(b) & 0x7fff_ffff)
}
fn referral_realm(names: &[u8]) -> Result<String> {
    let mut parts = only(names, 48)?;
    if tlv(&mut parts, 27)? != b"krbtgt" {
        return Err(BIND);
    }
    let next = core::str::from_utf8(only(parts, 27)?).map_err(|_| BIND)?;
    if !dns(next) {
        return Err(BIND);
    }
    Ok(String::from(next))
}

fn follow(visited: &mut Vec<String>, next: String) -> Result<()> {
    if visited.len() >= 8 || visited.iter().any(|r| r.eq_ignore_ascii_case(&next)) {
        return Err("Kerberos-Verweiskette zu lang oder zyklisch.");
    }
    visited.push(next);
    Ok(())
}

impl Login<'_> {
    fn body(&self, realm: &str, service: &[u8], nonce: u32, initial: bool) -> Vec<u8> {
        // RFC 6806 canonicalize, only for service ticket referrals.
        let flags = if initial { [0; 5] } else { [0, 0, 1, 0, 0] };
        let mut v = vec![field(0, &der(3, &flags))];
        if initial {
            v.push(field(1, &self.user))
        }
        v.extend([
            field(2, &string(realm)),
            field(3, service),
            // All-zero Kerberos lifetime requests the KDC policy limit (RFC 4120 §3.1.3).
            field(5, &der(24, b"19700101000000Z")),
            num(7, nonce),
            field(8, &seq(&[int(18)])),
        ]);
        seq(&v)
    }
    fn request(
        &self,
        r: &mut impl Realm,
        realm: &str,
        kind: u8,
        pre: Option<Vec<u8>>,
        body: &[u8],
    ) -> Result<Vec<u8>> {
        let mut v = vec![num(1, 5), num(2, kind as u32)];
        if let Some(p) = pre {
            v.push(field(3, &seq(&[p])))
        }
        v.push(field(4, body));
        r.exchange(realm, &der(96 + kind, &seq(&v)))
    }
    fn accept(
        &self,
        realm: &str,
        msg: &[u8],
        key: &Key,
        service: &[u8],
        nonce: u32,
        initial: bool,
    ) -> Result<Ticket> {
        if msg.first() == Some(&126) {
            return Err(error(app(msg, 30)?));
        }
        let id = if initial { 11 } else { 13 };
        let reply = app(msg, id)?;
        if number(reply, 0)? != 5
            || number(reply, 1)? != id as u32
            || get(reply, 3)? != string(self.realm)
            || get(reply, 4)? != self.user
        {
            return Err(INVALID);
        }
        let raw = get(reply, 5)?;
        // Leave headroom for the authenticator, SPNEGO and CredSSP envelopes.
        if raw.len() > 60 * 1024 {
            return Err("Kerberos-Ticket zu groß für CredSSP.");
        }
        let ticket = app(raw, 1)?;
        let plain = decrypt(key, if initial { 3 } else { 8 }, get(reply, 6)?)?;
        let body = if initial {
            app(&plain, 25).or_else(|_| app(&plain, 26))?
        } else {
            app(&plain, 26)?
        };
        // Name types are hints, compare the actual name components.
        let names = get(only(service, 48)?, 1)?;
        let actual = get(only(get(body, 10)?, 48)?, 1)?;
        if number(body, 2)? != nonce
            || get(body, 9)? != string(realm)
            || get(ticket, 1)? != string(realm)
            || get(only(get(ticket, 2)?, 48)?, 1)? != actual
        {
            return Err(BIND);
        }
        let referral = if actual == names {
            None
        } else if initial {
            return Err(BIND);
        } else {
            // Only a krbtgt named inside the authenticated reply can redirect
            // this request. Never send AS preauthentication to another realm.
            Some(referral_realm(actual)?)
        };
        Ok(Ticket {
            referral,
            raw: raw.to_vec(),
            key: read_key(get(body, 0)?)?,
        })
    }
    fn ap(
        &self,
        r: &mut impl Realm,
        t: &Ticket,
        check: &[u8],
        sequence: Option<u32>,
    ) -> Result<Vec<u8>> {
        let mut fields = vec![
            num(0, 5),
            field(1, &string(self.realm)),
            field(2, &self.user),
            field(3, check),
            num(4, self.usec),
            field(5, &self.time),
        ];
        let mut flags = [0; 5];
        if let Some(n) = sequence {
            fields.push(num(7, n));
            flags[1] = 0x20;
        }
        let auth = seal(
            &t.key,
            if sequence.is_some() { 11 } else { 7 },
            &der(98, &seq(&fields)),
            r,
        )?;
        Ok(der(
            110,
            &seq(&[
                num(0, 5),
                num(1, 14),
                field(2, &der(3, &flags)),
                field(3, &t.raw),
                field(4, &encrypted(&auth)),
            ]),
        ))
    }
    fn ticket(&self, r: &mut impl Realm, host: &str, user: &str, password: &str) -> Result<Ticket> {
        let tgt = principal(2, &["krbtgt", self.realm]);
        let nonce = random_u31(r)?;
        let body = self.body(self.realm, &tgt, nonce, true);
        let pre = self.request(r, self.realm, 10, None, &body)?;
        let default = format!("{}{user}", self.realm);
        let (salt, rounds) = hints(&pre, default.as_bytes())?;
        let key = password_key(password, salt, rounds)?;
        let stamp = seq(&[field(0, &self.time), num(1, self.usec)]);
        let enc = encrypted(&seal(&key, 1, &stamp, r)?);
        let msg = self.request(r, self.realm, 10, Some(pa(2, &enc)), &body)?;
        let mut t = self.accept(self.realm, &msg, &key, &tgt, nonce, true)?;
        drop(key);
        let service = principal(3, &["TERMSRV", host]);
        let mut visited = vec![String::from(self.realm)];
        loop {
            let realm = visited.last().ok_or(INVALID)?;
            let nonce = random_u31(r)?;
            let body = self.body(realm, &service, nonce, false);
            let check = seq(&[num(0, 16), explicit(1, &checksum(&t.key, 6, &body))]);
            let ap = self.ap(r, &t, &check, None)?;
            let msg = self.request(r, realm, 12, Some(pa(1, &ap)), &body)?;
            t = self.accept(realm, &msg, &t.key, &service, nonce, false)?;
            let Some(next) = t.referral.take() else {
                return Ok(t);
            };
            follow(&mut visited, next)?;
        }
    }
}
#[cfg(test)]
mod tests;

// RFC 4178: offer only the Kerberos GSS mechanism.
const OID: &[u8] = &[6, 9, 42, 134, 72, 134, 247, 18, 1, 2, 2];
fn init_token(ap: &[u8]) -> Vec<u8> {
    let gss = der(96, &[OID, &[1, 0], ap].concat());
    let init = seq(&[field(0, &der(48, OID)), explicit(2, &gss)]);
    der(
        96,
        &[&[6, 6, 43, 6, 1, 5, 5, 2][..], &field(0, &init)].concat(),
    )
}
struct Context {
    key: Key,
    send: u64,
    recv: u64,
    subkey: bool,
}
impl Context {
    fn accept(token: &[u8], login: &Login, t: &Ticket, send: u32) -> Result<Self> {
        let response = only(only(token, 161)?, 48)?;
        if get(response, 0)? != [10, 1, 0] || get(response, 1)? != OID {
            return Err(BIND);
        }
        let p = only(get(response, 2)?, 4)?;
        let ap = only(p, 96)?
            .strip_prefix(OID)
            .and_then(|s| s.strip_prefix(&[2, 0]))
            .ok_or(BIND)?;
        let reply = app(ap, 15)?;
        if number(reply, 0)? != 5 || number(reply, 1)? != 15 {
            return Err(INVALID);
        }
        let plain = decrypt(&t.key, 12, get(reply, 2)?)?;
        let data = app(&plain, 27)?;
        if get(data, 0)? != login.time || number(data, 1)? != login.usec {
            return Err(BIND);
        }
        let sub = get(data, 2).ok();
        let key = match sub {
            Some(v) => read_key(v)?,
            None => t.key.clone(),
        };
        Ok(Self {
            key,
            send: send.into(),
            recv: number(data, 3)?.into(),
            subkey: sub.is_some(),
        })
    }
    // RFC 4121 §4.2.4. The encrypted copy of the header has zero RRC.
    fn wrap(&mut self, r: &mut impl Realm, p: &[u8]) -> Result<Vec<u8>> {
        let mut h = vec![5, 4, if self.subkey { 6 } else { 2 }, 255, 0, 0, 0, 0];
        h.extend(self.send.to_be_bytes());
        let mut plain = Zeroizing::new(Vec::with_capacity(p.len() + h.len()));
        plain.extend_from_slice(p);
        plain.extend(&h);
        let mut enc = seal(&self.key, 24, &plain, r)?;
        enc.rotate_right(28);
        h[7] = 28;
        h.extend(enc);
        self.send += 1;
        Ok(h)
    }
    fn verify(&self, p: &[u8], expected: &[u8]) -> Result<()> {
        let (h, body) = p.split_at_checked(16).ok_or(BIND)?;
        if h[..4] != [5, 4, if self.subkey { 7 } else { 3 }, 255]
            || h[8..] != self.recv.to_be_bytes()
            || body.len() < 44
        {
            return Err(BIND);
        }
        let mut enc = body.to_vec();
        let rrc = u16::from_be_bytes([h[6], h[7]]) as usize;
        enc.rotate_left(rrc % body.len());
        let plain = open(&self.key, 22, &enc)?;
        let ec = u16::from_be_bytes([h[4], h[5]]) as usize;
        let mut header = h.to_vec();
        header[6..8].fill(0);
        if plain.len() != expected.len() + ec + 16
            || plain[plain.len() - 16..] != header
            || !bool::from(plain[..expected.len()].ct_eq(expected))
        {
            return Err(BIND);
        }
        Ok(())
    }
}
fn dns(s: &str) -> bool {
    s.len() <= 253
        && s.contains('.')
        && s.parse::<core::net::Ipv4Addr>().is_err()
        && s.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}
pub(crate) fn authenticate(
    io: &mut impl Link,
    r: &mut impl Realm,
    cert: &[u8],
    host: &str,
    account: &str,
    password: &str,
) -> Result<()> {
    let (user, domain) = account.split_once('@').ok_or(NAME)?;
    if !dns(host) || !dns(domain) || user.is_empty() || user.contains(['\\', '/']) {
        return Err(NAME);
    }
    let pk = public_key(cert)?;
    let realm = domain.to_ascii_uppercase();
    let login = Login {
        realm: &realm,
        user: principal(1, &[user]),
        time: der(24, r.utc()?.as_bytes()),
        usec: random_u31(r)? % 1000000,
    };
    let ticket = login.ticket(r, &host.to_ascii_lowercase(), user, password)?;
    let sequence = random_u31(r)?;
    // GSS checksum, no delegation via GSS. CredSSP supplies its own TLS binding.
    let mut flags = [0; 24];
    flags[0] = 16;
    flags[20] = 0x3e;
    let check = seq(&[num(0, 0x8003), explicit(1, &flags)]);
    let ap = login.ap(r, &ticket, &check, Some(sequence))?;
    request(io, &init_token(&ap), &[], &[], &[])?;
    let msg = receive(io)?;
    let mut ctx = Context::accept(reply(&msg, 161)?, &login, &ticket, sequence)?;
    let mut nonce = [0; 32];
    r.random(&mut nonce)?;
    let binding = |direction: &[u8]| {
        Sha256::new()
            .chain_update(direction)
            .chain_update(nonce)
            .chain_update(pk)
            .finalize()
    };
    let proof = ctx.wrap(r, &binding(b"CredSSP Client-To-Server Binding Hash\0"))?;
    request(io, &[], &proof, &nonce, &[])?;
    let msg = receive(io)?;
    ctx.verify(
        reply(&msg, 163)?,
        &binding(b"CredSSP Server-To-Client Binding Hash\0"),
    )?;
    let encrypted = ctx.wrap(r, &credentials(&realm, user, password))?;
    request(io, &[], &[], &[], &encrypted)
}
