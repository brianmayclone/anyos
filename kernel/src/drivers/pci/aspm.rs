// SPDX-License-Identifier: MIT
//! Per-function snapshot. Neither end alone describes the state of a link.

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Snapshot {
    pub kind: u8,
    pub supported: u8,
    pub enabled: u8,
}

/// The PCI enumerator supplies the offset of the PCI Express capability.
/// Stop before reading link registers on functions without a physical link.
pub(super) fn sample(
    header: u8,
    at: u8,
    mut read: impl FnMut(u8, u8) -> Option<u32>,
) -> Option<Snapshot> {
    if !(0x40..=0xec).contains(&at) || at & 3 != 0 {
        return None;
    }
    let head = read(at, 4)?;
    let next = (head >> 8) as u8;
    if head as u8 != 0x10 || !matches!((head >> 16) & 15, 1 | 2) {
        return None;
    }
    if next != 0 && (next < 0x40 || next & 3 != 0 || (at..=at + 0x13).contains(&next)) {
        return None;
    }
    match (header & 0x7f, (head >> 20) & 15) {
        (0, 0 | 1) | (1, 4..=6) => {}
        _ => return None,
    }
    let cap = read(at + 0x0c, 4)?;
    let control = read(at + 0x10, 2)?;
    if cap == u32::MAX || control >= u16::MAX as u32 || read(at, 4)? != head {
        return None;
    }
    Some(Snapshot {
        kind: ((head >> 20) & 15) as u8,
        supported: ((cap >> 10) & 3) as u8,
        enabled: (control & 3) as u8,
    })
}

/// A missing link snapshot still counts for topology. In particular a
/// conventional bridge can make an otherwise plausible match ambiguous.
#[derive(Clone, Copy)]
pub(super) struct Node {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub kind: Option<u8>,
    pub buses: Option<[u8; 3]>,
}

/// A pairing requires readable PCIe link registers at both ends.
pub(super) fn parent(nodes: &[Node], child: usize) -> Option<usize> {
    match nodes.get(child)?.kind {
        Some(0 | 1 | 5) => direct_port(nodes, child),
        _ => None,
    }
}

/// A device on this bus may lack a usable PCIe capability. Report the
/// missing data separately without claiming a physical link for it.
pub(super) fn unavailable(nodes: &[Node], child: usize) -> bool {
    matches!(nodes.get(child), Some(node) if node.kind.is_none())
        && direct_port(nodes, child).is_some()
}

/// Only a direct secondary bus identifies a physical peer. Ancestors'
/// subordinate ranges can include this bus but cannot identify its peer.
fn direct_port(nodes: &[Node], child: usize) -> Option<usize> {
    let end = nodes.get(child)?;
    if end.bus == 0 || end.device != 0 || end.function != 0 {
        return None;
    }
    let mut found = None;
    for (i, node) in nodes.iter().enumerate() {
        if i != child && node.bus == end.bus && (node.device != 0 || node.function == 0) {
            return None;
        }
        let Some([primary, secondary, last]) = node.buses else {
            continue;
        };
        if secondary != end.bus {
            continue;
        }
        if found.is_some()
            || !matches!(node.kind, Some(4 | 6))
            || primary != node.bus
            || primary >= secondary
            || secondary > last
        {
            return None;
        }
        found = Some(i);
    }
    let index = found?;
    let port = nodes[index];
    let [_, start, limit] = port.buses?;
    for (i, sibling) in nodes.iter().enumerate() {
        if i == index || sibling.bus != port.bus {
            continue;
        }
        if let Some([_, low, high]) = sibling.buses {
            if low <= limit && start <= high {
                return None;
            }
        }
    }
    Some(index)
}
