//! Run with rustc --edition 2021 --test tests/compat/x11_protocol.rs.
extern crate alloc;
#[path = "../../bin/lxegui/src/x11/drawable.rs"]
mod drawable;
#[path = "../../bin/lxegui/src/x11/protocol.rs"]
mod protocol;
use drawable::Drawables;
use protocol::{id, put16, put32, word, State};

#[test]
fn rejected_pixmap_requests_keep_their_sequence_and_invalid_value() {
    let bad_value = protocol::error(0xfffe, 2, 53, 4);
    assert_eq!(&bad_value[..11], &[0, 2, 254, 255, 4, 0, 0, 0, 0, 0, 53]);
    assert_eq!(bad_value[11..], [0; 21]);
    let bad_pixmap = protocol::error(0xffff, 4, 54, 0x200001);
    assert_eq!(&bad_pixmap[..11], &[0, 4, 255, 255, 1, 0, 32, 0, 0, 0, 54]);
}

fn req(op: u8, detail: u8, size: usize) -> Vec<u8> {
    let mut b = vec![0; size.div_ceil(4) * 4];
    b[0] = op;
    b[1] = detail;
    put16(&mut b, 2, size.div_ceil(4) as u16);
    b
}
fn reply(state: &mut State, b: &[u8]) -> Vec<u8> {
    let out = state.handle(42, b).unwrap().unwrap();
    assert_eq!(word(&out, 2), 42);
    assert_eq!(id(&out, 4) as usize * 4 + 32, out.len());
    out
}
fn intern(s: &mut State, name: &[u8], only_if_exists: bool) -> u32 {
    let mut b = req(16, only_if_exists as u8, 8 + name.len());
    put16(&mut b, 4, name.len() as u16);
    b[8..8 + name.len()].copy_from_slice(name);
    id(&reply(s, &b), 8)
}
#[test]
fn predefined_and_dynamic_atoms_roundtrip() {
    let mut s = State::default();
    assert_eq!(intern(&mut s, b"WM_NAME", true), 39);
    assert_eq!(intern(&mut s, b"WM_TRANSIENT_FOR", true), 68);
    assert_eq!(intern(&mut s, b"WM_PROTOCOLS", true), 0);
    let atom = intern(&mut s, b"WM_PROTOCOLS", false);
    assert_eq!(atom, intern(&mut s, b"WM_PROTOCOLS", true));
    let mut b = req(17, 0, 8);
    put32(&mut b, 4, atom);
    assert_eq!(&reply(&mut s, &b)[32..], b"WM_PROTOCOLS");
}
fn property(mode: u8, data: &[u8]) -> Vec<u8> {
    let mut b = req(18, mode, 24 + data.len());
    put32(&mut b, 4, 7);
    put32(&mut b, 8, 39);
    put32(&mut b, 12, 31);
    b[16] = 8;
    put32(&mut b, 20, data.len() as u32);
    b[24..24 + data.len()].copy_from_slice(data);
    b
}
#[test]
fn property_offsets_are_four_byte_units_and_deletion_waits_for_last_matching_read() {
    let mut s = State::default();
    for (mode, bytes) in [(0, &b"ab"[..]), (1, b"0123"), (2, b"c")] {
        s.handle(1, &property(mode, bytes)).unwrap();
    }
    assert_eq!(s.title(7), Some(&b"0123abc"[..]));
    let mut b = req(20, 1, 24);
    put32(&mut b, 4, 7);
    put32(&mut b, 8, 39);
    put32(&mut b, 12, 4);
    put32(&mut b, 20, 1);
    let wrong = reply(&mut s, &b);
    assert_eq!(id(&wrong, 12), 7);
    assert_eq!(id(&wrong, 16), 0);
    put32(&mut b, 12, 31);
    let first = reply(&mut s, &b);
    assert_eq!(id(&first, 12), 3);
    assert_eq!(&first[32..], b"0123");
    put32(&mut b, 16, 1);
    let last = reply(&mut s, &b);
    assert_eq!(id(&last, 16), 3);
    assert_eq!(&last[32..], b"abc\0");
    assert_eq!(s.title(7), None);
    assert_eq!(id(&reply(&mut s, &b), 8), 0);
}
#[test]
fn malformed_property_lengths_are_rejected_without_state_change() {
    let mut s = State::default();
    let mut b = property(0, b"ok");
    s.handle(0, &b).unwrap();
    put32(&mut b, 20, u32::MAX);
    assert!(s.handle(0, &b).is_err());
    assert_eq!(s.title(7), Some(&b"ok"[..]));
}
#[test]
fn truecolor_and_keyboard_mapping() {
    let mut s = State::default();
    let mut b = req(84, 0, 16);
    put16(&mut b, 8, 0xdead);
    put16(&mut b, 10, 0x55ff);
    put16(&mut b, 12, 0x8800);
    let color = reply(&mut s, &b);
    assert_eq!(id(&color, 16), 0xde5588);
    let mut query = req(91, 0, 12);
    put32(&mut query, 8, id(&color, 16));
    assert_eq!(&reply(&mut s, &query)[32..38], &color[8..14]);
    let mut k = req(101, 0, 8);
    k[4] = 8;
    k[5] = 248;
    let mapping = reply(&mut s, &k);
    assert_eq!(mapping[1], 2);
    assert_eq!(id(&mapping, 32 + 8 * (57 - 8)), b'n' as u32);
    assert_eq!(id(&mapping, 36 + 8 * (57 - 8)), b'N' as u32);
}
fn window(xid: u32, parent: u32, w: u16, h: u16) -> Vec<u8> {
    let mut b = req(1, 24, 32);
    put32(&mut b, 4, xid);
    put32(&mut b, 8, parent);
    put16(&mut b, 16, w);
    put16(&mut b, 18, h);
    b
}
#[test]
fn offscreen_image_survives_free_and_clipped_child_motion() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 5, 2)).unwrap();
    tree.create(&window(5, 4, 4, 2)).unwrap();
    let mut pix = req(53, 24, 16);
    put32(&mut pix, 4, 6);
    put32(&mut pix, 8, 5);
    put16(&mut pix, 12, 2);
    put16(&mut pix, 14, 1);
    tree.create(&pix).unwrap();
    let mut b = req(72, 2, 32);
    put16(&mut b, 12, 2);
    put16(&mut b, 14, 1);
    b[21] = 24;
    let a = 0xff112233;
    let c = 0xffddeeff;
    put32(&mut b, 24, a);
    put32(&mut b, 28, c);
    tree.get_mut(6).unwrap().put_image(&b).unwrap();
    tree.attributes(5, 1, &6u32.to_le_bytes()).unwrap();
    tree.remove(6);
    let child = tree.get_mut(5).unwrap();
    child.clear(0, 0, 4, 2);
    child.mapped = true;
    child.x = -1;
    child.y = 1;
    let mut buffer = vec![];
    let black = 0xff000000;
    assert_eq!(
        &tree.compose(&mut buffer).unwrap()[5..],
        &[c, a, c, black, black]
    );
    tree.get_mut(5).unwrap().x = 4;
    assert_eq!(
        &tree.compose(&mut buffer).unwrap()[5..],
        &[black, black, black, black, a]
    );
    tree.remove(5);
    assert_eq!(tree.compose(&mut buffer).unwrap(), &[black; 10]);
}
#[test]
fn oversized_surfaces_and_short_attributes_are_rejected() {
    let mut tree = Drawables::default();
    assert!(tree.create(&window(4, 1, u16::MAX, 1)).is_err());
    tree.create(&window(4, 1, 32, 8)).unwrap();
    assert!(tree.attributes(4, 1 << 11, &[]).is_err());
    assert!(tree.create(&window(4, 4, 32, 8)).is_err());
    assert!(tree.get_mut(4).unwrap().put_image(&req(72, 2, 24)).is_err());
}

