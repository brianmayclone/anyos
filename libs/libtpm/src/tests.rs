//! Tests that talk to the TPM in the way a guest does.
use crate::codes::{alg, handle, rc};
use crate::crypto::hash;
use crate::wire::{Put, Reader};
use crate::Tpm;

/// Good enough for tests: every call gives other bytes.
fn entropy(out: &mut [u8]) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let bytes = hash(alg::SHA512, &[&number.to_be_bytes()]);
    out.iter_mut().zip(bytes.iter().cycle()).for_each(|(out, byte)| *out = *byte);
}

pub struct Guest {
    pub tpm: Tpm,
    pub now: u64,
}

impl Guest {
    pub fn new() -> Self {
        let (tpm, known) = Tpm::new(None, entropy);
        assert!(!known);
        let mut guest = Self { tpm, now: 1000 };
        guest.run(0x144, &[], None, &[0, 0]).unwrap();
        guest
    }

    pub fn raw(&mut self, command: &[u8]) -> Vec<u8> {
        self.now += 1;
        let answer = self.tpm.execute(command, 0, self.now);
        assert_eq!(answer.len(), u32::from_be_bytes(answer[2..6].try_into().unwrap()) as usize);
        answer
    }

    /// Sends a command with passwords and returns what follows the code. With
    /// passwords, the length of the parameters and the proofs are cut off.
    pub fn run(&mut self, code: u32, handles: &[u32], auth: Option<&[&[u8]]>, params: &[u8]) -> Result<Vec<u8>, u32> {
        let mut command = Vec::new();
        command.u16(if auth.is_some() { 0x8002 } else { 0x8001 }).u32(0).u32(code);
        handles.iter().for_each(|id| {
            command.u32(*id);
        });
        if let Some(auth) = auth {
            let mut list = Vec::new();
            for password in auth {
                list.u32(handle::PASSWORD).sized(&[]).u8(1).sized(password);
            }
            command.u32(list.len() as u32).raw(&list);
        }
        command.raw(params);
        let size = command.len() as u32;
        command[2..6].copy_from_slice(&size.to_be_bytes());
        let answer = self.raw(&command);
        match u32::from_be_bytes(answer[6..10].try_into().unwrap()) {
            0 => Ok(answer[10..].to_vec()),
            code => Err(code),
        }
    }

    /// Like `run` for a command with one password and no handle in the answer.
    pub fn with(&mut self, code: u32, handles: &[u32], auth: &[u8], params: &[u8]) -> Result<Vec<u8>, u32> {
        let answer = self.run(code, handles, Some(&[auth]), params)?;
        let mut r = Reader(&answer);
        let size = r.u32().unwrap() as usize;
        Ok(r.bytes(size).unwrap().to_vec())
    }
}

#[test]
fn nothing_works_before_the_start() {
    let (tpm, _) = Tpm::new(None, entropy);
    let mut guest = Guest { tpm, now: 0 };
    assert_eq!(guest.run(0x17b, &[], None, &[0, 8]), Err(rc::INITIALIZE));
    assert_eq!(guest.run(0x144, &[], None, &[0, 1]), Err(rc::VALUE | 0x140));
    guest.run(0x144, &[], None, &[0, 0]).unwrap();
    assert_eq!(guest.run(0x144, &[], None, &[0, 0]), Err(rc::INITIALIZE));
    let a = guest.run(0x17b, &[], None, &[0, 8]).unwrap();
    assert_eq!(a.len(), 10);
    assert_ne!(a, guest.run(0x17b, &[], None, &[0, 8]).unwrap());
}

