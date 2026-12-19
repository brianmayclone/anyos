//! Width allocation in logical pixels, independent of the renderer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Action,
    Divider,
    Spacer,
    Field,
    Other,
}

pub(crate) struct Slot {
    pub role: Role,
    pub width: u32,
    pub hidden: bool,
}

pub(crate) const MORE: u32 = 30;

pub(crate) fn used(items: &[Slot], gap: u32) -> u32 {
    items
        .iter()
        .filter(|s| !s.hidden)
        .fold(0u32, |sum, s| {
            sum.saturating_add(s.width).saturating_add(gap)
        })
        .saturating_sub(gap)
}

fn shrink(items: &mut [Slot], role: Role, min: u32, mut need: u32) {
    for s in items.iter_mut().filter(|s| s.role == role && !s.hidden) {
        let take = need.min(s.width.saturating_sub(min));
        s.width -= take;
        need -= take;
        if need == 0 {
            break;
        }
    }
}

/// Keep real editors in the toolbar. Collapse empty space before shrinking
/// fields, then move whole actions (never a partial button) to the menu.
pub(crate) fn fit(items: &mut [Slot], width: u32, gap: u32) -> bool {
    use Role::*;
    let need = used(items, gap).saturating_sub(width);
    if need == 0 {
        return false;
    }
    shrink(items, Spacer, 0, need);
    for s in items.iter_mut() {
        s.hidden = s.role == Spacer && s.width == 0;
    }
    let need = used(items, gap).saturating_sub(width);
    shrink(items, Field, 96, need);
    let mut limit = width;
    let mut overflow = false;
    while used(items, gap) > limit {
        let Some(last) = items.iter().rposition(|s| !s.hidden && s.role == Action) else {
            // At very small sizes give remaining space to editable controls.
            let need = used(items, gap).saturating_sub(limit);
            shrink(items, Other, 0, need);
            let need = used(items, gap).saturating_sub(limit);
            shrink(items, Field, 0, need);
            break;
        };
        overflow = true;
        limit = width.saturating_sub(MORE.saturating_add(gap));
        items[last].hidden = true;
        // Don't leave a dangling separator when its group has moved.
        for s in items[..last].iter_mut().rev().filter(|s| !s.hidden) {
            if s.role != Divider && s.role != Spacer {
                break;
            }
            s.hidden = true;
        }
        for s in items[last + 1..].iter_mut().filter(|s| !s.hidden) {
            if s.role != Divider && s.role != Spacer {
                break;
            }
            s.hidden = true;
        }
    }
    overflow
}

#[cfg(test)]
mod tests {
    use super::{fit, Role::*, Slot};
    fn slot(role: super::Role, width: u32) -> Slot {
        Slot {
            role,
            width,
            hidden: false,
        }
    }
    #[test]
    fn exact_fit_and_one_less() {
        let mut row = [slot(Action, 56), slot(Divider, 1), slot(Action, 60)];
        assert!(!fit(&mut row, 125, 4));
        assert!(fit(&mut row, 124, 4));
        assert_eq!(row.map(|s| s.hidden), [false, true, true]);
    }
    #[test]
    fn compress_space_then_editor_and_keep_its_position() {
        let mut row = [
            slot(Action, 40),
            slot(Spacer, 10),
            slot(Field, 180),
            slot(Action, 40),
        ];
        assert!(!fit(&mut row, 200, 4));
        assert!(row[1].hidden);
        assert_eq!(row[2].width, 112);
        assert!(fit(&mut row, 175, 4));
        assert_eq!(row.map(|s| s.hidden), [false, true, false, true]);
    }
    #[test]
    fn even_tiny_windows_expose_the_menu() {
        let mut row = [slot(Field, 180), slot(Action, 42), slot(Action, 42)];
        assert!(fit(&mut row, 80, 4));
        assert_eq!(row[0].width, 46);
        assert_eq!(row.map(|s| s.hidden), [false, true, true]);
    }
}
