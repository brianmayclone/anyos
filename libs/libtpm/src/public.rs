//! What everybody may know about an object: its kind, its rules and its
//! public key.
use crate::codes::{alg, curve, rc, Rc};
use crate::crypto::{check_hash, digest_size, hash};
use crate::wire::{Put, Reader};
use alloc::vec::Vec;

/// Bits of the attributes.
pub(crate) mod attr {
    pub const FIXED_TPM: u32 = 1 << 1;
    pub const ST_CLEAR: u32 = 1 << 2;
    pub const FIXED_PARENT: u32 = 1 << 4;
    pub const ORIGIN: u32 = 1 << 5;
    pub const USER_WITH_AUTH: u32 = 1 << 6;
    pub const ADMIN_WITH_POLICY: u32 = 1 << 7;
    pub const NO_DA: u32 = 1 << 10;
    pub const ENCRYPTED_DUPLICATION: u32 = 1 << 11;
    pub const RESTRICTED: u32 = 1 << 16;
    pub const DECRYPT: u32 = 1 << 17;
    pub const SIGN: u32 = 1 << 18;
    pub const KNOWN: u32 = 0x000f_0cf6;
}

/// The longest modulus of an RSA key in bytes.
pub(crate) const MAX_RSA: usize = 3072 / 8;

/// AES in CFB mode, or no encryption with 0 bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Symmetric {
    pub bits: u16,
}

impl Symmetric {
    pub fn read(r: &mut Reader) -> Rc<Self> {
        match r.u16()? {
            alg::NULL => Ok(Self { bits: 0 }),
            alg::AES => {
                let bits = r.u16()?;
                if !matches!(bits, 128 | 192 | 256) {
                    return Err(rc::VALUE);
                }
                match r.u16()? {
                    alg::CFB | alg::NULL => Ok(Self { bits }),
                    _ => Err(rc::MODE),
                }
            }
            _ => Err(rc::SYMMETRIC),
        }
    }

    pub fn write(self, out: &mut Vec<u8>) {
        match self.bits {
            0 => out.u16(alg::NULL),
            bits => out.u16(alg::AES).u16(bits).u16(alg::CFB),
        };
    }

    pub fn bytes(self) -> usize {
        self.bits as usize / 8
    }
}

/// How a key signs or encrypts. `hash` is 0 where the scheme has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Scheme {
    pub alg: u16,
    pub hash: u16,
}

impl Scheme {
    pub const NONE: Self = Self { alg: alg::NULL, hash: 0 };

    pub fn read(r: &mut Reader) -> Rc<Self> {
        let alg = r.u16()?;
        let hash = match alg {
            alg::NULL | alg::RSAES => 0,
            alg::RSASSA | alg::RSAPSS | alg::OAEP | alg::ECDSA | alg::ECDH | alg::HMAC => {
                check_hash(r.u16()?)?
            }
            _ => return Err(rc::SCHEME),
        };
        Ok(Self { alg, hash })
    }

