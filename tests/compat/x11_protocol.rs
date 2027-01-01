//! Run with rustc --edition 2021 --test tests/compat/x11_protocol.rs.
extern crate alloc;
#[path = "../../bin/lxegui/src/x11/drawable.rs"]
mod drawable;
#[path = "../../bin/lxegui/src/x11/background/timing.rs"]
mod background;
#[path = "../../bin/lxegui/src/x11/crossing.rs"]
mod crossing;
#[path = "../../bin/lxegui/src/x11/keyring.rs"]
mod keyring;
#[path = "../../bin/lxegui/src/x11/links.rs"]
mod links;
// What keyring.rs takes from libkeyring.
extern crate self as libkeyring;
#[path = "../../libs/libkeyring/src/records.rs"]
pub mod records;
#[path = "../../bin/lxegui/src/x11/present.rs"]
mod present;
#[path = "../../bin/lxegui/src/x11/protocol.rs"]
mod protocol;
#[path = "../../bin/lxegui/src/x11/shared.rs"]
mod shared;
#[path = "../../bin/lxegui/src/x11/shm.rs"]
mod shm;
use drawable::{Drawables, GraphicsContext};
use protocol::{id, put16, put32, word, State};

#[test]
fn popup_input_distinguishes_root_and_local_positions() {
    let mut event = [0; 32];
    protocol::input_positions(&mut event, (335, 224), (323, 147));
    assert_eq!((word(&event, 20), word(&event, 22)), (335, 224));
    assert_eq!((word(&event, 24), word(&event, 26)), (323, 147));
    protocol::input_positions(&mut event, (5, 6), (-7, -71));
    assert_eq!((word(&event, 24) as i16, word(&event, 26) as i16), (-7, -71));
}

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
fn title_uses_modern_then_legacy_name_then_class_and_executable() {
    let mut s = State::default();
    s.set_desktop((1024, 768), (0, 0, 1024, 768));
    let name = intern(&mut s, b"_NET_WM_NAME", true);
    let utf8 = intern(&mut s, b"UTF8_STRING", true);
    assert_ne!(name, 0);
    assert_ne!(utf8, 0);
    assert_eq!(s.caption(7, "app"), "app");
    let mut loader = property(0, b"ld-linux-x86-64.so.2\0ld-linux-x86-64.so.2\0");
    put32(&mut loader, 8, 67);
    s.handle(0, &loader).unwrap();
    assert_eq!(s.caption(7, "app"), "app");
    let mut class = property(0, b"instance\0Application\0");
    put32(&mut class, 8, 67);
    s.handle(0, &class).unwrap();
    assert_eq!(s.caption(7, "app"), "Application");
    s.handle(0, &property(0, b"Caf\xe9")).unwrap();
    assert_eq!(s.caption(7, "app"), "Café");
    let mut modern = property(0, "Sitzung • 2\0".as_bytes());
    put32(&mut modern, 8, name);
    put32(&mut modern, 12, utf8);
    s.handle(0, &modern).unwrap();
    s.handle(0, &property(0, b"Legacy")).unwrap();
    assert_eq!(s.caption(7, "app"), "Sitzung • 2");
    let mut del = req(19, 0, 12);
    put32(&mut del, 4, 7);
    put32(&mut del, 8, name);
    s.handle(0, &del).unwrap();
    assert_eq!(s.caption(7, "app"), "Legacy");
    s.handle(0, &property(0, b"  \0")).unwrap();
    assert_eq!(s.caption(7, "app"), "Application");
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
    assert_eq!(s.handle(9, &b).unwrap().unwrap(), protocol::error(9, 16, 18, 0));
    assert_eq!(s.title(7), Some(&b"ok"[..]));
}
#[test]
fn warp_pointer_checks_source_translates_children_and_clips_to_screen() {
    let mut tree = Drawables::default();
    let mut top = window(4, 1, 120, 100);
    put16(&mut top, 12, 20);
    put16(&mut top, 14, 30);
    tree.create(&top).unwrap();
    tree.get_mut(4).unwrap().mapped = true;
    let mut child = window(5, 4, 50, 25);
    put16(&mut child, 12, 8);
    tree.create(&child).unwrap();
    let mut warp = req(41, 0, 24);
    put32(&mut warp, 4, 4);
    put32(&mut warp, 8, 5);
    put16(&mut warp, 12, 10);
    put16(&mut warp, 16, 20);
    put16(&mut warp, 20, 7);
    put16(&mut warp, 22, 6);
    let screen = (640, 480);
    assert_eq!(tree.warp_pointer(&warp, (29, 42), screen), Ok(None));
    assert_eq!(tree.warp_pointer(&warp, (50, 42), screen), Ok(None));
    assert_eq!(
        tree.warp_pointer(&warp, (30, 42), screen),
        Ok(Some((35, 36)))
    );
    put32(&mut warp, 4, 0);
    put32(&mut warp, 8, 0);
    put16(&mut warp, 22, (-30i16) as u16);
    assert_eq!(
        tree.warp_pointer(&warp, (636, 5), screen),
        Ok(Some((639, 0)))
    );
    put32(&mut warp, 8, 123);
    assert_eq!(tree.warp_pointer(&warp, (0, 0), screen), Err(123));
}

#[test]
fn query_keymap_tracks_keycodes_modifiers_and_focus_loss() {
    let mut state = State::default();
    let query = req(44, 0, 4);
    assert_eq!(protocol::modifier_mask(37), 4);
    assert_eq!(protocol::modifier_mask(39), 0);
    state.key_event(37, true);
    state.key_event(50, true);
    state.key_event(39, true);
    let map = reply(&mut state, &query);
    assert_eq!(map.len(), 40);
    assert_eq!(id(&map, 4), 2);
    assert_eq!(map[8 + 4], 0b1010_0000); // S and Control_L
    assert_eq!(map[8 + 6], 4); // Shift_L
    state.key_event(39, false);
    state.key_event(50, false);
    state.key_event(37, false);
    assert_eq!(&reply(&mut state, &query)[8..], &[0; 32]);
    state.key_event(119, true);
    state.clear_keys();
    assert_eq!(&reply(&mut state, &query)[8..], &[0; 32]);
}

#[test]
fn truecolor_colormaps_follow_window_attributes_and_resource_lifetime() {
    let mut state = State::default();
    let mut create = req(78, 0, 16);
    let xid = 0x200007;
    put32(&mut create, 4, xid);
    put32(&mut create, 8, 1);
    put32(&mut create, 12, VISUAL);
    assert!(!protocol::valid_allocation(&create, 0x400000));
    assert!(state.handle(42, &create).unwrap().is_none());
    assert_eq!(
        state.handle(42, &create).unwrap().unwrap(),
        protocol::error(42, 14, 78, xid)
    );
    let mut tree = Drawables::default();
    let mut top = window(4, 1, 5, 5);
    put32(&mut top, 28, 1 << 13);
    top.extend_from_slice(&xid.to_le_bytes());
    put16(&mut top, 2, 9);
    tree.create(&top).unwrap();
    tree.create(&window(5, 4, 3, 3)).unwrap();
    assert_eq!(tree.get(5).unwrap().colormap, xid);
    tree.attributes(5, 1 << 13, &2u32.to_le_bytes()).unwrap();
    assert_eq!(tree.get(5).unwrap().colormap, 2);
    tree.attributes(5, 1 << 13, &0u32.to_le_bytes()).unwrap();
    assert_eq!(tree.get(5).unwrap().colormap, xid);

    let mut list = req(83, 0, 8);
    put32(&mut list, 4, 1);
    assert_eq!(id(&reply(&mut state, &list), 32), 2);
    let mut change = req(81, 0, 8);
    put32(&mut change, 4, xid);
    assert!(state.handle(42, &change).unwrap().is_none());
    assert_eq!(id(&reply(&mut state, &list), 32), xid);
    change[0] = 79;
    assert!(state.handle(42, &change).unwrap().is_none());
    assert_eq!(id(&reply(&mut state, &list), 32), 2);
    assert_eq!(
        state.handle(42, &change).unwrap().unwrap(),
        protocol::error(42, 12, 79, xid)
    );
    create[1] = 1;
    assert_eq!(state.handle(42, &create).unwrap().unwrap()[1], 8);
}

#[test]
fn retiring_peer_maps_clears_inherited_references_only() {
    let mut tree = Drawables::default();
    let owner = 0x40_0000;
    let map: u32 = owner | 5;
    let other: u32 = owner | 7;
    tree.create(&window(4, 1, 5, 5)).unwrap();
    tree.attributes(4, 1 << 13, &map.to_le_bytes()).unwrap();
    tree.create(&window(5, 4, 3, 3)).unwrap();
    tree.create(&window(6, 1, 2, 2)).unwrap();
    tree.attributes(6, 1 << 13, &other.to_le_bytes()).unwrap();
    tree.create(&window(7, 1, 1, 1)).unwrap();
    assert_eq!(tree.get(5).unwrap().colormap, map);
    tree.retire_colormaps(|id| id == map);
    assert_eq!(tree.get(4).unwrap().colormap, 0);
    assert_eq!(tree.get(5).unwrap().colormap, 0);
    assert_eq!(tree.get(6).unwrap().colormap, other);
    tree.retire_colormaps(|id| id & !protocol::RESOURCE_MASK == owner);
    assert_eq!(tree.get(6).unwrap().colormap, 0);
    assert_eq!(tree.get(7).unwrap().colormap, protocol::DEFAULT_COLORMAP);
}

#[test]
fn named_colors_return_exact_and_truecolor_values() {
    let mut state = State::default();
    let color = |opcode: u8, name: &[u8]| {
        let mut b = req(opcode, 0, 12 + name.len());
        put32(&mut b, 4, 2);
        put16(&mut b, 8, name.len() as u16);
        b[12..12 + name.len()].copy_from_slice(name);
        b
    };
    for (name, pixel) in [
        ("green", 0x00ff00),
        ("Light Slate Grey", 0x778899),
        ("ALICEBLUE", 0xf0f8ff),
        ("gray50", 0x7f7f7f),
        ("grey100", 0xffffff),
        ("Red3", 0xcd0000),
        ("#ae4", 0xa0e040),
        ("rgb:a/ee/4", 0xaaee44),
    ] {
        let alloc = reply(&mut state, &color(85, name.as_bytes()));
        assert_eq!(id(&alloc, 8), pixel, "{name}");
        let lookup = reply(&mut state, &color(92, name.as_bytes()));
        assert_eq!(&alloc[12..24], &lookup[8..20]);
        for (i, shift) in [16, 8, 0].into_iter().enumerate() {
            assert_eq!(word(&alloc, 18 + 2 * i), ((pixel >> shift) & 255) as u16 * 257);
        }
    }
    let lookup = reply(&mut state, &color(92, b"rgb:1234/5678/9abc"));
    assert_eq!(word(&lookup, 8), 0x1234);
    assert_eq!(word(&lookup, 14), 0x1212);
    for op in [85, 92] {
        for name in ["", "gray101", "red5", "w\0hite", "rgb:fffff/1/1", "#rs3", "no color"] {
            let err = state.handle(42, &color(op, name.as_bytes())).unwrap().unwrap();
            assert_eq!(err, protocol::error(42, 15, op, 0));
        }
        let mut b = color(op, b"black");
        put32(&mut b, 4, 99);
        assert_eq!(state.handle(42, &b).unwrap().unwrap(), protocol::error(42, 12, op, 99));
        put16(&mut b, 8, 0xffff);
        assert_eq!(state.handle(42, &b).unwrap().unwrap(), protocol::error(42, 16, op, 0));
        assert_eq!(state.handle(42, &req(op, 0, 4)).unwrap().unwrap(), protocol::error(42, 16, op, 0));
    }
}

#[test]
fn truecolor_and_keyboard_mapping() {
    let mut s = State::default();
    let mut b = req(84, 0, 16);
    put32(&mut b, 4, 2);
    put16(&mut b, 8, 0xdead);
    put16(&mut b, 10, 0x55ff);
    put16(&mut b, 12, 0x8800);
    let color = reply(&mut s, &b);
    assert_eq!(id(&color, 16), 0xde5588);
    let mut query = req(91, 0, 12);
    put32(&mut query, 4, 2);
    put32(&mut query, 8, id(&color, 16));
    assert_eq!(&reply(&mut s, &query)[32..38], &color[8..14]);
    let mut k = req(101, 0, 8);
    k[4] = 8;
    k[5] = 248;
    let mapping = reply(&mut s, &k);
    assert_eq!(mapping[1], 6);
    assert_eq!(id(&mapping, 32 + 24 * (57 - 8)), b'n' as u32);
    assert_eq!(id(&mapping, 36 + 24 * (57 - 8)), b'N' as u32);
    for (key, sym) in [(110, 0xff50), (112, 0xff55), (115, 0xff57), (117, 0xff56)] {
        assert_eq!(id(&mapping, 32 + 24 * (key - 8)), sym);
    }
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
fn cached_pixmaps_do_not_exhaust_window_slots_or_abort_pipelined_create_gc() {
    let mut tree = Drawables::default();
    let mut pix = req(53, 24, 16);
    put32(&mut pix, 8, 1);
    put16(&mut pix, 12, 80);
    put16(&mut pix, 14, 16);
    for i in 0..1024 {
        put32(&mut pix, 4, 0x200000 + i);
        tree.create(&pix).unwrap();
    }
    let mut gc = req(55, 0, 16);
    put32(&mut gc, 4, 0x202000);
    put32(&mut gc, 8, 0x200080);
    assert!(tree.create_gc(40, &gc).is_ok());
    // At the pixmap limit the client can still create actual windows.
    for i in 0..128 {
        tree.create(&window(0x201000 + i, 1, 1, 1)).unwrap();
    }
    assert!(tree.create(&window(0x201080, 1, 1, 1)).is_err());
    for i in 0..1024 {
        tree.create(&window(0x201100 + i, 0x201000, 1, 1)).unwrap();
    }
    assert!(tree.create(&window(0x201500, 0x201000, 1, 1)).is_err());
    let rejected = 0x200400;
    put32(&mut pix, 4, rejected);
    assert!(tree.create(&pix).is_err());
    put32(&mut gc, 8, rejected);
    assert_eq!(tree.create_gc(42, &gc).err(), Some(protocol::error(42, 9, 55, rejected)));
    tree.remove(0x200080);
    tree.create(&pix).unwrap();
    assert!(tree.create_gc(43, &gc).is_ok());
}

#[test]
fn helper_gc_uses_the_peer_drawable_depth_and_local_resource_id() {
    let owner = 0x200000;
    let helper = 0x400000;
    let mut peer = Drawables::default();
    let local = Drawables::default();
    let mut pix = req(53, 32, 16);
    put32(&mut pix, 4, owner | 3);
    put32(&mut pix, 8, 1);
    put16(&mut pix, 12, 16);
    put16(&mut pix, 14, 16);
    peer.create(&pix).unwrap();
    let mut gc = req(55, 0, 20);
    put32(&mut gc, 4, helper | 5);
    put32(&mut gc, 8, owner | 3);
    put32(&mut gc, 12, 4);
    put32(&mut gc, 16, 0x12345678);
    assert!(protocol::valid_allocation(&gc, helper));
    assert!(!protocol::valid_allocation(&gc, owner));
    assert_eq!(local.create_gc(3, &gc).err(), Some(protocol::error(3, 9, 55, owner | 3)));
    let find = |base| (base == owner).then_some(&peer);
    assert_eq!(local.create_gc_for(4, &gc, find).unwrap().color, 0x12345678);
    put32(&mut gc, 8, owner | 4);
    assert_eq!(local.create_gc_for(5, &gc, find).err(), Some(protocol::error(5, 9, 55, owner | 4)));
}

#[test]
fn create_gc_checks_length_and_uses_drawable_depth() {
    let mut tree = Drawables::default();
    let mut pix = req(53, 32, 16);
    put32(&mut pix, 4, 4);
    put32(&mut pix, 8, 1);
    put16(&mut pix, 12, 1);
    put16(&mut pix, 14, 1);
    tree.create(&pix).unwrap();
    let mut gc = req(55, 0, 20);
    put32(&mut gc, 4, 5);
    put32(&mut gc, 8, 4);
    put32(&mut gc, 12, 4);
    put32(&mut gc, 16, 0x12345678);
    assert_eq!(tree.create_gc(1, &gc).unwrap().color, 0x12345678);
    put32(&mut gc, 8, 1);
    assert_eq!(tree.create_gc(2, &gc).unwrap().color, 0xff345678);
    for n in [12, 16] {
        assert_eq!(tree.create_gc(3, &gc[..n]).err(), Some(protocol::error(3, 16, 55, 0)));
    }
}

#[test]
fn parent_relative_background_tracks_the_parent_and_tile_origin() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 5, 2)).unwrap();
    // Slack uses ChangeWindowAttributes(CWBackPixmap, ParentRelative).
    tree.attributes(4, 2, &0x123456u32.to_le_bytes()).unwrap();
    tree.attributes(4, 1, &1u32.to_le_bytes()).unwrap();
    tree.clear(4, 0, 0, 5, 2).unwrap();
    assert_eq!(tree.get(4).unwrap().pixels, [0xff000000; 10]);

    let mut child = window(5, 4, 2, 1);
    put32(&mut child, 28, 1);
    child.extend_from_slice(&1u32.to_le_bytes());
    put16(&mut child, 2, 9);
    assert!(tree.parent_relative_matches(&child, 24).unwrap());
    assert!(!tree.parent_relative_matches(&child, 32).unwrap());
    tree.create(&child).unwrap();
    let mut pix = req(53, 24, 16);
    put32(&mut pix, 4, 6);
    put32(&mut pix, 8, 4);
    put16(&mut pix, 12, 2);
    put16(&mut pix, 14, 2);
    tree.create(&pix).unwrap();
    tree.get_mut(6).unwrap().pixels.copy_from_slice(&[1, 2, 3, 4]);
    tree.attributes(4, 1, &6u32.to_le_bytes()).unwrap();
    tree.remove(6);
    tree.get_mut(5).unwrap().x = -1;
    tree.get_mut(5).unwrap().y = 1;
    tree.clear(5, 0, 0, 2, 1).unwrap();
    assert_eq!(tree.get(5).unwrap().pixels, [4, 3]);
    tree.get_mut(5).unwrap().x = 0;
    tree.resize(5, 3, 2).unwrap();
    assert_eq!(tree.get(5).unwrap().pixels, [4, 3, 3, 1, 2, 1]);
    tree.attributes(4, 2, &0x123456u32.to_le_bytes()).unwrap();
    tree.clear(5, 0, 0, 3, 2).unwrap();
    assert_eq!(tree.get(5).unwrap().pixels, [0xff123456; 6]);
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
    tree.get_mut(6).unwrap().put_image(&b, &GraphicsContext::default()).unwrap();
    tree.attributes(5, 1, &6u32.to_le_bytes()).unwrap();
    tree.remove(6);
    tree.clear(5, 0, 0, 4, 2).unwrap();
    let child = tree.get_mut(5).unwrap();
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
    assert!(tree.get_mut(4).unwrap().put_image(&req(72, 2, 24), &GraphicsContext::default()).is_err());
}

#[test]
fn unmapped_leader_is_distinct_from_the_first_visible_root_child() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 1, 1)).unwrap();
    tree.create(&window(5, 1, 10, 4)).unwrap();
    tree.create(&window(6, 5, 2, 1)).unwrap();
    tree.select_top(5);
    assert_eq!(&tree.roots, &[4, 5]);
    assert_eq!(tree.children(5), &[6]);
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

#[test]
fn raster_target_resolves_the_window_owner_independently_of_the_gc_owner() {
    let (main, helper) = (0x20_0000, 0x40_0000);
    for op in [3, 10, 14, 15, 18, 19, 20, 21, 25, 38, 68, 70, 71, 72] {
        let mut b = req(op, 0, 24);
        put32(&mut b, 4, main | 2);
        put32(&mut b, 8, helper | 4);
        assert_eq!(protocol::drawable_owner(&b), Some(main));
        assert!(protocol::valid_allocation(&b, helper));
        put32(&mut b, 4, 1);
        assert_eq!(protocol::drawable_owner(&b), None);
    }
    for op in [1, 45, 53, 55, 94] {
        let mut b = req(op, 0, 32);
        put32(&mut b, 4, main | 2);
        assert_eq!(protocol::drawable_owner(&b), None);
        assert!(!protocol::valid_allocation(&b, helper));
        assert!(protocol::valid_allocation(&b, main));
    }
    assert_eq!(protocol::drawable_owner(&[72, 0, 1, 0]), None);
}

#[test]
fn randr_discovers_one_live_mode_and_primary_output() {
    use protocol::randr::*;
    let mut ext = req(98, 0, 16);
    put16(&mut ext, 4, 5);
    ext[8..13].copy_from_slice(b"RANDR");
    assert_eq!(&protocol::query_extension(7, &ext, false)[8..12], &[1, OPCODE, EVENT, ERROR]);
    let mut rr = Randr::default();
    assert!(rr.configure(1, 123, (1920, 1080), 144, 59_940).is_empty());
    let mut get = req(OPCODE, 25, 8);
    put32(&mut get, 4, 1);
    let r = rr.request(2, &get, true);
    assert_eq!(r.len(), 32 + 4 * id(&r, 4) as usize);
    assert_eq!((id(&r, 8), id(&r, 12)), (123, 123));
    assert_eq!((word(&r, 16), word(&r, 18), word(&r, 20)), (1, 1, 1));
    let (crtc, output, mode) = (id(&r, 32), id(&r, 36), id(&r, 40));
    assert_eq!((word(&r, 44), word(&r, 46)), (1920, 1080));
    assert_eq!(id(&r, 48), 124_291_584);
    assert_eq!(&r[72..72 + word(&r, 22) as usize], b"1920x1080");
    get[1] = 31;
    assert_eq!(id(&rr.request(3, &get, true), 8), output);
    let mut info = req(OPCODE, 9, 12);
    put32(&mut info, 4, output);
    let o = rr.request(4, &info, false);
    assert_eq!(id(&o, 12), crtc);
    assert_eq!((id(&o, 16), id(&o, 20)), (339, 191));
    assert_eq!((id(&o, 36), id(&o, 40)), (crtc, mode));
    info[1] = 20;
    assert_eq!(rr.request(5, &info, false)[1], ERROR + 1);
    put32(&mut info, 4, crtc);
    let c = rr.request(6, &info, false);
    assert_eq!((id(&c, 20), id(&c, 32)), (mode, output));
    assert_eq!(rr.request(7, &info[..8], true)[1], 16);
    assert_eq!(rr.request(8, &get, false)[1], 3);
    assert_eq!(rr.request(9, &req(OPCODE, 7, 20), true)[1], 10);
}

