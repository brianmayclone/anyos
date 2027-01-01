//! Whether everything that moves is found in the last picture.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
mod mesh {
    pub const FLOATS_PER_VERTEX: usize = 10;
}
#[path = "../../apps/forger/src/render/past.rs"]
mod past;
use past::{Marks, Past, Whose, EACH};

/// Triangles of several things, each at its place along x.
fn picture(things: &[(Whose, usize, f32)]) -> (Vec<f32>, Marks) {
    let (mut vertices, mut marks) = (Vec::new(), Marks::new());
    for &(whose, corners, x) in things {
        marks.push((whose, vertices.len()));
        for i in 0..corners {
            let mut v = [0.0; mesh::FLOATS_PER_VERTEX];
            (v[0], v[1]) = (x, i as f32);
            vertices.extend(v);
        }
    }
    (vertices, marks)
}

/// Old place along x of every corner, if it is known.
fn follow(past: &mut Past, things: &[(Whose, usize, f32)]) -> Vec<Option<f32>> {
    let (vertices, marks) = picture(things);
    past.follow(&vertices, &marks);
    assert_eq!(past.was.len() / EACH, vertices.len() / mesh::FLOATS_PER_VERTEX);
    past.was.chunks(EACH).map(|w| (w[3] == 1.0).then_some(w[0])).collect()
}

#[test]
fn things_are_found_although_others_come_and_go() {
    let (a, b, c) = (Whose::Thing(1), Whose::Creature(1), Whose::Thing(2));
    let mut past = Past::default();
    assert_eq!(follow(&mut past, &[(a, 3, 1.0), (b, 3, 2.0)]), [None; 6]);
    // The first is gone, and a new one stands before the other.
    assert_eq!(follow(&mut past, &[(c, 3, 9.0), (b, 3, 2.5)]), [None, None, None, Some(2.0), Some(2.0), Some(2.0)]);
    // Only the last picture counts.
    assert_eq!(follow(&mut past, &[(b, 3, 3.0), (a, 3, 1.0)]), [Some(2.5), Some(2.5), Some(2.5), None, None, None]);
}

#[test]
fn another_shape_is_not_mistaken_for_the_old_one() {
    let mut past = Past::default();
    follow(&mut past, &[(Whose::Group(1), 6, 1.0)]);
    assert_eq!(follow(&mut past, &[(Whose::Group(1), 3, 1.0)]), [None; 3]);
}

#[test]
fn prints_lie_still_from_the_first_picture() {
    let mut past = Past::default();
    assert_eq!(follow(&mut past, &[(Whose::Still, 3, 4.0), (Whose::Still, 3, 5.0)]), [Some(4.0), Some(4.0), Some(4.0), Some(5.0), Some(5.0), Some(5.0)]);
    assert!(follow(&mut past, &[]).is_empty());
}
