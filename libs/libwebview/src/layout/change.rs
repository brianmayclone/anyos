//! Changes to boxes of a finished layout.
use super::LayoutBox;
use alloc::vec::Vec;

/// Children on the way to a box, by place.
struct Path(Vec<(usize, Path)>);

fn find(bx: &LayoutBox, wanted: &impl Fn(&LayoutBox) -> bool) -> Option<Path> {
    let mut below = Vec::new();
    for (at, child) in bx.children.iter().enumerate() {
        if let Some(path) = find(child, wanted) {
            below.push((at, path));
        }
    }
    (!below.is_empty() || wanted(bx)).then_some(Path(below))
}

fn apply(bx: &mut LayoutBox, path: &Path, wanted: &impl Fn(&LayoutBox) -> bool, change: &mut impl FnMut(&mut LayoutBox)) {
    if wanted(bx) {
        change(bx);
    }
    for (at, below) in &path.0 {
        apply(&mut bx.children[*at], below, wanted, change);
    }
}

/// Change the wanted boxes. Only the lists above them are touched, the others
/// stay shared with what the next layout wants to use again.
pub(crate) fn change(root: &mut LayoutBox, wanted: impl Fn(&LayoutBox) -> bool, mut change: impl FnMut(&mut LayoutBox)) {
    if let Some(path) = find(root, &wanted) {
        apply(root, &path, &wanted, &mut change);
    }
}
