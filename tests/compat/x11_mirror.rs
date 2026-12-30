//! A window inside a window of another connection.
use super::*;

const TOP: u32 = 0x200001;
const GUEST: u32 = 0x400001;
const INNER: u32 = 0x400002;

fn window(xid: u32, parent: u32, (x, y, w, h): (i16, i16, u16, u16), color: u32) -> Vec<u8> {
    let mut b = req(1, 0, 36);
    put32(&mut b, 4, xid);
    put32(&mut b, 8, parent);
    for (at, v) in [(12, x as u16), (14, y as u16), (16, w), (18, h), (22, 1)] {
        put16(&mut b, at, v);
    }
    put32(&mut b, 28, 2);
    put32(&mut b, 32, color);
    b
}

#[test]
fn a_window_appears_inside_the_window_of_another_program() {
    let (mut host, mut own) = (Drawables::default(), Drawables::default());
    host.create(&window(TOP, 1, (0, 0, 4, 2), 0xff000001)).unwrap();
    let mine = host.guest(&window(GUEST, TOP, (3, 0, 2, 1), 0xff000002)).unwrap();
    assert_eq!(id(&mine, 8), 1);
    own.create(&mine).unwrap();
    host.mirror(GUEST, TOP, &own).unwrap();
    assert!(host.mirror(GUEST, TOP, &own).is_err() && host.children(TOP) == [GUEST]);
    own.create(&window(INNER, GUEST, (0, 0, 1, 1), 0xff000003)).unwrap();
    host.get_mut(TOP).unwrap().mapped = true;
    for xid in [GUEST, INNER] {
        own.get_mut(xid).unwrap().mapped = true;
    }

    let mut scratch = Vec::new();
    assert_eq!(host.reflect(GUEST, &own, &mut scratch), Some(true));
    assert_eq!(host.reflect(GUEST, &own, &mut scratch), Some(false), "the same picture");
    assert_eq!(host.compose(&mut Vec::new()).unwrap(), [0xff000001; 8], "still hidden");
    assert!(host.follow(GUEST, (3, 0, true)));
    assert!(!host.follow(GUEST, (3, 0, true)));
    // Clipped at the edge, with the window inside it
    let mut buffer = Vec::new();
    assert_eq!(host.compose(&mut buffer).unwrap()[..5], [0xff000001, 0xff000001, 0xff000001, 0xff000003, 0xff000001]);
    assert_eq!(host.translate(1, TOP, 3, 0).unwrap().0, GUEST, "under the pointer");

    // Another size, and a picture that was not brought over yet
    own.resize(GUEST, 1, 2).unwrap();
    host.compose(&mut buffer).unwrap();
    assert_eq!(host.reflect(GUEST, &own, &mut scratch), Some(true));
    assert_eq!(host.get(GUEST).unwrap().pixels.len(), 2);
    host.follow(GUEST, (0, 0, true));
    assert_eq!(host.compose(&mut buffer).unwrap()[..2], [0xff000003, 0xff000001]);

    host.remove(TOP);
    assert!(host.get(GUEST).is_err() && own.get(GUEST).is_ok());
}

#[test]
fn a_guest_takes_the_depth_of_its_parent() {
    let mut host = Drawables::default();
    let mut top = window(TOP, 1, (0, 0, 4, 2), 0);
    top[1] = 32;
    put32(&mut top, 24, protocol::visual(32));
    host.create(&top).unwrap();
    let mut b = window(GUEST, TOP, (0, 0, 1, 1), 0);
    let mine = host.guest(&b).unwrap();
    assert_eq!((mine[1], id(&mine, 24)), (32, protocol::visual(32)));
    b[1] = 24; // The visual of the parent has another depth.
    assert!(host.guest(&b).is_none());
}

#[test]
fn a_mirror_counts_against_the_memory_of_the_parent() {
    let (mut host, mut own) = (Drawables::default(), Drawables::default());
    host.create(&window(TOP, 1, (0, 0, 4096, 4096), 0)).unwrap();
    own.create(&window(GUEST, 1, (0, 0, 1, 1), 0)).unwrap();
    host.mirror(GUEST, TOP, &own).unwrap();
    host.create(&window(TOP + 1, TOP, (0, 0, 4096, 4096), 0)).unwrap();
    own.resize(GUEST, 4096, 4096).unwrap();
    assert!(!host.has_room(4096 * 4096, 1) && host.reflect(GUEST, &own, &mut Vec::new()).is_none());
    assert_eq!(host.get(GUEST).unwrap().pixels.len(), 1, "the old picture stays");
    host.remove(TOP + 1);
    assert!(host.has_room(4096 * 4096, 1));
    assert_eq!(host.reflect(GUEST, &own, &mut Vec::new()), Some(true));
}

#[test]
fn the_picture_of_any_top_window_has_the_windows_inside() {
    let mut tree = Drawables::default();
    tree.create(&window(TOP, 1, (0, 0, 2, 1), 0xff000001)).unwrap();
    tree.create(&window(TOP + 1, TOP, (1, 0, 1, 1), 0xff000002)).unwrap();
    tree.create(&window(TOP + 2, 1, (0, 0, 2, 1), 0xff000003)).unwrap();
    for xid in [TOP, TOP + 1, TOP + 2] {
        tree.get_mut(xid).unwrap().mapped = true;
    }
    tree.top = TOP + 2;
    let mut request = [0; 20];
    (request[0], request[1]) = (73, 2);
    put32(&mut request, 4, TOP);
    put16(&mut request, 12, 2);
    put16(&mut request, 14, 1);
    put32(&mut request, 16, u32::MAX);
    let mut picture = Vec::new();
    tree.get_image(1, &request, &mut Vec::new(), |bytes| { picture.extend_from_slice(bytes); Ok(()) }).unwrap();
    assert_eq!((id(&picture, 32) & 0xff, id(&picture, 36) & 0xff), (1, 2));
}
