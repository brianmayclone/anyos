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
    let (mine, mirror) = host.guest(&window(GUEST, TOP, (3, 0, 2, 1), 0xff000002)).unwrap();
    assert_eq!((id(&mine, 8), id(&mirror, 8), id(&mirror, 28)), (1, TOP, 0));
    own.create(&mine).unwrap();
    host.create(&mirror).unwrap();
    own.create(&window(INNER, GUEST, (0, 0, 1, 1), 0xff000003)).unwrap();
    host.get_mut(TOP).unwrap().mapped = true;
    for xid in [GUEST, INNER] {
        own.get_mut(xid).unwrap().mapped = true;
    }

    let mut scratch = Vec::new();
    host.reflect(GUEST, &mut own, &mut scratch);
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
    host.reflect(GUEST, &mut own, &mut scratch);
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
    let (mine, mirror) = host.guest(&b).unwrap();
    assert_eq!((mine[1], mirror[1], id(&mine, 24)), (32, 32, protocol::visual(32)));
    b[1] = 24; // The visual of the parent has another depth.
    assert!(host.guest(&b).is_none());
}