#[test]
fn randr_notifications_follow_the_selecting_window_and_actual_changes() {
    use protocol::randr::*;
    let mut rr = Randr::default();
    let mut select = req(OPCODE, 4, 12);
    put32(&mut select, 4, 100);
    put16(&mut select, 8, 0xffff);
    assert_eq!(rr.request(1, &select, true)[1], 2);
    put16(&mut select, 8, 7);
    assert!(rr.request(2, &select, true).is_empty());
    let e = rr.configure(3, 10, (1440, 900), 96, 60_000);
    assert_eq!(e.len(), 96);
    assert_eq!((e[0], word(&e, 2), id(&e, 16)), (EVENT, 3, 100));
    assert_eq!((word(&e, 24), word(&e, 26)), (1440, 900));
    assert_eq!((e[32], e[33], id(&e, 40)), (EVENT + 1, 0, 100));
    assert_eq!((e[64], e[65], id(&e, 76)), (EVENT + 1, 1, 100));
    assert!(rr.configure(4, 11, (1440, 900), 96, 60_000).is_empty());
    rr.retire(|win| win != 100);
    assert!(rr.configure(5, 12, (1280, 800), 96, 60_000).is_empty());
}

#[test]
fn xinerama_reports_one_live_root_and_validates_legacy_windows() {
    let mut ext = req(98, 0, 16);
    put16(&mut ext, 4, 8);
    ext[8..].copy_from_slice(b"XINERAMA");
    let opcode = protocol::XINERAMA;
    assert_eq!(&protocol::query_extension(11, &ext, false)[8..12], &[1, opcode, 0, 0]);
    let call = |m, n| protocol::xinerama(12, &req(opcode, m, n), false, (1366, 768));
    assert_eq!(&call(0, 8)[8..12], &[1, 0, 1, 0]);
    assert_eq!(id(&call(4, 4), 8), 1);
    assert_eq!(call(1, 8)[1], 3);
    assert_eq!(call(3, 8)[1], 16);
    assert_eq!(call(6, 4)[1], 1);
    for (w, h) in [(1366, 768), (3840, 2160)] {
        let out = protocol::xinerama(12, &req(opcode, 5, 4), false, (w, h));
        assert_eq!((out.len(), id(&out, 4), id(&out, 8)), (40, 2, 1));
        assert_eq!((id(&out, 32), word(&out, 36), word(&out, 38)), (0, w as u16, h as u16));
    }
    let mut legacy = req(opcode, 3, 12);
    put32(&mut legacy, 4, 1);
    let out = protocol::xinerama(12, &legacy, true, (1024, 768));
    assert_eq!((id(&out, 8), id(&out, 12), id(&out, 16)), (1024, 768, 1));
    put32(&mut legacy, 8, 1);
    assert_eq!(protocol::xinerama(12, &legacy, true, (1024, 768))[1], 2);
}

#[test]
fn extended_property_frame_is_bounded_and_survives_fragmentation() {
    let mut ext = req(98, 0, 20);
    put16(&mut ext, 4, 12);
    ext[8..].copy_from_slice(b"BIG-REQUESTS");
    let answer = protocol::query_extension(7, &ext, false);
    assert_eq!(&answer[8..12], &[1, protocol::BIG_REQUESTS, 0, 0]);
    let names = protocol::query_extension(8, &req(99, 0, 4), false);
    assert_eq!(names[1], 11);
    assert_eq!(&names[51..70], b"\x0cBIG-REQUESTS\x05RANDR");
    assert_eq!(&names[70..110], b"\x0fXInputExtension\x17Generic Event Extension");
    assert_eq!(&names[110..129], b"\x08XINERAMA\x09XKEYBOARD");

    let count = 256 * 256;
    let size = 28 + count * 4;
    let mut data = vec![0; size + 4];
    data[0] = 18;
    put32(&mut data, 4, (size / 4) as u32);
    put32(&mut data, 8, 0x200001);
    put32(&mut data, 12, 35);
    put32(&mut data, 16, 6);
    data[20] = 32;
    put32(&mut data, 24, count as u32);
    data[size..].copy_from_slice(&req(43, 0, 4));
    assert!(protocol::request_frame(&mut data, false).is_err());
    for len in [2, 4, 6, 8, 0xffff, size - 1] {
        assert_eq!(protocol::request_frame(&mut data[..len], true), Ok(None));
        assert_eq!(id(&data, 4), (size / 4) as u32);
    }
    let (n, offset) = protocol::request_frame(&mut data, true).unwrap().unwrap();
    assert_eq!((n, offset), (size, 4));
    assert!(State::default()
        .handle(1, &data[offset..n])
        .unwrap()
        .is_none());
    assert_eq!(
        protocol::request_frame(&mut data[n..], true),
        Ok(Some((4, 0)))
    );
    for words in [0, 1, protocol::MAX_REQUEST_WORDS + 1, u32::MAX] {
        put32(&mut data, 4, words);
        assert!(protocol::request_frame(&mut data, true).is_err());
    }
}

#[test]
fn property_atoms_span_connections_but_are_scoped_to_one_display() {
    let mut main = State::default();
    let mut helper = State::default();
    helper.share_atoms(&main);
    let one = intern(&mut main, b"APP_HELPER", false);
    let two = intern(&mut helper, b"APP_EXTRA", false);
    assert_ne!(one, two);
    assert_eq!(intern(&mut helper, b"APP_HELPER", true), one);
    assert_eq!(intern(&mut main, b"APP_EXTRA", true), two);
    assert_eq!(intern(&mut State::default(), b"APP_EXTRA", true), 0);
    let mut request = req(17, 0, 8);
    put32(&mut request, 4, two);
    assert_eq!(&reply(&mut main, &request)[32..41], b"APP_EXTRA");
}

#[test]
fn coordinate_translation_crosses_clients_and_keeps_bad_windows_recoverable() {
    let (main, helper) = (0x20_0000, 0x40_0000);
    let (a, b, child) = (main | 1, helper | 1, helper | 2);
    let mut first = Drawables::default();
    let mut second = Drawables::default();
    first.create(&window(a, 1, 120, 70)).unwrap();
    first.get_mut(a).unwrap().x = 30;
    first.get_mut(a).unwrap().y = -4;
    second.create(&window(b, 1, 80, 60)).unwrap();
    second.get_mut(b).unwrap().x = 20;
    second.create(&window(child, b, 12, 12)).unwrap();
    second.get_mut(child).unwrap().mapped = true;
    let lookup = |owner| match owner {
        x if x == main => Some(&first),
        x if x == helper => Some(&second),
        _ => None,
    };
    let mut r = req(40, 0, 16);
    put32(&mut r, 4, a);
    put32(&mut r, 8, b);
    put16(&mut r, 12, (-3i16) as u16);
    put16(&mut r, 14, 8);
    let answer = protocol::translate_coordinates(0x1234, &r, &second, lookup);
    assert_eq!(&answer[..4], &[1, 1, 0x34, 0x12]);
    assert_eq!(id(&answer, 8), child);
    assert_eq!((word(&answer, 12), word(&answer, 14)), (7, 4));
    put32(&mut r, 8, 1);
    let root = protocol::translate_coordinates(2, &r, &second, lookup);
    assert_eq!((word(&root, 12), word(&root, 14)), (27, 4));
    put32(&mut r, 8, b + 4);
    assert_eq!(
        protocol::translate_coordinates(3, &r, &first, lookup),
        protocol::error(3, 3, 40, b + 4)
    );
    put32(&mut r, 4, 0x600001);
    assert_eq!(
        protocol::translate_coordinates(4, &r, &first, lookup),
        protocol::error(4, 3, 40, 0x600001)
    );
    assert_eq!(
        protocol::translate_coordinates(5, &r[..12], &first, lookup),
        protocol::error(5, 16, 40, 0)
    );
}

#[test]
fn visibility_notifications_follow_map_state_and_selection() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 50, 30)).unwrap();
    tree.create(&window(5, 4, 8, 8)).unwrap();
    tree.get_mut(5).unwrap().mapped = true;
    tree.get_mut(5).unwrap().events = 1 << 16;
    assert!(protocol::visibility_on_map(&tree, 5, 1).is_none());
    tree.get_mut(4).unwrap().mapped = true;
    assert!(protocol::visibility_on_map(&tree, 4, 2).is_none());
    let event = protocol::visibility_on_map(&tree, 5, 0x1234).unwrap();
    assert_eq!(&event[..9], &[15, 0, 0x34, 0x12, 5, 0, 0, 0, 0]);
    tree.get_mut(5).unwrap().mapped = false;
    assert!(protocol::visibility_on_map(&tree, 5, 3).is_none());
}

#[test]
fn unmap_preserves_children_and_notifies_each_selected_window_once() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 50, 30)).unwrap();
    tree.create(&window(5, 4, 8, 8)).unwrap();
    tree.get_mut(4).unwrap().mapped = true;
    tree.get_mut(5).unwrap().mapped = true;
    tree.get_mut(4).unwrap().events = 1 << 17;
    tree.get_mut(5).unwrap().events = 1 << 21;
    let mut focus = Some((5, 2));
    let mut unmap_top =
        |tree: &mut Drawables| protocol::unmap(tree, &mut focus, 4, 1 << 19, 456).unwrap();
    assert_eq!(protocol::map_state(&tree, 5), 2);
    let events = unmap_top(&mut tree).unwrap();
    assert_eq!(events.len(), 3);
    for (event, target) in events.iter().zip([4, 1]) {
        assert_eq!((event[0], word(event, 2)), (18, 456));
        assert_eq!((id(event, 4), id(event, 8), event[12]), (target, 4, 0));
    }
    assert_eq!((events[2][0], id(&events[2], 4)), (10, 5));
    assert_eq!(protocol::map_state(&tree, 4), 0);
    assert_eq!(protocol::map_state(&tree, 5), 1);
    assert_eq!(unmap_top(&mut tree), None);
    assert_eq!(focus, Some((1, 0)));
    tree.get_mut(4).unwrap().mapped = true;
    assert_eq!(protocol::map_state(&tree, 5), 2);
    assert_eq!(protocol::unmap(&mut tree, &mut focus, 1, 0, 0), Ok(None));
    assert_eq!(protocol::unmap(&mut tree, &mut focus, 9, 0, 0), Err(3));
}

#[test]
fn synthetic_client_messages_preserve_data_and_use_recipient_sequence() {
    let mut b = req(25, 0, 44);
    put32(&mut b, 4, 4);
    b[12] = 33;
    b[13] = 32;
    put16(&mut b, 14, 77);
    put32(&mut b, 16, 4);
    put32(&mut b, 24, 0xaa00_ff17);
    let destination = |id| (id == 4).then_some((1, 0, 0));
    let out = protocol::send_event(&b, 4, 156, destination)
        .unwrap()
        .unwrap();
    assert_eq!(out[0], 33 | 0x80);
    assert_eq!(word(&out, 2), 156);
    assert_eq!(&out[4..], &b[16..]);
    assert_eq!(protocol::send_event(&b, 7, 0, destination), Err((3, 7)));
    b[13] = 24;
    assert_eq!(protocol::send_event(&b, 4, 0, destination), Err((2, 24)));
    assert_eq!(
        protocol::send_event(&b[..40], 4, 0, destination),
        Err((16, 0))
    );
    b[12] = 11;
    let keymap = protocol::send_event(&b, 4, 156, destination)
        .unwrap()
        .unwrap();
    assert_eq!(&keymap[1..], &b[13..]);
}

#[test]
fn send_event_honors_selection_propagation_and_do_not_propagate_mask() {
    let mut b = req(25, 0, 44);
    b[12] = 2;
    put32(&mut b, 8, 1);
    let send = |b: &[u8], blocked| {
        protocol::send_event(b, 5, 9, |id| match id {
            5 => Some((4, 0, blocked)),
            4 => Some((1, 1, 0)),
            1 => Some((0, 0, 0)),
            _ => None,
        })
    };
    assert_eq!(send(&b, 0), Ok(None));
    b[1] = 1;
    assert_eq!(send(&b, 0).unwrap().unwrap()[0], 0x82);
    assert_eq!(send(&b, 1), Ok(None));
    b[1] = 2;
    assert_eq!(send(&b, 0), Err((2, 2)));
    b[1] = 1;
    put32(&mut b, 8, 1 << 25);
    assert_eq!(send(&b, 0), Err((2, 1 << 25)));
}

const VISUAL: u32 = 3;
#[path = "../../bin/lxegui/src/x11/glx.rs"]
mod glx;

#[test]
fn selection_owner_is_the_claiming_client_and_stale_changes_are_ignored() {
    use protocol::SelectionEvent::{Changed, Core};
    let mut selections = protocol::Selections::default();
    let state = State::default();
    let mut set = req(22, 0, 16);
    put32(&mut set, 4, 0x400001);
    put32(&mut set, 8, 1); // PRIMARY
    let now = u32::MAX - 10;
    let valid = |win| win == 0x400001 || win == 0x400002;
    assert!(matches!(
        selections.request(7, &state, now, &set, valid).as_slice(),
        [Changed { owner: 0x400001, changed, .. }] if *changed == now
    ));
    for when in [now - 1, 21] {
        put32(&mut set, 12, when);
        assert!(selections.request(8, &state, 20, &set, valid).is_empty());
    }
    let mut convert = req(24, 0, 24);
    put32(&mut convert, 4, 0x400002);
    put32(&mut convert, 8, 1);
    put32(&mut convert, 12, 31); // STRING, property None
    put32(&mut convert, 20, 13);
    let request = selections.request(8, &state, 20, &convert, valid);
    let [Core(7, packet)] = request.as_slice() else { panic!() };
    assert_eq!(packet[0], 30);
    assert_eq!(id(packet, 4), 13);
    assert_eq!(id(packet, 8), 0x400001);
    assert_eq!(&packet[12..28], &convert[4..20]);
    put32(&mut set, 12, 10);
    let events = selections.request(8, &state, 20, &set, valid);
    assert!(matches!(events.as_slice(), [Core(7, e), Changed { changed: 10, .. }]
                     if e[0] == 29 && id(e, 8) == 0x400001));
    let removed = selections.retire(2, |client, _| client == 8);
    assert!(matches!(removed.as_slice(), [Changed { owner: 0, changed: 10, kind: 2, .. }]));
    put32(&mut set, 12, 9);
    assert!(selections.request(7, &state, 20, &set, valid).is_empty());
    let no_owner = selections.request(7, &state, 20, &convert, valid);
    assert!(matches!(no_owner.as_slice(), [Core(7, e)]
                     if e[0] == 31 && id(e, 20) == 0 && id(e, 4) == 13));
}

#[test]
fn bad_selection_requests_return_errors_to_the_requester() {
    use protocol::SelectionEvent::Core;
    let state = State::default();
    let mut selections = protocol::Selections::default();
    let mut convert = req(24, 0, 24);
    let mut invalid = |b: &[u8], code: u8, value: u32| {
        let out = selections.request(4, &state, 55, b, |win| win == 5);
        assert!(matches!(out.as_slice(), [Core(4, e)]
                         if *e == protocol::error(0, code, b[0], value)));
    };
    invalid(&convert[..8], 16, 0);
    invalid(&convert, 3, 0);
    put32(&mut convert, 4, 5);
    invalid(&convert, 5, 0);
    put32(&mut convert, 8, 1);
    invalid(&convert, 5, 0);
    put32(&mut convert, 12, 31);
    put32(&mut convert, 16, u32::MAX);
    invalid(&convert, 5, u32::MAX);
}

#[test]
fn xfixes_selection_subscription_and_owner_changes() {
    let mut events = protocol::SelectionEvents::default();
    let mut request = req(protocol::XFIXES, 2, 16);
    put32(&mut request, 4, 17);
    put32(&mut request, 8, 22);
    put32(&mut request, 12, 3);
    assert_eq!(events.select(2, &request, false)[1], 3);
    assert!(events.select(3, &request, true).is_empty());
    assert!(events.notify(4, 23, 1, 100, 110, 0).is_empty());
    let packet = events.notify(5, 22, 18, 110, 110, 0);
    assert_eq!(&packet[..4], &[92, 0, 5, 0]);
    assert_eq!((id(&packet, 4), id(&packet, 8), id(&packet, 12)), (17, 18, 22));
    assert_eq!((id(&packet, 16), id(&packet, 20)), (110, 110));
    assert_eq!(events.notify(6, 22, 0, 120, 110, 1)[1], 1);
    assert!(events.notify(7, 22, 0, 130, 110, 2).is_empty());
    put32(&mut request, 12, 0);
    assert!(events.select(8, &request, true).is_empty());
    assert!(events.notify(9, 22, 0, 140, 110, 0).is_empty());
}

#[test]
fn xfixes_swapchain_damage_region_lifecycle() {
    let op = protocol::XFIXES;
    let mut regions = protocol::Regions::default();
    let mut version = req(op, 0, 12);
    put32(&mut version, 4, 6);
    assert_eq!(id(&regions.request(1, &version, 0), 8), 2);
    let base = 0x200000;
    let mut create = req(op, 5, 8);
    put32(&mut create, 4, base + 1);
    assert_eq!(regions.request(2, &create, 0x400000)[1], 14);
    assert!(regions.request(3, &create, base).is_empty());
    assert_eq!(regions.request(4, &create, base)[1], 14);
    let mut set = req(op, 11, 24);
    put32(&mut set, 4, base + 1);
    for (i, n) in [-3i16, 5, 7, 8, 4, 12, 3, 10].into_iter().enumerate() {
        put16(&mut set, 8 + 2 * i, n as u16);
    }
    assert!(regions.request(5, &set, base).is_empty());
    let mut fetch = create.clone();
    fetch[1] = 19;
    let response = regions.request(6, &fetch, base);
    assert_eq!(&response[32..], &set[8..]);
    assert_eq!(word(&response, 8) as i16, -3);
    assert_eq!((word(&response, 12), word(&response, 14)), (10, 17));
    create[1] = 10;
    assert!(regions.request(7, &create, base).is_empty());
    assert_eq!(regions.request(8, &fetch, base)[0], 0);
}

#[test]
fn present_selection_configure_copy_and_retirement() {
    let mut ext = req(98, 0, 16);
    put16(&mut ext, 4, 7);
    ext[8..15].copy_from_slice(b"Present");
    let op = protocol::PRESENT;
    assert_eq!(&protocol::query_extension(1, &ext, false)[8..12], &[1, op, 0, 0]);
    let base = 0x200000;
    let (win, pixmap, eid) = (base + 1, base + 2, base + 3);
    let mut tree = Drawables::default();
    tree.create(&window(win, 1, 3, 1)).unwrap();
    let mut pix = req(53, 24, 16);
    put32(&mut pix, 4, pixmap);
    put32(&mut pix, 8, win);
    put16(&mut pix, 12, 2);
    put16(&mut pix, 14, 1);
    tree.create(&pix).unwrap();
    tree.get_mut(pixmap).unwrap().pixels.copy_from_slice(&[11, 22]);
    let mut state = present::Present::default();
    let (version, _) = state.request(2, &req(op, 0, 12), base, &mut tree, 0);
    assert_eq!((id(&version, 8), id(&version, 12)), (1, 0));
    let mut select = req(op, 3, 16);
    put32(&mut select, 4, eid);
    put32(&mut select, 8, win);
    put32(&mut select, 12, 7);
    assert_eq!(state.request(3, &select, 0x400000, &mut tree, 0).0[1], 14);
    assert!(state.request(4, &select, base, &mut tree, 0).0.is_empty());
    let config = state.configure(5, win, tree.get(win).unwrap());
    assert_eq!(&config[..4], &[35, op, 5, 0]);
    assert_eq!((id(&config, 12), id(&config, 16)), (eid, win));
    assert_eq!((word(&config, 24), word(&config, 26)), (3, 1));
    let mut copy = req(op, 1, 72);
    put32(&mut copy, 4, win);
    put32(&mut copy, 8, pixmap);
    put32(&mut copy, 12, 202);
    put16(&mut copy, 24, 1);
    put32(&mut copy, 32, 99); // Refuse unknown wait fences.
    let (failure, changed) = state.request(6, &copy, base, &mut tree, 0);
    assert!(!changed);
    assert_eq!((failure[1], word(&failure, 8)), (8, 1));
    put32(&mut copy, 32, 0);
    let (events, changed) = state.request(7, &copy, base, &mut tree, 4567);
    assert!(changed);
    assert_eq!(&tree.get(win).unwrap().pixels[1..], &[11, 22]);
    assert_eq!(events.len(), 72);
    assert_eq!((word(&events, 8), id(&events, 20), id(&events, 24)), (1, 202, 4567));
    assert_eq!((word(&events, 48), id(&events, 64)), (2, pixmap));
    put32(&mut select, 12, 0);
    state.request(8, &select, base, &mut tree, 0);
    assert!(state.configure(9, win, tree.get(win).unwrap()).is_empty());
    put32(&mut select, 12, 1);
    state.request(10, &select, base, &mut tree, 0);
    tree.remove(win);
    state.retire(&tree);
    tree.create(&window(win, 1, 1, 1)).unwrap();
    assert!(state.configure(11, win, tree.get(win).unwrap()).is_empty());
}

