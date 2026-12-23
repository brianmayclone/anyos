//! Digests of CommonCrypto. A context lies in the memory of the program and
//! has the size it knows: the count of bytes, the state, then one block.
use std::ffi::{c_int, c_void};

const K32: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
    0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
    0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
    0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];
const K64: [u64; 80] = [
    0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc, 0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118,
    0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2, 0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235, 0xc19bf174cf692694,
    0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65, 0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5,
    0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4, 0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70,
    0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed, 0x53380d139d95b3df, 0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
    0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30, 0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8, 0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8, 0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec, 0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b,
    0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178, 0x06f067aa72176fba, 0x0a637dc5a2c898a6, 0x113f9804bef90dae, 0x1b710b35131c471b,
    0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c, 0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
];

pub trait Digest {
    type Word: Copy + 'static;
    const START: &'static [Self::Word];
    const BLOCK: usize;
    const LENGTH: usize;
    fn block(state: &mut [Self::Word], data: &[u8]);
    fn count(bytes: u64) -> [u8; 16];
    fn store(word: Self::Word, out: &mut Vec<u8>);
}

fn word32(d: &[u8], i: usize) -> u32 {
    u32::from_be_bytes(d[i * 4..i * 4 + 4].try_into().unwrap())
}
fn add(state: &mut [u32], values: &[u32]) {
    state.iter_mut().zip(values).for_each(|(s, v)| *s = s.wrapping_add(*v));
}
macro_rules! common {
    ($word:ty, $block:literal, $length:literal, big) => {
        type Word = $word;
        const BLOCK: usize = $block;
        const LENGTH: usize = $length;
        fn count(bytes: u64) -> [u8; 16] { (bytes as u128 * 8).to_be_bytes() }
        fn store(word: $word, out: &mut Vec<u8>) { out.extend_from_slice(&word.to_be_bytes()) }
    };
}

pub struct Md5;
impl Digest for Md5 {
    type Word = u32;
    const START: &'static [u32] = &[0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
    const BLOCK: usize = 64;
    const LENGTH: usize = 16;
    fn count(bytes: u64) -> [u8; 16] {
        let mut out = [0; 16];
        out[8..].copy_from_slice(&(bytes << 3).to_le_bytes());
        out
    }
    fn store(word: u32, out: &mut Vec<u8>) {
        out.extend_from_slice(&word.to_le_bytes())
    }
    fn block(state: &mut [u32], data: &[u8]) {
        const TURN: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
        let [mut a, mut b, mut c, mut d] = [state[0], state[1], state[2], state[3]];
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => (b & c | !b & d, i),
                1 => (d & b | !d & c, (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), 7 * i % 16),
            };
            let k = ((i as f64 + 1.).sin().abs() * 4294967296.) as u32;
            let sum = a.wrapping_add(f).wrapping_add(k).wrapping_add(word32(data, g).swap_bytes());
            (a, d, c, b) = (d, c, b, b.wrapping_add(sum.rotate_left(TURN[i / 16][i % 4])));
        }
        add(state, &[a, b, c, d]);
    }
}

pub struct Sha1;
impl Digest for Sha1 {
    common!(u32, 64, 20, big);
    const START: &'static [u32] = &[0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    fn block(state: &mut [u32], data: &[u8]) {
        let mut w = [0; 80];
        for i in 0..80 {
            w[i] = if i < 16 { word32(data, i) } else { (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1) };
        }
        let [mut a, mut b, mut c, mut d, mut e] = [state[0], state[1], state[2], state[3], state[4]];
        for (i, w) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => (b & c | !b & d, 0x5a827999),
                1 => (b ^ c ^ d, 0x6ed9eba1),
                2 => (b & c | b & d | c & d, 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6u32),
            };
            let sum = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*w);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, sum);
        }
        add(state, &[a, b, c, d, e]);
    }
}

