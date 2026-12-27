use libnoise::stream::{Stream, Wrong};
use libnoise::{password, public};

fn ends(theirs: &[u8]) -> (Stream, Stream) {
    (Stream::new(true, [1; 32], [2; 32], b"FORG35"), Stream::new(false, [3; 32], [4; 32], theirs))
}

/// Pass everything on in parts of this size.
fn pass(a: &mut Stream, b: &mut Stream, size: usize) -> Result<(Vec<u8>, Vec<u8>), Wrong> {
    let (mut at_a, mut at_b) = (vec![], vec![]);
    while !a.out.is_empty() || !b.out.is_empty() {
        for part in std::mem::take(&mut a.out).chunks(size) {
            at_b.extend(b.receive(part)?);
        }
        for part in std::mem::take(&mut b.out).chunks(size) {
            at_a.extend(a.receive(part)?);
        }
    }
    Ok((at_a, at_b))
}

#[test]
fn everything_arrives_however_the_network_cuts_it() {
    let long: Vec<u8> = (0..70_000).map(|i| (i % 251) as u8).collect();
    for size in [1, 2, 3, 17, 1000, 1 << 20] {
        let (mut a, mut b) = ends(b"FORG35");
        // Both speak before they know each other.
        a.send(b"hello").unwrap();
        b.send(&long).unwrap();
        assert!(a.theirs().is_none());
        let (at_a, at_b) = pass(&mut a, &mut b, size).unwrap();
        assert_eq!((at_a, at_b), (long.clone(), b"hello".to_vec()));
        assert_eq!(a.theirs(), Some(&public(&[3; 32])));
        assert_eq!(b.theirs(), Some(&public(&[1; 32])));
        a.send(&long).unwrap();
        assert!(!a.out.windows(16).any(|w| w == &long[..16]));
        assert_eq!(pass(&mut a, &mut b, size).unwrap().1, long);
    }
}

#[test]
fn strangers_are_noticed_at_once() {
    let (mut a, mut b) = ends(b"FORG34");
    assert_eq!(pass(&mut a, &mut b, 100), Err(Wrong::Stranger));
    let (_, mut b) = ends(b"FORG35");
    assert_eq!(b.receive(b"GET / HTTP/1.1\r\n"), Err(Wrong::Stranger));
    assert_eq!(b.receive(b"FORG35"), Err(Wrong::Stranger));
    assert_eq!(b.send(b"x"), Err(Wrong::Stranger));
}

#[test]
fn long_pieces_are_refused_before_they_arrive() {
    let (_, mut b) = ends(b"FORG35");
    assert_eq!(b.receive(b"FORG35\xff\xff"), Err(Wrong::Broken));
    let (mut a, mut b) = ends(b"FORG35");
    pass(&mut a, &mut b, 100).unwrap();
    assert_eq!(b.receive(b"\xff\xff"), Err(Wrong::Broken));
}

#[test]
fn noise_from_the_network_never_crashes_it() {
    let mut seed = 7u32;
    for _ in 0..3000 {
        let (mut a, mut b) = ends(b"FORG35");
        pass(&mut a, &mut b, 100).unwrap();
        a.send(b"some words").unwrap();
        let mut bytes = std::mem::take(&mut a.out);
        for _ in 0..3 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let at = seed as usize % bytes.len();
            bytes[at] = (seed >> 24) as u8;
        }
        // Nothing wrong ever comes out.
        if let Ok(plain) = b.receive(&bytes) {
            assert!(plain.is_empty() || plain == b"some words");
        }
    }
}

#[test]
fn passwords_are_slow_and_only_the_right_one_fits() {
    // RFC 7914, section 11.
    assert_eq!(password::slow(b"passwd", b"salt", 1)[..8], [0x55, 0xac, 0x04, 0x6e, 0x56, 0xe3, 0x08, 0x9f]);
    assert_eq!(password::slow(b"Password", b"NaCl", 80000)[..8], [0x4d, 0xdc, 0xd8, 0xf6, 0x0b, 0x98, 0xbe, 0x21]);
    let salt = [8; 16];
    let proof = password::prove("Eikdal", &salt, password::LEAST).unwrap();
    let kept = password::keep(&proof);
    assert!(password::fits(&kept, &proof));
    assert!(!password::fits(&kept, &password::prove("eikdal", &salt, password::LEAST).unwrap()));
    assert!(!password::fits(&kept, &password::prove("Eikdal", &[9; 16], password::LEAST).unwrap()));
    // What was kept opens nothing.
    assert!(!password::fits(&kept, &kept));
    assert_eq!(password::prove("Eikdal", &salt, 1), None);
    assert_eq!(password::prove("Eikdal", &salt, u32::MAX), None);
    let start = std::time::Instant::now();
    password::prove("Eikdal", &salt, password::ROUNDS).unwrap();
    println!("a proof takes {:?}", start.elapsed());
}