#[test]
fn glx_discovery_and_wire_formats() {
    let mut ext = req(98, 0, 12);
    put16(&mut ext, 4, 3);
    ext[8..11].copy_from_slice(b"GLX");
    let r = protocol::query_extension(4, &ext, false);
    assert_eq!(word(&r, 2), 4);
    assert_eq!(&r[8..10], &[1, glx::OPCODE]);
    assert!(r[10] >= 64 && r[11] >= 128);
    ext[8..11].copy_from_slice(b"DRI");
    assert_eq!(protocol::query_extension(5, &ext, false)[8], 0);
    assert_eq!(&protocol::query_extension(6, &req(99, 0, 4), false)[32..51], b"\x03GLX\x07Present\x06XFIXES");
    let mut gl = glx::Glx::default();
    let mut tree = Drawables::default();
    for minor in [14, 18, 19, 21] {
        let mut b = req(glx::OPCODE, minor, if minor == 19 { 12 } else { 8 });
        if minor == 19 {
            put32(&mut b, 8, 1)
        }
        let r = gl.handle(42, 0x200000, &b, &mut tree, || false).unwrap();
        assert_eq!(r[0], 1);
        assert_eq!(word(&r, 2), 42);
        assert_eq!(r.len(), 32 + id(&r, 4) as usize * 4);
        match minor {
            14 => {
                assert_eq!(id(&r, 32), VISUAL);
                assert_eq!(id(&r, 4), id(&r, 12));
            }
            21 => {
                assert_eq!(id(&r, 4), id(&r, 8) * id(&r, 12) * 2);
            }
            _ => {
                assert_eq!(r[31 + id(&r, 12) as usize], 0);
            }
        }
        put32(&mut b, 4, 1);
        let err = gl.handle(43, 0x200000, &b, &mut tree, || false).unwrap();
        assert_eq!(err[1], 2);
        assert_eq!(word(&err, 8), minor as u16);
    }
}

#[test]
fn glx_dispatch_names_the_mesa_client_for_screen_zero() {
    let mut gl = glx::Glx::default();
    let mut tree = Drawables::default();
    let mut query = req(glx::OPCODE, 19, 12);
    for (name, token) in [(1, "anyOS"), (3, "GLX_EXT_libglvnd"), (0x20f6, "mesa")] {
        put32(&mut query, 8, name);
        let out = gl.handle(17, 0x200000, &query, &mut tree, || false).unwrap();
        assert_eq!(out[0], 1);
        let len = id(&out, 12) as usize;
        assert_eq!(out[31 + len], 0);
        let value = core::str::from_utf8(&out[32..31 + len]).unwrap();
        assert!(value.split_ascii_whitespace().any(|item| item == token));
    }
    put32(&mut query, 4, 1);
    let err = gl.handle(18, 0x200000, &query, &mut tree, || false).unwrap();
    assert_eq!(&err[..2], &[0, 2]);
}

#[test]
fn glx_direct_context_lifetime_and_share_lists() {
    let mut gl = glx::Glx::default();
    let mut tree = Drawables::default();
    let mut send = |b: &[u8]| gl.handle(42, 0x200000, b, &mut tree, || false);
    let mut ctx = req(glx::OPCODE, 3, 24);
    put32(&mut ctx, 4, 0x200007);
    put32(&mut ctx, 8, VISUAL);
    assert_eq!(send(&ctx).unwrap()[1], 2); // indirect rendering unavailable
    ctx[20] = 1;
    assert!(send(&ctx).is_none());
    assert_eq!(send(&ctx).unwrap()[1], 14); // duplicate
    put32(&mut ctx, 4, 0x400008);
    assert_eq!(send(&ctx).unwrap()[1], 14); // foreign client
    put32(&mut ctx, 4, 0x200008);
    put32(&mut ctx, 16, 0x200009);
    assert_eq!(send(&ctx).unwrap()[1], 160); // missing share group
    put32(&mut ctx, 16, 0x200007);
    assert!(send(&ctx).is_none());
    let mut get = req(glx::OPCODE, 6, 8);
    put32(&mut get, 4, 0x200008);
    assert_eq!(send(&get).unwrap()[8], 1);
    get[1] = 25;
    assert_eq!(id(&send(&get).unwrap(), 36), 0x200007);
    get[1] = 4;
    assert!(send(&get).is_none());
    assert_eq!(send(&get).unwrap()[1], 160);
}

#[test]
fn glx_pbuffer_uses_real_bounded_storage_and_releases_it() {
    let mut gl = glx::Glx::default();
    let mut tree = Drawables::default();
    let mut create = req(glx::OPCODE, 27, 36);
    for (i, v) in [0x40, 0x200001, 2, 0x8041, 64, 0x8040, 32]
        .into_iter()
        .enumerate()
    {
        put32(&mut create, 8 + 4 * i, v);
    }
    assert!(gl
        .handle(1, 0x200000, &create, &mut tree, || false)
        .is_none());
    assert_eq!(tree.get(0x200001).unwrap().pixels.len(), 2048);
    let mut query = req(glx::OPCODE, 29, 8);
    put32(&mut query, 4, 0x200001);
    let r = gl.handle(2, 0x200000, &query, &mut tree, || false).unwrap();
    assert_eq!((id(&r, 44), id(&r, 52)), (64, 32));
    query[1] = 28;
    assert!(gl
        .handle(3, 0x200000, &query, &mut tree, || false)
        .is_none());
    assert!(tree.get(0x200001).is_err());
    put32(&mut create, 24, 4097);
    assert_eq!(
        gl.handle(4, 0x200000, &create, &mut tree, || false)
            .unwrap()[1],
        2
    );
    put32(&mut create, 16, 3);
    assert_eq!(
        gl.handle(5, 0x200000, &create, &mut tree, || false)
            .unwrap()[1],
        16
    );
    assert!(tree.surfaces.is_empty());
}

#[test]
fn desktop_reports_work_area_separately_from_geometry() {
    let mut state = State::default();
    state.set_desktop((1024, 768), (0, 25, 1024, 661));
    let area = intern(&mut state, b"_NET_WORKAREA", true);
    let supported = intern(&mut state, b"_NET_SUPPORTED", true);
    assert_ne!(area, 0);
    let mut b = req(20, 0, 24);
    put32(&mut b, 4, 1);
    put32(&mut b, 8, supported);
    put32(&mut b, 20, 16);
    let r = reply(&mut state, &b);
    assert_eq!(id(&r, 8), 4);
    assert!(r[32..].chunks_exact(4).any(|p| id(p, 0) == area));
    put32(&mut b, 8, area);
    let r = reply(&mut state, &b);
    assert_eq!((r[1], id(&r, 8), id(&r, 16)), (32, 6, 4));
    assert_eq!([32, 36, 40, 44].map(|i| id(&r, i)), [0, 25, 1024, 661]);
    state.set_desktop((800, 600), (50, 20, 770, 599));
    let r = reply(&mut state, &b);
    assert_eq!([32, 36, 40, 44].map(|i| id(&r, i)), [50, 20, 750, 580]);
}

#[test]
fn a_program_that_only_asks_for_the_border_hints_can_drop_its_border() {
    let mut s = State::default();
    s.set_desktop((1024, 768), (0, 25, 1024, 661));
    let hints = intern(&mut s, b"_MOTIF_WM_HINTS", true);
    assert_ne!(hints, 0);
    assert!(!s.borderless(7));
}

#[test]
fn the_background_of_a_file_manager_is_told_from_other_windows() {
    let mut s = State::default();
    s.set_desktop((1024, 768), (0, 25, 1024, 661));
    let kind = intern(&mut s, b"_NET_WM_WINDOW_TYPE", true);
    let normal = intern(&mut s, b"_NET_WM_WINDOW_TYPE_NORMAL", true);
    let background = intern(&mut s, b"_NET_WM_WINDOW_TYPE_DESKTOP", false);
    assert!(!s.is_background(7));
    for (value, expected) in [(normal, false), (background, true)] {
        let mut request = property(0, &value.to_le_bytes());
        put32(&mut request, 8, kind);
        put32(&mut request, 12, 4);
        request[16] = 32;
        put32(&mut request, 20, 1);
        s.handle(2, &request).unwrap();
        assert_eq!(s.is_background(7), expected);
        assert!(!s.is_splash(7));
    }
}

#[test]
fn window_manager_identifies_itself_to_toolkits() {
    let mut state = State::default();
    state.set_desktop((1024, 768), (0, 25, 1024, 661));
    let check = intern(&mut state, b"_NET_SUPPORTING_WM_CHECK", true);
    let name = intern(&mut state, b"_NET_WM_NAME", true);
    let utf8 = intern(&mut state, b"UTF8_STRING", true);
    let supported = intern(&mut state, b"_NET_SUPPORTED", true);
    let normal = intern(&mut state, b"_NET_WM_WINDOW_TYPE_NORMAL", true);
    let mut get = |win, atom| {
        let mut b = req(20, 0, 24);
        put32(&mut b, 4, win);
        put32(&mut b, 8, atom);
        put32(&mut b, 20, 32);
        reply(&mut state, &b)
    };
    // The root and the window itself name the same existing window.
    let r = get(1, check);
    let win = id(&r, 32);
    assert_eq!((r[1], id(&r, 8), win), (32, 33, protocol::WM_WINDOW));
    assert_eq!(id(&get(win, check), 32), win);
    let r = get(win, name);
    assert_eq!((id(&r, 8), &r[32..37]), (utf8, b"anyOS".as_slice()));
    // LibreOffice ignores a window manager without normal windows.
    let r = get(1, supported);
    assert!(r[32..].chunks_exact(4).any(|p| id(p, 0) == normal));
    let tree = Drawables::managed();
    assert_eq!(tree.get(win).unwrap().parent, 1);
    assert!(tree.children(1).is_empty());
    assert_eq!(tree.top, 0);
}

#[test]
fn maximized_state_set_before_mapping_is_an_initial_request() {
    let mut state = State::default();
    state.set_desktop((1024, 768), (0, 25, 1024, 661));
    let wm = intern(&mut state, b"_NET_WM_STATE", true);
    let h = intern(&mut state, b"_NET_WM_STATE_MAXIMIZED_HORZ", true);
    let v = intern(&mut state, b"_NET_WM_STATE_MAXIMIZED_VERT", true);
    let fs = intern(&mut state, b"_NET_WM_STATE_FULLSCREEN", true);
    assert!(state.initial_maximized(42).is_none());
    let bytes = |atoms: &[u32]| atoms.iter().flat_map(|a| a.to_le_bytes()).collect::<Vec<u8>>();
    state.publish_state(42, wm, bytes(&[v, h]));
    assert_eq!(state.initial_maximized(42), Some((wm, [true, true, false], bytes(&[v, h]))));
    state.publish_state(42, wm, bytes(&[v]));
    assert_eq!(state.initial_maximized(42).unwrap().1, [false, true, false]);
    // Fullscreen covers the whole screen and takes precedence.
    state.publish_state(42, wm, bytes(&[v, h, fs]));
    assert!(state.initial_maximized(42).is_none());
}

#[test]
fn setup_offers_argb_in_addition_to_rgb_and_bitmap_formats() {
    let b = protocol::setup_success(0x20_0000, (1920, 1080), 96);
    assert_eq!(8 + 4 * word(&b, 6) as usize, b.len());
    assert_eq!((b[28], b[29]), (1, 3));
    let screen = 40 + (word(&b, 24) as usize).next_multiple_of(4) + 8 * b[29] as usize;
    for (i, format) in [[24, 32, 32], [1, 1, 32], [32, 32, 32]].iter().enumerate() {
        assert_eq!(&b[48 + i * 8..51 + i * 8], format);
    }
    assert_eq!((word(&b, screen + 20), word(&b, screen + 22)), (1920, 1080));
    assert_eq!((id(&b, screen + 32), b[screen + 38]), (VISUAL, 24));
    assert_eq!(b[screen + 39], 3);
    let mut at = screen + 40;
    for (depth, visual) in [(24, VISUAL), (1, 0), (32, protocol::ARGB_VISUAL)] {
        assert_eq!(b[at], depth);
        let count = word(&b, at + 2);
        assert_eq!(count, (depth != 1) as u16);
        at += 8;
        if count == 1 {
            assert_eq!((id(&b, at), b[at + 4]), (visual, 4));
            assert_eq!((id(&b, at + 8), id(&b, at + 12), id(&b, at + 16)),
                       (0xff0000, 0xff00, 0xff));
            at += 24;
        }
    }
    assert_eq!(at, b.len());
}

#[test]
fn argb_visual_preserves_alpha_through_gc_put_copy_and_masked_get() {
    let mut state = State::default();
    let mut tree = Drawables::default();
    let (win, map, pix) = (0x20_0001, 0x20_0002, 0x20_0003);
    let mut cmap = req(78, 0, 16);
    put32(&mut cmap, 4, map);
    put32(&mut cmap, 8, 1);
    put32(&mut cmap, 12, protocol::ARGB_VISUAL);
    assert!(state.handle(1, &cmap).unwrap().is_none());
    assert_eq!(state.colormap_visual(map), Some(protocol::ARGB_VISUAL));
    assert_eq!(state.colormap_visual(protocol::DEFAULT_COLORMAP), Some(VISUAL));

    let mut top = window(win, 1, 2, 1);
    top[1] = 32;
    assert!(tree.window_depth(&top).is_none());
    put32(&mut top, 24, protocol::ARGB_VISUAL);
    put32(&mut top, 28, 1 << 13);
    top.extend_from_slice(&map.to_le_bytes());
    put16(&mut top, 2, 9);
    tree.create(&top).unwrap();
    let mut child = window(win + 3, win, 1, 1);
    child[1] = 0;
    assert_eq!(tree.window_depth(&child), Some(32));
    assert_eq!(tree.get(win).unwrap().pixels, [0, 0]);

    let mut pm = req(53, 32, 16);
    put32(&mut pm, 4, pix);
    put32(&mut pm, 8, win);
    put16(&mut pm, 12, 2);
    put16(&mut pm, 14, 1);
    tree.create(&pm).unwrap();
    let mut gc = GraphicsContext::for_depth(32);
    gc.change(4, &0x40201008u32.to_le_bytes()).unwrap();
    gc.fill(tree.get_mut(pix).unwrap(), &[0, 0, 0, 0, 1, 0, 1, 0]);
    let mut put = req(72, 2, 28);
    put16(&mut put, 12, 1);
    put16(&mut put, 14, 1);
    put16(&mut put, 16, 1);
    put[21] = 32;
    put32(&mut put, 24, 0x80605040);
    tree.get_mut(pix).unwrap().put_image(&put, &gc).unwrap();
    let mut copy = req(62, 0, 28);
    put32(&mut copy, 4, pix);
    put32(&mut copy, 8, win);
    put16(&mut copy, 24, 2);
    put16(&mut copy, 26, 1);
    tree.copy_area(&copy, &gc).unwrap();
    assert_eq!(tree.get(win).unwrap().pixels, [0x40201008, 0x80605040]);
    let mut get = req(73, 2, 20);
    put32(&mut get, 4, win);
    put16(&mut get, 12, 2);
    put16(&mut get, 14, 1);
    put32(&mut get, 16, 0xff000000);
    let mut data = Vec::new();
    tree.get_image(3, &get, &mut Vec::new(), |p| {
        data.extend_from_slice(p);
        Ok(())
    }).unwrap();
    assert_eq!((data[1], id(&data, 8)), (32, protocol::ARGB_VISUAL));
    assert_eq!((id(&data, 32), id(&data, 36)), (0x40000000, 0x80000000));
}

#[test]
fn front_buffer_get_image_masks_clips_and_streams() {
    let mut tree = Drawables::default();
    let xid = 0x200002;
    tree.create(&window(xid, 1, 512, 256)).unwrap();
    tree.get_mut(xid).unwrap().pixels.fill(0xff90abcd);
    let mut get = req(73, 2, 20);
    put32(&mut get, 4, xid);
    put16(&mut get, 12, 512);
    put16(&mut get, 14, 256);
    put32(&mut get, 16, 0xff00ff);
    assert_eq!(protocol::drawable_owner(&get), Some(0x200000));
    let mut output = Vec::new();
    tree.get_image(13, &get, &mut Vec::new(), |p| {
        assert!(p.len() <= 65536);
        output.extend_from_slice(p);
        Ok(())
    })
    .unwrap();
    assert_eq!(
        (word(&output, 2), output[1], id(&output, 4), id(&output, 8)),
        (13, 24, 512 * 256, VISUAL)
    );
    assert_eq!(output.len(), 32 + 512 * 256 * 4);
    assert!(output[32..].chunks_exact(4).all(|p| id(p, 0) == 0x9000cd));
    put16(&mut get, 8, 1);
    tree.get_image(14, &get, &mut Vec::new(), |p| {
        assert_eq!((p[0], p[1], p[10]), (0, 8, 73));
        Ok(())
    })
    .unwrap();
}

#[test]
fn indirect_context_is_reported_only_after_device_probe() {
    let mut gl = glx::Glx::default();
    let mut tree = Drawables::default();
    let mut ctx = req(glx::OPCODE, 3, 24);
    put32(&mut ctx, 4, 0x200008);
    put32(&mut ctx, 8, VISUAL);
    let r = gl.handle(1, 0x200000, &ctx, &mut tree, || false).unwrap();
    assert_eq!(r[1], 2);
    assert_eq!(gl.indirect, None);
    assert!(gl.handle(2, 0x200000, &ctx, &mut tree, || true).is_none());
    assert_eq!(gl.indirect, Some(0x200008));
    put32(&mut ctx, 4, 0x200009);
    let r = gl
        .handle(3, 0x200000, &ctx, &mut tree, || panic!("duplicate device"))
        .unwrap();
    assert_eq!(r[1], 2);
    let mut get = req(glx::OPCODE, 6, 8);
    put32(&mut get, 4, 0x200008);
    let r = gl.handle(4, 0x200000, &get, &mut tree, || false).unwrap();
    assert_eq!((r[0], r[8]), (1, 0));
    get[1] = 4;
    assert!(gl.handle(5, 0x200000, &get, &mut tree, || false).is_none());
    assert_eq!(gl.indirect, None);
    assert!(gl.handle(6, 0x200000, &ctx, &mut tree, || true).is_none());
}

#[test]
fn glx_window_alias_uses_existing_x11_backing_store() {
    let mut gl = glx::Glx::default();
    let mut tree = Drawables::default();
    tree.create(&window(0x200001, 1, 640, 480)).unwrap();
    let mut b = req(glx::OPCODE, 31, 24);
    put32(&mut b, 12, 0x200001);
    put32(&mut b, 16, 0x200002);
    let mut query = req(glx::OPCODE, 29, 8);
    put32(&mut query, 4, 0x200002);
    let mut destroy = req(glx::OPCODE, 32, 8);
    put32(&mut destroy, 4, 0x200002);
    for config in [0x40, 0x42] {
        put32(&mut b, 8, config);
        assert!(gl.handle(1, 0x200000, &b, &mut tree, || false).is_none());
        assert_eq!(gl.target(0x200002), 0x200001);
        let result = gl.handle(2, 0x200000, &query, &mut tree, || false).unwrap();
        assert_eq!((id(&result, 32), id(&result, 36)), (0x8013, config));
        assert!(gl.handle(3, 0x200000, &destroy, &mut tree, || false).is_none());
        assert_eq!(gl.target(0x200002), 0x200002);
        assert_eq!(tree.get(0x200001).unwrap().w, 640);
    }
}

#[test]
fn xft_and_gdk_follow_the_same_fractional_resolution() {
    let mut state = State::default();
    assert_eq!(protocol::screen_mm(2560, 144), 452);
    assert_eq!(protocol::screen_mm(1440, 144), 254);
    let mut b = req(20, 0, 24);
    put32(&mut b, 4, 1);
    put32(&mut b, 20, 128);
    let mut prev = 0;
    for dpi in [96u32, 120, 144, 168, 192, 216, 240, 264, 288] {
        state.set_dpi(dpi);
        let selection = intern(&mut state, b"_XSETTINGS_S0", true);
        let settings = intern(&mut state, b"_XSETTINGS_SETTINGS", true);
        assert!(selection != 0 && state.settings_selection(selection));
        assert!(settings != 0 && !state.settings_selection(settings));
        put32(&mut b, 8, 23);
        let r = reply(&mut state, &b);
        assert_eq!((r[1], id(&r, 8)), (8, 31));
        assert_eq!(&r[32..32 + id(&r, 16) as usize], format!("Xft.dpi:\t{dpi}\n").as_bytes());
        put32(&mut b, 8, settings);
        put32(&mut b, 12, settings);
        let r = reply(&mut state, &b);
        put32(&mut b, 12, 0);
        assert_eq!((r[1], id(&r, 8)), (8, settings));
        let p = &r[32..];
        let serial = id(p, 4);
        assert_eq!((id(p, 0), serial, id(p, 8)), (0, prev + 1, 3));
        prev = serial;
        let mut offset = 12;
        let mut read = |key: &[u8]| {
            assert_eq!(word(p, offset), 0);
            let len = word(p, offset + 2) as usize;
            offset += 4;
            assert_eq!(&p[offset..offset + len], key);
            offset = (offset + len + 3) & !3;
            assert_eq!(id(p, offset), serial);
            offset += 8;
            id(p, offset - 4)
        };
        let xft = read(b"Xft/DPI");
        let scale = read(b"Gdk/WindowScalingFactor");
        let unscaled = read(b"Gdk/UnscaledDPI");
        assert_eq!(offset, p.len());
        assert_eq!(xft, dpi * 1024);
        assert_eq!(scale, dpi / 96);
        assert_eq!(unscaled * scale, xft);
    }
}

