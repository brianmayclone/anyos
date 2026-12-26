//! Several instances of one program share one Dock slot. The slot keeps the
//! owners of all its windows, oldest first.
use crate::types::DockItem;
use alloc::vec::Vec;

/// Two windows are still faster to reach through their own icons.
pub const GROUP_FROM: usize = 3;

impl DockItem {
    /// Window owners of this slot. Empty while the program is not running.
    pub fn owners(&self) -> impl Iterator<Item = u32> + '_ {
        core::iter::once(self.tid).filter(|t| *t != 0).chain(self.others.iter().copied())
    }

    pub fn is_group(&self) -> bool {
        !self.others.is_empty()
    }

    /// Forget one owner. False if the slot did not hold it.
    pub fn release(&mut self, tid: u32) -> bool {
        if tid == 0 {
            return false;
        }
        if self.tid == tid {
            self.tid = if self.others.is_empty() { 0 } else { self.others.remove(0) };
            self.running = self.tid != 0;
            return true;
        }
        let before = self.others.len();
        self.others.retain(|t| *t != tid);
        self.others.len() != before
    }
}

/// All Windows programs share the path of their host, and so do Android apps
/// that somebody opens without their bundle, each at most once, and Linux
/// programs without a bundle. Only the last carry their own name. A slot
/// that waits for its first window keeps its place until then.
fn same_program(a: &DockItem, b: &DockItem) -> bool {
    a.bin_path == b.bin_path
        && a.start.is_none() && b.start.is_none()
        && !matches!(a.bin_path.as_str(), "/System/bin/wxeui" | "/System/bin/axe")
        && (a.bin_path != "/System/bin/lxegui" || a.name == b.name)
}

/// The next slot to fill and the slots that move into it, in display order.
pub fn collapse(items: &[DockItem]) -> Option<(usize, Vec<usize>)> {
    for (first, item) in items.iter().enumerate() {
        if items[..first].iter().any(|i| same_program(i, item)) {
            continue;
        }
        let members: Vec<usize> = (first..items.len()).filter(|i| same_program(&items[*i], item)).collect();
        let owners: usize = members.iter().map(|i| items[*i].owners().count()).sum();
        if members.len() < 2 || owners < GROUP_FROM {
            continue;
        }
        let keep = members.iter().copied().find(|i| items[*i].pinned).unwrap_or(first);
        return Some((keep, members.into_iter().filter(|i| *i != keep).collect()));
    }
    None
}

/// Owners that need their own slot again.
pub fn expand(item: &mut DockItem, enabled: bool) -> Vec<u32> {
    if enabled && item.owners().count() >= GROUP_FROM {
        return Vec::new();
    }
    core::mem::take(&mut item.others)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(name: &str, path: &str, tid: u32, pinned: bool) -> DockItem {
        DockItem {
            name: name.into(), bin_path: path.into(), icon: None, icon_hires: None,
            running: tid != 0, tid, others: Vec::new(), pinned, ..DockItem::default()
        }
    }

    #[test]
    fn three_instances_share_the_pinned_slot_and_two_do_not() {
        let path = "/Applications/Terminal.app";
        let mut items = vec![item("Terminal", path, 5, false), item("Finder", "/f", 1, true)];
        items.push(item("Terminal", path, 7, true));
        assert_eq!(collapse(&items), None);
        items.push(item("Terminal", path, 9, false));
        assert_eq!(collapse(&items), Some((2, vec![0, 3])));
        // The pinned instance has ended, three others remain.
        items[2].tid = 0;
        assert_eq!(collapse(&items), None);
        items.push(item("Terminal", path, 11, false));
        assert_eq!(collapse(&items), Some((2, vec![0, 3, 4])));
    }

    #[test]
    fn a_full_group_takes_a_fourth_instance() {
        let mut items = vec![item("T", "/t", 1, true), item("T", "/t", 4, false)];
        items[0].others = vec![2, 3];
        assert_eq!(collapse(&items), Some((0, vec![1])));
    }

    #[test]
    fn different_programs_behind_one_host_stay_apart() {
        let wxe: Vec<_> = (1..5).map(|t| item("WXE", "/System/bin/wxeui", t, false)).collect();
        assert_eq!(collapse(&wxe), None);
        let axe: Vec<_> = (1..5).map(|t| item("AXE", "/System/bin/axe", t, false)).collect();
        assert_eq!(collapse(&axe), None);
        let mut x11: Vec<_> = ["a", "b", "a", "b"].iter().zip(1..)
            .map(|(n, t)| item(n, "/System/bin/lxegui", t, false)).collect();
        assert_eq!(collapse(&x11), None);
        x11.push(item("b", "/System/bin/lxegui", 5, false));
        assert_eq!(collapse(&x11), Some((1, vec![3, 4])));
    }

    #[test]
    fn a_shrinking_or_disabled_group_gives_every_owner_a_slot() {
        let mut group = item("T", "/t", 1, true);
        group.others = vec![2, 3];
        assert!(expand(&mut group, true).is_empty());
        assert!(!group.release(9) && !group.release(0));
        assert!(group.release(1));
        assert_eq!((group.tid, group.running), (2, true));
        assert_eq!(expand(&mut group, true), [3]);
        assert!(!group.is_group());
        assert!(group.release(2));
        assert_eq!((group.tid, group.running), (0, false));
        let mut group = item("T", "/t", 1, true);
        group.others = vec![2, 3, 4];
        assert_eq!(expand(&mut group, false), [2, 3, 4]);
    }
}
