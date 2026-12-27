use libnoise::{public, Broken, Channel, Handshake, MESSAGE, TAG};

const KIND: &str = "Noise_XX_25519_ChaChaPoly_SHA256";
const ABOUT: &[u8] = b"forger 35";

fn pair() -> (Handshake, Handshake) {
    (Handshake::new(true, [1; 32], [2; 32], ABOUT), Handshake::new(false, [3; 32], [4; 32], ABOUT))
}

fn joined() -> (Channel, Channel) {
    let (mut a, mut b) = pair();
    b.read(&a.write(b"").unwrap()).unwrap();
    a.read(&b.write(b"").unwrap()).unwrap();
    b.read(&a.write(b"").unwrap()).unwrap();
    (a.finish().unwrap(), b.finish().unwrap())
}

fn other(calls: bool) -> snow::HandshakeState {
    let b = snow::Builder::new(KIND.parse().unwrap()).local_private_key(&[9; 32]).prologue(ABOUT);
    if calls { b.build_initiator().unwrap() } else { b.build_responder().unwrap() }
}

#[test]
fn talks_to_another_implementation_in_both_roles() {
    for calls in [true, false] {
        let mut ours = Handshake::new(calls, [5; 32], [6; 32], ABOUT);
        let mut theirs = other(!calls);
        let mut buf = vec![0; MESSAGE];
        for round in 0..3u8 {
            let text = [round; 21];
            if ours.writes() {
                let n = theirs.read_message(&ours.write(&text).unwrap(), &mut buf).unwrap();
                assert_eq!(&buf[..n], text);
            } else {
                let n = theirs.write_message(&text, &mut buf).unwrap();
                assert_eq!(ours.read(&buf[..n]).unwrap(), text);
            }
        }
        assert!(ours.done());
        assert_eq!(ours.theirs(), Some(&public(&[9; 32])));
        assert_eq!(theirs.get_remote_static().unwrap(), public(&[5; 32]));
        let hash = theirs.get_handshake_hash().to_vec();
        let mut ours = ours.finish().unwrap();
        assert_eq!(ours.hash()[..], hash[..]);
        let mut theirs = theirs.into_transport_mode().unwrap();
        for n in [0, 1, 63, 64, 65, 5000, MESSAGE - TAG] {
            let text: Vec<u8> = (0..n).map(|i| (i * 7) as u8).collect();
            let got = theirs.read_message(&ours.seal(&text).unwrap(), &mut buf).unwrap();
            assert_eq!(buf[..got], text[..]);
            let got = theirs.write_message(&text, &mut buf).unwrap();
            assert_eq!(ours.open(&buf[..got]).unwrap(), text);
        }
    }
}

#[test]
fn every_changed_byte_of_the_beginning_is_noticed() {
    // Message, byte. What the first one says is only proven by the second.
    for at in 0..3 {
        let mut i = 0;
        loop {
            let (mut a, mut b) = pair();
            let bent = |n: usize, mut m: Vec<u8>| {
                if n == at && i < m.len() {
                    m[i] ^= 1;
                }
                m
            };
            let length = [32 + 2, 32 + 48 + TAG + 2, 48 + TAG + 2][at];
            if i >= length {
                break;
            }
            let mut talk = || -> Result<(), Broken> {
                let m = bent(0, a.write(b"hi")?);
                b.read(&m)?;
                let m = bent(1, b.write(b"hi")?);
                a.read(&m)?;
                let m = bent(2, a.write(b"hi")?);
                b.read(&m)?;
                Ok(())
            };
            assert_eq!(talk(), Err(Broken), "message {at} byte {i}");
            i += 1;
        }
    }
}

#[test]
fn both_have_to_agree_on_what_it_is_about() {
    let mut a = Handshake::new(true, [1; 32], [2; 32], b"one");
    let mut b = Handshake::new(false, [3; 32], [4; 32], b"two");
    b.read(&a.write(b"").unwrap()).unwrap();
    assert_eq!(a.read(&b.write(b"").unwrap()), Err(Broken));
    // Nothing goes on after that.
    assert_eq!(a.write(b""), Err(Broken));
    assert!(a.finish().is_err());
}

#[test]
fn messages_cannot_be_changed_repeated_swapped_or_sent_back() {
    let (mut a, mut b) = joined();
    let first = a.seal(b"first").unwrap();
    for i in 0..first.len() {
        let mut bent = first.clone();
        bent[i] ^= 0x80;
        assert!(joined().1.open(&bent).is_err());
    }
    let second = a.seal(b"second").unwrap();
    assert!(joined().1.open(&second).is_err());
    assert!(a.open(&first).is_err());
    assert_eq!(b.open(&first).unwrap(), b"first");
    assert!(b.open(&first).is_err());
}

#[test]
fn weak_keys_and_short_messages_are_refused() {
    let (_, mut b) = pair();
    b.read(&[0; 32]).unwrap();
    assert_eq!(b.write(b""), Err(Broken));
    for n in 0..32 {
        assert_eq!(pair().1.read(&vec![7; n]), Err(Broken));
    }
    assert!(joined().0.open(&[0; TAG - 1]).is_err());
    assert!(joined().0.seal(&vec![0; MESSAGE - TAG + 1]).is_err());
}

#[test]
fn nobody_speaks_out_of_turn() {
    let (mut a, mut b) = pair();
    assert_eq!(b.write(b""), Err(Broken));
    let m = a.write(b"").unwrap();
    assert_eq!(a.write(b""), Err(Broken));
    b.read(&m).unwrap();
    assert!(b.finish().is_err());
}