macro_rules! sha2 {
    ($name:ident, $word:ty, $block:literal, $length:literal, $rounds:literal, $k:ident, $turns:expr, $start:expr) => {
        pub struct $name;
        impl Digest for $name {
            common!($word, $block, $length, big);
            const START: &'static [$word] = &$start;
            fn block(state: &mut [$word], data: &[u8]) {
                const T: [u32; 12] = $turns;
                const SIZE: usize = std::mem::size_of::<$word>();
                let mut w = [0 as $word; $rounds];
                for i in 0..$rounds {
                    w[i] = if i < 16 {
                        <$word>::from_be_bytes(data[i * SIZE..(i + 1) * SIZE].try_into().unwrap())
                    } else {
                        let (x, y) = (w[i - 15], w[i - 2]);
                        let s0 = x.rotate_right(T[0]) ^ x.rotate_right(T[1]) ^ x >> T[2];
                        let s1 = y.rotate_right(T[3]) ^ y.rotate_right(T[4]) ^ y >> T[5];
                        w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1)
                    };
                }
                let mut v: [$word; 8] = state[..8].try_into().unwrap();
                for i in 0..$rounds {
                    let [a, b, c, _, e, f, g, h] = v;
                    let s1 = e.rotate_right(T[6]) ^ e.rotate_right(T[7]) ^ e.rotate_right(T[8]);
                    let one = h.wrapping_add(s1).wrapping_add(e & f ^ !e & g).wrapping_add($k[i]).wrapping_add(w[i]);
                    let s0 = a.rotate_right(T[9]) ^ a.rotate_right(T[10]) ^ a.rotate_right(T[11]);
                    let two = s0.wrapping_add(a & b ^ a & c ^ b & c);
                    v.rotate_right(1);
                    v[4] = v[4].wrapping_add(one);
                    v[0] = one.wrapping_add(two);
                }
                state.iter_mut().zip(v).for_each(|(s, v)| *s = s.wrapping_add(v));
            }
        }
    };
}
const T32: [u32; 12] = [7, 18, 3, 17, 19, 10, 6, 11, 25, 2, 13, 22];
const T64: [u32; 12] = [1, 8, 7, 19, 61, 6, 14, 18, 41, 28, 34, 39];
sha2!(Sha224, u32, 64, 28, 64, K32, T32, [0xc1059ed8, 0x367cd507, 0x3070dd17, 0xf70e5939, 0xffc00b31, 0x68581511, 0x64f98fa7, 0xbefa4fa4]);
sha2!(Sha256, u32, 64, 32, 64, K32, T32, [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19]);
sha2!(Sha384, u64, 128, 48, 80, K64, T64, [
    0xcbbb9d5dc1059ed8, 0x629a292a367cd507, 0x9159015a3070dd17, 0x152fecd8f70e5939, 0x67332667ffc00b31, 0x8eb44a8768581511, 0xdb0c2e0d64f98fa7, 0x47b5481dbefa4fa4]);
sha2!(Sha512, u64, 128, 64, 80, K64, T64, [
    0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1, 0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179]);

/// The parts of a context: count, state, block.
unsafe fn parts<'a, D: Digest>(c: *mut u8) -> (*mut u64, &'a mut [D::Word], &'a mut [u8]) {
    let state = c.add(8);
    let block = state.add(std::mem::size_of_val(D::START));
    (c as *mut u64, std::slice::from_raw_parts_mut(state as *mut D::Word, D::START.len()), std::slice::from_raw_parts_mut(block, D::BLOCK))
}

pub unsafe extern "C" fn start<D: Digest>(c: *mut u8) -> c_int {
    let (count, state, _) = parts::<D>(c);
    count.write_unaligned(0);
    state.copy_from_slice(D::START);
    1
}

pub unsafe extern "C" fn update<D: Digest>(c: *mut u8, data: *const c_void, len: u32) -> c_int {
    if len == 0 {
        return 1;
    }
    let (count, state, block) = parts::<D>(c);
    let mut data = std::slice::from_raw_parts(data as *const u8, len as usize);
    let used = (count.read_unaligned() % D::BLOCK as u64) as usize;
    count.write_unaligned(count.read_unaligned() + len as u64);
    if used > 0 {
        let n = data.len().min(D::BLOCK - used);
        block[used..used + n].copy_from_slice(&data[..n]);
        data = &data[n..];
        if used + n < D::BLOCK {
            return 1;
        }
        D::block(state, block);
    }
    let mut whole = data.chunks_exact(D::BLOCK);
    whole.by_ref().for_each(|b| D::block(state, b));
    block[..whole.remainder().len()].copy_from_slice(whole.remainder());
    1
}