#[test]
fn transparent_cursor_copies_one_bit_mask_and_dies_at_free_cursor() {
    let mut tree = Drawables::default();
    let mut state = State::default();
    let mut pix = req(53, 1, 16);
    put32(&mut pix, 4, 6);
    put32(&mut pix, 8, 1);
    put16(&mut pix, 12, 9);
    put16(&mut pix, 14, 2);
    tree.create(&pix).unwrap();
    let mask = tree.get_mut(6).unwrap();
    mask.pixels.fill(0xff000000);
    state.create_cursor(42, Some(mask)).unwrap();
    mask.pixels[17] |= 1;
    state.create_cursor(43, Some(mask)).unwrap();
    state.create_cursor(44, None).unwrap();
    tree.remove(6);
    assert!(state.cursor_hidden(42));
    assert!(!state.cursor_hidden(43));
    assert!(!state.cursor_hidden(44));
    assert!(!state.cursor_hidden(0));
    let mut free = req(95, 0, 8);
    put32(&mut free, 4, 42);
    state.handle(1, &free).unwrap();
    assert!(!state.cursor_hidden(42));
}

#[test]
fn monochrome_mask_roundtrips_with_row_padding_and_plane_mask() {
    let mut tree = Drawables::default();
    let mut pix = req(53, 1, 16);
    put32(&mut pix, 4, 6);
    put32(&mut pix, 8, 1);
    put16(&mut pix, 12, 9);
    put16(&mut pix, 14, 2);
    tree.create(&pix).unwrap();
    let gc = GraphicsContext::default();
    let mut put = req(72, 2, 32);
    put16(&mut put, 12, 9);
    put16(&mut put, 14, 2);
    put[21] = 1;
    put[24..].copy_from_slice(&[0x42, 0xff, 9, 9, 0x81, 0, 8, 8]);
    let mask = tree.get_mut(6).unwrap();
    assert!(mask.put_image(&put[..28], &gc).is_err());
    mask.put_image(&put, &gc).unwrap();
    let mut get = req(73, 2, 20);
    put32(&mut get, 4, 6);
    put16(&mut get, 12, 9);
    put16(&mut get, 14, 2);
    for plane in [0, 1] {
        put32(&mut get, 16, plane);
        let mut reply = Vec::new();
        tree.get_image(3, &get, &mut Vec::new(), |part| {
            reply.extend_from_slice(part);
            Ok(())
        }).unwrap();
        assert_eq!(reply[1], 1);
        assert_eq!(id(&reply, 4), 2);
        let expected = if plane == 0 { [0; 8] } else { [0x42, 1, 0, 0, 0x81, 0, 0, 0] };
        assert_eq!(reply[32..], expected);
    }
}

#[test]
fn gtk_clip_origin_copy_and_overlapping_scroll() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 6, 1)).unwrap();
    let mut put = req(72, 2, 48);
    put16(&mut put, 12, 6);
    put16(&mut put, 14, 1);
    put[21] = 24;
    for i in 0..6 {
        put32(&mut put, 24 + i * 4, i as u32 + 1);
    }
    let mut clip = req(59, 0, 20);
    put16(&mut clip, 8, (-1i16) as u16);
    put16(&mut clip, 12, 2);
    put16(&mut clip, 16, 3);
    put16(&mut clip, 18, 1);
    let mut gc = GraphicsContext::default();
    gc.set_clip(&clip).unwrap();
    let mut copy = GraphicsContext::default();
    copy.copy_from(&gc, (1 << 17) | (1 << 19));
    gc.change(1 << 19, &0u32.to_le_bytes()).unwrap();
    let window = tree.get_mut(4).unwrap();
    window.pixels.fill(0);
    window.put_image(&put, &copy).unwrap();
    assert_eq!(window.pixels, [0, 0xff000002, 0xff000003, 0xff000004, 0, 0]);
    window.put_image(&put, &gc).unwrap();
    let mut scroll = req(62, 0, 28);
    put32(&mut scroll, 4, 4);
    put32(&mut scroll, 8, 4);
    put16(&mut scroll, 20, 1);
    put16(&mut scroll, 24, 6);
    put16(&mut scroll, 26, 1);
    tree.copy_area(&scroll, &copy).unwrap();
    assert_eq!(tree.get(4).unwrap().pixels, [1, 1, 2, 3, 5, 6].map(|x| x | 0xff000000));
}

#[test]
fn close_down_mode_is_local_and_rejects_malformed_changes() {
    let mut state = State::default();
    let mut peer = State::default();
    peer.share_atoms(&state);
    assert_eq!(state.close_down, 0);
    for mode in [1, 0, 2] {
        assert!(state.handle(42, &req(112, mode, 4)).unwrap().is_none());
        assert_eq!(state.close_down, mode);
        assert_eq!(peer.close_down, 0);
    }
    for (mode, size, error) in [(3, 4, 2), (0, 8, 16)] {
        let reply = state.handle(43, &req(112, mode, size)).unwrap().unwrap();
        assert_eq!((reply[1], reply[10]), (error, 112));
        assert_eq!(state.close_down, 2);
    }
}

#[test]
fn screen_saver_settings_belong_to_the_display_and_reject_malformed_changes() {
    let mut state = State::default();
    let mut peer = State::default();
    peer.share_atoms(&state);
    let set = |timeout: i16, interval: i16, blanking, exposures| {
        let mut b = req(107, 0, 12);
        put16(&mut b, 4, timeout as u16);
        put16(&mut b, 6, interval as u16);
        b[8..10].copy_from_slice(&[blanking, exposures]);
        b
    };
    let get = |s: &mut State| {
        let out = reply(s, &req(108, 0, 4));
        assert_eq!(out.len(), 32);
        (word(&out, 8), word(&out, 10), out[12], out[13])
    };
    let default = get(&mut state);
    // A slide show asks, turns the screen saver off and restores it.
    assert!(state.handle(42, &set(0, 30, 0, 0)).unwrap().is_none());
    assert_eq!(get(&mut peer), (0, 30, 0, 0));
    assert!(peer.handle(42, &set(-1, -1, 2, 2)).unwrap().is_none());
    assert_eq!(get(&mut state), default);
    for (b, code, value) in [
        (set(-2, 0, 0, 0), 2, -2i32 as u32), (set(0, -9, 0, 0), 2, -9i32 as u32), (set(7, 7, 3, 0), 2, 3),
        (set(7, 7, 0, 4), 2, 4), (req(107, 0, 8), 16, 0), (req(108, 0, 8), 16, 0),
        (req(115, 2, 4), 2, 2), (req(115, 0, 8), 16, 0),
    ] {
        let err = state.handle(43, &b).unwrap().unwrap();
        assert_eq!((err[0], err[1], word(&err, 2), id(&err, 4), err[10]), (0, code, 43, value, b[0]));
        assert_eq!(get(&mut state), default);
    }
    for mode in [0, 1] {
        assert!(state.handle(42, &req(115, mode, 4)).unwrap().is_none());
    }
}

#[test]
fn bell_checks_length_and_signed_percentage_without_closing_the_connection() {
    let mut state = State::default();
    for percent in [-100i8, -1, 0, 1, 100] {
        assert!(state.handle(42, &req(104, percent as u8, 4)).unwrap().is_none());
    }
    for percent in [-128i8, -101, 101, 127] {
        let err = state.handle(42, &req(104, percent as u8, 4)).unwrap().unwrap();
        assert_eq!((err[0], err[1], word(&err, 2), err[10]), (0, 2, 42, 104));
        assert_eq!(id(&err, 4), percent as u32);
    }
    let err = state.handle(43, &req(104, 0, 8)).unwrap().unwrap();
    assert_eq!((err[1], word(&err, 2), err[10]), (16, 43, 104));
    assert!(state.handle(44, &req(104, 0, 4)).unwrap().is_none());
}

#[test]
fn characters_roundtrip_through_the_advertised_keymap() {
    let mut s = State::default();
    let mut keys = req(101, 0, 8);
    keys[4] = 8;
    keys[5] = 112;
    let map = reply(&mut s, &keys);
    // Every character that a keyboard layout of the desktop can produce.
    let typed = "äöüÄÖÜß€§°²³µ´¨£¢¦éèàçùóÓąĄćĆęĘłŁńŃśŚźŹżŻ";
    let mut seen = std::collections::HashSet::new();
    for ch in (b'!'..=b'~').map(char::from).chain(typed.chars()) {
        let (key, state) = protocol::character_key(ch as u32).unwrap();
        assert!(seen.insert((key, state)), "{ch}");
        let column = [0, 1, 4, 5][usize::from(state & 1) + 2 * usize::from(state >> 7)];
        let sym = id(&map, 32 + 24 * (key as usize - 8) + 4 * column);
        assert_eq!(sym, match ch { '\u{100}'..='\u{1ff}' => 0x100_0000 | ch as u32, _ => ch as u32 });
    }
    assert!(protocol::character_key('ж' as u32).is_none());
}

#[test]
fn modal_and_document_keep_their_own_map_state() {
    let mut tree = Drawables::default();
    for (xid, parent) in [(4, 1), (5, 4), (6, 1), (7, 6)] {
        tree.create(&window(xid, parent, 4, 4)).unwrap();
        tree.get_mut(xid).unwrap().mapped = true;
    }
    tree.select_top(6);
    for id in 4..=7 {
        assert_eq!(protocol::map_state(&tree, id), 2);
    }
    tree.remove(6);
    assert_eq!(tree.top, 4);
    assert_eq!(tree.children(4), [5]);
    assert!(tree.get(7).is_err());
}

#[test]
fn relative_lines_and_open_polygon_obey_clipping() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 5, 4)).unwrap();
    let s = tree.get_mut(4).unwrap();
    let mut gc = GraphicsContext::default();
    gc.color = 7;
    let mut line = req(65, 1, 24);
    line[12..].copy_from_slice(&[1, 0, 2, 0, 2, 0, 0, 0, 0, 0, 255, 255]);
    s.geometry(&line, &gc).unwrap();
    assert_eq!(s.pixels.iter().filter(|&&c| c == 7).count(), 4);
    assert_eq!(s.pixels[8], 7);
    let mut clip = req(59, 0, 20);
    clip[12..].copy_from_slice(&[2, 0, 1, 0, 3, 0, 2, 0]);
    gc.set_clip(&clip).unwrap();
    let mut poly = req(69, 0, 32);
    poly[16..].copy_from_slice(&[1, 0, 0, 0, 4, 0, 0, 0, 4, 0, 3, 0, 1, 0, 3, 0]);
    gc.color = 9;
    s.geometry(&poly, &gc).unwrap();
    let filled: Vec<_> = (0..20).filter(|&i| s.pixels[i] == 9).collect();
    assert_eq!(filled, [7, 8, 12, 13]);
    poly[13] = 2;
    assert!(s.geometry(&poly, &gc).is_err());
}

#[test]
fn copy_plane_expands_the_selected_bit_to_gc_colors() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 3, 1)).unwrap();
    tree.create(&window(5, 1, 3, 1)).unwrap();
    tree.get_mut(4).unwrap().pixels.copy_from_slice(&[4, 5, 2]);
    let mut gc = GraphicsContext::default();
    gc.change(12, &[7, 0, 0, 0, 9, 0, 0, 0]).unwrap();
    let mut copy = req(63, 0, 32);
    put32(&mut copy, 4, 4);
    put32(&mut copy, 8, 5);
    put16(&mut copy, 24, 3);
    put16(&mut copy, 26, 1);
    put32(&mut copy, 28, 4);
    tree.copy_area(&copy, &gc).unwrap();
    assert_eq!(
        tree.get(5).unwrap().pixels,
        [0xff000007, 0xff000007, 0xff000009]
    );
}

#[test]
fn popup_override_redirect_survives_event_mask_changes() {
    let mut tree = Drawables::default();
    let mut popup = window(4, 1, 120, 26);
    put32(&mut popup, 28, 1 << 9);
    popup.extend_from_slice(&1u32.to_le_bytes());
    tree.create(&popup).unwrap();
    assert!(tree.get(4).unwrap().override_redirect);
    tree.attributes(4, 1 << 11, &1u32.to_le_bytes()).unwrap();
    assert!(tree.get(4).unwrap().override_redirect);
    tree.attributes(4, 1 << 9, &0u32.to_le_bytes()).unwrap();
    assert!(!tree.get(4).unwrap().override_redirect);
}

#[test]
fn dock_icon_selects_largest_bounded_argb_frame() {
    let mut state = State::default();
    let atom = intern(&mut state, b"_NET_WM_ICON", false);
    let mut install = |frames: &[u32], kind: u32| {
        let bytes: Vec<u8> = frames.iter().flat_map(|x| x.to_le_bytes()).collect();
        let mut request = property(0, &bytes);
        put32(&mut request, 8, atom);
        put32(&mut request, 12, kind);
        request[16] = 32;
        put32(&mut request, 20, frames.len() as u32);
        state.handle(2, &request).unwrap();
        state
            .window_icon(7, 3)
            .map(|(w, h, data)| (w, h, data.to_vec()))
    };
    let pixel = 0xff225588;
    let frames = [
        1, 1, pixel, 3, 1, pixel, 0x800000ff, 0, 4, 1, pixel, pixel, pixel, pixel,
    ];
    let (w, h, pixels) = install(&frames, 6).unwrap();
    assert_eq!((w, h), (3, 1));
    assert_eq!(id(&pixels, 4), 0x800000ff);
    assert_eq!(install(&frames, 31), None);
    assert_eq!(install(&[1, 1, 0x00ffffff], 6), None);
    assert_eq!(install(&[1, 0], 6), None);
    assert_eq!(install(&[4, 4, pixel], 6), None);
    assert_eq!(install(&[u32::MAX, 2, pixel], 6), None);
}

#[test]
fn core_fonts_are_bounded_and_queryable() {
    let mut state = State::default();
    let mut list = req(49, 0, 12);
    put16(&mut list, 4, 1);
    put16(&mut list, 6, 4);
    list[8..].copy_from_slice(b"F?X*");
    let names = reply(&mut state, &list);
    assert_eq!(word(&names, 8), 1);
    assert_eq!(&names[32..38], b"\x05fixed");
    put16(&mut list, 4, 0);
    assert_eq!(word(&reply(&mut state, &list), 8), 0);
    put16(&mut list, 4, 20);
    list[8..].copy_from_slice(b"nope");
    assert_eq!(word(&reply(&mut state, &list), 8), 0);
    put16(&mut list, 6, 5);
    assert_eq!(state.handle(42, &list).unwrap().unwrap()[1], 16);

    let mut open = req(45, 0, 17);
    put32(&mut open, 4, 8);
    put16(&mut open, 8, 5);
    open[12..17].copy_from_slice(b"fixed");
    assert!(state.handle(42, &open).unwrap().is_none());
    assert!(state.text_fonts.contains_key(&8));
    assert_eq!(state.handle(42, &open).unwrap().unwrap()[1], 14);
    put32(&mut open, 4, 9);
    open[12..17].copy_from_slice(b"nope!");
    assert_eq!(state.handle(42, &open).unwrap().unwrap()[1], 15);
    let query = protocol::fonts::query(&mut state, 42, &req(47, 0, 8));
    assert_eq!(query.len(), 68);
    assert_eq!(id(&query, 4), 9);
    assert_eq!(word(&query, 46), 1);
    assert_eq!(Some(id(&query, 60)), state.atom(b"FONT"));
    let mut name = req(17, 0, 8);
    put32(&mut name, 4, id(&query, 64));
    let name = state.handle(42, &name).unwrap().unwrap();
    assert_eq!(&name[32..32 + word(&name, 8) as usize], protocol::fonts::XLFD);
    assert_eq!(word(&query, 12), 8);
    assert_eq!(word(&query, 28), 8);
    assert_eq!(word(&query, 52) + word(&query, 54), 16);
    let extents = protocol::fonts::query(&mut state, 42, &req(48, 1, 14));
    assert_eq!(id(&extents, 16), 24);
    let mut close = req(46, 0, 8);
    put32(&mut close, 4, 8);
    assert!(state.handle(42, &close).unwrap().is_none());
    assert!(!state.text_fonts.contains_key(&8));
    assert_eq!(state.handle(42, &close).unwrap().unwrap()[1], 7);
}

#[test]
fn polytext16_decodes_char2b_signed_deltas_and_font_shifts() {
    let mut text = req(75, 0, 31);
    put32(&mut text, 4, 0x200004);
    put16(&mut text, 12, 4);
    text[16..31].copy_from_slice(&[2, 0xfe, 0, 65, 3, 0xa9, 255, 0, 0x20, 0, 8, 1, 4, 0, 66]);
    let mut chars = Vec::new();
    protocol::fonts::text(&text, |font| font == 0x200008, |x, ch| chars.push((x, ch))).unwrap();
    assert_eq!(chars, [(2, 'A'), (10, 'Ω'), (22, 'B')]);
    assert_eq!(protocol::drawable_owner(&text), Some(0x200000));
    assert_eq!(protocol::fonts::text(&text, |_| false, |_, _| {}), Err((7, 0x200008)));
    text[16] = 100;
    assert_eq!(protocol::fonts::text(&text, |_| true, |_, _| {}), Err((16, 0)));
}

#[test]
fn core_text_uses_drawable_pixels_with_clipping_and_background() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 32, 16)).unwrap();
    tree.create(&window(5, 4, 32, 16)).unwrap();
    let dest = tree.get_mut(5).unwrap();
    dest.pixels.fill(0xff123456);
    let mut gc = GraphicsContext::default();
    let mut clip = req(59, 0, 20);
    put16(&mut clip, 12, 8);
    put16(&mut clip, 16, 8);
    put16(&mut clip, 18, 16);
    gc.set_clip(&clip).unwrap();
    let mut text = req(75, 0, 24);
    put16(&mut text, 14, 13);
    text[16..].copy_from_slice(&[3, 0, 0, 65, 0, 66, 0, 67]);
    gc.text(dest, &text, |_| true, |_, _| panic!()).unwrap();
    assert!(dest.pixels.contains(&gc.color));
    for (i, &pixel) in dest.pixels.iter().enumerate() {
        if !(8..16).contains(&(i % 32)) {
            assert_eq!(pixel, 0xff123456);
        }
    }
    let mut image = req(76, 1, 17);
    put16(&mut image, 12, 8);
    put16(&mut image, 14, 13);
    image[16] = b' ';
    gc.text(dest, &image, |_| true, |_, _| panic!()).unwrap();
    assert!(!dest.pixels.contains(&gc.color));
    assert_eq!(dest.pixels[8], 0xff000001);
    let mut wide = req(77, 1, 18);
    put16(&mut wide, 12, 8);
    put16(&mut wide, 14, 13);
    wide[16..18].copy_from_slice(&[0x03, 0xa9]);
    gc.text(dest, &wide, |_| true, |ch, cell| {
        assert_eq!(ch, 'Ω');
        cell[0] = 0xffffffff;
    }).unwrap();
    assert_eq!(dest.pixels[8], gc.color);
}

#[test]
fn managed_window_decoration_hints_at_map_time() {
    let mut state = State::default();
    state.set_desktop((1024, 768), (0, 0, 1024, 768));
    let motif = intern(&mut state, b"_MOTIF_WM_HINTS", false);
    let kind = intern(&mut state, b"_NET_WM_WINDOW_TYPE", true);
    let splash = intern(&mut state, b"_NET_WM_WINDOW_TYPE_SPLASH", true);
    assert_ne!(splash, 0);
    assert!(!state.borderless(7));
    let mut install = |atom, ty, values: &[u32]| {
        let bytes: Vec<u8> = values.iter().flat_map(|x| x.to_le_bytes()).collect();
        let mut request = property(0, &bytes);
        put32(&mut request, 8, atom);
        put32(&mut request, 12, ty);
        request[16] = 32;
        put32(&mut request, 20, values.len() as u32);
        state.handle(2, &request).unwrap();
        state.borderless(7)
    };
    assert!(!install(motif, motif, &[2, 0, 0]));
    assert!(!install(motif, 6, &[2, 0, 0, 0, 0]));
    assert!(!install(motif, motif, &[1, 0, 0, 0, 0]));
    assert!(install(motif, motif, &[2, 0, 0, 0, 0]));
    assert!(!install(motif, motif, &[0; 5]));
    assert!(!install(kind, 6, &[splash]));
    assert!(install(kind, 4, &[splash]));
    assert!(!install(motif, motif, &[2, 0, 1, 0, 0]));
    assert!(!state.borderless(8));
}

#[test]
fn glx_rgb_and_argb_configs_keep_their_visual_depth_and_stencil() {
    let mut gl = glx::Glx::default();
    let mut tree = Drawables::default();
    let list = gl.handle(1, 0x200000, &req(glx::OPCODE, 21, 8), &mut tree, || false).unwrap();
    let expected = [
        (0x40, VISUAL, 24, 8),
        (0x41, protocol::ARGB_VISUAL, 24, 8),
        (0x42, VISUAL, 24, 0),
    ];
    let stride = 8 * id(&list, 12) as usize;
    assert_eq!(id(&list, 8) as usize, expected.len());
    assert_eq!(list.len(), 32 + expected.len() * stride);
    for (row, (config, visual, depth, stencil)) in list[32..].chunks_exact(stride).zip(expected) {
        let attr = |key| id(row.chunks_exact(8).find(|p| id(p, 0) == key).unwrap(), 4);
        assert_eq!((attr(0x8013), attr(0x800b)), (config, visual));
        assert_eq!((attr(12), attr(13)), (depth, stencil));
        assert_eq!(attr(0x8010) & 5, 5); // GLX_WINDOW_BIT | GLX_PBUFFER_BIT
    }
}

fn glx_round_trip(config: u32, visual: u32, pixmap_depth: u8) {
    let mut gl = glx::Glx::default();
    let mut tree = Drawables::default();
    let mut send = |b: &[u8]| gl.handle(1, 0x200000, b, &mut tree, || false);
    let mut ctx = req(glx::OPCODE, 24, 28);
    put32(&mut ctx, 4, 0x200007);
    put32(&mut ctx, 8, config);
    put32(&mut ctx, 16, 0x8014);
    ctx[24] = 1;
    assert!(send(&ctx).is_none());
    let mut query = req(glx::OPCODE, 25, 8);
    put32(&mut query, 4, 0x200007);
    let result = send(&query).unwrap();
    assert_eq!((id(&result, 40), id(&result, 44)), (0x800b, visual));
    assert_eq!((id(&result, 56), id(&result, 60)), (0x8013, config));
    let mut pb = req(glx::OPCODE, 27, 36);
    for (i, v) in [config, 0x200001, 2, 0x8041, 8, 0x8040, 4].into_iter().enumerate() {
        put32(&mut pb, 8 + 4 * i, v);
    }
    assert!(send(&pb).is_none());
    query[1] = 29;
    put32(&mut query, 4, 0x200001);
    let result = send(&query).unwrap();
    assert_eq!((id(&result, 32), id(&result, 36)), (0x8013, config));
    assert_eq!(tree.get(0x200001).unwrap().depth, pixmap_depth);
}

