//! Run independently with rustc --edition 2021 --test src/protocol.rs.
use super::*;
use alloc::vec;

#[derive(Default)]
struct Mock {
    input: Vec<u8>,
    read: usize,
    writes: Vec<Vec<u8>>,
    tls: bool,
    fail_tls: bool,
}

impl Link for Mock {
    fn read_exact(&mut self, data: &mut [u8]) -> bool {
        let Some(s) = self.input.get(self.read..self.read + data.len()) else {
            return false;
        };
        data.copy_from_slice(s);
        self.read += data.len();
        true
    }
    fn write_all(&mut self, data: &[u8]) -> bool {
        assert!(self.tls || self.writes.is_empty());
        assert!(data.len() <= MAX_PACKET);
        self.writes.push(data.to_vec());
        true
    }
    fn start_tls(&mut self) -> bool {
        assert_eq!(self.writes.len(), 1);
        assert_eq!(self.writes[0][11], 2);
        assert_eq!(self.writes[0][13..], [8, 0, 1, 0, 0, 0]);
        self.tls = !self.fail_tls;
        self.tls
    }
}

fn request(protocols: u8) -> Mock {
    Mock {
        input: vec![
            3, 0, 0, 19, 14, 0xe0, 0, 0, 0, 0, 0, 1, 0, 8, 0, protocols, 0, 0, 0,
        ],
        ..Mock::default()
    }
}

fn mcs(input: &mut Vec<u8>, body: &[u8]) {
    input.extend_from_slice(&[3, 0]);
    input.extend_from_slice(&((body.len() + 7) as u16).to_be_bytes());
    input.extend_from_slice(&[2, 0xf0, 0x80]);
    input.extend_from_slice(body);
}

fn global_packet(input: &mut Vec<u8>, data: &[u8]) {
    let mut packet = vec![0x64, 0, CLIENT_ID, 3, 0xeb, 0x70];
    packet.extend_from_slice(&(0x8000 | data.len() as u16).to_be_bytes());
    packet.extend_from_slice(data);
    mcs(input, &packet);
}

fn data_packet(kind: u8, payload: &[u16]) -> Vec<u8> {
    let mut packet = Vec::new();
    let n = payload.len() as u16 * 2;
    words(
        &mut packet,
        &[18 + n, 0x17, USER, SERVER, 1, 0x100, n, kind as u16, 0],
    );
    words(&mut packet, payload);
    packet
}

fn handshake(secret: &[u16]) -> Mock {
    let mut peer = request(3);
    let input = &mut peer.input;
    let mut blocks = Vec::new();
    words(&mut blocks, &[0xc001, 146, 4, 8]);
    blocks.resize(140, 0);
    words(
        &mut blocks,
        &[24, 9, 2, 0xc002, 12, 0, 0, 0, 0, 0xc003, 20, 1, 0],
    );
    blocks.extend_from_slice(b"rdpdr\0\0\0\0\0\0\0");
    let mut gcc = vec![
        0,
        5,
        0,
        0x14,
        0x7c,
        0,
        1,
        0x80,
        14 + blocks.len() as u8,
        0,
        8,
        0,
        0x10,
        0,
        1,
        0xc0,
        0,
        b'D',
        b'u',
        b'c',
        b'a',
        0x80,
        blocks.len() as u8,
    ];
    gcc.extend_from_slice(&blocks);
    let mut connect = vec![4, 1, 1, 4, 1, 1, 1, 1, 0xff];
    for _ in 0..3 {
        connect.extend_from_slice(&[
            0x30, 26, 2, 1, 34, 2, 1, 2, 2, 1, 0, 2, 1, 1, 2, 1, 0, 2, 1, 1, 2, 3, 0, 0xff, 0xf8,
            2, 1, 2,
        ]);
    }
    connect.extend_from_slice(&[4, 0x81, gcc.len() as u8]);
    connect.extend_from_slice(&gcc);
    let mut initial = vec![0x7f, 0x65, 0x82];
    initial.extend_from_slice(&(connect.len() as u16).to_be_bytes());
    initial.extend_from_slice(&connect);
    mcs(input, &initial);
    mcs(input, &[4, 1, 0, 1, 0]);
    mcs(input, &[0x28]);
    for id in 0xeb..=0xed {
        mcs(input, &[0x38, 0, CLIENT_ID, 3, id]);
    }
    let mut info = Vec::new();
    words(
        &mut info,
        &[
            0x40,
            0,
            0,
            0,
            0x18,
            0,
            0,
            2,
            secret.len() as u16 * 2,
            0,
            0,
            0,
            0x00e4,
            0,
        ],
    );
    words(&mut info, secret);
    words(&mut info, &[0, 0, 0]);
    global_packet(input, &info);

    let mut confirm = Vec::new();
    words(
        &mut confirm,
        &[
            72, 0x13, USER, SERVER, 1, SERVER, 0, 56, 2, 0, 1, 24, 1, 3, 0x200, 0, 0, 0x404, 0, 0,
            0, 1, 2, 28, 32, 1, 1, 1, 800, 600, 0, 1, 1, 0, 1, 0,
        ],
    );
    global_packet(input, &confirm);
    let mut tail = data_packet(31, &[1, SERVER]);
    tail.extend(data_packet(20, &[4, 0, 0, 0]));
    tail.extend(data_packet(20, &[1, 0, 0, 0]));
    tail.extend(data_packet(39, &[0, 0, 3, 0x32]));
    global_packet(input, &tail);
    peer
}