pub unsafe extern "C" fn finish<D: Digest>(out: *mut u8, c: *mut u8) -> c_int {
    let (count, state, block) = parts::<D>(c);
    let bytes = count.read_unaligned();
    let used = (bytes % D::BLOCK as u64) as usize;
    let tail = D::BLOCK / 8;
    let mut last = block[..used].to_vec();
    last.push(0x80);
    while last.len() % D::BLOCK != D::BLOCK - tail {
        last.push(0);
    }
    last.extend_from_slice(&D::count(bytes)[16 - tail..]);
    last.chunks_exact(D::BLOCK).for_each(|b| D::block(state, b));
    let mut result = Vec::with_capacity(64);
    state.iter().for_each(|w| D::store(*w, &mut result));
    std::ptr::copy_nonoverlapping(result.as_ptr(), out, D::LENGTH);
    1
}

/// Everything at once. Without a place for the result a static one is used.
pub unsafe extern "C" fn whole<D: Digest>(data: *const c_void, len: u32, out: *mut u8) -> *mut u8 {
    static mut RESULT: [u8; 64] = [0; 64];
    let out = if out.is_null() { &raw mut RESULT as *mut u8 } else { out };
    let mut context = [0u64; 32];
    let c = context.as_mut_ptr() as *mut u8;
    start::<D>(c);
    update::<D>(c, data, len);
    finish::<D>(out, c);
    out
}

fn vec<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
    let (mut context, mut out) = ([0u64; 32], vec![0; D::LENGTH]);
    let c = context.as_mut_ptr() as *mut u8;
    unsafe {
        start::<D>(c);
        parts.iter().for_each(|p| { update::<D>(c, p.as_ptr() as *const c_void, p.len() as u32); });
        finish::<D>(out.as_mut_ptr(), c);
    }
    out
}

fn keyed<D: Digest>(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut block = if key.len() > D::BLOCK { vec::<D>(&[key]) } else { key.to_vec() };
    block.resize(D::BLOCK, 0);
    let pad = |x: u8| block.iter().map(|b| b ^ x).collect::<Vec<_>>();
    let inner = vec::<D>(&[&pad(0x36), data]);
    vec::<D>(&[&pad(0x5c), &inner])
}

/// `CCHmac(algorithm, key, key length, data, length, result)`
pub unsafe extern "C" fn hmac(algorithm: u32, key: *const u8, key_len: usize, data: *const u8, len: usize, out: *mut u8) {
    let bytes = |p: *const u8, n: usize| if n == 0 { &[][..] } else { std::slice::from_raw_parts(p, n) };
    let (key, data) = (bytes(key, key_len), bytes(data, len));
    let result = match algorithm {
        0 => keyed::<Sha1>(key, data),
        1 => keyed::<Md5>(key, data),
        2 => keyed::<Sha256>(key, data),
        3 => keyed::<Sha384>(key, data),
        4 => keyed::<Sha512>(key, data),
        5 => keyed::<Sha224>(key, data),
        _ => return,
    };
    std::ptr::copy_nonoverlapping(result.as_ptr(), out, result.len());
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hex(b: &[u8]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }
    #[test]
    fn known_results() {
        assert_eq!(hex(&vec::<Md5>(&[b"abc"])), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(hex(&vec::<Sha1>(&[b"abc"])), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex(&vec::<Sha224>(&[b"abc"])), "23097d223405d8228642a477bda255b32aadbce4bda0b3f7e36c9da7");
        assert_eq!(hex(&vec::<Sha256>(&[b"a", b"", b"bc"])), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(hex(&vec::<Sha384>(&[b"abc"])).starts_with("cb00753f45a35e8bb5a03d699ac65007272c32ab0eded163"));
        assert!(hex(&vec::<Sha512>(&[b"abc"])).starts_with("ddaf35a193617abacc417349ae20413112e6fa4e89a97ea2"));
        assert_eq!(hex(&keyed::<Sha256>(b"key", b"The quick brown fox jumps over the lazy dog")), "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8");
    }
    #[test]
    fn pieces_make_no_difference() {
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7) as u8).collect();
        for n in [1, 55, 56, 63, 64, 65, 111, 112, 127, 128, 129, 1000] {
            let d = &data[..n];
            for at in [0, 1, n / 2, n] {
                assert_eq!(vec::<Sha256>(&[d]), vec::<Sha256>(&[&d[..at], &d[at..]]));
                assert_eq!(vec::<Sha512>(&[d]), vec::<Sha512>(&[&d[..at], &d[at..]]));
                assert_eq!(vec::<Md5>(&[d]), vec::<Md5>(&[&d[..at], &d[at..]]));
            }
        }
        assert_eq!(hex(&vec::<Sha1>(&[&[b'a'; 1000]])), "291e9a6c66994949b57ba5e650361e98fc36b1ba");
    }
}