#[test]
fn registers_follow_the_firmware() {
    let mut guest = Guest::new();
    let mut params = vec![0, 0, 0, 1, 0, 0xb];
    params.extend([5; 32]);
    guest.with(0x182, &[4], b"", &params).unwrap();
    assert_eq!(guest.run(0x182, &[4], None, &params), Err(rc::AUTH_MISSING));
    assert_eq!(guest.with(0x182, &[24], b"", &params), Err(rc::VALUE | 0x100));
    let answer = guest.run(0x17e, &[], None, &[0, 0, 0, 1, 0, 0xb, 3, 0x10, 0, 0]).unwrap();
    assert_eq!(answer[..4], [0, 0, 0, 1]);
    assert!(answer.ends_with(&hash(alg::SHA256, &[&[0; 32], &[5; 32]])));

    // A digest in pieces for all banks at once.
    let answer = guest.run(0x186, &[], None, &[0, 0, 0, 0x10]).unwrap();
    let id = u32::from_be_bytes(answer[..4].try_into().unwrap());
    guest.with(0x15c, &[id], b"", &[0, 2, b'a', b'b']).unwrap();
    let answer = guest.run(0x185, &[5, id], Some(&[b"", b""]), &[0, 1, b'c']).unwrap();
    let digest = hash(alg::SHA256, &[b"abc"]);
    assert!(answer.windows(32).any(|part| part == digest));
    assert_eq!(guest.with(0x15c, &[id], b"", &[0, 0]), Err(rc::REFERENCE_H0));

    // Sleeping keeps the registers, a restart does not.
    guest.run(0x145, &[], None, &[0, 1]).unwrap();
    let state = guest.tpm.changes().unwrap();
    assert!(guest.tpm.changes().is_none());
    let read = [0, 0, 0, 1, 0, 0xb, 3, 0x10, 0, 0];
    for (kind, same) in [(1, true), (0, false)] {
        let (tpm, known) = Tpm::new(Some(&state), entropy);
        assert!(known);
        let mut again = Guest { tpm, now: 0 };
        again.run(0x144, &[], None, &[0, kind]).unwrap();
        let answer = again.run(0x17e, &[], None, &read).unwrap();
        assert_eq!(answer.ends_with(&hash(alg::SHA256, &[&[0; 32], &[5; 32]])), same);
    }
}

#[test]
fn abilities_are_listed() {
    let mut guest = Guest::new();
    let mut ask = |kind: u32, from: u32, count: u32| {
        let mut params = Vec::new();
        params.u32(kind).u32(from).u32(count);
        guest.run(0x17a, &[], None, &params)
    };
    let family = ask(6, 0x100, 1).unwrap();
    assert_eq!(family, [&[1, 0, 0, 0, 6, 0, 0, 0, 1, 0, 0, 1, 0][..], b"2.0\0"].concat());
    let commands = ask(2, 0, 254).unwrap();
    let codes: Vec<u32> = commands[9..].chunks(4).map(|c| u32::from_be_bytes(c.try_into().unwrap()) & 0xffff).collect();
    assert!(codes.windows(2).all(|pair| pair[0] < pair[1]) && codes.contains(&0x144));
    assert_eq!(ask(5, 0, 1).unwrap().len(), 5 + 4 + 3 * 6);
    for kind in 0..9 {
        for from in [0, 0x100, 0x0200_0000, 0x4000_0000, 0x8000_0000, 0xffff_ffff] {
            let _ = ask(kind, from, u32::MAX);
        }
    }
    assert_eq!(ask(99, 0, 1), Err(rc::VALUE | 0x140));
}

#[test]
fn broken_commands_do_no_harm() {
    let mut guest = Guest::new();
    let mut command = Vec::new();
    command.u16(0x8002).u32(0).u32(0x182).u32(4).u32(9).u32(handle::PASSWORD).u16(0).u8(1).u16(0);
    command.u32(1).u16(0xb).raw(&[1; 32]);
    let size = command.len() as u32;
    command[2..6].copy_from_slice(&size.to_be_bytes());
    assert_eq!(guest.raw(&command)[6..10], [0; 4]);
    for len in 0..command.len() {
        let mut short = command[..len].to_vec();
        if len >= 6 {
            short[2..6].copy_from_slice(&(len as u32).to_be_bytes());
        }
        assert_ne!(guest.raw(&short)[6..10], [0; 4]);
    }
    // Any byte may hold anything.
    let mut noise = crate::crypto::Drbg::new(b"noise".to_vec());
    for _ in 0..20_000 {
        let mut broken = command.clone();
        for byte in noise.take(3).chunks(3) {
            broken[6 + byte[0] as usize % (command.len() - 6)] = byte[1];
            broken[8] = 1;
            broken[9] = byte[2];
        }
        guest.raw(&broken);
    }
}

