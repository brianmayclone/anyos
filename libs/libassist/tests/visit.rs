//! Two computers from the ticket number to the end, without a network.
use libassist::{
    link::{Link, Lost, MOST},
    message::{Answer, Device, Phase, Request, Thing, Wireless, LEVEL},
    pairing::{Attempts, Developer, Fresh, Paired, Tester, Wrong},
    permit::{Permit, Purpose},
    ticket::Ticket,
};

const RUN: &[u8] = b"sixteen bytes :)";
const PLACE: [u8; 16] = [9; 16];

fn fresh(n: u8) -> Fresh {
    Fresh { own: [n; 32], once: [n + 1; 32], scalar: [n + 2; 64] }
}

/// `change` is somebody in between, with the number of the message.
fn pair(one: &str, two: &str, change: impl Fn(u8, &mut Vec<u8>)) -> Result<(Paired, Paired), (&'static str, Wrong)> {
    let (one, two) = (Ticket::read(one).unwrap(), Ticket::read(two).unwrap());
    let (mut tester, mut m) = Tester::new(&one, RUN, fresh(10));
    change(1, &mut m);
    let (developer, mut m) = Developer::new(&two, RUN, &m, fresh(20)).map_err(|e| ("developer", e))?;
    change(2, &mut m);
    let mut m = tester.answer(&m).map_err(|e| ("tester", e))?;
    change(3, &mut m);
    let (b, mut m) = developer.finish(&m, PLACE).map_err(|e| ("developer", e))?;
    change(4, &mut m);
    Ok((tester.finish(&m).map_err(|e| ("tester", e))?, b))
}

#[test]
fn the_same_number_connects() {
    let (a, b) = pair("1234 5678 9012", "123456789012", |_, _| {}).unwrap();
    assert_eq!(a, Paired { theirs: libnoise::public(&[20; 32]), place: PLACE });
    assert_eq!(b, Paired { theirs: libnoise::public(&[10; 32]), place: PLACE });
}

#[test]
fn the_developer_notices_every_wrong_number() {
    for wrong in ["1234 5678 9013", "1234 6678 9012"] {
        assert_eq!(pair("1234 5678 9012", wrong, |_, _| {}), Err(("developer", Wrong::Number)));
    }
}

#[test]
fn nothing_can_be_changed_in_between() {
    for message in 1..=4 {
        // The first, the middle and the last byte.
        for part in 0..3 {
            let result = pair("1234 5678 9012", "1234 5678 9012", |n, m| {
                if n == message {
                    let at = part * (m.len() - 1) / 2;
                    m[at] ^= 1;
                }
            });
            assert!(result.is_err(), "message {message} part {part}");
        }
        assert!(pair("1234 5678 9012", "1234 5678 9012", |n, m| if n == message { m.clear() }).is_err());
    }
}

#[test]
fn a_ticket_ends_after_its_guesses_and_after_its_use() {
    let mut a = Attempts::new();
    for _ in 0..Attempts::WRONG {
        assert!(a.begin());
        a.end(false);
    }
    assert!(!a.open() && !a.begin());
    // A run that began in time does not count any more.
    assert!(!a.end(true));

    let mut a = Attempts::new();
    assert!(a.begin() && a.begin());
    assert!(a.end(true));
    assert!(!a.open());
    assert!(!a.end(true), "two computers cannot use one ticket");

    let mut a = Attempts::new();
    assert_eq!((0..100).filter(|_| a.begin()).count(), Attempts::BEGUN as usize);
}

fn links(known: u8) -> (Link, Link) {
    let key = libnoise::public;
    (Link::new(true, [1; 32], [2; 32], key(&[3; 32])), Link::new(false, [3; 32], [4; 32], key(&[known; 32])))
}
fn pass(a: &mut Link, b: &mut Link) -> Result<(Vec<Vec<u8>>, Vec<Vec<u8>>), Lost> {
    let (mut at_a, mut at_b) = (vec![], vec![]);
    loop {
        let (x, y) = (a.take(), b.take());
        if x.is_empty() && y.is_empty() {
            return Ok((at_a, at_b));
        }
        for part in x.chunks(1000) {
            at_b.extend(b.receive(part)?);
        }
        for part in y.chunks(1000) {
            at_a.extend(a.receive(part)?);
        }
    }
}

#[test]
fn messages_arrive_whole() {
    let (mut a, mut b) = links(1);
    assert_eq!(a.send(b"early"), Err(Lost::Broken));
    pass(&mut a, &mut b).unwrap();
    assert!(a.ready() && b.ready());
    let long = vec![7; 300_000];
    b.send(&long).unwrap();
    b.send(b"").unwrap();
    a.send(b"x").unwrap();
    assert_eq!(pass(&mut a, &mut b).unwrap(), (vec![long, vec![]], vec![vec![b'x']]));
    assert_eq!(a.send(&vec![0; MOST + 1]), Err(Lost::Broken));
}

#[test]
fn others_and_changes_end_the_connection() {
    let (mut a, mut b) = links(5);
    assert_eq!(pass(&mut a, &mut b), Err(Lost::Stranger));
    assert!(!b.ready());
    assert_eq!(b.receive(b""), Err(Lost::Stranger));

    let (mut a, mut b) = links(1);
    pass(&mut a, &mut b).unwrap();
    a.send(b"load").unwrap();
    let sent = a.take();
    let mut bad = sent.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert_eq!(b.receive(&bad), Err(Lost::Broken));

    // The same bytes a second time.
    let (mut a, mut b) = links(1);
    pass(&mut a, &mut b).unwrap();
    a.send(b"load").unwrap();
    let sent = a.take();
    assert_eq!(b.receive(&sent).unwrap().len(), 1);
    assert_eq!(b.receive(&sent), Err(Lost::Broken));
}