#[test]
fn glx_argb_config_round_trips_through_context_and_pbuffer() {
    glx_round_trip(0x41, protocol::ARGB_VISUAL, 32);
}

#[test]
fn glx_no_stencil_also_accepts_an_indirect_context() {
    let mut gl = glx::Glx::default();
    let mut tree = Drawables::default();
    let mut ctx = req(glx::OPCODE, 24, 28);
    put32(&mut ctx, 4, 0x200007);
    put32(&mut ctx, 8, 0x42);
    put32(&mut ctx, 16, 0x8014);
    assert!(gl.handle(1, 0x200000, &ctx, &mut tree, || true).is_none());
    assert_eq!(gl.indirect, Some(0x200007));
    let mut query = req(glx::OPCODE, 25, 8);
    put32(&mut query, 4, 0x200007);
    let result = gl.handle(2, 0x200000, &query, &mut tree, || false).unwrap();
    assert_eq!((id(&result, 56), id(&result, 60)), (0x8013, 0x42));
}

#[test]
fn glx_rgb_configs_with_different_stencil_buffers_keep_their_ids() {
    // Both color buffers are RGB24 even when there is no stencil attachment.
    glx_round_trip(0x40, VISUAL, 24);
    glx_round_trip(0x42, VISUAL, 24);
}

#[test]
fn canvas_fit_keeps_aspect_ratio_and_never_enlarges() {
    assert_eq!(protocol::fit_canvas((1024, 768), (1024, 633)), (844, 633));
    assert_eq!(protocol::fit_canvas((1110, 490), (1600, 800)), (1110, 490));
    assert_eq!(protocol::fit_canvas((1110, 490), (1024, 661)), (1024, 452));
    assert_eq!(protocol::fit_canvas((800, 900), (1024, 675)), (600, 675));
    assert_eq!(protocol::fit_canvas((1110, 490), (0, 0)), (1110, 490));
}

#[test]
fn managed_dialog_reflows_inside_work_area_without_scaling_other_windows() {
    let mut state = State::default();
    state.set_desktop((1024, 768), (0, 25, 1024, 661));
    let transient = intern(&mut state, b"WM_TRANSIENT_FOR", true);
    let kind = intern(&mut state, b"_NET_WM_WINDOW_TYPE", true);
    let dialog = intern(&mut state, b"_NET_WM_WINDOW_TYPE_DIALOG", true);
    let splash = intern(&mut state, b"_NET_WM_WINDOW_TYPE_SPLASH", true);
    let motif = intern(&mut state, b"_MOTIF_WM_HINTS", false);
    let install = |state: &mut State, atom, ty, values: &[u32]| {
        let bytes: Vec<u8> = values.iter().flat_map(|x| x.to_le_bytes()).collect();
        let mut request = property(0, &bytes);
        put32(&mut request, 8, atom);
        put32(&mut request, 12, ty);
        request[16] = 32;
        put32(&mut request, 20, values.len() as u32);
        state.handle(2, &request).unwrap();
    };
    let fit = |state: &State, w, h| state.fit_dialog(7, (w, h), (1024, 661), 28);
    assert_eq!(fit(&state, 1200, 900), (1200, 900));
    install(&mut state, transient, 33, &[0]);
    assert_eq!(state.transient_for(7), None);
    install(&mut state, transient, 33, &[8]);
    assert_eq!(state.transient_for(7), Some(8));
    assert_eq!(state.transient_for(8), None);
    assert_eq!(fit(&state, 1200, 900), (1024, 633));
    install(&mut state, kind, 4, &[splash]);
    assert_eq!(fit(&state, 1200, 900), (1200, 900));
    install(&mut state, kind, 4, &[dialog]);
    assert_eq!(fit(&state, 1200, 500), (1024, 500));
    assert_eq!(fit(&state, 640, 800), (640, 633));
    assert_eq!(fit(&state, 480, 320), (480, 320));
    install(&mut state, motif, motif, &[2, 0, 0, 0, 0]);
    assert_eq!(fit(&state, 640, 800), (640, 661));
}

#[test]
fn destroyed_window_properties_release_space_and_bad_alloc_keeps_display_alive() {
    let mut state = State::default();
    let mut change = req(18, 0, 24 + 128 * 1024);
    put32(&mut change, 8, 35);
    put32(&mut change, 12, 6);
    change[16] = 32;
    put32(&mut change, 20, 32 * 1024);
    for window in 1..=16 {
        put32(&mut change, 4, window);
        assert!(state.handle(1, &change).unwrap().is_none());
    }
    // A further property must produce a protocol error, not a disconnect.
    put32(&mut change, 4, 17);
    let response = state.handle(52, &change).unwrap().unwrap();
    assert_eq!(response, protocol::error(52, 11, 18, 0));
    // Simulate withdrawing a transient parent and its child.
    state.retire_properties(|win| win != 15 && win != 16);
    assert!(state.handle(53, &change).unwrap().is_none());
    let mut list = req(21, 0, 8);
    for window in [1, 14, 15, 16, 17] {
        put32(&mut list, 4, window);
        let reply = state.handle(54, &list).unwrap().unwrap();
        assert_eq!(word(&reply, 8), u16::from(!matches!(window, 15 | 16)));
    }
}

#[test]
fn tray_manager_advertises_embedding_and_bounds_balloon_messages() {
    use protocol::tray::{Message, Request, icon};
    let mut state = State::default();
    state.set_dpi(96);
    let mut selection = req(23, 0, 8);
    put32(&mut selection, 4, intern(&mut state, b"_NET_SYSTEM_TRAY_S0", true));
    let mut owners = protocol::Selections::default();
    let replies = owners.request(7, &state, 8, &selection, |_| true);
    assert!(matches!(replies.as_slice(), [protocol::SelectionEvent::Core(7, b)] if id(b,8)==1));
    let mut dock = req(25, 0, 44);
    put32(&mut dock, 4, 1);
    dock[12] = 33;
    dock[13] = 32;
    put32(&mut dock, 20, intern(&mut state, b"_NET_SYSTEM_TRAY_OPCODE", true));
    put32(&mut dock, 32, 123);
    assert!(matches!(state.tray_request(&dock), Some(Request::Dock(123))));
    assert_eq!(id(&state.embedded(123, 8), 4), 123);
    dock[13] = 8;
    assert!(state.tray_request(&dock).is_none());
    let mut msg = Message::default();
    msg.begin(4097, 1000, 1);
    assert!(msg.append(b"rejected").is_none());
    msg.begin(3, 1000, 2);
    msg.cancel(2);
    assert!(msg.append(b"abc").is_none());
    msg.begin(3, 50000, 3);
    assert!(msg.append(&[0xe2,0x82]).is_none());
    assert_eq!(msg.append(&[0xac,0,0]), Some(("€",30000)));
    assert!(msg.append(b"again").is_none());
    let pixels = icon(&[0x80800000; 8], 4, 2, 32);
    assert_eq!(pixels[0],0);
    assert_eq!(pixels[128],0x80ff0000);
    assert_eq!(pixels.iter().filter(|&&p| p!=0).count(),128);
}

#[test]
fn tray_menu_passes_rows_and_the_choice() {
    use protocol::tray::{menu_rows, Request};
    let mut state = State::default();
    assert!(state.tray_choice(123, 7).is_none());
    let atom = intern(&mut state, b"_ANYOS_TRAY_MENU", false);
    let mut ready = req(25, 0, 44);
    put32(&mut ready, 4, 1);
    ready[12] = 33;
    ready[13] = 32;
    put32(&mut ready, 16, 123);
    put32(&mut ready, 20, atom);
    assert!(matches!(state.tray_request(&ready), Some(Request::Menu(123))));
    let choice = state.tray_choice(123, -7).unwrap();
    assert_eq!((choice[0], choice[1], id(&choice, 4), id(&choice, 8)), (33, 32, 123, atom));
    assert_eq!(id(&choice, 12) as i32, -7);

    let (text, numbers) = menu_rows("1\t\tOpen|now\n2\ts\t\n3\tdc\tAt login\n9\tm\tMore\n".as_bytes()).unwrap();
    assert_eq!(text, "Open/now|-|\u{1d}✓ At login|More ›");
    assert_eq!(numbers, [1, 2, 3, 9]);
    assert!(menu_rows(b"").is_none());
    assert!(menu_rows(b"x\t\tOpen\n").is_none());
    assert_eq!(menu_rows("1\t\ta\n".repeat(80).as_bytes()).unwrap().1.len(), 64);
}

#[test]
fn raster_functions_honor_plane_masks_and_keep_depth_24_opaque() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 1, 1)).unwrap();
    let surface = tree.get_mut(4).unwrap();
    let mut rect = [0; 8];
    put16(&mut rect, 4, 1);
    put16(&mut rect, 6, 1);
    // Source and destination enumerate all four pairs across their low nibble.
    for op in 0u32..16 {
        let mut gc = GraphicsContext::default();
        gc.change(1, &op.to_le_bytes()).unwrap();
        gc.change(2, &15u32.to_le_bytes()).unwrap();
        gc.change(4, &3u32.to_le_bytes()).unwrap();
        surface.pixels[0] = 0xffabcd05;
        gc.fill(surface, &rect);
        assert_eq!(surface.pixels[0], 0xffabcd00 | op);
    }
}

#[test]
fn inverted_outline_draws_each_corner_once_and_erases_without_damage() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 4, 4)).unwrap();
    let surface = tree.get_mut(4).unwrap();
    surface.pixels.fill(0xffffffff);
    let mut rectangle = req(67, 0, 20);
    put16(&mut rectangle, 16, 3);
    put16(&mut rectangle, 18, 3);
    let mut src = GraphicsContext::default();
    src.change(1, &6u32.to_le_bytes()).unwrap();
    src.change(2, &0x00ffffffu32.to_le_bytes()).unwrap();
    src.change(4, &0x00ffffffu32.to_le_bytes()).unwrap();
    let mut gc = GraphicsContext::default();
    gc.copy_from(&src, 7);
    surface.geometry(&rectangle, &gc).unwrap();
    assert_eq!(surface.pixels.iter().filter(|&&c| c == 0xff000000).count(), 12);
    surface.geometry(&rectangle, &gc).unwrap();
    assert!(surface.pixels.iter().all(|&c| c == 0xffffffff));
}

#[test]
fn destroy_notifies_mapped_window_and_children_before_parent() {
    let mut tree = Drawables::default();
    for (win, parent) in [(4, 1), (5, 4), (6, 1)] {
        tree.create(&window(win, parent, 32, 32)).unwrap();
        let surface = tree.get_mut(win).unwrap();
        surface.mapped = true;
        surface.events = (1 << 17) | (1 << 19);
    }
    let mut focus = Some((5, 2));
    let events = protocol::destroy(&mut tree, &mut focus, 4, 1 << 19, 456).unwrap();
    let actual: Vec<_> = events.iter().map(|e| {
        assert_eq!(word(e, 2), 456);
        (e[0], id(e, 4), id(e, 8))
    }).collect();
    assert_eq!(actual, [(18,4,4),(18,1,4),(17,5,5),(17,4,5),(17,4,4),(17,1,4)]);
    assert_eq!(focus, Some((1, 0)));
    assert!(tree.get(4).is_err() && tree.get(5).is_err());
    assert_eq!(tree.top, 6);
    assert_eq!(protocol::destroy(&mut tree, &mut focus, 4, 0, 7), Err(3));
    assert!(protocol::destroy(&mut tree, &mut focus, 1, 0, 7).unwrap().is_empty());
    assert!(tree.get(6).unwrap().mapped);
}

#[test]
fn destroy_unmapped_window_still_completes_close_handshake() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 32, 32)).unwrap();
    tree.get_mut(4).unwrap().events = 1 << 17;
    let events = protocol::destroy(&mut tree, &mut None, 4, 0, 55).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!((events[0][0], id(&events[0], 4), id(&events[0], 8)), (17, 4, 4));
}

#[test]
fn maximize_toggles_requested_axes_and_preserves_other_window_state() {
    let mut state = State::default();
    state.set_desktop((1024, 768), (0, 25, 1024, 661));
    let wm = intern(&mut state, b"_NET_WM_STATE", true);
    let fs = intern(&mut state, b"_NET_WM_STATE_FULLSCREEN", true);
    let h = intern(&mut state, b"_NET_WM_STATE_MAXIMIZED_HORZ", true);
    let v = intern(&mut state, b"_NET_WM_STATE_MAXIMIZED_VERT", true);
    let other = intern(&mut state, b"_NET_WM_STATE_ABOVE", false);
    let mut change = req(18, 0, 28);
    put32(&mut change, 4, 42);
    put32(&mut change, 8, wm);
    put32(&mut change, 12, 4);
    change[16] = 32;
    put32(&mut change, 20, 1);
    put32(&mut change, 24, other);
    assert!(state.handle(1, &change).unwrap().is_none());
    let mut apply = |action, flags| {
        let (atom, axes, bytes) = state.change_wm_state(42, action, flags)?;
        state.publish_state(42, atom, bytes);
        Some((atom, axes))
    };
    assert_eq!(apply(1, [v, h]), Some((wm, [true, true, false])));
    assert_eq!(apply(1, [h, 0]), Some((wm, [true, true, false])));
    assert_eq!(apply(1, [fs, 0]), Some((wm, [true, true, true])));
    assert_eq!(apply(2, [fs, 0]), Some((wm, [true, true, false])));
    assert_eq!(apply(2, [v, 0]), Some((wm, [true, false, false])));
    assert_eq!(apply(0, [v, h]), Some((wm, [false, false, false])));
    assert_eq!(apply(2, [other, 0]), None);
    let mut get = req(20, 0, 24);
    put32(&mut get, 4, 42);
    put32(&mut get, 8, wm);
    put32(&mut get, 20, 16);
    assert_eq!(&reply(&mut state, &get)[32..], &other.to_le_bytes());
}

#[test]
fn composition_borrows_covering_pixels_but_preserves_overlays() {
    let mut tree = Drawables::default();
    let mut scratch = vec![];
    tree.create(&window(4, 1, 5, 2)).unwrap();
    tree.create(&window(5, 4, 5, 2)).unwrap();
    tree.create(&window(6, 4, 1, 1)).unwrap();
    let frame = tree.compose(&mut scratch).unwrap();
    assert_eq!(frame.as_ptr(), tree.get(4).unwrap().pixels.as_ptr());
    tree.get_mut(5).unwrap().mapped = true;
    tree.get_mut(5).unwrap().pixels.fill(0xff112233);
    let frame = tree.compose(&mut scratch).unwrap();
    assert_eq!(frame.as_ptr(), tree.get(5).unwrap().pixels.as_ptr());
    let overlay = tree.get_mut(6).unwrap();
    overlay.mapped = true;
    overlay.pixels[0] = 0xffabcdef;
    overlay.x = 5;
    assert_eq!(tree.compose(&mut scratch).unwrap()[0], 0xff112233);
    assert!(scratch.is_empty());
    tree.get_mut(6).unwrap().x = 0;
    let frame = tree.compose(&mut scratch).unwrap();
    assert_eq!(frame[0], 0xffabcdef);
    assert_eq!(frame[1..], [0xff112233; 9]);
}

#[test]
fn uxterm_fixed_alias_and_recolor_cursor_lifetime() {
    let mut state = State::default();
    let name = b"-misc-fixed-medium-r-semicondensed--13-120-75-75-c-60-iso10646-1";
    let mut open = req(45, 0, 12 + name.len());
    put32(&mut open, 4, 8);
    put16(&mut open, 8, name.len() as u16);
    open[12..12 + name.len()].copy_from_slice(name);
    assert!(state.handle(42, &open).unwrap().is_none());
    assert!(state.text_fonts.contains_key(&8));

    let mut glyph = req(94, 0, 32);
    put32(&mut glyph, 4, 9);
    put32(&mut glyph, 8, 8);
    put32(&mut glyph, 12, 8);
    put16(&mut glyph, 16, 88);
    put16(&mut glyph, 18, 32);
    assert!(state.handle(42, &glyph).unwrap().is_none());
    put32(&mut glyph, 12, 99);
    assert_eq!(state.handle(42, &glyph).unwrap().unwrap(), protocol::error(42, 7, 94, 99));
    let mut color = req(96, 0, 20);
    put32(&mut color, 4, 9);
    put16(&mut color, 8, u16::MAX);
    assert!(state.handle(42, &color).unwrap().is_none());
    assert_eq!(state.handle(42, &req(96, 0, 16)).unwrap().unwrap()[1], 16);
    let mut free = req(95, 0, 8);
    put32(&mut free, 4, 9);
    assert!(state.handle(42, &free).unwrap().is_none());
    assert_eq!(state.handle(42, &color).unwrap().unwrap(), protocol::error(42, 6, 96, 9));
}

#[path = "../../bin/lxegui/src/x11/buttons.rs"]
mod buttons;
#[path = "../../bin/lxegui/src/x11/xi.rs"]
mod xi;

/// Two windows, the inner one with the given core events. XInput2 selects
/// presses, releases and movement of the pointer in `selected`.
fn pointer_windows(selected: &[u32], core: u32) -> (Drawables, xi::Input) {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 100, 50)).unwrap();
    tree.create(&window(5, 4, 20, 10)).unwrap();
    for win in [4, 5] {
        tree.get_mut(win).unwrap().mapped = true;
    }
    tree.get_mut(4).unwrap().events = 0x4c;
    tree.get_mut(5).unwrap().events = core;
    let mut input = xi::Input::default();
    for &win in selected {
        select_pointer(&tree, &mut input, win, 0b1110000);
    }
    (tree, input)
}

fn select_pointer(tree: &Drawables, input: &mut xi::Input, win: u32, events: u32) {
    let mut select = req(xi::OPCODE, 46, 20);
    put32(&mut select, 4, win);
    put16(&mut select, 8, 1);
    put16(&mut select, 12, 1);
    put16(&mut select, 14, 1);
    put32(&mut select, 16, events);
    assert!(input.request(1, &select, tree, (0, 0, 0), 0, 4).is_none());
}

#[test]
fn a_click_takes_xinput2_or_the_core_protocol_but_never_both() {
    use xi::Route::{Core, Xi};
    const PRESS: u32 = 1 << 2;
    let outer = Some(Xi(4, 0b1110000));
    // The same window selected both: a second click would close a menu again.
    let (tree, input) = pointer_windows(&[4], 0);
    assert_eq!(input.route(&tree, 4, 4, PRESS, None, None), outer);
    assert_eq!(input.route(&tree, 5, 4, PRESS, None, None), outer);
    // The inner window comes first, whichever protocol it uses.
    let (tree, input) = pointer_windows(&[4], PRESS);
    assert_eq!(input.route(&tree, 5, 4, PRESS, None, None), Some(Core));
    let (tree, input) = pointer_windows(&[4, 5], PRESS);
    assert_eq!(input.route(&tree, 5, 4, PRESS, None, None), Some(Xi(5, 0b1110000)));
    // Programs without XInput2 keep the core events.
    let (tree, input) = pointer_windows(&[], 0);
    assert_eq!(input.route(&tree, 5, 4, PRESS, None, None), Some(Core));
    // A core grab takes everything, with owner_events only what is left over.
    let (tree, input) = pointer_windows(&[4], 0);
    assert_eq!(input.route(&tree, 4, 4, PRESS, Some(false), None), Some(Core));
    assert_eq!(input.route(&tree, 4, 4, PRESS, Some(true), None), outer);
}

#[test]
fn a_release_goes_the_way_of_its_press() {
    const RELEASE: u32 = 1 << 3;
    let (mut tree, mut input) = pointer_windows(&[4], 0);
    let press = input.route(&tree, 4, 4, 1 << 2, None, None);
    let Some(xi::Route::Xi(win, events)) = press else { panic!() };
    // The program changes its selection while the button is down.
    select_pointer(&tree, &mut input, 4, 0);
    assert_eq!(input.route(&tree, 4, 5, RELEASE, None, press), press);
    let event = input.event_on(&tree, 1, 0, win, 5, 1, (3, 3), 0x100, Some((win, events))).unwrap();
    assert_eq!((word(&event, 8), id(&event, 24)), (5, 4));
    // A menu that closes while the button is down releases the pointer.
    assert!(press.unwrap().alive(&tree));
    tree.get_mut(4).unwrap().mapped = false;
    assert!(!press.unwrap().alive(&tree));
    tree.get_mut(4).unwrap().mapped = true;
    let press = input.route(&tree, 4, 4, 1 << 2, None, None);
    assert_eq!(press, Some(xi::Route::Core));
    select_pointer(&tree, &mut input, 4, 0b1110000);
    assert_eq!(input.route(&tree, 4, 5, RELEASE, None, press), press);
}

#[test]
fn a_hidden_window_does_not_hold_the_pointer() {
    let (mut tree, mut input) = pointer_windows(&[4], 0);
    let mut grab = req(xi::OPCODE, 51, 28);
    put32(&mut grab, 4, 5);
    put16(&mut grab, 16, 2);
    grab[18..20].copy_from_slice(&[1, 1]);
    put16(&mut grab, 22, 1);
    put32(&mut grab, 24, 0b1110000);
    assert_eq!(input.request(1, &grab, &tree, (0, 0, 0), 0, 4).unwrap()[8], 0);
    input.release_hidden(&tree);
    assert!(input.grabbed());
    // The window itself or one around it may go.
    for hidden in [5, 4] {
        input.request(1, &grab, &tree, (0, 0, 0), 0, 4);
        tree.get_mut(hidden).unwrap().mapped = false;
        input.release_hidden(&tree);
        assert!(!input.grabbed());
        tree.get_mut(hidden).unwrap().mapped = true;
    }
}

