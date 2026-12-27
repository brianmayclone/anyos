use libassist::relay::{decode, encode, piece, Event, Events, Inbox, Outbox, PIECE};

#[test]
fn bytes_become_text_and_back() {
    for n in 0..70 {
        let bytes: Vec<u8> = (0..n).map(|i| (i * 37 + 200) as u8).collect();
        assert_eq!(decode(&encode(&bytes)), Some(bytes));
    }
    assert_eq!(encode(b"\xfb\xff\x00a"), "-_8AYQ");
    for bad in ["A", "AAAAA", "AB", "AA==", "A+AA", "ä"] {
        assert_eq!(decode(bad), None, "{bad}");
    }
}

#[test]
fn pieces_arrive_in_their_order_and_once() {
    let bytes: Vec<u8> = (0..PIECE * 3 + 5).map(|i| (i % 253) as u8).collect();
    let mut out = Outbox::default();
    let mut all = out.pieces(&bytes);
    assert_eq!((all.len(), all[3].0.as_str()), (4, "p00000004"));
    all.extend(out.pieces(b"end"));
    let mut inbox = Inbox::default();
    let mut got = vec![];
    // As after an interruption: again, and in another order.
    for i in [1, 0, 0, 1, 4, 2, 3, 4] {
        got.extend(inbox.take(&all[i].0, &all[i].1).unwrap());
    }
    assert_eq!(got, [&bytes[..], b"end"].concat());
    for (name, text) in [("6", "AA"), ("p6", "AA"), ("p+0000006", "AA"), ("p00000006", "!"), (&piece(200)[..], "AA")] {
        assert_eq!(inbox.take(name, text), None, "{name}");
    }
    assert_eq!(inbox.take("p00000006", &"A".repeat(PIECE * 2)), None);
}

#[test]
fn events_of_the_relay() {
    let text = concat!(
        "event: put\ndata: {\"path\":\"/\",\"data\":{\"r1\":{\"p00000001\":\"AA\",\"p00000002\":\"BB\"},\"n\":5}}\n\n",
        "event: keep-alive\ndata: null\n\n",
        "event: put\r\ndata: {\"path\":\"/r1/p00000003\",\"data\":\"CC\"}\r\n\r\n",
        "event: put\ndata: {\"path\":\"/r1/p00000001\",\"data\":null}\n\n",
        "event: patch\ndata: {\"path\":\"/r1\",\"data\":{\"p00000002\":null,\"p00000004\":\"DD\"}}\n\n",
        "event: cancel\ndata: null\n\n",
    );
    let pair = |p: &str, t: &str| (p.to_string(), t.to_string());
    let expected = vec![
        Event::Texts(vec![pair("/r1/p00000001", "AA"), pair("/r1/p00000002", "BB")]),
        Event::Alive,
        Event::Texts(vec![pair("/r1/p00000003", "CC")]),
        Event::Texts(vec![]),
        Event::Texts(vec![pair("/r1/p00000004", "DD")]),
        Event::Over,
    ];
    for size in [1, 7, 10_000] {
        let mut events = Events::default();
        let got: Vec<Event> = text.as_bytes().chunks(size).flat_map(|c| events.feed(c).unwrap()).collect();
        assert_eq!(got, expected);
    }
}

#[test]
fn nonsense_from_the_relay_ends_it() {
    let deep = format!("{{\"path\":\"/\",\"data\":{}", "{\"a\":".repeat(5000));
    for data in ["", "{", "[]", "{\"data\":\"A\"}", "{\"path\":\"/\",\"data\":\"\\n\"}", "{\"path\":\"/\"} x", &deep] {
        assert_eq!(Events::default().feed(format!("event: put\ndata: {data}\n\n").as_bytes()), None, "{data:.40}");
    }
    let mut events = Events::default();
    assert!((0..20).any(|_| events.feed(&[b'a'; 1 << 20]).is_none()));
}
