use super::*;
use drawable::shape::{EVENT, OPCODE};

const WIN: u32 = 0x200001;
const CHILD: u32 = 0x200002;
const MASK: u32 = 0x200003;

fn tree() -> Drawables {
    let mut tree = Drawables::default();
    for (xid, parent, x, w, color) in [(WIN, 1, 0, 8, 0xff000001u32), (CHILD, WIN, 4, 4, 0xff000002)] {
        let mut b = req(1, 24, 36);
        put32(&mut b, 4, xid);
        put32(&mut b, 8, parent);
        put16(&mut b, 12, x);
        put16(&mut b, 16, w);
        put16(&mut b, 18, 4);
        put16(&mut b, 22, 1);
        put32(&mut b, 28, 2);
        put32(&mut b, 32, color);
        tree.create(&b).unwrap();
        tree.get_mut(xid).unwrap().mapped = true;
    }
    tree
}

fn rectangles(op: u8, kind: u8, window: u32, offset: (i16, i16), list: &[[i16; 4]]) -> Vec<u8> {
    let mut b = req(OPCODE, 1, 16 + 8 * list.len());
    (b[4], b[5]) = (op, kind);
    put32(&mut b, 8, window);
    put16(&mut b, 12, offset.0 as u16);
    put16(&mut b, 14, offset.1 as u16);
    for (n, v) in list.iter().flatten().enumerate() {
        put16(&mut b, 16 + 2 * n, *v as u16);
    }
    b
}

fn region(tree: &mut Drawables, window: u32, kind: u8) -> Vec<[i16; 4]> {
    let mut b = req(OPCODE, 8, 12);
    put32(&mut b, 4, window);
    b[8] = kind;
    let out = tree.shape_request(7, 0, &b);
    assert_eq!((out[0], id(&out, 4), out.len()), (1, 2 * id(&out, 8), 32 + 8 * id(&out, 8) as usize));
    out[32..].chunks(8).map(|r| [0, 2, 4, 6].map(|n| word(r, n) as i16)).collect()
}

fn area(list: &[[i16; 4]]) -> i32 {
    list.iter().map(|r| r[2] as i32 * r[3] as i32).sum()
}

#[test]
fn the_extension_is_found() {
    let mut b = req(98, 0, 16);
    put16(&mut b, 4, 5);
    b[8..13].copy_from_slice(b"SHAPE");
    assert_eq!(protocol::query_extension(1, &b, false)[8..12], [1, OPCODE, EVENT, 0]);
    for local in [false, true] {
        let list = protocol::query_extension(1, &req(99, 0, 4), local);
        let (mut at, mut names) = (32, 0);
        while at < list.len() && list[at] != 0 {
            at += 1 + list[at] as usize;
            names += 1;
        }
        assert_eq!(names, list[1]);
    }
    assert_eq!(word(&tree().shape_request(1, 0, &req(OPCODE, 0, 4)), 8), 1);
}

#[test]
fn a_window_without_a_shape_is_a_full_rectangle() {
    let mut t = tree();
    for kind in 0..3 {
        assert_eq!(region(&mut t, WIN, kind), [[0, 0, 8, 4]]);
    }
    assert_eq!(t.translate(1, 1, 5, 1).unwrap().0, WIN);
}

#[test]
fn an_empty_input_shape_lets_the_pointer_through() {
    let mut t = tree();
    assert!(t.shape_request(1, 0, &rectangles(0, 2, CHILD, (0, 0), &[])).is_empty());
    assert_eq!(region(&mut t, CHILD, 2), [[0i16; 4]; 0]);
    assert_eq!(t.translate(1, WIN, 5, 1).unwrap().0, 0);
    // The picture stays, and the whole window comes back with None.
    let mut b = req(152, 21, 20);
    put32(&mut b, 4, CHILD);
    b[8] = 2;
    assert_eq!(t.compose(&mut Vec::new()).unwrap()[5], 0xff000002);
    assert!(t.shape_from_region(1, 0, &b, None).is_empty());
    assert_eq!(t.translate(1, WIN, 5, 1).unwrap().0, CHILD);
}

#[test]
fn regions_are_combined() {
    let mut t = tree();
    let mut ask = |op, list: &[[i16; 4]]| {
        assert!(t.shape_request(1, 0, &rectangles(op, 0, WIN, (0, 0), list)).is_empty());
        area(&region(&mut t, WIN, 0))
    };
    assert_eq!(ask(1, &[[0, 0, 1, 1]]), 32); // nothing to add to
    assert_eq!(ask(3, &[[2, 1, 2, 2]]), 28);
    assert_eq!(ask(1, &[[2, 1, 1, 1], [2, 1, 1, 1]]), 29);
    assert_eq!(ask(2, &[[0, 0, 4, 4], [2, 0, 2, 4]]), 13);
    assert_eq!(ask(4, &[[0, 0, 4, 4]]), 3);
    assert_eq!(ask(0, &[[0, 0, 3, 3], [1, 1, 3, 3]]), 14);
}