#[test]
fn passive_button_grabs_track_modifiers_and_wildcard_exceptions() {
    let mut buttons = buttons::Buttons::default();
    let mut state = State::default();
    let mut grab = req(28, 1, 24);
    put32(&mut grab, 4, 18);
    put16(&mut grab, 8, 12);
    grab[10] = 1;
    grab[11] = 1;
    grab[20] = 1;
    put16(&mut grab, 22, 4);
    buttons.request(&grab).unwrap();
    let path = [1, 3, 18];
    assert_eq!(buttons.activate(path, 1, state.modifiers()), None);
    state.key_event(37, true);
    assert_eq!(buttons.activate(path, 1, state.modifiers()), Some((18, 12, true, 0, 0)));
    assert_eq!(buttons.activate(path, 1, 0x104), None);
    assert_eq!(buttons.activate([1, 3, 17], 1, 4), None);
    put32(&mut grab, 4, 3);
    grab[20] = 0;
    put16(&mut grab, 22, 0x8000);
    buttons.request(&grab).unwrap();
    assert_eq!(buttons.activate(path, 1, 4), Some((3, 12, true, 0, 0)));
    let mut ungrab = req(29, 1, 12);
    put32(&mut ungrab, 4, 3);
    put16(&mut ungrab, 8, 4);
    buttons.request(&ungrab).unwrap();
    assert_eq!(buttons.activate(path, 1, 4), Some((18, 12, true, 0, 0)));
    assert_eq!(buttons.activate(path, 2, 4), Some((3, 12, true, 0, 0)));
    buttons.retire(|win| win != 18);
    assert_eq!(buttons.activate(path, 1, 4), None);
    assert_eq!(buttons.request(&grab[..12]), Err((16, 0)));
    put16(&mut grab, 22, 0x100);
    assert_eq!(buttons.request(&grab), Err((2, 0x100)));
}

#[test]
fn canvas_reduction_keeps_one_pixel_strokes_and_channels() {
    let mut out = Vec::new();
    let src = [0xff0000ff, 0xff00ff00, 0xffff0000, 0xffffffff];
    assert!(protocol::downsample(&src, (2, 2), &mut out, (1, 1)));
    assert_eq!(out, [0xff808080]);
    assert!(protocol::downsample(&src, (2, 2), &mut out, (1, 2)));
    assert_eq!(out, [0xff008080, 0xffff8080]);
    assert!(!protocol::downsample(&src, (2, 2), &mut out, (3, 1)));
}

#[test]
fn padded_zpixmap_strips_wait_for_the_last_row() {
    let mut image = vec![0; 24 + 1376 * 47 * 4];
    image[0] = 72;
    image[1] = 2;
    put16(&mut image, 12, 1376);
    put16(&mut image, 14, 47);
    assert!(protocol::image_strip(&image, 1366, 850));
    put16(&mut image, 18, 799);
    assert!(protocol::image_strip(&image, 1366, 850));
    put16(&mut image, 18, 803);
    assert!(!protocol::image_strip(&image, 1366, 850));
    put16(&mut image, 18, 0);
    assert!(!protocol::image_strip(&image[..24], 1366, 850));
    assert!(!protocol::image_strip(&image, 1600, 850));
    put16(&mut image, 16, 5);
    assert!(!protocol::image_strip(&image, 1366, 850));
}

#[test]
fn image_copy_sets_storage_alpha_and_preserves_masked_planes() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 2, 1)).unwrap();
    let mut put = req(72, 2, 32);
    put16(&mut put, 12, 2);
    put16(&mut put, 14, 1);
    put[21] = 24;
    put32(&mut put, 24, 0x12345678);
    put32(&mut put, 28, 0x00112233);
    let dst = tree.get_mut(4).unwrap();
    let mut gc = GraphicsContext::for_depth(24);
    dst.put_image(&put, &gc).unwrap();
    assert_eq!(dst.pixels, [0xff345678, 0xff112233]);
    gc.change(2, &0x0000ff00u32.to_le_bytes()).unwrap();
    put32(&mut put, 24, 0x00aabbcc);
    put32(&mut put, 28, 0x00ddeeff);
    dst.put_image(&put, &gc).unwrap();
    assert_eq!(dst.pixels, [0xff34bb78, 0xff11ee33]);
}

#[test]
fn tray_advertises_argb_and_scales_straight_alpha_window_art() {
    use protocol::tray::application_icon;
    let mut state = State::default();
    state.set_dpi(96);
    let visual = intern(&mut state, b"_NET_SYSTEM_TRAY_VISUAL", true);
    assert_ne!(visual, 0);
    let mut q = req(20, 0, 24);
    put32(&mut q, 4, 1);
    put32(&mut q, 8, visual);
    put32(&mut q, 12, 32); // VISUALID
    put32(&mut q, 20, 1);
    let value = reply(&mut state, &q);
    assert_eq!(id(&value, 8), 32);
    assert_eq!(id(&value, 32), protocol::ARGB_VISUAL);
    let mut art = vec![0u8; 32 * 16 * 4];
    for pair in art.chunks_exact_mut(8) {
        pair.copy_from_slice(&[0, 0, 255, 255, 255, 0, 0, 0]);
    }
    let pixels = application_icon(32, 16, &art);
    assert_eq!(pixels[0], 0);
    assert_eq!(pixels[128], 0x80ff0000);
    assert_eq!(pixels.iter().filter(|&&p| p!=0).count(), 128);
    assert_eq!(application_icon(32, 16, &art[4..]), [0; 256]);
}

#[test]
fn xfixes_cursor_atom_lifetime_and_failed_changes() {
    let mut state = State::default();
    let mut peer = State::default();
    peer.share_atoms(&state);
    state.create_cursor(42, None).unwrap();
    let mut set = req(protocol::XFIXES, 23, 16);
    let mut get = req(protocol::XFIXES, 24, 8);
    put32(&mut get, 4, 42);
    put32(&mut set, 4, 42);
    assert_eq!(id(&state.cursor_name(1, &get), 8), 0);
    put16(&mut set, 8, 3);
    set[12..].copy_from_slice(b"pen!");
    assert!(state.cursor_name(2, &set).is_empty());
    let saved = state.cursor_name(3, &get);
    assert_eq!(word(&saved, 2), 3);
    assert_eq!(id(&saved, 4), 1);
    assert_eq!(id(&saved, 8), peer.atom(b"pen").unwrap());
    assert_eq!(word(&saved, 12), 3);
    assert_eq!(&saved[32..], b"pen\0");
    put16(&mut set, 8, 5);
    assert_eq!(state.cursor_name(4, &set)[1], 16);
    assert_eq!(state.cursor_name(5, &get[..4])[1], 16);
    put16(&mut set, 8, 1025);
    set.resize(12 + 1028, 0);
    assert_eq!(state.cursor_name(6, &set)[1], 11);
    assert_eq!(state.cursor_name(3, &get), saved);
    let mut free = req(95, 0, 8);
    put32(&mut free, 4, 42);
    state.handle(7, &free).unwrap();
    let err = state.cursor_name(8, &get);
    assert_eq!((err[1], word(&err, 8), err[10], id(&err, 4)), (6, 24, protocol::XFIXES, 42));
    state.create_cursor(42, None).unwrap();
    assert_eq!(id(&state.cursor_name(9, &get), 8), 0);
    put16(&mut set, 8, 0);
    assert!(state.cursor_name(10, &set[..12]).is_empty());
    let empty = state.cursor_name(11, &get);
    assert_eq!(word(&empty, 12), 0);
    assert_ne!(id(&empty, 8), 0);
    assert_eq!(Some(id(&empty, 8)), peer.atom(b""));
}

#[test]
fn xybitmap_applies_gc_colors_to_truecolor_destinations() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 3, 1)).unwrap();
    let mut gc = GraphicsContext::default();
    gc.color = 0x123456;
    gc.change(1 << 3, &0xabcdefu32.to_le_bytes()).unwrap();
    let mut put = req(72, 0, 28);
    put16(&mut put, 12, 3);
    put16(&mut put, 14, 1);
    put[20] = 2;
    put[21] = 1;
    put[24] = 0b10100;
    let dst = tree.get_mut(4).unwrap();
    dst.put_image(&put, &gc).unwrap();
    assert_eq!(dst.pixels, [0xff123456, 0xffabcdef, 0xff123456]);
    put[1] = 1;
    assert!(dst.put_image(&put, &gc).is_err());
}

#[test]
fn nested_widgets_clip_compose_translate_and_follow_ancestor_lifetime() {
    let mut tree = Drawables::default();
    for (id, parent, x, w) in [(4, 1, 2, 6), (5, 4, 1, 3), (6, 5, 1, 4), (7, 4, 3, 1)] {
        tree.create(&window(id, parent, w, 1)).unwrap();
        let s = tree.get_mut(id).unwrap();
        s.mapped = true;
        s.x = x;
        s.pixels.fill(id);
    }
    let mut pixels = Vec::new();
    assert_eq!(tree.compose(&mut pixels).unwrap(), [4, 5, 6, 7, 4, 4]);
    assert_eq!(tree.translate(1, 5, 5, 0).unwrap(), (6, 2, 0));
    assert_eq!(tree.translate(6, 1, 0, 0).unwrap(), (4, 4, 0));
    tree.get_mut(7).unwrap().mapped = false;
    assert_eq!(tree.compose(&mut pixels).unwrap(), [4, 5, 6, 6, 4, 4]);
    tree.get_mut(4).unwrap().mapped = false;
    assert_eq!(protocol::map_state(&tree, 6), 1);
    tree.remove(5);
    assert!(tree.get(6).is_err());
    assert_eq!(tree.children(4), [7]);
}

#[test]
fn signed_arcs_clip_and_respect_pie_and_chord_modes() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 9, 9)).unwrap();
    let dst = tree.get_mut(4).unwrap();
    let mut gc = GraphicsContext::default();
    gc.color = 0xff123456;
    let mut arc = req(68, 0, 24);
    put16(&mut arc, 16, 8);
    put16(&mut arc, 18, 8);
    put16(&mut arc, 22, 360 * 64);
    dst.pixels.fill(0);
    dst.geometry(&arc, &gc).unwrap();
    for i in [4, 36, 44, 76] {
        assert_eq!(dst.pixels[i], gc.color);
    }
    assert_eq!(dst.pixels[40], 0);
    arc[0] = 71;
    put16(&mut arc, 22, (-90i16 * 64) as u16);
    dst.pixels.fill(0);
    dst.geometry(&arc, &gc).unwrap();
    assert_eq!(dst.pixels[50], gc.color);
    assert_eq!(dst.pixels[32], 0);
    gc.change(1 << 22, &0u32.to_le_bytes()).unwrap();
    dst.pixels.fill(0);
    dst.geometry(&arc, &gc).unwrap();
    assert_eq!(dst.pixels[50], 0);
    assert_eq!(dst.pixels[60], gc.color);
    arc.truncate(20);
    assert!(dst.geometry(&arc, &gc).is_err());
}

#[test]
fn passive_key_grabs_prefer_ancestors_and_allow_specific_ungrab() {
    let mut keys = buttons::Keys::default();
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 2, 2)).unwrap();
    tree.create(&window(5, 4, 1, 1)).unwrap();
    let mut grab = req(33, 1, 16);
    put32(&mut grab, 4, 5);
    put16(&mut grab, 8, 4);
    grab[10..13].copy_from_slice(&[42, 1, 1]);
    keys.request(&grab).unwrap();
    assert_eq!(keys.activate(&tree, 5, 42, 0x104), Some((5, true)));
    assert_eq!(keys.activate(&tree, 5, 42, 0), None);
    grab[1] = 0;
    grab[10] = 0;
    put32(&mut grab, 4, 4);
    put16(&mut grab, 8, 0x8000);
    keys.request(&grab).unwrap();
    assert_eq!(keys.activate(&tree, 5, 42, 4), Some((4, false)));
    let mut remove = req(34, 42, 12);
    put32(&mut remove, 4, 4);
    put16(&mut remove, 8, 4);
    keys.request(&remove).unwrap();
    assert_eq!(keys.activate(&tree, 5, 42, 4), Some((5, true)));
    assert_eq!(keys.activate(&tree, 5, 42, 0), Some((4, false)));
    keys.retire(|_| false);
    assert_eq!(keys.activate(&tree, 5, 42, 0), None);
    grab[10] = 1;
    assert_eq!(keys.request(&grab), Err((2, 1)));
}

#[test]
fn synchronous_button_grabs_hold_motion_and_replay_only_the_triggering_event() {
    let mut buttons = buttons::Buttons::default();
    let mut b = req(28, 1, 24);
    put32(&mut b, 4, 7);
    put16(&mut b, 8, 12);
    b[11] = 1;
    b[20] = 1;
    buttons.request(&b).unwrap();
    let result = buttons.activate([1, 4, 5, 6, 7], 1, 0).unwrap();
    assert_eq!(result, (7, 12, true, 1, 0));
    let mut freeze = buttons::Freeze::default();
    let event = (4, 1, 22, 33, 0);
    freeze.begin(result.3, 4, event);
    assert!(freeze.blocked(6) && freeze.blocked(5));
    assert!(!freeze.blocked(2) && !freeze.blocked(0));
    assert_eq!(freeze.allow(2), Some((4, event)));
    assert_eq!(freeze.allow(2), None);
    freeze.begin(3, 4, event);
    freeze.allow(1);
    assert!(!freeze.blocked(4) && freeze.blocked(2));
    freeze.delivered(4, (6, 0, 25, 30, 0));
    assert!(!freeze.blocked(6));
    freeze.delivered(4, event);
    assert!(freeze.blocked(6));
    freeze.allow(6);
    assert!(!freeze.blocked(2) && !freeze.blocked(5));
}

#[test]
fn confined_passive_grabs_follow_mapped_ancestors_and_retire_with_target() {
    let mut tree = Drawables::default();
    let mut top = window(4, 1, 120, 100);
    put16(&mut top, 12, 20);
    put16(&mut top, 14, 30);
    tree.create(&top).unwrap();
    let mut child = window(5, 4, 50, 25);
    put16(&mut child, 12, 100);
    tree.create(&child).unwrap();
    tree.get_mut(5).unwrap().mapped = true;
    assert_eq!(tree.pointer_bounds(5, (640, 480)), None);
    tree.get_mut(4).unwrap().mapped = true;
    assert_eq!(tree.pointer_bounds(5, (640, 480)), Some((120, 30, 139, 54)));
    assert_eq!(tree.pointer_bounds(5, (125, 48)), Some((120, 30, 124, 47)));
    let mut buttons = buttons::Buttons::default();
    let mut b = req(28, 1, 24);
    put32(&mut b, 4, 4);
    put32(&mut b, 12, 5);
    buttons.request(&b).unwrap();
    assert_eq!(buttons.activate([1, 4], 1, 0).unwrap().4, 5);
    buttons.retire(|win| win != 5);
    assert_eq!(buttons.activate([1, 4], 1, 0), None);
}

#[test]
fn xi_device_presence_subscription_is_per_window_and_survives_invalid_requests() {
    let mut xi = xi::Input::default();
    let tree = Drawables::default();
    let send = |xi: &mut xi::Input, b: &[u8]| xi.request(7, b, &tree, (0, 0, 0), 0, 1);
    let mut query = req(xi::OPCODE, 7, 8);
    put32(&mut query, 4, 1);
    let mut select = req(xi::OPCODE, 6, 16);
    put32(&mut select, 4, 1);
    put16(&mut select, 8, 1);
    put32(&mut select, 12, 0x10000);
    assert!(send(&mut xi, &select).is_none());
    assert!(send(&mut xi, &select).is_none());
    let selected = send(&mut xi, &query).unwrap();
    assert_eq!(&selected[..12], &[1, 7, 7, 0, 2, 0, 0, 0, 1, 0, 1, 0]);
    assert_eq!(&selected[32..], &[0; 8]);
    put16(&mut select, 8, 2);
    assert_eq!(send(&mut xi, &select).unwrap()[1], 16);
    put16(&mut select, 8, 1);
    put32(&mut select, 12, 0);
    assert_eq!(send(&mut xi, &select).unwrap()[1], xi::ERR + 4);
    assert_eq!(send(&mut xi, &query).unwrap(), selected);
    xi.retire(|_| false);
    assert_eq!(send(&mut xi, &query).unwrap().len(), 32);
    put32(&mut query, 4, 12345);
    assert_eq!(send(&mut xi, &query).unwrap()[1], 3);
}

#[test]
fn xi_master_pair_has_real_button_and_keyboard_sources() {
    let mut xi = xi::Input::default();
    let tree = Drawables::default();
    let mut b = req(xi::OPCODE, 48, 8);
    let mut ask = |id| {
        put16(&mut b, 4, id);
        xi.request(9, &b, &tree, (0, 0, 0x100), 0, 1).unwrap()
    };
    let all = ask(0);
    assert_eq!(word(&all, 8), 4);
    assert_eq!(word(&ask(1), 8), 2);
    assert_eq!(word(&ask(4), 8), 1);
    assert_eq!(ask(6)[1], xi::ERR);
    assert_eq!(all.len(), 32 + 4 * id(&all, 4) as usize);
    let mut pos = 32;
    for dev in 2..6 {
        assert_eq!(word(&all, pos), dev);
        assert_eq!(word(&all, pos + 2), dev - 1);
        assert_eq!(word(&all, pos + 4), if dev < 4 { dev ^ 1 } else { dev - 2 });
        let classes = word(&all, pos + 6);
        pos += 12 + 4 * (word(&all, pos + 8) as usize).div_ceil(4);
        assert_eq!(classes, if dev % 2 == 0 { 3 } else { 1 });
        if dev % 2 == 0 {
            assert_eq!(word(&all, pos + 6), 5);
            assert_eq!(id(&all, pos + 8), 2);
        } else {
            assert_eq!(word(&all, pos + 6), 248);
            assert_eq!(id(&all, pos + 8), 8);
        }
        for _ in 0..classes {
            assert_eq!(word(&all, pos + 4), 4 + (dev % 2));
            pos += word(&all, pos + 2) as usize * 4;
        }
    }
    assert_eq!(pos, all.len());
}

#[test]
fn xi_event_selection_is_atomic_and_uses_window_coordinates() {
    let mut tree = Drawables::default();
    let mut top = window(4, 1, 120, 100);
    put16(&mut top, 12, 20);
    put16(&mut top, 14, 30);
    tree.create(&top).unwrap();
    tree.get_mut(4).unwrap().mapped = true;
    let mut xi = xi::Input::default();
    let mut select = req(xi::OPCODE, 46, 20);
    put32(&mut select, 4, 4);
    put16(&mut select, 8, 1);
    put16(&mut select, 12, 1);
    put16(&mut select, 14, 1);
    put32(&mut select, 16, (1 << 2) | (1 << 4) | (1 << 9));
    assert!(xi.request(7, &select, &tree, (0, 0, 0), 0, 4).is_none());
    put32(&mut select, 16, 0);
    put16(&mut select, 8, 2);
    assert_eq!(
        xi.request(9, &select, &tree, (0, 0, 0), 0, 4).unwrap()[1],
        16
    );
    let event = |xi: &xi::Input, kind| xi.event(&tree, 10, 911, 4, kind, 11, (25, 22), 0x104);
    let e = event(&xi, 2).unwrap();
    assert_eq!(&e[0..2], &[35, xi::OPCODE]);
    assert_eq!((word(&e, 8), word(&e, 10), word(&e, 52)), (2, 3, 5));
    assert_eq!((id(&e, 40), id(&e, 44) as i32), (5 << 16, -8 << 16));
    assert_eq!((id(&e, 72), id(&e, 80)), (4, 2));
    assert_eq!(word(&event(&xi, 4).unwrap(), 52), 4);
    assert_eq!(event(&xi, 9).unwrap().len(), 76);
    assert!(event(&xi, 5).is_none());
    xi.retire(|win| win != 4);
    assert!(event(&xi, 2).is_none());
}

#[test]
fn xi_raw_motion_requires_selection_and_preserves_signed_deltas() {
    let mut xi = xi::Input::default();
    let tree = Drawables::default();
    assert!(xi.raw(1, 2, 6, 0, (-9, 11)).is_none());
    let mut select = req(xi::OPCODE, 46, 20);
    put32(&mut select, 4, 1);
    put16(&mut select, 8, 1);
    put16(&mut select, 12, 1);
    put16(&mut select, 14, 1);
    put32(&mut select, 16, 1 << 17);
    assert!(xi.request(7, &select, &tree, (0, 0, 0), 0, 1).is_none());
    let e = xi.raw(1, 2, 6, 0, (-9, 11)).unwrap();
    assert_eq!((word(&e, 8), word(&e, 22), id(&e, 32)), (17, 1, 3));
    assert_eq!((id(&e, 36) as i32, id(&e, 44)), (-9, 11));
    assert_eq!(e[36..52], e[52..68]);
    assert!(xi.raw(1, 2, 6, 0, (0, 0)).is_none());
    assert!(xi.raw(1, 2, 2, 24, (0, 0)).is_none());
}

#[test]
fn managed_borderless_placement_avoids_dock_but_preserves_small_windows() {
    let screen = (1024, 768);
    let work = (0, 25, 1024, 661);
    assert_eq!(protocol::work_origin((608, 656), screen, work), (-1, 27));
    assert_eq!(protocol::work_origin((800, 600), screen, work), (-1, 55));
    assert_eq!(protocol::work_origin((600, 400), screen, work), (-1, -1));
    assert_eq!(protocol::work_origin((940, 400), screen, (80, 25, 944, 743)), (82, -1));
    assert_eq!(protocol::work_origin((940, 400), screen, (0, 25, 944, 743)), (2, -1));
}

