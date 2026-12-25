//! Keys and sealed data: creation, and the form in which a guest keeps them.
use crate::codes::{alg, rc, Rc};
use crate::crypto::{cfb, digest_size, hash, hmac, kdfa, same, Drbg};
use crate::keys::{ecc_check, ecc_generate, ecc_public, RsaKey};
use crate::public::{attr, Kind, Public, Scheme, Symmetric};
use crate::wire::{sized, Put, Reader};
use alloc::vec::Vec;

/// The most data that one object can seal.
pub(crate) const MAX_SEALED: usize = 128;

/// The secret half of an object.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Sensitive {
    pub kind: u16,
    pub auth: Vec<u8>,
    pub seed: Vec<u8>,
    pub data: Vec<u8>,
}

impl Sensitive {
    pub fn read(r: &mut Reader) -> Rc<Self> {
        Ok(Self {
            kind: r.u16()?,
            auth: r.limited(64)?,
            seed: r.limited(64)?,
            data: r.limited(crate::public::MAX_RSA / 2)?,
        })
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.u16(self.kind).sized(&self.auth).sized(&self.seed).sized(&self.data);
        out
    }
}

/// Zeros at the end of a password do not count.
pub(crate) fn trim(auth: &[u8]) -> Vec<u8> {
    let end = auth.iter().rposition(|byte| *byte != 0).map_or(0, |last| last + 1);
    auth[..end].to_vec()
}

#[derive(Clone)]
pub(crate) struct Object {
    pub public: Public,
    /// Missing if only the public half was loaded.
    pub sensitive: Option<Sensitive>,
    pub hierarchy: u32,
    pub name: Vec<u8>,
    pub qualified: Vec<u8>,
    rsa: Option<RsaKey>,
}

/// The name of an object together with those of all objects above it.
pub(crate) fn qualified(alg: u16, parent: &[u8], name: &[u8]) -> Vec<u8> {
    let mut out = alg.to_be_bytes().to_vec();
    out.extend(hash(alg, &[parent, name]));
    out
}

impl Object {
    /// Fills in the keys of a template. Takes every secret from `random`.
    pub fn create(
        mut public: Public, auth: &[u8], data: &[u8], hierarchy: u32, parent: &[u8], random: &mut Drbg,
    ) -> Rc<Self> {
        public.check()?;
        let size = digest_size(public.name_alg);
        if size == 0 {
            return Err(rc::HASH);
        }
        if auth.len() > size {
            return Err(rc::SIZE);
        }
        let origin = public.has(attr::ORIGIN);
        let storage = public.is_parent();
        let mut seed = if storage { random.take(size) } else { Vec::new() };
        let asymmetric = matches!(public.kind, Kind::Rsa { .. } | Kind::Ecc { .. });
        if origin != data.is_empty() || asymmetric && !origin {
            return Err(rc::ATTRIBUTES);
        }
        let name_alg = public.name_alg;
        let mut rsa = None;
        let secret = match &mut public.kind {
            Kind::Rsa { bits, modulus, .. } => {
                let key = RsaKey::generate(*bits, random)?;
                *modulus = key.modulus();
                let prime = key.prime();
                rsa = Some(key);
                prime
            }
            Kind::Ecc { curve, x, y, .. } => {
                let (d, point) = ecc_generate(*curve, random)?;
                (*x, *y) = point;
                d
            }
            Kind::KeyedHash { scheme, unique } => {
                // A key for an HMAC has the size of its hash.
                let own = if scheme.hash != 0 { digest_size(scheme.hash) } else { size };
                let data = if origin { random.take(own) } else { data.to_vec() };
                if data.len() > MAX_SEALED {
                    return Err(rc::SIZE);
                }
                seed = random.take(size);
                *unique = hash(name_alg, &[&seed, &data]);
                data
            }
            Kind::Cipher { symmetric, unique } => {
                let data = if origin { random.take(symmetric.bytes()) } else { data.to_vec() };
                if data.len() != symmetric.bytes() {
                    return Err(rc::KEY);
                }
                seed = random.take(size);
                *unique = hash(name_alg, &[&seed, &data]);
                data
            }
        };
        let sensitive = Sensitive { kind: public.alg(), auth: trim(auth), seed, data: secret };
        Ok(Self::assemble(public, Some(sensitive), hierarchy, parent, rsa))
    }

    fn assemble(
        public: Public, sensitive: Option<Sensitive>, hierarchy: u32, parent: &[u8], rsa: Option<RsaKey>,
    ) -> Self {
        let name = public.name();
        let qualified = qualified(public.name_alg, parent, &name);
        Self { public, sensitive, hierarchy, name, qualified, rsa }
    }