fn active() -> Session {
    let mut mock = handshake(&[0x61]);
    Session::accept(&mut mock, 800, 600, |_, _| true).unwrap()
}

#[test]
fn no_plaintext_or_failed_tls_fallback() {
    for mut mock in [request(0), request(2)] {
        assert!(Session::accept(&mut mock, 800, 600, |_, _| panic!()).is_err());
        assert_eq!(mock.writes[0][11..], [3, 0, 8, 0, 1, 0, 0, 0]);
        assert!(!mock.tls);
    }
    let mut mock = handshake(&[0x61]);
    mock.fail_tls = true;
    assert!(Session::accept(&mut mock, 800, 600, |_, _| panic!()).is_err());
    assert_eq!(mock.read, 19);
}

#[test]
fn login_and_batched_activation() {
    let mut peer = handshake(&[0xd83d, 0xde00]);
    let mut called = false;
    let s = Session::accept(&mut peer, 800, 600, |name, pw| {
        called = true;
        name == "ä" && pw == "😀"
    })
    .unwrap();
    assert!(called && peer.tls && s.compress);
    assert_eq!(s.bpp, 32);
    assert_eq!(peer.read, peer.input.len());
    assert_eq!(peer.writes.last().unwrap()[OUT_HEADER + 14], 40);
}

#[test]
fn no_license_or_desktop_on_denial() {
    let mut peer = handshake(&[0x61]);
    let result = Session::accept(&mut peer, 800, 600, |_, _| false);
    assert_eq!(result.err(), Some("access denied"));
    assert_eq!(peer.writes.len(), 6);
}

#[test]
fn malformed_credentials_never_reach_callback() {
    for pw in [
        &[][..],
        &[0x61, 0, 0x62],
        &[0xd800],
        &[0xde00],
        &[0x41; 513],
    ] {
        let mut peer = handshake(pw);
        assert!(Session::accept(&mut peer, 800, 600, |_, _| panic!()).is_err());
    }
}

#[test]
fn incomplete_handshake_cannot_activate() {
    let mut peer = handshake(&[0x61]);
    for n in (0..peer.input.len()).rev() {
        peer.input.truncate(n);
        peer.read = 0;
        peer.writes.clear();
        peer.tls = false;
        assert!(Session::accept(&mut peer, 800, 600, |_, _| true).is_err());
    }
}

#[test]
fn both_input_formats_and_refresh() {
    let mut session = active();
    let mut peer = Mock {
        input: vec![
            0, 0x80, 16, 3, 2, 0x1d, 0x20, 0, 8, 1, 0, 2, 0, 0x81, 0xa9, 3,
        ],
        ..Mock::default()
    };
    let mut events = Vec::new();
    session.read_input(&mut peer, |e| events.push(e)).unwrap();
    let mut slow = data_packet(
        28,
        &[2, 0, 0, 0, 4, 0x8100, 0x1d, 0, 0, 0, 0x8001, 0x9000, 3, 4],
    );
    slow.extend(data_packet(33, &[1, 0, 0, 0, 20, 20]));
    global_packet(&mut peer.input, &slow);
    session.read_input(&mut peer, |e| events.push(e)).unwrap();
    assert_eq!(
        events,
        [
            Input::Key {
                scancode: 0x1d,
                down: true,
                extended: true
            },
            Input::Mouse {
                x: 1,
                y: 2,
                flags: 0x800
            },
            Input::Unicode {
                unit: 0x3a9,
                down: false
            },
            Input::Key {
                scancode: 0x1d,
                down: false,
                extended: true
            },
            Input::Mouse {
                x: 3,
                y: 4,
                flags: 0x9000
            },
            Input::Refresh
        ]
    );
}