/// The guest's side of a session, calculated on its own.
struct Link {
    id: u32,
    nonce: Vec<u8>,
    key: Vec<u8>,
}

const FIRST: [u8; 16] = [0x11; 16];

fn number(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes[..4].try_into().unwrap())
}

impl Guest {
    /// Kind 0 proves passwords, 1 is a policy and 3 a trial.
    fn session(&mut self, kind: u8, bind: u32, auth: &[u8]) -> Link {
        let mut params = Vec::new();
        params.sized(&FIRST).u16(0).u8(kind).u16(alg::AES).u16(128).u16(alg::CFB).u16(alg::SHA256);
        let answer = self.run(0x176, &[handle::NULL, bind], None, &params).unwrap();
        let nonce = answer[6..].to_vec();
        let key = match bind {
            handle::NULL => Vec::new(),
            _ => crate::crypto::kdfa(alg::SHA256, auth, "ATH", &nonce, &FIRST, 256),
        };
        Link { id: number(&answer), nonce, key }
    }

    /// Runs a command with one session, checks the proof in the answer and
    /// returns its parameters. `secret` is the password in the proof.
    fn prove(
        &mut self, link: &mut Link, code: u32, handles: &[(u32, &[u8])], secret: &[u8], flags: u8, params: &[u8],
    ) -> Result<Vec<u8>, u32> {
        let nonce = [0x22; 16];
        let mut params = params.to_vec();
        let hide = |encrypt: bool, newer: &[u8], older: &[u8], data: &mut [u8]| {
            let key = [&link.key[..], secret].concat();
            let both = crate::crypto::kdfa(alg::SHA256, &key, "CFB", newer, older, 256);
            crate::crypto::cfb(encrypt, &both[..16], &both[16..], data).unwrap();
        };
        if flags & 0x20 != 0 {
            let size = u16::from_be_bytes([params[0], params[1]]) as usize;
            hide(true, &nonce, &link.nonce, &mut params[2..2 + size]);
        }
        let mut all = code.to_be_bytes().to_vec();
        handles.iter().for_each(|(_, name)| all.extend_from_slice(name));
        all.extend_from_slice(&params);
        let digest = hash(alg::SHA256, &[&all]);
        let key = [&link.key[..], secret].concat();
        let sign = |digest: &[u8], a: &[u8], b: &[u8]| {
            crate::crypto::hmac(alg::SHA256, &key, &[digest, a, b, &[flags]])
        };
        let proof = if key.is_empty() { Vec::new() } else { sign(&digest, &nonce, &link.nonce) };
        let mut command = Vec::new();
        command.u16(0x8002).u32(0).u32(code);
        handles.iter().for_each(|(id, _)| {
            command.u32(*id);
        });
        let mut list = Vec::new();
        list.u32(link.id).sized(&nonce).u8(flags).sized(&proof);
        command.u32(list.len() as u32).raw(&list).raw(&params);
        let size = command.len() as u32;
        command[2..6].copy_from_slice(&size.to_be_bytes());
        let answer = self.raw(&command);
        if number(&answer[6..]) != 0 {
            return Err(number(&answer[6..]));
        }
        let mut r = Reader(&answer[10..]);
        let size = r.u32().unwrap() as usize;
        let mut out = r.bytes(size).unwrap().to_vec();
        let newer = r.sized().unwrap().to_vec();
        assert_eq!(r.u8().unwrap(), flags);
        let given = r.sized().unwrap();
        if !key.is_empty() {
            let digest = hash(alg::SHA256, &[&[0; 4], &code.to_be_bytes(), &out]);
            assert_eq!(given, sign(&digest, &newer, &nonce), "the answer must be genuine");
        }
        if flags & 0x40 != 0 {
            let size = u16::from_be_bytes([out[0], out[1]]) as usize;
            hide(false, &newer, &nonce, &mut out[2..2 + size]);
        }
        link.nonce = newer;
        Ok(out)
    }

