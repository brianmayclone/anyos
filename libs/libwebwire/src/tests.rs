use crate::*;
use alloc::{string::String, vec, vec::Vec};

fn open() -> Request {
    Open { width: 800, height: 600, scale: 1500, background: 0xffff_ffff }.into()
}

#[test]
fn messages_survive_the_way_in_any_pieces() {
    let script = RunScript { source: "1 + 'ü'".into() };
    let sent: Vec<Request> = vec![
        Hello { version: VERSION }.into(),
        open(),
        Scroll { x: -5, y: 70_000, relative: true }.into(),
        script.into(),
        Close {}.into(),
    ];
    let bytes: Vec<u8> = sent
        .iter()
        .enumerate()
        .flat_map(|(task, message)| message.frame(7, task as u32, 0).bytes().unwrap())
        .collect();
    for piece in [1, 3, 16, 17, bytes.len()] {
        let mut frames = Frames::default();
        let mut got = Vec::new();
        for part in bytes.chunks(piece) {
            frames.add(part);
            while let Some(frame) = frames.next().unwrap() {
                assert_eq!((frame.view, frame.task), (7, got.len() as u32));
                got.push(Request::read(&frame).unwrap().unwrap());
            }
        }
        assert_eq!(got, sent);
    }
}

#[test]
fn reports_survive_the_way() {
    let state = State {
        address: "https://example.test/".into(),
        title: "Tïtle".into(),
        progress: 1000,
        back: true,
        forward: false,
        scroll_x: 0,
        scroll_y: -3,
        content_width: 800,
        content_height: 90_000,
    };
    let changed = vec![Rect { x: 1, y: 2, width: 3, height: 4 }, Rect { x: 5, y: 6, width: 7, height: 8 }];
    for report in [Report::from(state), Picture { memory: 1, number: 2, changed }.into(), Unsupported {}.into()] {
        assert_eq!(Report::read(&report.frame(1, 2, ANSWER)), Ok(Some(report)));
    }
}

#[test]
fn a_wrong_length_ends_the_connection() {
    let mut frames = Frames::default();
    let mut bytes = open().frame(1, 0, 0).bytes().unwrap();
    bytes[..4].copy_from_slice(&(LONGEST as u32 + 1).to_le_bytes());
    frames.add(&bytes);
    assert_eq!(frames.next(), Err(Broken));
    let long = Frame { kind: 1, flags: 0, view: 0, task: 0, content: vec![0; LONGEST + 1] };
    assert_eq!(long.bytes(), None);
}

#[test]
fn every_shortened_message_is_an_error() {
    let state = LoadText { text: "<p>".into(), base: "https://example.test/".into(), mime: "text/html".into() };
    let whole = Request::from(state).frame(1, 0, 0);
    for length in 0..whole.content.len() {
        let short = Frame { content: whole.content[..length].to_vec(), ..whole.clone() };
        assert_eq!(Request::read(&short), Err(Broken), "{length}");
    }
}

#[test]
fn wrong_values_are_errors_and_unknown_kinds_are_not() {
    let frame = |kind, content: &[u32]| Frame {
        kind,
        flags: 0,
        view: 1,
        task: 0,
        content: content.iter().flat_map(|word| word.to_le_bytes()).collect(),
    };
    // Neither yes nor no
    assert_eq!(Request::read(&frame(7, &[0, 0, 2])), Err(Broken));
    // Four thousand million places without content
    assert_eq!(Report::read(&frame(4, &[1, 1, u32::MAX])), Err(Broken));
    // Text that is not UTF-8
    assert_eq!(Request::read(&frame(8, &[4, u32::MAX])), Err(Broken));
    assert_eq!(Request::read(&frame(999, &[1])), Ok(None));
    // A newer version adds something to the end
    assert_eq!(Request::read(&frame(1, &[1, 5])), Ok(Some(Hello { version: 1 }.into())));
}

#[test]
fn numbers_are_unique_and_the_header_for_c_has_them() {
    let header: String = include_str!("../include/webwire.h").into();
    let value = |name: &str| {
        let line = header.lines().find(|line| line.split_whitespace().nth(1) == Some(name));
        let word = line.and_then(|line| line.split_whitespace().nth(2)).unwrap_or_else(|| panic!("{name} is missing"));
        word.trim_end_matches('u').parse::<usize>().unwrap()
    };
    assert_eq!(value("WEBWIRE_VERSION"), VERSION as usize);
    assert_eq!(value("WEBWIRE_HEADER"), HEADER);
    assert_eq!(value("WEBWIRE_LONGEST"), LONGEST);
    assert_eq!(value("WEBWIRE_ANSWER"), ANSWER as usize);
    for (side, kinds) in [("REQUEST", Request::KINDS), ("REPORT", Report::KINDS)] {
        for (at, (name, number)) in kinds.iter().enumerate() {
            assert!(kinds[..at].iter().all(|(_, other)| other != number), "{number} twice");
            let mut full = alloc::format!("WEBWIRE_{side}");
            for letter in name.chars() {
                if letter.is_uppercase() {
                    full.push('_');
                }
                full.push(letter.to_ascii_uppercase());
            }
            assert_eq!(value(&full), usize::from(*number), "{full}");
        }
    }
}