    pub fn write(self, out: &mut Vec<u8>) {
        out.u16(self.alg);
        if self.hash != 0 {
            out.u16(self.hash);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Rsa { symmetric: Symmetric, scheme: Scheme, bits: u16, exponent: u32, modulus: Vec<u8> },
    Ecc { symmetric: Symmetric, scheme: Scheme, curve: u16, x: Vec<u8>, y: Vec<u8> },
    KeyedHash { scheme: Scheme, unique: Vec<u8> },
    Cipher { symmetric: Symmetric, unique: Vec<u8> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Public {
    pub name_alg: u16,
    pub attributes: u32,
    pub policy: Vec<u8>,
    pub kind: Kind,
}

/// Bytes of one coordinate, or an error for an unknown curve.
pub(crate) fn curve_size(id: u16) -> Rc<usize> {
    match id {
        curve::P256 => Ok(32),
        curve::P384 => Ok(48),
        _ => Err(rc::CURVE),
    }
}

impl Public {
    pub fn read(r: &mut Reader) -> Rc<Self> {
        let kind = r.u16()?;
        let name_alg = match r.u16()? {
            alg::NULL => alg::NULL,
            other => check_hash(other)?,
        };
        let attributes = r.u32()?;
        if attributes & !attr::KNOWN != 0 {
            return Err(rc::ATTRIBUTES);
        }
        let policy = r.limited(64)?;
        if !policy.is_empty() && policy.len() != digest_size(name_alg) {
            return Err(rc::SIZE);
        }
        let kind = match kind {
            alg::RSA => {
                let symmetric = Symmetric::read(r)?;
                let scheme = Scheme::read(r)?;
                let bits = r.u16()?;
                if !matches!(bits, 2048 | 3072) {
                    return Err(rc::VALUE);
                }
                let exponent = r.u32()?;
                if exponent != 0 && exponent != 65537 {
                    return Err(rc::RANGE);
                }
                Kind::Rsa { symmetric, scheme, bits, exponent, modulus: r.limited(MAX_RSA)? }
            }
            alg::ECC => {
                let symmetric = Symmetric::read(r)?;
                let scheme = Scheme::read(r)?;
                let curve = r.u16()?;
                let size = curve_size(curve)?;
                // A derivation that belongs to the key is not in use anywhere.
                if r.u16()? != alg::NULL {
                    return Err(rc::KDF);
                }
                Kind::Ecc { symmetric, scheme, curve, x: r.limited(size)?, y: r.limited(size)? }
            }
            alg::KEYEDHASH => {
                let scheme = Scheme::read(r)?;
                if !matches!(scheme.alg, alg::NULL | alg::HMAC) {
                    return Err(rc::SCHEME);
                }
                Kind::KeyedHash { scheme, unique: r.limited(64)? }
            }
            alg::SYMCIPHER => {
                let symmetric = Symmetric::read(r)?;
                if symmetric.bits == 0 {
                    return Err(rc::SYMMETRIC);
                }
                Kind::Cipher { symmetric, unique: r.limited(64)? }
            }
            _ => return Err(rc::TYPE),
        };
        Ok(Self { name_alg, attributes, policy, kind })
    }

    /// Like `read`, with the length in front and nothing behind.
    pub fn read_sized(r: &mut Reader) -> Rc<Self> {
        let mut inner = Reader(r.sized()?);
        let public = Self::read(&mut inner)?;
        inner.end()?;
        Ok(public)
    }

    pub fn alg(&self) -> u16 {
        match self.kind {
            Kind::Rsa { .. } => alg::RSA,
            Kind::Ecc { .. } => alg::ECC,
            Kind::KeyedHash { .. } => alg::KEYEDHASH,
            Kind::Cipher { .. } => alg::SYMCIPHER,
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(512);
        out.u16(self.alg()).u16(self.name_alg).u32(self.attributes).sized(&self.policy);
        match &self.kind {
            Kind::Rsa { symmetric, scheme, bits, exponent, modulus } => {
                symmetric.write(&mut out);
                scheme.write(&mut out);
                out.u16(*bits).u32(*exponent).sized(modulus);
            }
            Kind::Ecc { symmetric, scheme, curve, x, y } => {
                symmetric.write(&mut out);
                scheme.write(&mut out);
                out.u16(*curve).u16(alg::NULL).sized(x).sized(y);
            }
            Kind::KeyedHash { scheme, unique } => {
                scheme.write(&mut out);
                out.sized(unique);
            }
            Kind::Cipher { symmetric, unique } => {
                symmetric.write(&mut out);
                out.sized(unique);
            }
        }
        out
    }

    /// The digest that stands for this object everywhere.
    pub fn name(&self) -> Vec<u8> {
        if digest_size(self.name_alg) == 0 {
            return Vec::new();
        }
        let mut name = self.name_alg.to_be_bytes().to_vec();
        name.extend(hash(self.name_alg, &[&self.bytes()]));
        name
    }

    pub fn has(&self, bits: u32) -> bool {
        self.attributes & bits == bits
    }

    pub fn symmetric(&self) -> Symmetric {
        match self.kind {
            Kind::Rsa { symmetric, .. } | Kind::Ecc { symmetric, .. } | Kind::Cipher { symmetric, .. } => symmetric,
            Kind::KeyedHash { .. } => Symmetric::default(),
        }
    }

    pub fn scheme(&self) -> Scheme {
        match self.kind {
            Kind::Rsa { scheme, .. } | Kind::Ecc { scheme, .. } | Kind::KeyedHash { scheme, .. } => scheme,
            Kind::Cipher { .. } => Scheme::NONE,
        }
    }

    /// Whether other objects can lie below this one.
    pub fn is_parent(&self) -> bool {
        self.has(attr::RESTRICTED | attr::DECRYPT)
            && !self.has(attr::SIGN)
            && self.name_alg != alg::NULL
            && matches!(self.kind, Kind::Rsa { .. } | Kind::Ecc { .. })
    }

    /// The rules of part 1, 27.2, that hold for every object.
    pub fn check(&self) -> Rc<()> {
        let (sign, decrypt) = (self.has(attr::SIGN), self.has(attr::DECRYPT));
        let restricted = self.has(attr::RESTRICTED);
        if self.has(attr::FIXED_TPM) && !self.has(attr::FIXED_PARENT) {
            return Err(rc::ATTRIBUTES);
        }
        if restricted && sign == decrypt {
            return Err(rc::ATTRIBUTES);
        }
        let scheme = self.scheme();
        match &self.kind {
            Kind::KeyedHash { .. } => {
                // Data that is only stored has neither of the two uses.
                if (decrypt && !sign) || (restricted && decrypt) {
                    return Err(rc::ATTRIBUTES);
                }
                if !sign && scheme != Scheme::NONE || restricted && scheme == Scheme::NONE {
                    return Err(rc::SCHEME);
                }
            }
            Kind::Cipher { .. } => {
                if restricted || !(sign || decrypt) {
                    return Err(rc::ATTRIBUTES);
                }
            }
            Kind::Rsa { .. } | Kind::Ecc { .. } => {
                if !(sign || decrypt) {
                    return Err(rc::ATTRIBUTES);
                }
                let storage = restricted && decrypt;
                if storage != (self.symmetric().bits != 0) {
                    return Err(rc::SYMMETRIC);
                }
                let rsa = self.alg() == alg::RSA;
                let signs = matches!(
                    (rsa, scheme.alg),
                    (true, alg::RSASSA | alg::RSAPSS) | (false, alg::ECDSA)
                );
                let hides = matches!(
                    (rsa, scheme.alg),
                    (true, alg::RSAES | alg::OAEP) | (false, alg::ECDH)
                );
                let fits = match scheme.alg {
                    alg::NULL => !(restricted && sign),
                    _ if storage || sign && decrypt => false,
                    _ if sign => signs,
                    _ => hides,
                };
                if !fits {
                    return Err(rc::SCHEME);
                }
            }
        }
        Ok(())
    }
}