    /// The usual key below which others lie. Returns its handle and name.
    fn root(&mut self, hierarchy: u32) -> (u32, Vec<u8>) {
        let public = crate::object::tests::storage(crate::object::tests::ecc(128));
        self.primary(hierarchy, &public.bytes())
    }

    fn primary(&mut self, hierarchy: u32, public: &[u8]) -> (u32, Vec<u8>) {
        let mut params = Vec::new();
        params.sized(&[0; 4]).sized(public).u16(0).u32(0);
        let answer = self.run(0x131, &[hierarchy], Some(&[b""]), &params).unwrap();
        let mut r = Reader(&answer[8..]);
        let public = r.sized().unwrap();
        (number(&answer), [&[0, 0xb][..], &hash(alg::SHA256, &[public])].concat())
    }

    /// Seals `data` below `root` and loads it again.
    fn seal(&mut self, root: u32, auth: &[u8], policy: &[u8], attributes: u32, data: &[u8]) -> (u32, Vec<u8>) {
        let mut public = crate::object::tests::sealed();
        public.policy = policy.to_vec();
        public.attributes = attributes;
        let mut secret = Vec::new();
        secret.sized(auth).sized(data);
        let mut params = Vec::new();
        params.sized(&secret).sized(&public.bytes()).u16(0).u32(0);
        let answer = self.with(0x153, &[root], b"", &params).unwrap();
        let mut r = Reader(&answer);
        let (private, public) = (r.sized().unwrap(), r.sized().unwrap());
        let mut params = Vec::new();
        params.sized(private).sized(public);
        let answer = self.run(0x157, &[root], Some(&[b""]), &params).unwrap();
        (number(&answer), [&[0, 0xb][..], &hash(alg::SHA256, &[public])].concat())
    }
}

/// Stays in this TPM and opens with a password.
const SEALED: u32 = 0x52;

#[test]
fn sealed_data_opens_with_its_password() {
    let mut guest = Guest::new();
    let (root, _) = guest.root(handle::OWNER);
    let (again, _) = guest.root(handle::OWNER);
    let public = |guest: &mut Guest, id: u32| guest.run(0x173, &[id], None, &[]).unwrap();
    assert_eq!(public(&mut guest, root), public(&mut guest, again), "primary keys come back");
    let (id, name) = guest.seal(root, b"pin", &[], SEALED, b"secret");
    assert_eq!(guest.with(0x15e, &[id], b"pin", &[]).unwrap(), b"\0\x06secret");
    assert_eq!(guest.with(0x15e, &[id], b"pin\0", &[]).unwrap(), b"\0\x06secret");
    assert_eq!(guest.with(0x15e, &[id], b"no", &[]), Err(rc::AUTH_FAIL | 0x900));

    // With a session, neither the password nor the secret is visible.
    let mut link = guest.session(0, handle::NULL, b"");
    let at = [(id, &name[..])];
    assert_eq!(guest.prove(&mut link, 0x15e, &at, b"pin", 0x41, &[]).unwrap(), b"\0\x06secret");
    assert_eq!(guest.prove(&mut link, 0x15e, &at, b"pin", 0x01, &[]).unwrap(), b"\0\x06secret");
    assert_eq!(guest.prove(&mut link, 0x15e, &at, b"bad", 0x01, &[]), Err(rc::AUTH_FAIL | 0x900));
    // Without the wish to continue, the session ends.
    guest.prove(&mut link, 0x15e, &at, b"pin", 0x00, &[]).unwrap();
    assert_eq!(guest.prove(&mut link, 0x15e, &at, b"pin", 0x00, &[]), Err(rc::REFERENCE_S0));

    // A session for this object does not need the password again.
    let mut bound = guest.session(0, id, b"pin");
    assert_eq!(guest.prove(&mut bound, 0x15e, &at, b"", 0x01, &[]).unwrap(), b"\0\x06secret");
}