#[test]
fn malformed_batches_have_no_partial_side_effects() {
    let mut session = active();
    for input in [
        vec![8, 5, 0, 0x1e, 0x20],
        vec![0xc4, 4, 0, 0x1e],
        vec![0, 0x80, 2],
        vec![3, 0, 0, 2],
    ] {
        let mut peer = Mock {
            input,
            ..Mock::default()
        };
        assert!(session.read_input(&mut peer, |_| panic!()).is_err());
    }
}

#[test]
fn raw_24bit_padding_bottom_up_and_bounds() {
    let mut s = active();
    s.bpp = 24;
    s.compress = false;
    let mut peer = Mock {
        tls: true,
        ..Mock::default()
    };
    let fb = [0x123456, 0xdeadbeef, 0xabcdef];
    s.send_bitmap(&mut peer, &fb, 2, 0, 0, 1, 2).unwrap();
    let data = &peer.writes[0];
    assert_eq!(data[45..55], [4, 0, 2, 0, 24, 0, 0, 0, 24, 0]);
    assert_eq!(&data[55..58], &[0xef, 0xcd, 0xab]);
    assert_eq!(&data[58..67], &[0; 9]);
    assert_eq!(&data[67..70], &[0x56, 0x34, 0x12]);
    for (stride, x, y, w, h) in [
        (usize::MAX, 0, 1, 1, 2),
        (2, 0, 0, 0, 1),
        (2, 1, 1, 1, 1),
        (2, 0, 0, 3, 1),
    ] {
        assert!(s.send_bitmap(&mut peer, &fb, stride, x, y, w, h).is_err());
    }
    assert_eq!(peer.writes.len(), 1);
}

#[test]
fn planar_deltas_and_interleaved_color_runs() {
    let mut s = active();
    let mut peer = Mock {
        tls: true,
        ..Mock::default()
    };
    let fb = [
        0x010000, 0x010000, 0x010000, 0x010000, 0xff0000, 0xff0000, 0xff0000, 0xff0000,
    ];
    s.send_bitmap(&mut peer, &fb, 4, 0, 0, 4, 2).unwrap();
    assert_eq!(
        &peer.writes[0][55..],
        &[0x30, 0x13, 255, 0x13, 4, 4, 4, 4, 4]
    );
    s.bpp = 24;
    s.send_bitmap(&mut peer, &fb, 4, 0, 0, 4, 2).unwrap();
    assert_eq!(&peer.writes[1][55..], &[0x64, 0, 0, 255, 0x64, 0, 0, 1]);
}

#[test]
fn update_batching_and_size_limits() {
    let mut s = active();
    let mut peer = Mock {
        tls: true,
        ..Mock::default()
    };
    let fb = vec![0xffc0ffee; 800 * 600];
    s.send_bitmap(&mut peer, &fb, 800, 0, 0, 800, 600).unwrap();
    assert!(peer.writes.len() > 1 && peer.writes.len() < 6);
    let mut area = 0usize;
    for p in peer.writes {
        assert_eq!(u16::from_be_bytes([p[2], p[3]]) as usize, p.len());
        let mut data = Reader(&p[OUT_HEADER..]);
        assert_eq!(data.le16().unwrap() as usize, p.len() - OUT_HEADER);
        assert_eq!(data.le16().unwrap(), 0x17);
        assert_eq!(data.le16().unwrap(), SERVER);
        let (kind, mut bitmap) = data.data().unwrap();
        assert_eq!(kind, 2);
        assert_eq!(bitmap.le16().unwrap(), 1);
        let count = bitmap.le16().unwrap();
        for _ in 0..count {
            bitmap.take(8).unwrap();
            area += bitmap.le16().unwrap() as usize * bitmap.le16().unwrap() as usize;
            bitmap.take(4).unwrap();
            let len = bitmap.le16().unwrap();
            bitmap.take(len as usize).unwrap();
        }
        bitmap.finish().unwrap();
    }
    assert_eq!(area, fb.len());
}

