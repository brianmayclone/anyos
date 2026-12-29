//! SetDashes validation, GC state and zero-width line rendering.
use super::{put16, req, window, Drawables, GraphicsContext};

fn set(offset: u16, lengths: &[u8]) -> Vec<u8> {
    let mut b = req(58, 0, 12 + lengths.len().next_multiple_of(4));
    put16(&mut b, 8, offset);
    put16(&mut b, 10, lengths.len() as u16);
    b[12..12 + lengths.len()].copy_from_slice(lengths);
    b
}

fn dashed(style: u32) -> GraphicsContext {
    let mut gc = GraphicsContext::default();
    gc.change(1 << 5, &style.to_le_bytes()).unwrap();
    gc.color = 7;
    gc
}

#[test]
fn rejected_lists_keep_the_previous_offset_and_lengths() {
    let mut gc = dashed(1);
    gc.set_dashes(&set(1, &[2, 1])).unwrap();
    assert_eq!(gc.set_dashes(&set(0, &[])), Err(2));
    assert_eq!(gc.set_dashes(&set(0, &[4, 0])), Err(2));
    assert_eq!(gc.set_dashes(&set(0, &[4])[..12]), Err(16));
    let mut extra = set(0, &[2]);
    extra.extend([0; 4]);
    assert_eq!(gc.set_dashes(&extra), Err(16));
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 7, 1)).unwrap();
    let dst = tree.get_mut(4).unwrap();
    dst.pixels.fill(0);
    dst.segment(&[0, 0, 0, 0, 6, 0, 0, 0], &gc);
    assert_eq!(dst.pixels, [7, 0, 7, 7, 0, 7, 7]);
}

#[test]
fn copied_odd_pattern_alternates_and_segments_restart() {
    let mut src = dashed(2);
    src.set_dashes(&set(0, &[2, 1, 1])).unwrap();
    let mut gc = dashed(0);
    gc.copy_from(&src, (1 << 5) | (1 << 21));
    src.set_dashes(&set(0, &[1])).unwrap();
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 8, 2)).unwrap();
    let dst = tree.get_mut(4).unwrap();
    let bg = 0xff000001;
    for y in 0..2 {
        dst.segment(&[0, 0, y, 0, 7, 0, y, 0], &gc);
    }
    assert_eq!(dst.pixels[..8], [7, 7, bg, 7, bg, bg, 7, bg]);
    assert_eq!(dst.pixels[..8], dst.pixels[8..]);
}

#[test]
fn clipped_polyline_counts_hidden_steps_and_shared_vertices_once() {
    let mut gc = dashed(1);
    gc.change(1 << 21, &2u32.to_le_bytes()).unwrap();
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 6, 1)).unwrap();
    let dst = tree.get_mut(4).unwrap();
    dst.pixels.fill(0);
    let mut line = req(65, 0, 24);
    line[12..].copy_from_slice(&[255, 255, 0, 0, 2, 0, 0, 0, 5, 0, 0, 0]);
    dst.geometry(&line, &gc).unwrap();
    assert_eq!(dst.pixels, [7, 0, 0, 7, 7, 0]);
}

#[test]
fn closed_xor_polyline_keeps_the_first_corner() {
    let mut gc = dashed(1);
    gc.change(1, &6u32.to_le_bytes()).unwrap();
    gc.set_dashes(&set(0, &[2, 2])).unwrap();
    assert_eq!(gc.change(1 << 5, &3u32.to_le_bytes()), Err((2, 3)));
    assert_eq!(gc.change((1 << 5) | (1 << 21), &[0; 8]), Err((2, 0)));
    assert_eq!(gc.change(1 << 5, &[]), Err((16, 0)));
    let mut tree = Drawables::default();
    tree.create(&window(4, 1, 3, 3)).unwrap();
    let dst = tree.get_mut(4).unwrap();
    dst.pixels.fill(0);
    let mut line = req(65, 0, 32);
    line[12..].copy_from_slice(&[0,0,0,0, 2,0,0,0, 2,0,2,0, 0,0,2,0, 0,0,0,0]);
    dst.geometry(&line, &gc).unwrap();
    let ink = 0xff000007;
    assert_eq!(dst.pixels, [ink, ink, 0, 0, 0, 0, 0, ink, ink]);
}