#[test]
fn guessing_ends_soon() {
    let mut guest = Guest::new();
    let (root, _) = guest.root(handle::OWNER);
    let (id, _) = guest.seal(root, b"pin", &[], SEALED, b"secret");
    let mut limits = Vec::new();
    limits.u32(3).u32(60).u32(60);
    guest.with(0x13a, &[handle::LOCKOUT], b"", &limits).unwrap();
    for _ in 0..3 {
        assert_eq!(guest.with(0x15e, &[id], b"no", &[]), Err(rc::AUTH_FAIL | 0x900));
    }
    assert_eq!(guest.with(0x15e, &[id], b"pin", &[]), Err(rc::LOCKOUT));
    guest.now += 61_000;
    assert!(guest.with(0x15e, &[id], b"pin", &[]).is_ok());
    // The count survives switching off.
    for _ in 0..3 {
        let _ = guest.with(0x15e, &[id], b"no", &[]);
    }
    let state = guest.tpm.changes().unwrap();
    let mut again = Guest { tpm: Tpm::new(Some(&state), entropy).0, now: 0 };
    again.run(0x144, &[], None, &[0, 0]).unwrap();
    let (root, _) = again.root(handle::OWNER);
    let (id, _) = again.seal(root, b"pin", &[], SEALED, b"secret");
    assert_eq!(again.with(0x15e, &[id], b"pin", &[]), Err(rc::LOCKOUT));
    again.with(0x139, &[handle::LOCKOUT], b"", &[]).unwrap();
    assert!(again.with(0x15e, &[id], b"pin", &[]).is_ok());
}

#[test]
fn a_disk_key_opens_only_after_the_same_start() {
    let mut guest = Guest::new();
    let select = [0, 0, 0, 1, 0, 0xb, 3, 0x80, 0, 0];
    let trial = guest.session(3, handle::NULL, b"");
    let policy = |guest: &mut Guest, id: u32| {
        guest.run(0x17f, &[id], None, &[&[0, 0][..], &select].concat())?;
        guest.run(0x189, &[id], None, &[])
    };
    let digest = policy(&mut guest, trial.id).unwrap()[2..].to_vec();
    // The same digest, calculated by hand.
    let registers = hash(alg::SHA256, &[&[0; 32]]);
    assert_eq!(digest, hash(alg::SHA256, &[&[0; 32], &0x17fu32.to_be_bytes(), &select, &registers]));

    let (root, _) = guest.root(handle::OWNER);
    // Without a password of its own, only the policy opens it.
    let (id, name) = guest.seal(root, b"", &digest, 0x12, b"disk key");
    assert_eq!(guest.with(0x15e, &[id], b"", &[]), Err(rc::AUTH_UNAVAILABLE));
    let mut link = guest.session(1, handle::NULL, b"");
    let at = [(id, &name[..])];
    assert_eq!(guest.prove(&mut link, 0x15e, &at, b"", 1, &[]), Err(rc::POLICY_FAIL | 0x900));
    policy(&mut guest, link.id).unwrap();
    assert_eq!(guest.prove(&mut link, 0x15e, &at, b"", 1, &[]).unwrap(), b"\0\x08disk key");
    // One policy opens once.
    assert_eq!(guest.prove(&mut link, 0x15e, &at, b"", 1, &[]), Err(rc::POLICY_FAIL | 0x900));

    // A change between the check and the use counts as well.
    policy(&mut guest, link.id).unwrap();
    guest.with(0x182, &[7], b"", &[&[0, 0, 0, 1, 0, 0xb][..], &[1; 32]].concat()).unwrap();
    assert_eq!(guest.prove(&mut link, 0x15e, &at, b"", 1, &[]), Err(rc::PCR_CHANGED));
    guest.run(0x180, &[link.id], None, &[]).unwrap();
    policy(&mut guest, link.id).unwrap();
    assert_eq!(guest.prove(&mut link, 0x15e, &at, b"", 1, &[]), Err(rc::POLICY_FAIL | 0x900));
    // A trial opens nothing.
    let mut trial = trial;
    assert_eq!(guest.prove(&mut trial, 0x15e, &at, b"", 1, &[]), Err(rc::ATTRIBUTES | 0x900));
}