#[test]
fn what_is_cut_out_is_transparent_only_without_a_frame() {
    let mut t = tree();
    t.shape_request(1, 0, &rectangles(0, 0, WIN, (1, 0), &[[0, 0, 5, 3]]));
    t.shape_request(1, 0, &rectangles(0, 0, CHILD, (0, 0), &[[1, 0, 3, 4]]));
    let row = |t: &Drawables, y: usize| t.compose(&mut Vec::new()).unwrap()[8 * y..8 * y + 8].iter().map(|p| p & 3).collect::<Vec<_>>();
    assert_eq!(row(&t, 0), [1, 1, 1, 1, 1, 2, 2, 2]);
    t.shapes.frameless.insert(WIN);
    assert_eq!(row(&t, 0), [0, 1, 1, 1, 1, 2, 0, 0]);
    assert_eq!(row(&t, 3), [0; 8]);
    t.remove(WIN);
    assert!(!t.shapes.is_cut(WIN) && !t.shapes.is_cut(CHILD));
}

#[test]
fn a_bitmap_becomes_few_rectangles() {
    let mut t = tree();
    let mut b = req(53, 1, 16);
    put32(&mut b, 4, MASK);
    put32(&mut b, 8, WIN);
    put16(&mut b, 12, 4);
    put16(&mut b, 14, 4);
    t.create(&b).unwrap();
    t.get_mut(MASK).unwrap().pixels = vec![0, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 0, 1, 0, 1];
    let mut b = req(OPCODE, 2, 20);
    put32(&mut b, 8, WIN);
    put16(&mut b, 12, 2);
    put32(&mut b, 16, MASK);
    assert!(t.shape_request(1, 0, &b).is_empty());
    assert_eq!(region(&mut t, WIN, 0), [[3, 0, 2, 1], [2, 1, 4, 2], [3, 3, 1, 1], [5, 3, 1, 1]]);
    put32(&mut b, 16, WIN);
    assert_eq!(t.shape_request(1, 0, &b)[1], 4);
}

#[test]
fn changes_are_reported_and_bad_requests_refused() {
    let mut t = tree();
    let mut b = req(OPCODE, 6, 12);
    put32(&mut b, 4, WIN);
    b[8] = 1;
    assert!(t.shape_request(1, 0, &b).is_empty());
    let event = t.shape_request(9, 77, &rectangles(0, 0, WIN, (0, 0), &[[1, 1, 2, 2]]));
    assert_eq!((event.len(), event[0], event[1], event[20]), (32, EVENT, 0, 1));
    assert_eq!((id(&event, 4), word(&event, 8), word(&event, 12), id(&event, 16)), (WIN, 1, 2, 77));
    let code = |t: &mut Drawables, b: &[u8]| t.shape_request(1, 0, b)[1];
    assert_eq!(code(&mut t, &rectangles(0, 0, 99, (0, 0), &[])), 3);
    assert_eq!(code(&mut t, &rectangles(0, 3, WIN, (0, 0), &[])), 2);
    assert_eq!(code(&mut t, &rectangles(5, 0, WIN, (0, 0), &[])), 2);
    assert_eq!(code(&mut t, &req(OPCODE, 9, 4)), 1);
    for minor in 0..9 {
        assert_eq!(code(&mut t, &req(OPCODE, minor, 24)), if minor == 1 { 3 } else { 16 });
    }
    let dots: Vec<_> = (0..5000).map(|n| [2 * (n % 100), 2 * (n / 100), 1, 1]).collect();
    // Too many rectangles change nothing, even if little would be left.
    for op in 0..5 {
        assert_eq!(code(&mut t, &rectangles(0, 0, WIN, (0, 0), &dots[4999..])), 0);
        assert_eq!(code(&mut t, &rectangles(op, 0, WIN, (0, 0), &dots)), 11);
        assert_eq!(region(&mut t, WIN, 0), dots[4999..]);
        let mut whole = req(OPCODE, 2, 20);
        whole[4] = 5 + op;
        put32(&mut whole, 8, WIN);
        assert_eq!(code(&mut t, &whole), 2);
    }
}
