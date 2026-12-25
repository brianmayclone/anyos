//! Numbers from the TPM 2.0 library specification, part 2.

/// The result of a step, or the code that the guest receives.
pub(crate) type Rc<T> = Result<T, u32>;

#[allow(dead_code)]
pub(crate) mod rc {
    pub const INITIALIZE: u32 = 0x100;
    pub const AUTH_TYPE: u32 = 0x124;
    pub const AUTH_MISSING: u32 = 0x125;
    pub const POLICY: u32 = 0x126;
    pub const PCR_CHANGED: u32 = 0x128;
    pub const DISABLED: u32 = 0x120;
    pub const AUTH_UNAVAILABLE: u32 = 0x12f;
    pub const COMMAND_SIZE: u32 = 0x142;
    pub const COMMAND_CODE: u32 = 0x143;
    pub const AUTHSIZE: u32 = 0x144;
    pub const AUTH_CONTEXT: u32 = 0x145;
    pub const NV_RANGE: u32 = 0x146;
    pub const NV_LOCKED: u32 = 0x148;
    pub const NV_AUTHORIZATION: u32 = 0x149;
    pub const NV_UNINITIALIZED: u32 = 0x14a;
    pub const NV_SPACE: u32 = 0x14b;
    pub const NV_DEFINED: u32 = 0x14c;
    pub const CPHASH: u32 = 0x151;
    pub const SENSITIVE: u32 = 0x155;
    pub const ASYMMETRIC: u32 = 0x81;
    pub const ATTRIBUTES: u32 = 0x82;
    pub const HASH: u32 = 0x83;
    pub const VALUE: u32 = 0x84;
    pub const HIERARCHY: u32 = 0x85;
    pub const MODE: u32 = 0x89;
    pub const TYPE: u32 = 0x8a;
    pub const HANDLE: u32 = 0x8b;
    pub const KDF: u32 = 0x8c;
    pub const RANGE: u32 = 0x8d;
    pub const AUTH_FAIL: u32 = 0x8e;
    pub const NONCE: u32 = 0x8f;
    pub const SCHEME: u32 = 0x92;
    pub const SIZE: u32 = 0x95;
    pub const SYMMETRIC: u32 = 0x96;
    pub const TAG: u32 = 0x97;
    pub const INSUFFICIENT: u32 = 0x9a;
    pub const SIGNATURE: u32 = 0x9b;
    pub const KEY: u32 = 0x9c;
    pub const POLICY_FAIL: u32 = 0x9d;
    pub const INTEGRITY: u32 = 0x9f;
    pub const TICKET: u32 = 0xa0;
    pub const BAD_AUTH: u32 = 0xa2;
    pub const EXPIRED: u32 = 0xa3;
    pub const POLICY_CC: u32 = 0xa4;
    pub const BINDING: u32 = 0xa5;
    pub const CURVE: u32 = 0xa6;
    pub const ECC_POINT: u32 = 0xa7;
    pub const OBJECT_MEMORY: u32 = 0x902;
    pub const SESSION_MEMORY: u32 = 0x903;
    pub const SESSION_HANDLES: u32 = 0x905;
    pub const LOCALITY: u32 = 0x907;
    pub const REFERENCE_H0: u32 = 0x910;
    pub const REFERENCE_S0: u32 = 0x918;
    pub const LOCKOUT: u32 = 0x921;
}

/// Tells the guest which parameter, handle or session is wrong.
pub(crate) trait Blame<T> {
    fn param(self, number: u32) -> Rc<T>;
    fn handle(self, number: u32) -> Rc<T>;
    fn session(self, number: u32) -> Rc<T>;
}

fn plain(code: u32) -> bool {
    code & 0xfc0 == 0x80
}

impl<T> Blame<T> for Rc<T> {
    fn param(self, number: u32) -> Rc<T> {
        self.map_err(|code| if plain(code) { code | 0x40 | number << 8 } else { code })
    }
    fn handle(self, number: u32) -> Rc<T> {
        self.map_err(|code| if plain(code) { code | number << 8 } else { code })
    }
    fn session(self, number: u32) -> Rc<T> {
        self.map_err(|code| if plain(code) { code | 0x800 | number << 8 } else { code })
    }
}

pub(crate) mod alg {
    pub const RSA: u16 = 1;
    pub const SHA1: u16 = 4;
    pub const HMAC: u16 = 5;
    pub const AES: u16 = 6;
    pub const MGF1: u16 = 7;
    pub const KEYEDHASH: u16 = 8;
    pub const XOR: u16 = 0xa;
    pub const SHA256: u16 = 0xb;
    pub const SHA384: u16 = 0xc;
    pub const SHA512: u16 = 0xd;
    pub const NULL: u16 = 0x10;
    pub const RSASSA: u16 = 0x14;
    pub const RSAES: u16 = 0x15;
    pub const RSAPSS: u16 = 0x16;
    pub const OAEP: u16 = 0x17;
    pub const ECDSA: u16 = 0x18;
    pub const ECDH: u16 = 0x19;
    pub const KDF1_56A: u16 = 0x20;
    pub const KDF1_108: u16 = 0x22;
    pub const ECC: u16 = 0x23;
    pub const SYMCIPHER: u16 = 0x25;
    pub const CFB: u16 = 0x43;
}

pub(crate) mod curve {
    pub const P256: u16 = 3;
    pub const P384: u16 = 4;
}

pub(crate) mod handle {
    pub const OWNER: u32 = 0x4000_0001;
    pub const NULL: u32 = 0x4000_0007;
    pub const PASSWORD: u32 = 0x4000_0009;
    pub const LOCKOUT: u32 = 0x4000_000a;
    pub const ENDORSEMENT: u32 = 0x4000_000b;
    pub const PLATFORM: u32 = 0x4000_000c;
    pub const PLATFORM_NV: u32 = 0x4000_000d;
    pub const NV: u32 = 0x0100_0000;
    pub const HMAC: u32 = 0x0200_0000;
    pub const POLICY: u32 = 0x0300_0000;
    pub const TRANSIENT: u32 = 0x8000_0000;
    pub const PERSISTENT: u32 = 0x8100_0000;
    /// From here on, persistent objects belong to the firmware.
    pub const PERSISTENT_PLATFORM: u32 = 0x8180_0000;

    pub fn kind(handle: u32) -> u32 {
        handle & 0xff00_0000
    }
}

pub(crate) mod tag {
    pub const NO_SESSIONS: u16 = 0x8001;
    pub const SESSIONS: u16 = 0x8002;
    pub const ATTEST_NV: u16 = 0x8014;
    pub const ATTEST_CERTIFY: u16 = 0x8017;
    pub const ATTEST_QUOTE: u16 = 0x8018;
    pub const ATTEST_TIME: u16 = 0x8019;
    pub const ATTEST_CREATION: u16 = 0x801a;
    pub const CREATION: u16 = 0x8021;
    pub const VERIFIED: u16 = 0x8022;
    pub const AUTH_SECRET: u16 = 0x8023;
    pub const HASHCHECK: u16 = 0x8024;
    pub const AUTH_SIGNED: u16 = 0x8025;
}

pub(crate) const GENERATED: u32 = 0xff54_4347;