#[test]
fn a_policy_can_ask_for_the_password_too() {
    let mut guest = Guest::new();
    let digest = hash(alg::SHA256, &[&[0; 32], &0x16bu32.to_be_bytes()]);
    let (root, _) = guest.root(handle::OWNER);
    let (id, name) = guest.seal(root, b"pin", &digest, 0x12, b"x");
    let at = [(id, &name[..])];
    let mut link = guest.session(1, handle::NULL, b"");
    guest.run(0x16b, &[link.id], None, &[]).unwrap();
    assert_eq!(guest.prove(&mut link, 0x15e, &at, b"bad", 1, &[]), Err(rc::AUTH_FAIL | 0x900));
    assert_eq!(guest.prove(&mut link, 0x15e, &at, b"pin", 1, &[]).unwrap(), b"\0\x01x");
}

#[test]
fn places_keep_their_data() {
    let mut guest = Guest::new();
    let define = |attributes: u32, size: u16| {
        let mut public = Vec::new();
        public.u32(0x0180_0001).u16(alg::SHA256).u32(attributes).u16(0).u16(size);
        let mut params = Vec::new();
        params.sized(b"pw").sized(&public);
        params
    };
    let at = 0x0180_0001;
    guest.with(0x12a, &[handle::OWNER], b"", &define(0x0004_0004, 16)).unwrap();
    assert_eq!(guest.with(0x12a, &[handle::OWNER], b"", &define(0x0004_0004, 16)), Err(rc::NV_DEFINED));
    assert_eq!(guest.with(0x14e, &[at, at], b"pw", &[0, 4, 0, 0]), Err(rc::NV_UNINITIALIZED));
    guest.with(0x137, &[at, at], b"pw", &[0, 4, b'd', b'a', b't', b'a', 0, 2]).unwrap();
    assert_eq!(guest.with(0x14e, &[at, at], b"pw", &[0, 4, 0, 2]).unwrap(), b"\0\x04data");
    // The owner has no right here, although it made the place.
    assert_eq!(guest.with(0x14e, &[handle::OWNER, at], b"", &[0, 4, 0, 2]), Err(rc::NV_AUTHORIZATION));
    assert_eq!(guest.with(0x14e, &[at, at], b"pw", &[0, 9, 0, 9]), Err(rc::NV_RANGE));

    let state = guest.tpm.changes().unwrap();
    let mut again = Guest { tpm: Tpm::new(Some(&state), entropy).0, now: 0 };
    again.run(0x144, &[], None, &[0, 0]).unwrap();
    assert_eq!(again.with(0x14e, &[at, at], b"pw", &[0, 4, 0, 2]).unwrap(), b"\0\x04data");
    again.with(0x122, &[handle::OWNER, at], b"", &[]).unwrap();
    assert_eq!(again.run(0x169, &[at], None, &[]), Err(rc::HANDLE | 0x100));
}

#[test]
fn keys_stay_and_the_owner_can_clear_them() {
    let mut guest = Guest::new();
    let (root, name) = guest.root(handle::OWNER);
    let place = 0x8100_0001u32;
    guest.with(0x120, &[handle::OWNER, root], b"", &place.to_be_bytes()).unwrap();
    let state = guest.tpm.changes().unwrap();
    let mut again = Guest { tpm: Tpm::new(Some(&state), entropy).0, now: 0 };
    again.run(0x144, &[], None, &[0, 0]).unwrap();
    let answer = again.run(0x173, &[place], None, &[]).unwrap();
    assert!(answer.windows(name.len()).any(|part| part == name));
    // A key of the owner changes for ever with a clear.
    again.with(0x126, &[handle::LOCKOUT], b"", &[]).unwrap();
    assert_eq!(again.run(0x173, &[place], None, &[]), Err(rc::HANDLE | 0x100));
    assert_ne!(again.root(handle::OWNER).1, name);

    // A new password holds from the answer on.
    let mut link = again.session(0, handle::NULL, b"");
    let owner = handle::OWNER.to_be_bytes();
    let _ = again.with(0x129, &[handle::OWNER], b"", b"\0\x03own").unwrap();
    let at = [(handle::OWNER, &owner[..])];
    assert!(again.prove(&mut link, 0x128, &at, b"own", 1, &[0, 0, 0, 1, 0, 0, 0, 0]).is_ok());
    assert_eq!(again.with(0x128, &[handle::OWNER], b"", &[0, 0, 0, 2, 0, 0, 0, 0]), Err(rc::BAD_AUTH | 0x900));
}