    /// An object from outside. Both halves must belong together.
    pub fn load(public: Public, sensitive: Option<Sensitive>, hierarchy: u32, parent: &[u8]) -> Rc<Self> {
        public.check()?;
        let mut rsa = None;
        match &public.kind {
            Kind::Rsa { bits, modulus, .. } => {
                if modulus.len() != *bits as usize / 8 || modulus[0] & 0x80 == 0 {
                    return Err(rc::KEY);
                }
            }
            Kind::Ecc { curve, x, y, .. } => ecc_check(*curve, x, y)?,
            Kind::KeyedHash { unique, .. } | Kind::Cipher { unique, .. } => {
                if unique.len() != digest_size(public.name_alg) {
                    return Err(rc::KEY);
                }
            }
        }
        if let Some(secret) = &sensitive {
            if secret.kind != public.alg() {
                return Err(rc::TYPE);
            }
            if secret.auth.len() > digest_size(public.name_alg).max(20) {
                return Err(rc::SIZE);
            }
            if public.is_parent() && secret.seed.len() != digest_size(public.name_alg) {
                return Err(rc::KEY);
            }
            let fits = match &public.kind {
                Kind::Rsa { modulus, .. } => {
                    rsa = Some(RsaKey::load(modulus, &secret.data)?);
                    true
                }
                Kind::Ecc { curve, x, y, .. } => {
                    let point = ecc_public(*curve, &secret.data)?;
                    same(&point.0, x) && same(&point.1, y)
                }
                Kind::KeyedHash { unique, .. } => {
                    secret.data.len() <= MAX_SEALED
                        && same(&hash(public.name_alg, &[&secret.seed, &secret.data]), unique)
                }
                Kind::Cipher { symmetric, unique } => {
                    secret.data.len() == symmetric.bytes()
                        && same(&hash(public.name_alg, &[&secret.seed, &secret.data]), unique)
                }
            };
            if !fits {
                return Err(rc::BINDING);
            }
        }
        Ok(Self::assemble(public, sensitive, hierarchy, parent, rsa))
    }

    pub fn secret(&self) -> Rc<&Sensitive> {
        self.sensitive.as_ref().ok_or(rc::HANDLE)
    }

    pub fn auth(&self) -> &[u8] {
        self.sensitive.as_ref().map_or(&[], |secret| &secret.auth)
    }

    pub fn rsa(&self) -> Rc<&RsaKey> {
        self.rsa.as_ref().ok_or(rc::KEY)
    }

    /// The scheme of the key, or the one that the command asks for.
    pub fn choose(&self, wanted: Scheme) -> Rc<Scheme> {
        match (self.public.scheme(), wanted) {
            (own, Scheme::NONE) => Ok(own),
            (Scheme::NONE, wanted) => Ok(wanted),
            (own, wanted) if own == wanted => Ok(own),
            _ => Err(rc::SCHEME),
        }
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        out.u32(self.hierarchy).sized(&self.qualified).sized(&self.public.bytes());
        out.sized(&self.sensitive.as_ref().map(Sensitive::bytes).unwrap_or_default());
    }

    pub fn read(r: &mut Reader) -> Rc<Self> {
        let hierarchy = r.u32()?;
        let qualified = r.limited(66)?;
        let public = Public::read_sized(r)?;
        let mut secret = Reader(r.sized()?);
        let sensitive = if secret.0.is_empty() { None } else { Some(Sensitive::read(&mut secret)?) };
        let mut object = Self::load(public, sensitive, hierarchy, &[])?;
        object.qualified = qualified;
        Ok(object)
    }
}

/// Encrypts and signs the secret half with keys that come from `seed`. Below
/// a parent, a random start value belongs to it, see part 1, 22.
pub(crate) fn wrap(
    alg: u16, symmetric: Symmetric, seed: &[u8], iv: Option<&[u8]>, name: &[u8], plain: &[u8],
) -> Rc<Vec<u8>> {
    let mut body = plain.to_vec();
    let key = kdfa(alg, seed, "STORAGE", name, &[], symmetric.bits as usize);
    cfb(true, &key, iv.unwrap_or(&[0; 16]), &mut body)?;
    let body = [iv.map(sized).unwrap_or_default(), body].concat();
    let mut out = sized(&integrity(alg, seed, &body, name));
    out.raw(&body);
    Ok(out)
}

fn integrity(alg: u16, seed: &[u8], body: &[u8], name: &[u8]) -> Vec<u8> {
    let key = kdfa(alg, seed, "INTEGRITY", &[], &[], digest_size(alg) * 8);
    hmac(alg, &key, &[body, name])
}

/// The reverse of `wrap`. Refuses data that somebody changed.
pub(crate) fn unwrap(
    alg: u16, symmetric: Symmetric, seed: &[u8], has_iv: bool, name: &[u8], data: &[u8],
) -> Rc<Vec<u8>> {
    let mut r = Reader(data);
    let sum = r.sized()?;
    if !same(sum, &integrity(alg, seed, r.0, name)) {
        return Err(rc::INTEGRITY);
    }
    let iv = if has_iv { r.sized()? } else { &[0; 16] };
    let mut plain = r.0.to_vec();
    let key = kdfa(alg, seed, "STORAGE", name, &[], symmetric.bits as usize);
    cfb(false, &key, iv, &mut plain)?;
    Ok(plain)
}