#[test]
fn joins_must_cover_only_assigned_channels_once() {
    for wrong in [0xeb, 0xef] {
        let mut peer = handshake(&[0x61]);
        let at = peer
            .input
            .windows(5)
            .position(|p| p == [0x38, 0, CLIENT_ID, 3, 0xed])
            .unwrap();
        peer.input[at + 4] = wrong;
        assert!(Session::accept(&mut peer, 800, 600, |_, _| panic!()).is_err());
    }
}

#[test]
fn static_virtual_channels_cannot_submit_desktop_input() {
    let mut s = active();
    let mut peer = Mock::default();
    let input = data_packet(28, &[1, 0, 0, 0, 4, 0, 0x1d, 0]);
    global_packet(&mut peer.input, &input);
    peer.input[11] = 0xed;
    s.read_input(&mut peer, |_| panic!()).unwrap();
    peer.read = 0;
    peer.input[11] = 0xee;
    assert!(s.read_input(&mut peer, |_| panic!()).is_err());
}

fn graphics_client() -> Mock {
    let mut peer = handshake(&[0x61]);
    let at = peer
        .input
        .windows(8)
        .position(|w| w == [24, 0, 9, 0, 2, 0, 2, 0xc0])
        .unwrap();
    peer.input[at + 5] = 1; // RNS_UD_CS_SUPPORT_DYNVC_GFX_PROTOCOL
    let at = peer
        .input
        .windows(8)
        .position(|w| w == b"rdpdr\0\0\0")
        .unwrap();
    peer.input[at..at + 8].copy_from_slice(b"drdynvc\0");
    peer
}

fn dvc(peer: &mut Mock, bytes: &[u8]) {
    let mut data = Vec::new();
    data.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    data.extend_from_slice(&3u32.to_le_bytes());
    data.extend_from_slice(bytes);
    let at = peer.input.len();
    global_packet(&mut peer.input, &data);
    peer.input[at + 11] = 0xed;
}

fn graphics_open() -> (Session, Mock) {
    let mut peer = graphics_client();
    let mut session = Session::accept_with_avc420(&mut peer, 1024, 768, |_, _| true).unwrap();
    assert_eq!(peer.writes[0][12], 2);
    assert_eq!(&peer.writes.last().unwrap()[23..], &[0x50, 0, 1, 0]);
    dvc(&mut peer, &[0x50, 0, 1, 0]);
    session.read_input(&mut peer, |_| panic!()).unwrap();
    assert_eq!(
        &peer.writes.last().unwrap()[23..],
        b"\x10\x01Microsoft::Windows::RDS::Graphics\0"
    );
    dvc(&mut peer, &[0x10, 1, 0, 0, 0, 0]);
    session.read_input(&mut peer, |_| panic!()).unwrap();
    assert!(!session.avc420_ready());
    (session, peer)
}

#[test]
fn graphics_requires_both_encoder_and_client_consent() {
    let mut peer = graphics_client();
    let mut session = Session::accept(&mut peer, 1024, 768, |_, _| true).unwrap();
    assert_eq!(peer.writes[0][12], 0);
    assert!(!session.avc420_ready());
    assert!(session
        .send_avc420(&mut peer, &[0, 0, 0, 1, 0x65], 0)
        .is_err());
    let mut peer = handshake(&[0x61]);
    let session = Session::accept_with_avc420(&mut peer, 1024, 768, |_, _| true).unwrap();
    assert!(!session.avc420_ready());
    assert_eq!(peer.writes.last().unwrap()[OUT_HEADER + 14], 40);
    let (mut session, mut peer) = graphics_open();
    dvc(
        &mut peer,
        &[
            0x30, 1, 0x12, 0, 0, 0, 22, 0, 0, 0, 1, 0, 5, 1, 8, 0, 4, 0, 0, 0, 0, 0, 0, 0,
        ],
    );
    session.read_input(&mut peer, |_| panic!()).unwrap();
    assert!(!session.avc420_ready());
    assert_eq!(&peer.writes.last().unwrap()[23..], &[0x40, 1]);
    session
        .send_bitmap(&mut peer, &[0xffabcdef], 1, 0, 0, 1, 1)
        .unwrap();
}