#[test]
fn statements_are_signed() {
    use crate::public::{Kind, Public, Scheme, Symmetric};
    let mut guest = Guest::new();
    let rsa = |scheme| Kind::Rsa { symmetric: Symmetric::default(), scheme, bits: 2048, exponent: 0, modulus: vec![] };
    let ecc = |scheme| Kind::Ecc { symmetric: Symmetric::default(), scheme, curve: 3, x: vec![], y: vec![] };
    for kind in [
        rsa(Scheme { alg: alg::RSASSA, hash: alg::SHA256 }),
        ecc(Scheme { alg: alg::ECDSA, hash: alg::SHA256 }),
    ] {
        let public = Public { name_alg: alg::SHA256, attributes: 0x5_0072, policy: vec![], kind };
        let (key, _) = guest.primary(handle::ENDORSEMENT, &public.bytes());
        let mut params = Vec::new();
        params.sized(b"nonce").u16(alg::NULL).raw(&[0, 0, 0, 1, 0, 0xb, 3, 1, 0, 0]);
        let answer = guest.with(0x158, &[key], b"", &params).unwrap();
        let mut r = Reader(&answer);
        let body = r.sized().unwrap();
        assert!(body.starts_with(b"\xffTCG\x80\x18") && body.ends_with(&hash(alg::SHA256, &[&[0; 32]])));
        let mut params = crate::wire::sized(&hash(alg::SHA256, &[body]));
        params.extend_from_slice(r.0);
        let ticket = guest.run(0x177, &[key], None, &params).unwrap();
        assert_eq!(ticket[..6], [0x80, 0x22, 0x40, 0, 0, 0xb]);
        params[5] ^= 1;
        assert_eq!(guest.run(0x177, &[key], None, &params), Err(rc::SIGNATURE | 0x240));

        // The key refuses digests that the guest made up.
        let mut params = crate::wire::sized(&[1; 32]);
        params.u16(alg::NULL).u16(0x8024).u32(handle::NULL).u16(0);
        assert_eq!(guest.with(0x15d, &[key], b"", &params), Err(rc::TICKET | 0x340));
        // What the TPM hashed itself is fine, unless it looks like a statement.
        for (data, fine) in [(&b"hello"[..], true), (b"\xffTCGx", false)] {
            let mut params = crate::wire::sized(data);
            params.u16(alg::SHA256).u32(handle::OWNER);
            let hashed = guest.run(0x17d, &[], None, &params).unwrap();
            let params = [&hashed[..34], &alg::NULL.to_be_bytes(), &hashed[34..]].concat();
            assert_eq!(guest.with(0x15d, &[key], b"", &params).is_ok(), fine);
        }
        guest.run(0x165, &[], None, &key.to_be_bytes()).unwrap();
    }
}

#[test]
fn credentials_reach_only_the_right_key() {
    let mut guest = Guest::new();
    let (key, _) = guest.root(handle::ENDORSEMENT);
    let (root, _) = guest.root(handle::OWNER);
    let (id, name) = guest.seal(root, b"", &[], SEALED, b"x");
    let mut params = Vec::new();
    params.sized(b"challenge").sized(&name);
    let sent = guest.run(0x168, &[key], None, &params).unwrap();
    let answer = guest.run(0x147, &[id, key], Some(&[b"", b""]), &sent).unwrap();
    assert!(answer[4..].starts_with(b"\0\x09challenge"));
    assert_eq!(guest.run(0x147, &[root, key], Some(&[b"", b""]), &sent), Err(rc::INTEGRITY | 0x140));
}