impl Object {
    /// The secret half of a child, for the guest to keep.
    pub fn seal(&self, child: &Object, iv: &[u8]) -> Rc<Vec<u8>> {
        let plain = sized(&child.secret()?.bytes());
        let public = &self.public;
        wrap(public.name_alg, public.symmetric(), &self.secret()?.seed, Some(iv), &child.name, &plain)
    }

    /// Loads a child that `seal` protected.
    pub fn open(&self, public: Public, private: &[u8]) -> Rc<Object> {
        if !self.public.is_parent() {
            return Err(rc::TYPE);
        }
        let own = &self.public;
        let seed = &self.secret()?.seed;
        let plain = unwrap(own.name_alg, own.symmetric(), seed, true, &public.name(), private)?;
        let mut outer = Reader(&plain);
        let mut inner = Reader(outer.sized()?);
        let sensitive = Sensitive::read(&mut inner)?;
        inner.end()?;
        Object::load(public, Some(sensitive), self.hierarchy, &self.qualified)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::codes::{curve, handle};
    use alloc::vec;

    pub fn storage(kind: Kind) -> Public {
        let attributes = attr::FIXED_TPM | attr::FIXED_PARENT | attr::ORIGIN | attr::USER_WITH_AUTH
            | attr::NO_DA | attr::RESTRICTED | attr::DECRYPT;
        Public { name_alg: alg::SHA256, attributes, policy: vec![], kind }
    }

    pub fn ecc(bits: u16) -> Kind {
        let symmetric = Symmetric { bits };
        Kind::Ecc { symmetric, scheme: Scheme::NONE, curve: curve::P256, x: vec![], y: vec![] }
    }

    pub fn sealed() -> Public {
        Public {
            name_alg: alg::SHA256,
            attributes: attr::FIXED_TPM | attr::FIXED_PARENT | attr::USER_WITH_AUTH,
            policy: vec![],
            kind: Kind::KeyedHash { scheme: Scheme::NONE, unique: vec![] },
        }
    }

    #[test]
    fn children_survive_outside_of_the_tpm() {
        let random = &mut Drbg::new(b"objects".to_vec());
        let parent = [0x40, 0, 0, 1];
        let root = Object::create(storage(ecc(128)), b"", b"", handle::OWNER, &parent, random).unwrap();
        let child = Object::create(sealed(), b"pin\0\0", b"secret", handle::OWNER, &root.qualified, random).unwrap();
        assert_eq!(child.auth(), b"pin");
        let mut private = root.seal(&child, &[7; 16]).unwrap();
        let again = root.open(child.public.clone(), &private).unwrap();
        assert!(again.sensitive == child.sensitive);
        assert_eq!(again.qualified, child.qualified);

        // Every changed byte is noticed, and so is a foreign public half.
        for at in 0..private.len() {
            private[at] ^= 1;
            assert!(root.open(child.public.clone(), &private).is_err());
            private[at] ^= 1;
        }
        for len in 0..private.len() {
            assert!(root.open(child.public.clone(), &private[..len]).is_err());
        }
        let mut other = child.public.clone();
        other.attributes |= attr::NO_DA;
        assert_eq!(root.open(other, &private).err(), Some(rc::INTEGRITY));
        assert_eq!(child.open(sealed(), &private).err(), Some(rc::TYPE));

        let mut bytes = Vec::new();
        root.write(&mut bytes);
        let back = Object::read(&mut Reader(&bytes)).unwrap();
        assert_eq!((back.name, back.qualified), (root.name, root.qualified));
    }

    #[test]
    fn templates_must_make_sense() {
        let random = &mut Drbg::new(vec![]);
        let mut make = |public: Public, data: &[u8]| {
            Object::create(public, b"", data, handle::OWNER, &[], random).err()
        };
        assert_eq!(make(storage(ecc(0)), b""), Some(rc::SYMMETRIC));
        assert_eq!(make(storage(ecc(128)), b"data"), Some(rc::ATTRIBUTES));
        assert_eq!(make(sealed(), b""), Some(rc::ATTRIBUTES));
        assert_eq!(make(sealed(), &[1; MAX_SEALED + 1]), Some(rc::SIZE));
        assert_eq!(make(sealed(), &[1; MAX_SEALED]), None);
        let mut both = storage(ecc(128));
        both.attributes |= attr::SIGN;
        assert_eq!(make(both, b""), Some(rc::ATTRIBUTES));
    }

    #[test]
    fn public_halves_keep_their_form() {
        let rsa = Kind::Rsa {
            symmetric: Symmetric { bits: 128 },
            scheme: Scheme::NONE,
            bits: 2048,
            exponent: 0,
            modulus: vec![9; 256],
        };
        for public in [storage(rsa), storage(ecc(256)), sealed()] {
            let bytes = public.bytes();
            assert_eq!(Public::read(&mut Reader(&bytes)).unwrap(), public);
            for len in 0..bytes.len() {
                assert!(Public::read(&mut Reader(&bytes[..len])).is_err());
            }
        }
    }
}
