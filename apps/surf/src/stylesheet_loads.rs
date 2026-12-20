// SPDX-License-Identifier: MIT
//! Each stylesheet link owns one request tree, including nested @imports.
//! Replacing its href invalidates outstanding results for that tree only.

#[cfg(test)]
extern crate alloc;

use alloc::{string::String, vec::Vec};

#[derive(Default)]
pub(crate) struct StylesheetLoads {
    links: Vec<Link>,
    has_ready: bool,
    serial: usize,
}

struct Link {
    node: usize,
    href: String,
    serial: usize,
    pending: usize,
    failed: bool,
    notified: bool,
}

impl StylesheetLoads {
    pub fn clear(&mut self) {
        self.links.clear();
        self.has_ready = false;
    }

    pub fn begin(&mut self, node: usize, href: &str) -> Option<usize> {
        if self.links.iter().any(|link| link.node == node && link.href == href) {
            return None;
        }
        self.links.retain(|link| link.node != node);
        self.serial = self.serial.wrapping_add(1);
        self.links.push(Link {
            node,
            href: String::from(href),
            serial: self.serial,
            pending: 1,
            failed: false,
            notified: false,
        });
        Some(self.serial)
    }

    /// Return false for a response superseded by a new link request.
    pub fn finish(&mut self, serial: usize, success: bool, imports: usize) -> bool {
        let Some(link) = self.links.iter_mut().find(|l| l.serial == serial && l.pending > 0) else {
            return false;
        };
        link.failed |= !success;
        link.pending = link.pending - 1 + imports;
        self.has_ready |= link.pending == 0;
        true
    }

    pub fn drain_ready(&mut self, mut notify: impl FnMut(usize, &str, bool)) {
        if !core::mem::take(&mut self.has_ready) {
            return;
        }
        for link in &mut self.links {
            if link.pending == 0 && !link.notified {
                notify(link.node, &link.href, !link.failed);
                link.notified = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_complete_as_one_event_without_blocking_other_links() {
        let mut loads = StylesheetLoads::default();
        let a = loads.begin(1, "theme.css").unwrap();
        let b = loads.begin(2, "empty.css").unwrap();
        assert_eq!(loads.begin(1, "theme.css"), None);
        assert!(loads.finish(a, true, 2));
        assert!(loads.finish(b, true, 0));
        assert!(loads.finish(a, true, 1));
        assert!(loads.finish(a, false, 0));
        let mut events = Vec::new();
        loads.drain_ready(|id, _, ok| events.push((id, ok)));
        assert_eq!(events, [(2, true)]);
        assert!(loads.finish(a, true, 0));
        loads.drain_ready(|id, _, ok| events.push((id, ok)));
        assert_eq!(events, [(2, true), (1, false)]);
        loads.drain_ready(|_, _, _| panic!("duplicate event"));
    }

    #[test]
    fn changed_and_navigated_links_discard_stale_responses() {
        let mut loads = StylesheetLoads::default();
        let old = loads.begin(4, "a.css").unwrap();
        let new = loads.begin(4, "b.css").unwrap();
        assert!(!loads.finish(old, true, 0));
        loads.clear();
        let current = loads.begin(4, "b.css").unwrap();
        assert!(!loads.finish(new, false, 0));
        assert!(loads.finish(current, true, 0));
        loads.drain_ready(|node, href, ok| assert_eq!((node, href, ok), (4, "b.css", true)));
    }
}