fn requests() -> Vec<Request> {
    let mut all = vec![
        Request::Devices,
        Request::Config([0, 31, 3]),
        Request::Table(*b"SSDT", 4),
        Request::Log(u64::MAX),
        Request::Load { permit: vec![1], signature: vec![2; 384], driver: vec![3; 5000] },
        Request::Status,
        Request::Unload("card-reader".into()),
        Request::Restart,
        Request::Graphics("i915".into()),
        Request::Results(vec![(Thing::Pci([0, 31, 6]), true), (Thing::Usb([0x138a, 0x97]), false), (Thing::Port(9), false), (Thing::Pointer, true)]),
        Request::Results(vec![]),
        Request::Wifi(true), Request::Computer, Request::Keep { permit: vec![1], signature: vec![2; 3], driver: vec![4; 5] },
        Request::Wifi(false),
        Request::End,
    ];
    all.extend(Phase::ALL.map(|p| Request::Say(p, (p as u8 % 2 == 0).then_some(500))));
    all
}
fn answers() -> Vec<Answer> {
    let device = Device { at: [0, 2, 0], vendor: 0x8086, device: 0x24fd, subsystem: [1, 2], class: [2, 0x80, 0, 0x78], holder: "iwl".into() };
    vec![
        Answer::Hello { version: "0.5.1".into(), kernel: "abc".into(), visit: Some([5; 16]), crashed: Some("card".into()), level: 0 },
        Answer::Hello { version: "".into(), kernel: "".into(), visit: None, crashed: None, level: 0 },
        Answer::Devices { pci: vec![device.clone(), device], usb: vec!["ü".into()] },
        Answer::Bytes(vec![0; 256]),
        Answer::Log(12, "text\n".into()),
        Answer::Status { state: "running".into(), why: "".into(), printed: "1".into() },
        Answer::Done,
        Answer::Refused("no".into()),
        Answer::Wifi(Wireless::Never), Answer::Computer([5; 16], 1),
        Answer::Wifi(Wireless::NotNow),
        Answer::End,
    ]
}

#[test]
fn messages_come_back_the_same_and_only_whole() {
    for r in requests() {
        let bytes = r.write();
        assert_eq!(Request::read(&bytes), Ok(r));
        (0..bytes.len()).for_each(|n| assert!(Request::read(&bytes[..n]).is_err()));
        assert!(Request::read(&[&bytes[..], &[0]].concat()).is_err());
    }
    for a in answers() {
        let bytes = a.write();
        assert_eq!(Answer::read(&bytes), Ok(a));
        (0..bytes.len()).for_each(|n| assert!(Answer::read(&bytes[..n]).is_err()));
        assert!(Answer::read(&[&bytes[..], &[0]].concat()).is_err());
    }
}

/// Versions up to 0.5.7339 say nothing about what they can do.
#[test]
fn an_app_tells_what_it_can_do() {
    let hello = |level| Answer::Hello { version: "0.5.7339".into(), kernel: "abc".into(), visit: None, crashed: None, level };
    let (old, new) = (hello(0).write(), hello(LEVEL).write());
    assert_eq!(new, [&old[..], &[LEVEL]].concat());
    assert_eq!((Answer::read(&old), Answer::read(&new)), (Ok(hello(0)), Ok(hello(LEVEL))));
    assert!(Answer::read(&[&new[..], &[1]].concat()).is_err());
}

#[test]
fn unknown_requests_and_forbidden_tables_are_refused() {
    assert!(Request::read(&[11]).is_err());
    assert!(Request::read(&[9, 10, 0]).is_err());
    assert!(Request::read(&[13, 2]).is_err() && Answer::read(&[9, 5]).is_err());
    assert!(Request::read(&[12, 1, 0, 5, 1]).is_err());
    let many = [&[12, 101, 0][..], &[4, 1].repeat(101)].concat();
    assert!(Request::read(&many).is_err());
    // It holds the product key of Windows.
    assert!(Request::read(&Request::Table(*b"MSDM", 0).write()).is_err());
    // A length without content reserves nothing.
    assert!(Answer::read(&[3, 255, 255, 255, 255]).is_err());
}

#[test]
fn a_permit_has_exactly_one_text() {
    let permit = Permit { purpose: Purpose::Visit { number: [1; 16], kernel: "98f09a051+abc".into() }, name: "card-reader".into(), at: (2, 0x1f, 7), vendor: 0x10ec, device: 0x525a, sum: [0xab; 32] };
    let text = permit.text();
    assert_eq!(Permit::parse(text.as_bytes()), Some(permit.clone()));
    for bad in [
        text.replace("v1", "v2"),
        text.replace("abab", "ABAB"),
        text.replace('\n', "\r\n"),
        text.replace("name card", "name  card"),
        text.replace("10ec525a", "+0ec525a"),
        text.replace("card-reader", "../card"),
        text.trim_end().into(),
        format!("{text}\n"),
        format!("{text}more 1\n"),
    ] {
        assert_eq!(Permit::parse(bad.as_bytes()), None, "{bad}");
    }
    // A name cannot bring lines of its own.
    let odd = Permit { name: "a\nkernel b".into(), ..permit };
    assert_eq!(Permit::parse(odd.text().as_bytes()), None);
}
