//! The symbols of a tree grow with the text beside them.
use crate::control::{Control, ControlBase};
use crate::tree_view::TreeView;
use crate::{draw::Surface, theme};

const MARK: u32 = 0xFFFF_00FF;

/// Width and height of what a symbol with this side covers at this scale.
fn drawn(side: u16, scale: u32) -> (usize, usize) {
    const W: usize = 640;
    const H: usize = 160;
    unsafe { theme::test_scale(scale) };
    let mut tree = TreeView::new(ControlBase::new(1, 0, 0, 0, 200, 50));
    let node = tree.add_node(None, b"Inbox");
    tree.set_node_icon(node, &vec![MARK; side as usize * side as usize], side, side);
    let mut pixels = vec![0u32; W * H];
    tree.render(&Surface(pixels.as_mut_ptr(), W as u32, H as u32), 0, 0);
    let rows = pixels.chunks(W).filter(|row| row.contains(&MARK)).count();
    let width = pixels.chunks(W).map(|row| row.iter().filter(|p| **p == MARK).count()).max().unwrap();
    (width, rows)
}

#[test]
fn symbols_follow_the_scale_of_the_display() {
    let _theme = crate::keep_theme();
    // A symbol for 100 %, and one the program already made for the display
    let sizes = [(16, 100, 16), (16, 150, 24), (16, 200, 32), (14, 100, 14), (14, 200, 28), (24, 150, 24), (32, 200, 32),
        // The display has another scale since then.
        (32, 100, 16), (16, 200, 32), (24, 200, 32)]
        .map(|(side, scale, wanted)| (drawn(side, scale), (wanted, wanted)));
    unsafe { theme::test_scale(100) };
    for (got, wanted) in sizes {
        assert_eq!(got, wanted);
    }
}
