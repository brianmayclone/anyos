//! A drop uses the release point in the current tree, even without mouse motion.
use crate::control::{Control, ControlBase};
use crate::tree_view::TreeView;

#[test]
fn drop_uses_local_row_boundaries_and_ignores_previous_hover() {
    let mut tree = TreeView::new(ControlBase::new(1, 0, 120, 80, 160, 100));
    assert_eq!(tree.node_at(40, 10), None);
    let first = tree.add_node(None, b"First");
    let second = tree.add_node(None, b"Second");
    tree.handle_mouse_move(40, 12);
    assert_eq!(tree.hovered(), Some(first));
    for y in [1, 24] {
        assert_eq!(tree.node_at(40, y), Some(first));
    }
    for y in [25, 48] {
        assert_eq!(tree.node_at(40, y), Some(second));
    }
    for (x, y) in [(-1, 12), (160, 12), (40, -1), (40, 0), (40, 49)] {
        assert_eq!(tree.node_at(x, y), None, "({x}, {y})");
    }
    assert_eq!(tree.hovered(), Some(first));
    assert_eq!(tree.selected(), None);
}

#[test]
fn collapsing_a_branch_changes_the_drop_target_without_moving_the_pointer() {
    let mut tree = TreeView::new(ControlBase::new(1, 0, 0, 0, 160, 100));
    let parent = tree.add_node(None, b"Parent");
    let child = tree.add_node(Some(parent), b"Child");
    tree.add_node(Some(child), b"Grandchild");
    let next = tree.add_node(None, b"Next");
    tree.handle_mouse_move(50, 25);
    assert_eq!(tree.hovered(), Some(child));
    tree.set_expanded(parent, false);
    assert_eq!(tree.node_at(50, 25), Some(next));
    assert_eq!(tree.node_at(50, 49), None);
}

#[test]
fn a_partially_scrolled_row_is_only_a_target_inside_the_view() {
    let mut tree = TreeView::new(ControlBase::new(1, 0, 0, 0, 160, 50));
    tree.row_height = 30;
    let first = tree.add_node(None, b"First");
    let second = tree.add_node(None, b"Second");
    let third = tree.add_node(None, b"Third");
    tree.set_scroll(15);
    assert_eq!(tree.node_at(40, 0), None);
    assert_eq!(tree.node_at(40, 15), Some(first));
    assert_eq!(tree.node_at(40, 16), Some(second));
    assert_eq!(tree.node_at(40, 45), Some(second));
    assert_eq!(tree.node_at(40, 46), Some(third));
    assert_eq!(tree.node_at(40, 50), None);
}

#[test]
fn first_painted_pixel_of_a_row_targets_that_row() {
    let _theme = crate::keep_theme();
    let mut tree = TreeView::new(ControlBase::new(1, 0, 0, 3, 100, 90));
    tree.row_height = 34;
    let first = tree.add_node(None, b"");
    let second = tree.add_node(None, b"");
    tree.add_node(None, b"");
    tree.set_selected(Some(second));
    for scale in [100, 125, 150, 200] {
        unsafe { crate::theme::test_scale(scale) };
        for scroll in [0, 5] {
            tree.set_scroll(scroll);
            let mut pixels = vec![0u32; 240 * 240];
            let surface = crate::draw::Surface(pixels.as_mut_ptr(), 240, 240);
            tree.render(&surface, 0, 4);
            let edge = crate::dpi::edge(7 + 1 + 34 - scroll, scale);
            for (y, node) in [(edge - 1, first), (edge, second)] {
                let local = crate::dpi::pixel(y, scale) - 7;
                assert_eq!(tree.node_at(50, local), Some(node));
                let color = pixels[y as usize * 240 + crate::dpi::edge(50, scale) as usize];
                assert_eq!(color == crate::theme::colors().selection, node == second,
                    "scale {scale}, scroll {scroll}, pixel {y}");
            }
        }
    }
    unsafe { crate::theme::test_scale(100) };
}