#[test]
fn managed_recenter_respects_dock_and_native_title_bar() {
    let place = |pos, area| protocol::work_position(pos, (819, 614 + 28), (1024, 768), area);
    let work = (0, 25, 1024, 669);
    assert_eq!(place((102, 77), work), (102, 52));
    assert_eq!(place((102, 45), work), (102, 45));
    assert_eq!(place((0, 0), (80, 25, 944, 743)), (80, 25));
    assert_eq!(place((155, 32), (0, 25, 944, 743)), (125, 32));
    assert_eq!(place((1040, 77), work), (1040, 77));
    assert_eq!(place((-1200, 77), work), (-1200, 77));
}

#[test]
fn pointer_controls_are_display_local_and_preserve_fractional_motion() {
    let mut state = State::default();
    let mut client = State::default();
    client.share_atoms(&state);
    let read = |s: &mut State| s.handle(9, &req(106, 0, 4)).unwrap().unwrap();
    let default = read(&mut state);
    assert_eq!(default.len(), 32);
    assert_eq!(&default[8..14], &[1, 0, 1, 0, 0, 0]);
    let mut change = req(105, 0, 12);
    change[10..].fill(1);
    put16(&mut change, 4, 3);
    put16(&mut change, 6, 2);
    put16(&mut change, 8, 3);
    assert!(client.handle(1, &change).unwrap().is_none());
    assert_eq!(&read(&mut state)[8..14], &change[4..10]);
    assert_eq!(read(&mut State::default()), default);
    assert_eq!(state.pointer_delta(1, 1), (1, 1));
    assert_eq!(state.pointer_delta(-3, 5), (-4, 7));
    assert_eq!(client.pointer_delta(-3, 5), (-5, 8));
    let snapshot = read(&mut state);
    for (field, value) in [(4, 0xfffe), (6, 0), (8, 0x8000), (10, 2)] {
        let mut bad = change.clone();
        put16(&mut bad, field, value);
        assert_eq!(client.handle(2, &bad).unwrap().unwrap()[1], 2);
        assert_eq!(read(&mut state), snapshot);
    }
    assert_eq!(client.handle(3, &req(106, 0, 8)).unwrap().unwrap()[1], 16);
    change[4..10].fill(0xff);
    assert!(client.handle(4, &change).unwrap().is_none());
    assert_eq!(read(&mut state), default);
}

#[test]
fn keyboard_controls_are_shared_by_clients_but_scoped_to_the_display() {
    let mut state = State::default();
    let mut client = State::default();
    client.share_atoms(&state);
    let read = |s: &mut State| s.handle(1, &req(103, 0, 4)).unwrap().unwrap();
    let change = |s: &mut State, mask: u32, values: &[u32]| {
        let mut b = req(102, 0, 8 + values.len() * 4);
        put32(&mut b, 4, mask);
        for (i, &v) in values.iter().enumerate() {
            put32(&mut b, 8 + i * 4, v);
        }
        s.handle(2, &b).unwrap()
    };
    let default = read(&mut state);
    assert_eq!(default.len(), 52);
    assert_eq!(default[1], 1);
    assert_eq!(id(&default, 4), 5);
    assert!(change(&mut client, 128, &[0]).is_none());
    assert_eq!(read(&mut state)[1], 0);
    assert_eq!(read(&mut State::default()), default);
    assert!(!state.suppress_repeat(38));
    state.key_event(38, true);
    assert!(state.suppress_repeat(38));
    state.key_event(38, false);
    assert!(!state.suppress_repeat(38));
    assert!(change(&mut client, 128, &[2]).is_none());
    assert_eq!(read(&mut state), default);
    assert!(change(&mut state, 0xc0, &[38, 0]).is_none());
    state.key_event(38, true);
    state.key_event(39, true);
    assert!(state.suppress_repeat(38));
    assert!(!state.suppress_repeat(39));
    assert_eq!(read(&mut state)[24], 0xbf);
    assert!(change(&mut state, 0xc0, &[38, 2]).is_none());
    assert!(!state.suppress_repeat(38));
    assert!(change(&mut state, 0x3f, &[15, 40, 440, 250, 32, 1]).is_none());
    let saved = read(&mut client);
    assert_eq!(id(&saved, 8), 1 << 31);
    assert_eq!(&saved[12..14], &[15, 40]);
    assert_eq!((word(&saved, 14), word(&saved, 16)), (440, 250));
    assert_eq!(change(&mut state, 0x40, &[38]).unwrap()[1], 8);
    assert_eq!(change(&mut state, 0x81, &[20, 3]).unwrap()[1], 2);
    assert_eq!(change(&mut state, 0x80, &[]).unwrap()[1], 16);
    assert_eq!(read(&mut client), saved);
}

#[test]
fn xi_touch_selection_requires_a_complete_sequence_and_roundtrips() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 120, 100)).unwrap();
    let mut xi = xi::Input::default();
    let mut select = req(xi::OPCODE, 46, 20);
    put32(&mut select, 4, 4);
    put16(&mut select, 8, 1);
    put16(&mut select, 12, 1);
    put16(&mut select, 14, 1);
    put32(&mut select, 16, 0x1c0000);
    let send = |xi: &mut xi::Input, b: &[u8]| xi.request(7, b, &tree, (0, 0, 0), 0, 4);
    assert!(send(&mut xi, &select).is_none());
    for bad in [0x40000, 0xc0000, 0x180000, 0x801c0000] {
        put32(&mut select, 16, bad);
        assert_eq!(send(&mut xi, &select).unwrap()[1], 2);
    }
    let mut get = req(xi::OPCODE, 60, 8);
    put32(&mut get, 4, 4);
    let reply = send(&mut xi, &get).unwrap();
    assert_eq!(word(&reply, 8), 1);
    assert_eq!(id(&reply, 36), 0x1c0000);
}

#[test]
fn xi_warp_preserves_fractional_source_bounds_and_signed_destinations() {
    let tree = Drawables::default();
    let mut b = req(xi::OPCODE, 41, 36);
    put32(&mut b, 4, 1);
    put32(&mut b, 12, 0x98000); // [9.5, 11.5)
    put16(&mut b, 20, 2);
    put32(&mut b, 24, (-3i32 << 16) as u32);
    put32(&mut b, 28, 0x28000);
    put16(&mut b, 32, 2);
    let pos = |x| tree.warp_pointer(&b, (x, 40), (1024, 768));
    assert_eq!(pos(9), Ok(None));
    assert_eq!(pos(10), Ok(Some((7, 42))));
    assert_eq!(pos(11), Ok(Some((8, 42))));
    assert_eq!(pos(12), Ok(None));
}

mod buffers {
    use super::*;
    use shared::{Fence, Host, Memory, Shared};
    use std::{cell::{Cell, RefCell}, rc::Rc};

    #[derive(Clone, Default)]
    struct Fake { words: Rc<RefCell<Vec<u32>>>, fence: Rc<Cell<bool>>, accesses: Rc<Cell<i32>> }
    impl Memory for Fake {
        fn size(&self) -> usize { self.words.borrow().len() * 4 }
        fn access(&self, begin: bool, _: bool) -> bool {
            self.accesses.set(self.accesses.get() + if begin { 1 } else { -1 });
            true
        }
        fn load(&self, at: usize, out: &mut [u32]) {
            assert_eq!(self.accesses.get(), 1);
            out.copy_from_slice(&self.words.borrow()[at..at + out.len()]);
        }
        fn store(&self, at: usize, data: &[u32]) {
            assert_eq!(self.accesses.get(), 1);
            self.words.borrow_mut()[at..at + data.len()].copy_from_slice(data);
        }
    }
    impl Fence for Fake {
        fn triggered(&self) -> bool { self.fence.get() }
        fn trigger(&self) { self.fence.set(true) }
        fn reset(&self) { self.fence.set(false) }
    }
    #[derive(Default)]
    struct Queue(Vec<Fake>);
    impl Queue {
        fn take(&mut self) -> Option<Fake> { (!self.0.is_empty()).then(|| self.0.remove(0)) }
    }
    impl Host for Queue {
        fn open(&mut self) -> Option<u32> { Some(9) }
        fn memory(&mut self) -> Option<Box<dyn Memory>> { Some(Box::new(self.take()?)) }
        fn fence(&mut self) -> Option<Box<dyn Fence>> { Some(Box::new(self.take()?)) }
        fn skip(&mut self) { self.take(); }
    }

    const BASE: u32 = 0x200000;
    const WIN: u32 = BASE + 1;
    const PIXMAP: u32 = BASE + 2;
    const IDLE_FENCE: u32 = BASE + 3;
    const WAIT_FENCE: u32 = BASE + 4;

    /// 2x2 pixels, 4 words per row, behind 16 unused bytes.
    fn import(pixmap: u32) -> Vec<u8> {
        let mut b = req(shared::DRI3, 7, 64);
        put32(&mut b, 4, pixmap);
        put32(&mut b, 8, WIN);
        b[12] = 1;
        put16(&mut b, 16, 2);
        put16(&mut b, 18, 2);
        put32(&mut b, 20, 16);
        put32(&mut b, 24, 16);
        b[52] = 24;
        b[53] = 32;
        b
    }

    fn present(serial: u32, target: u64) -> Vec<u8> {
        let mut b = req(protocol::PRESENT, 1, 72);
        for (at, v) in [(4, WIN), (8, PIXMAP), (12, serial), (36, IDLE_FENCE)] {
            put32(&mut b, at, v);
        }
        b[48..56].copy_from_slice(&target.to_le_bytes());
        b
    }

    struct Setup { tree: Drawables, shared: Shared, present: present::Present, buffer: Fake, idle: Fake }

    fn setup() -> Setup {
        let mut s = Setup {
            tree: Drawables::default(), shared: Shared::default(), present: Default::default(),
            buffer: Fake::default(), idle: Fake::default(),
        };
        s.tree.create(&window(WIN, 1, 3, 2)).unwrap();
        *s.buffer.words.borrow_mut() = (100..112).collect();
        let mut host = Queue(vec![s.buffer.clone(), s.idle.clone()]);
        assert!(s.shared.dri3(1, &import(PIXMAP), BASE, &mut s.tree, &mut host).0.is_empty());
        let mut fence = req(shared::DRI3, 4, 16);
        put32(&mut fence, 4, WIN);
        put32(&mut fence, 8, IDLE_FENCE);
        assert!(s.shared.dri3(2, &fence, BASE, &mut s.tree, &mut host).0.is_empty());
        let mut select = req(protocol::PRESENT, 3, 16);
        for (at, v) in [(4, BASE + 9), (8, WIN), (12, 7)] {
            put32(&mut select, at, v);
        }
        assert!(s.present.local(3, &select, BASE, &mut s.tree, &s.shared, 0).0.is_empty());
        s
    }

    #[test]
    fn imports_check_every_size_and_always_take_the_descriptor() {
        let mut s = setup();
        let mut host = Queue::default();
        let mut code = |b: &[u8], fds: usize| {
            host.0 = vec![s.buffer.clone(); fds];
            let (out, _) = s.shared.dri3(1, b, BASE, &mut s.tree, &mut host);
            assert!(host.0.is_empty());
            out.get(1).copied()
        };
        assert_eq!(code(&import(PIXMAP), 1), Some(14));
        assert_eq!(code(&import(0x400001), 1), Some(14));
        assert_eq!(code(&import(PIXMAP + 50), 0), Some(2));
        // 48 bytes: 16 before, two rows of 16. One more row or byte is too much.
        for (at, value) in [(18, 3), (20, 20), (24, 20), (24, 18), (20, 4), (20, 18), (56, 1), (53, 16), (52, 30)] {
            let mut b = import(PIXMAP + 50);
            if at < 20 { put16(&mut b, at, value) } else { b[at] = value as u8 }
            assert_eq!(code(&b, 1), Some(2), "{at} {value}");
        }
        let mut huge = import(PIXMAP + 50);
        huge[20..28].fill(0xfc);
        assert_eq!(code(&huge, 1), Some(2));
        let mut planes = import(PIXMAP + 50);
        planes[12] = 3;
        assert_eq!(code(&planes, 3), Some(2));
        assert_eq!(code(&import(PIXMAP + 50), 1), None);
        let mut modifiers = req(shared::DRI3, 6, 12);
        modifiers[8] = 24;
        modifiers[9] = 32;
        let (out, _) = s.shared.dri3(1, &modifiers, BASE, &mut s.tree, &mut host);
        assert_eq!((out.len(), id(&out, 8), id(&out, 12)), (48, 1, 1));
        assert_eq!(out[32..], [0; 16]); // DRM_FORMAT_MOD_LINEAR
    }

    #[test]
    fn pictures_come_in_time_and_give_their_buffer_back() {
        let mut s = setup();
        // Second 1 is picture 60, so 61 comes 17 ms later.
        let (events, changed) = s.present.local(4, &present(7, 61), BASE, &mut s.tree, &s.shared, 1000);
        assert!(events.is_empty() && !changed && s.present.waits() && !s.idle.triggered());
        assert!(!s.present.due(4, &mut s.tree, &s.shared, 1010).1);
        let (events, changed) = s.present.due(4, &mut s.tree, &s.shared, 1017);
        assert!(changed && !s.present.waits() && s.idle.triggered());
        assert_eq!(s.tree.get(WIN).unwrap().pixels[..2], [0xff00_0068, 0xff00_0069]);
        assert_eq!(s.tree.get(WIN).unwrap().pixels[3..5], [0xff00_006c, 0xff00_006d]);
        assert_eq!(events.len(), 72);
        assert_eq!((word(&events, 8), events[10], events[11], id(&events, 20)), (1, 0, 0, 7));
        assert_eq!((id(&events, 24), id(&events, 32)), (1_017_000, 61));
        assert_eq!((word(&events, 48), id(&events, 64), id(&events, 68)), (2, PIXMAP, IDLE_FENCE));
        // Too late is at once, and the picture's number tells it.
        let (events, _) = s.present.local(5, &present(8, 62), BASE, &mut s.tree, &s.shared, 2000);
        assert_eq!(id(&events, 32), 120);
        // Every fourth picture, plus one.
        let mut every = present(9, 0);
        every[56] = 4;
        every[64] = 1;
        assert!(!s.present.local(6, &every, BASE, &mut s.tree, &s.shared, 2000).1);
        assert_eq!(id(&s.present.due(6, &mut s.tree, &s.shared, 2017).0, 32), 121);
        assert_eq!(s.buffer.accesses.get(), 0);
    }

    #[test]
    fn fences_hold_pictures_and_a_freed_pixmap_does_not() {
        let mut s = setup();
        let mut create = req(shared::SYNC, 14, 16);
        put32(&mut create, 4, WIN);
        put32(&mut create, 8, WAIT_FENCE);
        assert!(s.shared.sync(4, &create, BASE).is_empty());
        let mut waits = present(1, 0);
        put32(&mut waits, 32, WAIT_FENCE);
        assert!(!s.present.local(5, &waits, BASE, &mut s.tree, &s.shared, 100).1);
        // The later picture must not overtake it.
        assert!(!s.present.local(6, &present(2, 0), BASE, &mut s.tree, &s.shared, 100).1);
        let mut trigger = req(shared::SYNC, 15, 8);
        put32(&mut trigger, 4, WAIT_FENCE);
        assert!(s.shared.sync(7, &trigger, BASE).is_empty());
        let (events, _) = s.present.due(7, &mut s.tree, &s.shared, 100);
        assert_eq!((id(&events, 20), id(&events, 72 + 20)), (1, 2));
        assert!(!s.present.local(8, &present(3, 1000), BASE, &mut s.tree, &s.shared, 100).1);
        let (events, changed) = s.present.release(9, PIXMAP, &mut s.tree, &s.shared, 100);
        assert!(changed && !s.present.waits());
        assert_eq!(id(&events, 20), 3);
        // A window that has gone gives the buffer back without a picture.
        s.idle.reset();
        assert!(!s.present.local(10, &present(4, 1000), BASE, &mut s.tree, &s.shared, 100).1);
        s.tree.remove(WIN);
        assert!(!s.present.due(11, &mut s.tree, &s.shared, 100).1);
        assert!(!s.present.waits() && s.idle.triggered());
        let mut unknown = present(5, 0);
        put32(&mut unknown, 36, 77);
        s.tree.create(&window(WIN, 1, 3, 2)).unwrap();
        assert_eq!(s.present.local(12, &unknown, BASE, &mut s.tree, &s.shared, 100).0[1], shared::SYNC_ERROR + 2);
    }

    #[test]
    fn ordinary_requests_see_and_change_the_buffer() {
        let mut s = setup();
        s.shared.pull(PIXMAP, &mut s.tree);
        assert_eq!(s.tree.get(PIXMAP).unwrap().pixels, [0xff00_0068, 0xff00_0069, 0xff00_006c, 0xff00_006d]);
        s.tree.get_mut(PIXMAP).unwrap().pixels[3] = 5;
        s.shared.push(PIXMAP, &s.tree);
        assert_eq!(s.buffer.words.borrow()[4 + 5], 5);
        assert_eq!(s.buffer.words.borrow()[4 + 6], 110); // Between the rows.
        s.shared.forget(PIXMAP);
        assert!(!s.shared.has(PIXMAP));
    }

    #[test]
    fn extensions_are_only_there_for_local_clients() {
        let mut ext = req(98, 0, 12);
        put16(&mut ext, 4, 4);
        for (name, answer) in [(b"DRI3", [1, shared::DRI3, 0, 0]), (b"SYNC", [1, shared::SYNC, shared::SYNC_EVENT, shared::SYNC_ERROR])] {
            ext[8..12].copy_from_slice(name);
            assert_eq!(protocol::query_extension(1, &ext, false)[8], 0);
            assert_eq!(protocol::query_extension(1, &ext, true)[8..12], answer);
        }
        let names = protocol::query_extension(1, &req(99, 0, 4), true);
        assert_eq!(names[1], 13);
        assert_eq!(names.len(), 32 + id(&names, 4) as usize * 4);
    }
}

#[test]
fn reparented_windows_move_between_the_root_and_a_wrapper() {
    let request = |id: u32, parent: u32, x: i16, y: i16| {
        let mut b = vec![0; 16];
        (b[0], b[2]) = (7, 4);
        put32(&mut b, 4, id);
        put32(&mut b, 8, parent);
        put16(&mut b, 12, x as u16);
        put16(&mut b, 14, y as u16);
        b
    };
    let mut tree = Drawables::default();
    for (id, parent) in [(4, 1), (5, 4), (6, 1)] {
        tree.create(&window(id, parent, 4, 1)).unwrap();
    }
    tree.get_mut(4).unwrap().events = 1 << 17; // StructureNotify
    tree.get_mut(6).unwrap().events = 1 << 19; // SubstructureNotify
    let events = protocol::reparent(&mut tree, &request(4, 6, -3, 9), 1 << 19, 77).unwrap();
    assert_eq!(events.iter().map(|e| (e[0], id(e, 4), id(e, 8), id(e, 12))).collect::<Vec<_>>(),
        [(21, 4, 4, 6), (21, 1, 4, 6), (21, 6, 4, 6)]);
    assert_eq!((word(&events[0], 2), word(&events[0], 16) as i16, word(&events[0], 18)), (77, -3, 9));
    assert_eq!((tree.roots.as_slice(), tree.top), (&[6][..], 6));
    assert!(tree.belongs(5, 6));
    // Loops, pixmaps, unknown windows and short requests change nothing.
    assert_eq!(protocol::reparent(&mut tree, &request(6, 5, 0, 0), 0, 0), Err((8, 5)));
    assert_eq!(protocol::reparent(&mut tree, &request(9, 1, 0, 0), 0, 0), Err((3, 9)));
    assert_eq!(protocol::reparent(&mut tree, &request(4, 9, 0, 0), 0, 0), Err((3, 9)));
    assert_eq!(protocol::reparent(&mut tree, &[7, 0, 1, 0], 0, 0), Err((16, 0)));
    assert!(protocol::reparent(&mut tree, &request(4, 1, 0, 0), 0, 0).unwrap().len() == 2);
    assert_eq!((tree.roots.as_slice(), tree.children(6)), (&[6, 4][..], &[][..]));
}

#[test]
fn drawing_requests_name_their_graphics_contexts() {
    let mut b = [0; 24];
    put32(&mut b, 4, 0x200001);
    put32(&mut b, 8, 0x400002);
    put32(&mut b, 12, 0x600003);
    for (op, wanted) in [(72, [0x400002, 0]), (62, [0x600003, 0]), (57, [0x200001, 0x400002]), (58, [0x200001, 0]), (60, [0x200001, 0]), (73, [0, 0]), (55, [0, 0])] {
        b[0] = op;
        assert_eq!(protocol::contexts(&b), wanted);
    }
    assert_eq!(protocol::contexts(&[72, 0, 1, 0]), [0, 0]);
}

#[test]
fn fills_follow_the_stipple_that_java_draws_its_text_with() {
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 4, 2)).unwrap();
    let mut pix = req(53, 1, 16);
    put32(&mut pix, 4, 9);
    put32(&mut pix, 8, 4);
    put16(&mut pix, 12, 2);
    put16(&mut pix, 14, 1);
    tree.create(&pix).unwrap();
    tree.get_mut(9).unwrap().pixels.copy_from_slice(&[1, 0]);
    let mut gc = GraphicsContext::for_depth(24);
    let words = |list: &[u32]| list.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
    // Foreground, background, fill style, stipple and x origin.
    gc.change(4 | 8 | 1 << 8 | 1 << 11 | 1 << 12, &words(&[7, 5, 2, 9, 1])).unwrap();
    let all = [0, 0, 0, 0, 4, 0, 1, 0];
    let line = |tree: &Drawables| tree.get(4).unwrap().pixels[..4].iter().map(|p| p & 0xffffff).collect::<Vec<_>>();
    tree.get_mut(4).unwrap().pixels.fill(0);
    tree.load_pattern(&gc);
    gc.fill(tree.get_mut(4).unwrap(), &all);
    assert_eq!(line(&tree), [0, 7, 0, 7]);
    // The next glyph arrives in the same pixmap.
    tree.get_mut(9).unwrap().pixels.copy_from_slice(&[0, 1]);
    gc.change(1 << 8, &words(&[3])).unwrap();
    tree.load_pattern(&gc);
    gc.fill(tree.get_mut(4).unwrap(), &all);
    assert_eq!(line(&tree), [7, 5, 7, 5]);
    // Without a usable pixmap and with FillSolid everything is filled.
    gc.change(1 << 8, &words(&[0])).unwrap();
    tree.load_pattern(&gc);
    gc.fill(tree.get_mut(4).unwrap(), &all);
    assert_eq!(line(&tree), [7, 7, 7, 7]);
}