#[test]
fn unmapped_leader_is_distinct_from_the_first_visible_root_child() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 1, 1)).unwrap();
    tree.create(&window(5, 1, 10, 4)).unwrap();
    tree.create(&window(6, 5, 2, 1)).unwrap();
    tree.select_top(5);
    assert_eq!(&tree.roots, &[4, 5]);
    assert_eq!(&tree.children, &[6]);
    let visible = tree.get_mut(5).unwrap();
    visible.x = 7;
    visible.y = 3;
    visible.mapped = true;
    let child = tree.get_mut(6).unwrap();
    child.x = 1;
    child.y = 2;
    child.mapped = true;
    assert_eq!(tree.translate(1, 5, 8, 5).unwrap(), (6, 1, 2));
    assert_eq!(tree.translate(6, 1, 0, 0).unwrap(), (5, 8, 5));
    tree.remove(4);
    assert_eq!(tree.top, 5);
    tree.remove(5);
    assert!(tree.get(6).is_err());
    assert!(tree.roots.is_empty());
}

#[test]
fn resize_preserves_rows_and_fills_gaps_with_window_background() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 2, 2)).unwrap();
    let s = tree.get_mut(4).unwrap();
    s.bg = 7;
    s.pixels.copy_from_slice(&[1, 2, 3, 4]);
    tree.resize(4, 3, 3).unwrap();
    assert_eq!(&tree.get(4).unwrap().pixels, &[1, 2, 7, 3, 4, 7, 7, 7, 7]);
    tree.resize(4, 1, 2).unwrap();
    assert!(tree.resize(4, 0, 1).is_err());
    assert!(tree.resize(4, 4097, 1).is_err());
    assert_eq!(&tree.get(4).unwrap().pixels, &[1, 3]);
}