#[test]
fn graphics_rejects_bad_fragment_and_channel() {
    for payload in [
        &[0x28, 1, 0xff, 0xff, 0xff, 0xff, 1][..],
        &[0x30, 2, 1],
        &[0x30, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    ] {
        let (mut session, mut peer) = graphics_open();
        dvc(&mut peer, payload);
        assert!(session.read_input(&mut peer, |_| panic!()).is_err());
        assert!(!session.avc420_ready());
    }
}

#[test]
fn fragmented_graphics_and_avc420_frame() {
    let (mut s, mut peer) = graphics_open();
    dvc(&mut peer, &[0x20, 1, 22, 0x12, 0, 0, 0, 22, 0, 0, 0]);
    s.read_input(&mut peer, |_| panic!()).unwrap();
    assert!(!s.avc420_ready());
    dvc(
        &mut peer,
        &[0x30, 1, 1, 0, 5, 1, 8, 0, 4, 0, 0, 0, 0x10, 0, 0, 0],
    );
    let mut events = Vec::new();
    s.read_input(&mut peer, |e| events.push(e)).unwrap();
    assert_eq!(events, [Input::Refresh]);
    assert!(s.avc420_ready());
    let init = &peer.writes.last().unwrap()[27..];
    assert_eq!(init[0], 0x13);
    assert_eq!(init[20], 0x0e);
    assert_eq!(init[360], 9);
    assert_eq!(init[375], 15);
    peer.writes.clear();
    assert!(s.send_avc420(&mut peer, &[0, 0, 0, 1, 0x41, 0], 0).is_err());
    // Simulated codec output for a transport framing test.
    let mut idr = vec![0, 0, 0, 1, 0x67, 0, 0, 1, 0x68, 0, 0, 1, 0x65];
    idr.resize(100000, 0x7f);
    s.send_avc420(&mut peer, &idr, 0).unwrap();
    let mut wire = Vec::new();
    let mut total = 0;
    for chunk in &peer.writes {
        let mut r = Reader(chunk);
        while !r.0.is_empty() {
            r.expect(&[3, 0]).unwrap();
            let n = r.be16().unwrap() as usize;
            let mut p = Reader(r.take(n - 4).unwrap());
            p.expect(&[2, 0xf0, 0x80, 0x68, 0, 1, 3, 0xed, 0x70])
                .unwrap();
            assert_eq!(p.per_length().unwrap(), p.0.len());
            let size = p.le32().unwrap() as usize;
            assert_eq!(p.le32().unwrap(), 3);
            assert!(size <= 1600 && size == p.0.len());
            if total == 0 {
                p.expect(&[0x28, 1]).unwrap();
                total = p.le32().unwrap() as usize;
            } else {
                p.expect(&[0x30, 1]).unwrap();
            }
            wire.extend_from_slice(p.0);
        }
    }
    assert_eq!(total, wire.len());
    let mut r = Reader(&wire);
    r.expect(&[0xe1, 2, 0]).unwrap();
    assert_eq!(r.le32().unwrap() as usize, idr.len() + 67);
    let mut frame = Vec::new();
    for _ in 0..2 {
        let len = r.le32().unwrap() as usize;
        assert_eq!(r.byte().unwrap(), 4);
        frame.extend_from_slice(r.take(len - 1).unwrap());
    }
    r.finish().unwrap();
    assert_eq!(frame[0], 11);
    assert_eq!(frame[16], 1);
    assert_eq!(frame[26], 0x0b);
    assert_eq!(&frame[55..55 + idr.len()], &idr);
    assert_eq!(
        &frame[frame.len() - 12..],
        &[12, 0, 0, 0, 12, 0, 0, 0, 1, 0, 0, 0]
    );
    dvc(&mut peer, &[0x40, 1]);
    s.read_input(&mut peer, |e| events.push(e)).unwrap();
    assert_eq!(events, [Input::Refresh, Input::Refresh]);
    assert!(!s.avc420_ready());
}