#[test]
fn xkb_describes_the_core_keymap_and_reports_modifiers_before_keys() {
    use protocol::xkb::{EVENT, OPCODE};
    let mut state = State::default();
    let mut ask = |state: &mut State, minor: u8, len: usize, set: &[(usize, u16)]| {
        let mut b = req(OPCODE, minor, len);
        if minor != 0 { put16(&mut b, 4, 0x100); }
        set.iter().for_each(|&(at, v)| put16(&mut b, at, v));
        state.xkb_request(9, &b)
    };
    let used = ask(&mut state, 0, 8, &[(4, 1)]).unwrap();
    assert_eq!((used[0], used[1], word(&used, 8)), (1, 1, 1));
    // Symbols of the key A only, then its modifier map entry for Shift.
    let map = ask(&mut state, 8, 28, &[(8, 2 | 4), (12, 38 | 1 << 8), (22, 50 | 1 << 8)]).unwrap();
    assert_eq!(map.len(), 32 + 4 * id(&map, 4) as usize);
    assert_eq!((word(&map, 18), map[33]), (4, 1));
    assert_eq!(&map[40..48], &[4, 0, 0, 0, 1, 4, 4, 0]);
    assert_eq!((id(&map, 48), id(&map, 52)), (0x61, 0x41));
    assert_eq!(&map[64..66], &[50, 1]);
    // A range past the last key, a missing device and a short request.
    assert_eq!(ask(&mut state, 8, 28, &[(8, 2), (12, 250 | 9 << 8)]).unwrap()[..2], [0, 2]);
    assert_eq!(ask(&mut state, 4, 8, &[(4, 77)]).unwrap()[1], protocol::xkb::ERROR);
    assert_eq!(ask(&mut state, 8, 8, &[]).unwrap()[1], 16);
    // Nobody hears of modifiers before selecting StateNotify.
    assert!(state.xkb_state(1, 5, 1).is_none());
    assert!(ask(&mut state, 1, 16, &[(6, 4), (10, 4)]).is_none());
    let event = state.xkb_state(1, 5, 1).unwrap();
    assert_eq!((event[0], event[1], event[9], event[10]), (EVENT, 2, 1, 1));
    assert!(state.xkb_state(2, 6, 1).is_none());
    assert_eq!(state.xkb_state(3, 7, 0).unwrap()[9], 0);
    // Reading the state restarts the comparison.
    ask(&mut state, 4, 8, &[]).unwrap();
    assert!(state.xkb_state(4, 8, 0).is_some());
}

/// Records of all programs, and whether the keyring answers.
#[derive(Default)]
struct Records(std::collections::BTreeMap<String, Vec<u8>>, bool);

impl records::Records for Records {
    fn names(&mut self, prefix: &str) -> Result<Vec<String>, records::Failed> {
        if self.1 { Err(records::Failed) } else { Ok(self.0.keys().filter_map(|k| k.strip_prefix(prefix)).map(String::from).collect()) }
    }
    fn number(&mut self) -> u32 { self.0.keys().filter(|k| !k.ends_with("/index")).count() as u32 + 1 }
    fn load(&mut self, name: &str) -> Result<Option<Vec<u8>>, records::Failed> {
        if self.1 { Err(records::Failed) } else { Ok(self.0.get(name).cloned()) }
    }
    fn store(&mut self, name: &str, data: &[u8]) -> Result<(), records::Failed> {
        assert!(name.len() <= 128 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b)));
        self.0.insert(name.into(), data.into());
        Ok(())
    }
    fn delete(&mut self, name: &str) -> Result<(), records::Failed> {
        self.0.remove(name);
        Ok(())
    }
}

#[test]
fn keyring_records_belong_to_one_program() {
    let mut records = Records::default();
    let ask = |records: &mut Records, program: &str, minor, number, data: &[u8]| {
        let mut b = req(keyring::OPCODE, minor, 12 + data.len());
        put32(&mut b, 4, number);
        put32(&mut b, 8, data.len() as u32);
        b[12..12 + data.len()].copy_from_slice(data);
        let out = keyring::answer(9, &b, program, records);
        assert_eq!((out[0], word(&out, 2)), (1, 9));
        (out[1] == 1).then(|| (id(&out, 8), out[32..32 + id(&out, 12) as usize].to_vec()))
    };
    let (one, two) = ("/usr/bin/one", "/opt/\u{fc}/one");
    assert_eq!(ask(&mut records, one, 0, 0, b""), Some((0, vec![])));
    assert_eq!(ask(&mut records, one, 2, 0, b"first"), Some((1, vec![])));
    assert_eq!(ask(&mut records, one, 2, 0, b"x"), Some((2, vec![])));
    assert_eq!(ask(&mut records, one, 2, 1, b"again"), Some((1, vec![])));
    assert_eq!(ask(&mut records, one, 1, 1, b""), Some((1, b"again".to_vec())));
    assert_eq!(ask(&mut records, one, 0, 0, b"").unwrap().1, [1, 0, 0, 0, 2, 0, 0, 0]);
    // The other program has the same file name, but not the same records.
    assert_eq!(ask(&mut records, two, 1, 1, b""), Some((0, vec![])));
    assert_eq!(ask(&mut records, two, 3, 1, b""), Some((1, vec![])));
    assert_eq!(ask(&mut records, one, 1, 1, b""), Some((1, b"again".to_vec())));
    assert_eq!(ask(&mut records, one, 2, 7, b"unknown"), None);
    assert_eq!(ask(&mut records, one, 2, 0, &[0; 16385]), None);
    assert_eq!(ask(&mut records, one, 3, 1, b""), Some((1, vec![])));
    assert_eq!(ask(&mut records, one, 1, 1, b""), Some((0, vec![])));
    // A keyring that does not answer must not look like an empty one.
    records.1 = true;
    assert_eq!(ask(&mut records, one, 2, 0, b"lost"), None);
    records.1 = false;
    assert_eq!(ask(&mut records, one, 1, 2, b""), Some((2, b"x".to_vec())));
    let mut short = req(keyring::OPCODE, 2, 12);
    put32(&mut short, 8, 400);
    assert_eq!(keyring::answer(9, &short, one, &mut records)[..2], [0, 16]);
}

#[test]
fn hint_when_a_program_goes_on_without_a_window() {
    let start = u32::MAX - 500; // the clock wraps around
    let at = |ms: u32| start.wrapping_add(ms);
    // Closed by the user, with an icon in the menu bar.
    let mut state = background::Background::default();
    assert!(!state.due(at(0), true, true));
    state.action(at(1000));
    assert!(!state.due(at(1100), false, true));
    assert!(!state.due(at(2500), false, true));
    assert!(state.due(at(2700), false, true));
    state.told = true;
    assert!(!state.due(at(2800), false, true));
    // Without an icon the program gets more time to end.
    let mut state = background::Background::default();
    state.due(at(0), true, false);
    state.action(at(1000));
    state.due(at(1100), false, false);
    assert!(!state.due(at(5000), false, false));
    assert!(state.due(at(7200), false, false));
    // The next window of the program is open in time.
    let mut state = background::Background::default();
    state.due(at(0), true, true);
    state.action(at(1000));
    state.due(at(1100), false, true);
    state.due(at(1500), true, true);
    assert!(!state.due(at(9000), true, true));
    // A splash screen that closes by itself, or no window at all.
    let mut state = background::Background::default();
    assert!(!state.due(at(0), false, true));
    state.due(at(100), true, true);
    state.due(at(200), false, true);
    assert!(!state.due(at(9000), false, true));
}

/// Shared memory of a program, for the tests of MIT-SHM.
struct Memory(std::rc::Rc<std::cell::RefCell<Vec<u8>>>, bool);
impl shm::Segment for Memory {
    fn size(&self) -> usize { self.0.borrow().len() }
    fn read_only(&self) -> bool { self.1 }
    fn read(&self, at: usize, out: &mut [u8]) { out.copy_from_slice(&self.0.borrow()[at..at + out.len()]) }
    fn write(&self, at: usize, data: &[u8]) { self.0.borrow_mut()[at..at + data.len()].copy_from_slice(data) }
}

fn shm_put(total: (u16, u16), from: (u16, u16), size: (u16, u16), offset: u32) -> Vec<u8> {
    let mut b = req(shm::OPCODE, shm::PUT, 40);
    put32(&mut b, 4, 0x20_0001);
    put32(&mut b, 8, 0x20_0002);
    for (at, v) in [(12, total.0), (14, total.1), (16, from.0), (18, from.1), (20, size.0), (22, size.1), (24, 5), (26, 6)] {
        put16(&mut b, at, v);
    }
    (b[28], b[29], b[30]) = (24, 2, 1);
    put32(&mut b, 32, 0x20_0009);
    put32(&mut b, 36, offset);
    b
}

#[test]
fn extension_numbers_are_unique() {
    let mut seen = [None::<&str>; 256];
    for name in ["GLX", "Present", "XFIXES", "BIG-REQUESTS", "RANDR", "XInputExtension", "Generic Event Extension",
        "XINERAMA", "XKEYBOARD", "DRI3", "SYNC", "MIT-SHM", "ANYOS-KEYRING"] {
        let mut b = req(98, 0, 8 + name.len());
        put16(&mut b, 4, name.len() as u16);
        b[8..8 + name.len()].copy_from_slice(name.as_bytes());
        let out = protocol::query_extension(1, &b, true);
        assert_eq!(out[8], 1, "{name}");
        assert_eq!(seen[out[9] as usize].replace(name), None, "{name}");
    }
}

#[test]
fn shared_memory_segments_belong_to_their_client() {
    let mut segments = shm::Segments::default();
    let mut ask = |b: &[u8], memory: Option<bool>| segments.request(7, b, 0x20_0000, |id, read_only| {
        assert_eq!(id, 44);
        memory.map(|_| Box::new(Memory(Default::default(), read_only)) as Box<dyn shm::Segment>)
    });
    let version = ask(&req(shm::OPCODE, 0, 4), None);
    assert_eq!((version[1], word(&version, 8), word(&version, 10)), (0, 1, 1));
    let mut attach = req(shm::OPCODE, 1, 16);
    put32(&mut attach, 4, 0x20_0009);
    put32(&mut attach, 8, 44);
    let refused = ask(&attach, None);
    assert_eq!((refused[0], refused[1], refused[8], refused[10]), (0, 10, 1, shm::OPCODE));
    assert!(ask(&attach, Some(true)).is_empty());
    assert_eq!(ask(&attach, Some(true))[1], 14, "the number is taken");
    put32(&mut attach, 4, 0x40_0009);
    assert_eq!(ask(&attach, Some(true))[1], 14, "the number of another client");
    let mut detach = req(shm::OPCODE, 2, 8);
    put32(&mut detach, 4, 0x20_0009);
    assert!(ask(&detach, None).is_empty());
    assert_eq!(ask(&detach, None)[1], shm::ERROR);
    assert_eq!(ask(&req(shm::OPCODE, 5, 28), None)[1], 17);
    assert_eq!(ask(&req(shm::OPCODE, 6, 12), None)[1], 1);
    assert_eq!(ask(&req(shm::OPCODE, 1, 12), None)[1], 16);
}

#[test]
fn shared_pictures_become_core_requests() {
    // 4 x 3 pixels after 8 bytes. Every pixel is its own number.
    let bytes: Vec<u8> = [0u32; 2].into_iter().chain(0..12).flat_map(u32::to_le_bytes).collect();
    let memory = Memory(std::rc::Rc::new(bytes.into()), false);
    let mut out = vec![9; 500];
    let part = shm_put((4, 3), (1, 1), (2, 2), 8);
    let event = shm::put(7, &part, Some(&memory), Some(24), &mut out).unwrap().unwrap();
    assert_eq!((out[0], out[1], word(&out, 12), word(&out, 14), word(&out, 16), word(&out, 18), out[21]), (72, 2, 2, 2, 5, 6, 24));
    assert_eq!((id(&out, 4), id(&out, 8)), (0x20_0001, 0x20_0002));
    let pixels: Vec<u32> = out[24..].chunks_exact(4).map(|p| id(p, 0)).collect();
    assert_eq!(pixels, [5, 6, 9, 10]);
    assert_eq!((event[0], word(&event, 2), id(&event, 4), word(&event, 8), event[10]), (shm::EVENT, 7, 0x20_0001, 3, shm::OPCODE));
    assert_eq!((id(&event, 12), id(&event, 16)), (0x20_0009, 8));
    let whole = shm_put((4, 3), (0, 0), (4, 3), 8);
    shm::put(7, &whole, Some(&memory), Some(24), &mut out).unwrap();
    assert_eq!((out.len(), id(&out, 24), id(&out, 68)), (72, 0, 11));

    let mut check = |b: &[u8], memory, depth, code| {
        assert_eq!(shm::put(7, b, memory, depth, &mut out).unwrap_err()[1], code);
    };
    check(&whole, None, Some(24), shm::ERROR);
    check(&whole, Some(&memory), None, 9);
    check(&whole, Some(&memory), Some(32), 8);
    check(&shm_put((4, 3), (0, 0), (4, 3), 12), Some(&memory), Some(24), 10);
    check(&shm_put((4, 3), (0, 0), (4, 3), u32::MAX), Some(&memory), Some(24), 10);
    check(&shm_put((u16::MAX, u16::MAX), (0, 0), (1, 1), 0), Some(&memory), Some(24), 10);
    check(&shm_put((4, 3), (3, 0), (2, 1), 8), Some(&memory), Some(24), 2);
    check(&shm_put((4, 3), (0, 0), (u16::MAX, 1), 8), Some(&memory), Some(24), 2);
    check(&whole[..36], Some(&memory), Some(24), 16);
}

#[test]
fn pictures_are_fetched_into_writable_segments_only() {
    let store = std::rc::Rc::new(std::cell::RefCell::new(vec![0; 40]));
    let mut b = req(shm::OPCODE, shm::GET, 32);
    put32(&mut b, 4, 0x20_0001);
    put16(&mut b, 12, 2);
    put16(&mut b, 14, 3);
    put32(&mut b, 16, u32::MAX);
    b[20] = 2;
    put32(&mut b, 28, 16);
    let memory = Memory(store.clone(), false);
    let core = shm::get(7, &b, Some(&memory), Some(24)).unwrap();
    assert_eq!((core[0], core[1], word(&core, 12), word(&core, 14), id(&core, 16)), (73, 2, 2, 3, u32::MAX));
    let mut answer = protocol::reply(7, 24);
    answer[1] = 24;
    answer[32..].fill(0xab);
    let out = shm::got(&b, &memory, &answer);
    assert_eq!((out[0], out[1], id(&out, 4), id(&out, 12)), (1, 24, 0, 24));
    assert!(store.borrow()[..16].iter().all(|&v| v == 0) && store.borrow()[16..].iter().all(|&v| v == 0xab));
    assert_eq!(shm::get(7, &b, Some(&Memory(store.clone(), true)), Some(24)).unwrap_err()[1], 10);
    put32(&mut b, 28, 20);
    assert_eq!(shm::get(7, &b, Some(&memory), Some(24)).unwrap_err()[1], 10);
}

/// Window 4 with the rows 5 and 6, row 5 holds 7. Window 8 is a menu.
fn crossing_tree(events: u32) -> Drawables {
    let mut tree = Drawables::managed();
    for (xid, parent, x, y, w, h) in [
        (4, 1, 100, 50, 80, 60), (5, 4, 0, 0, 80, 20), (6, 4, 0, 20, 80, 20),
        (7, 5, 10, 5, 10, 10), (8, 1, 120, 60, 40, 40),
    ] {
        tree.create(&window(xid, parent, w, h)).unwrap();
        let s = tree.get_mut(xid).unwrap();
        (s.x, s.y, s.mapped, s.events) = (x, y, true, events);
    }
    tree
}

fn crossed(events: &[[u8; 32]]) -> Vec<(u8, u32, u8, u8, u32)> {
    events.iter().map(|e| (e[0], id(e, 12), e[1], e[30], id(e, 16))).collect()
}

const BOTH: u32 = 0x30;
fn moment(root: (i32, i32)) -> crossing::Moment {
    crossing::Moment { seq: 9, time: 7, root, state: 0x100, focus: 4 }
}

#[test]
fn pointer_crossings_follow_the_window_tree() {
    let tree = crossing_tree(BOTH);
    assert_eq!(crossing::window_at(&tree, 4, (15, 10)), 7);
    assert_eq!(crossing::window_at(&tree, 4, (5, 30)), 6);
    assert_eq!(crossing::window_at(&tree, 4, (5, 55)), 4);
    assert_eq!(crossing::window_at(&tree, 4, (-1, 5)), 1);
    let mut c = crossing::Crossings::default();
    // From the root window down to the innermost window.
    let first = c.moved(&tree, None, 7, &moment((115, 60)));
    assert_eq!(crossed(&first), [(7, 4, 1, 0, 5), (7, 5, 1, 0, 7), (7, 7, 0, 0, 0)]);
    let e = &first[2];
    assert_eq!((word(e, 2), id(e, 4), id(e, 8), word(e, 28), e[31]), (9, 7, 1, 0x100, 3));
    assert_eq!((word(e, 20), word(e, 22), word(e, 24), word(e, 26)), (115, 60, 5, 5));
    assert!(c.moved(&tree, None, 7, &moment((116, 60))).is_empty());
    // To a neighbour, to the parent and out of the window.
    assert_eq!(crossed(&c.moved(&tree, None, 6, &moment((105, 80)))),
        [(8, 7, 3, 0, 0), (8, 5, 4, 0, 7), (7, 6, 3, 0, 0)]);
    assert_eq!(crossed(&c.moved(&tree, None, 4, &moment((105, 105)))),
        [(8, 6, 0, 0, 0), (7, 4, 2, 0, 6)]);
    assert!(c.left(&tree, None, 8, &moment((0, 0))).is_empty());
    assert_eq!(crossed(&c.left(&tree, None, 4, &moment((0, 0)))), [(8, 4, 0, 0, 0)]);
}

#[test]
fn pointer_crossings_respect_masks_and_grabs() {
    let tree = crossing_tree(0);
    let mut c = crossing::Crossings::default();
    assert!(c.moved(&tree, None, 6, &moment((105, 80))).is_empty());
    // Only the grab window hears of the pointer without owner_events.
    let tree = crossing_tree(BOTH);
    let mut c = crossing::Crossings::default();
    c.moved(&tree, None, 6, &moment((105, 80)));
    let grab = Some((8, BOTH as u16, false));
    assert_eq!(crossed(&c.moved(&tree, grab, 6, &moment((105, 80)))),
        [(8, 6, 3, 1, 0), (8, 4, 4, 1, 6), (7, 8, 3, 1, 0)]);
    assert!(c.moved(&tree, grab, 5, &moment((105, 55))).is_empty());
    assert_eq!(crossed(&c.moved(&tree, grab, 8, &moment((125, 65)))), [(7, 8, 3, 0, 0)]);
    // A menu with owner_events marks its rows during the grab.
    let menu = Some((8, BOTH as u16, true));
    assert_eq!(crossed(&c.moved(&tree, menu, 6, &moment((105, 80)))),
        [(8, 8, 3, 0, 0), (7, 4, 4, 0, 6), (7, 6, 3, 0, 0)]);
    // The end of the grab returns the pointer to the window below it.
    assert_eq!(crossed(&c.moved(&tree, None, 6, &moment((105, 80)))),
        [(8, 8, 3, 2, 0), (7, 4, 4, 2, 6), (7, 6, 3, 2, 0)]);
}

#[test]
fn a_client_below_its_title_bar_stays_where_it_asks_to_be() {
    // Content of a window whose 28 pixel title bar starts below the menu bar.
    let place = |pos| protocol::work_position(pos, (1018, 641), (1024, 768), (0, 25 + 28, 1024, 669 - 28));
    assert_eq!(place((3, 53)), (3, 53));
    assert_eq!(place((3, 25)), (3, 53));
    assert_eq!(place((0, 0)), (0, 53));
}

#[path = "x11_shape.rs"]
mod shape;

#[path = "x11_mirror.rs"]
mod mirror;

#[path = "x11_dashes.rs"]
mod dashes;

#[test]
fn links_go_to_the_browser() {
    let ask = |address: &[u8], yes: bool| {
        let mut request = vec![links::OPCODE, 0, 0, 0];
        request.extend((address.len() as u32).to_le_bytes());
        request.extend(address);
        request.resize(request.len().next_multiple_of(4), 0);
        let mut opened = None;
        let out = links::answer(7, &request, |address| {
            opened = Some(address.to_string());
            yes
        });
        assert_eq!((out[0], out.len()), (1, 32));
        (opened, out[1])
    };
    assert_eq!(ask(b"https://claude.ai/login?a=1", true), (Some("https://claude.ai/login?a=1".into()), 1));
    assert_eq!(ask(b"http://a.de", false), (Some("http://a.de".into()), 0));
    let long = [b"https://a.de/".as_slice(), &[b'x'; 3000]].concat();
    for bad in [b"file:///etc/passwd".as_slice(), b"claude://login", b"https:a.de", b"https://a.de/ --refresh x", b"https://a.de/\n", b"\xff", b"", &long] {
        assert_eq!(ask(bad, true), (None, 0));
    }
    let short = [links::OPCODE, 0, 3, 0, 9, 0, 0, 0, b'h', 0, 0, 0];
    assert_eq!(links::answer(7, &short, |_| unreachable!())[0], 0);
}