#[test]
fn contexts_leave_and_return() {
    let mut guest = Guest::new();
    let (root, _) = guest.root(handle::OWNER);
    let (id, name) = guest.seal(root, b"pin", &[], SEALED, b"x");
    let mut saved = guest.run(0x162, &[id], None, &[]).unwrap();
    guest.run(0x165, &[], None, &id.to_be_bytes()).unwrap();
    let back = number(&guest.run(0x161, &[], None, &saved).unwrap());
    assert_eq!(guest.with(0x15e, &[back], b"pin", &[]).unwrap(), b"\0\x01x");
    let last = saved.len() - 1;
    saved[last] ^= 1;
    assert_eq!(guest.run(0x161, &[], None, &saved), Err(rc::INTEGRITY | 0x140));

    // A session comes back once, and never as an old copy.
    let mut link = guest.session(0, handle::NULL, b"");
    let first = guest.run(0x162, &[link.id], None, &[]).unwrap();
    assert_eq!(number(&guest.run(0x161, &[], None, &first).unwrap()), link.id);
    guest.prove(&mut link, 0x15e, &[(back, &name)], b"pin", 1, &[]).unwrap();
    let second = guest.run(0x162, &[link.id], None, &[]).unwrap();
    assert_eq!(guest.run(0x161, &[], None, &first), Err(rc::HANDLE | 0x140));
    guest.run(0x161, &[], None, &second).unwrap();
    guest.prove(&mut link, 0x15e, &[(back, &name)], b"pin", 1, &[]).unwrap();

    // A digest in progress can leave as well.
    let id = number(&guest.run(0x186, &[], None, &[0, 0, 0, 0xb]).unwrap());
    guest.with(0x15c, &[id], b"", b"\0\x01a").unwrap();
    let saved = guest.run(0x162, &[id], None, &[]).unwrap();
    guest.run(0x165, &[], None, &id.to_be_bytes()).unwrap();
    let id = number(&guest.run(0x161, &[], None, &saved).unwrap());
    let answer = guest.with(0x13e, &[id], b"", &[0, 1, b'b', 0x40, 0, 0, 7]).unwrap();
    assert_eq!(answer[2..34], hash(alg::SHA256, &[b"ab"]));
}

#[test]
fn no_command_trusts_its_parameters() {
    let mut noise = crate::crypto::Drbg::new(b"parameters".to_vec());
    let mut guest = Guest::new();
    let codes: Vec<u32> = (0x11f..0x194).filter(|code| *code != 0x145).collect();
    let (root, _) = guest.root(handle::OWNER);
    let (sealed, _) = guest.seal(root, b"", &[], SEALED, b"x");
    let mut public = Vec::new();
    public.u32(0x0180_0001).u16(alg::SHA256).u32(0x0006_0006).u16(0).u16(64);
    let ids = [root, sealed, 0x0180_0001, handle::OWNER, handle::PLATFORM, handle::NULL, 7, 0x0300_0000];
    for round in 0..30_000 {
        if round % 500 == 0 {
            // Wild commands may remove what the others need.
            guest = Guest::new();
            guest.root(handle::OWNER);
            guest.seal(root, b"", &[], SEALED, b"x");
            let mut params = Vec::new();
            params.sized(&[]).sized(&public);
            guest.with(0x12a, &[handle::OWNER], b"", &params).unwrap();
            guest.session(1, handle::NULL, b"");
        }
        let pick = noise.take(8);
        let code = codes[(pick[0] as usize * 256 + pick[1] as usize) % codes.len()];
        let count = pick[2] as usize % 4;
        let handles: Vec<u32> = (0..count).map(|at| ids[pick[3 + at] as usize % ids.len()]).collect();
        let size = pick[6] as usize % 90;
        let mut params = noise.take(size);
        // Small numbers get further than random ones.
        params.iter_mut().filter(|byte| **byte > 60).for_each(|byte| *byte = 0);
        let auth: &[&[u8]] = &[b"", b""];
        let auth = [None, Some(&auth[..1]), Some(auth)][pick[7] as usize % 3];
        let _ = guest.run(code, &handles, auth, &params);
    }
}
