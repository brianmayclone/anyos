// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Conversation grouping for the message list.
//!
//! Messages are linked through `Message-ID`, `In-Reply-To` and `References`
//! (RFC 5322 §3.6.4). Messages whose headers are missing or point at
//! messages we do not have are attached to a conversation with the same
//! normalized subject ("Re:", "Fwd:", ... stripped).
//!
//! The module works on plain string slices so that it carries no UI or
//! storage dependencies and can be unit-tested on the host:
//! `rustc --test --edition 2021 src/conversation.rs`.

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

/// Header data of one message needed for grouping.
pub struct Key<'a> {
    pub message_id: &'a str,
    pub in_reply_to: &'a str,
    pub references: &'a str,
    pub subject: &'a str,
    /// Sortable date (`YYYY-MM-DD HH:MM:SS`).
    pub date: &'a str,
}

/// One row of the grouped list.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Row {
    /// Index into the input slice.
    pub index: usize,
    /// Nesting level inside the conversation (0 = first message).
    pub depth: u8,
    /// Number of messages in the conversation (same for all its rows).
    pub size: usize,
}

/// Render the indentation from the same visible rows used for sorting.
pub fn subject(text: &str, depth: u8) -> String {
    if depth == 0 {
        return String::from(text);
    }
    let mut label = "  ".repeat(depth as usize);
    label.push_str("↳ ");
    label.push_str(text);
    label
}

/// Record prefix removal separately, since case folding can change byte length.
fn normalize_subject(subject: &str) -> (String, bool) {
    let mut s = subject.trim();
    let mut prefixed = false;
    loop {
        let lower = s.as_bytes();
        let mut cut = 0;
        for p in ["re:", "fw:", "fwd:", "aw:", "wg:", "antw:", "sv:"] {
            if lower.len() >= p.len() && lower[..p.len()].eq_ignore_ascii_case(p.as_bytes()) {
                cut = p.len();
                break;
            }
        }
        if cut == 0 {
            break;
        }
        prefixed = true;
        s = s[cut..].trim_start();
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        for l in c.to_lowercase() {
            out.push(l);
        }
    }
    (out, prefixed)
}

fn find(root: &mut [usize], mut i: usize) -> usize {
    while root[i] != i {
        root[i] = root[root[i]];
        i = root[i];
    }
    i
}

fn union(root: &mut [usize], a: usize, b: usize) {
    let (ra, rb) = (find(root, a), find(root, b));
    if ra != rb {
        root[rb] = ra;
    }
}

/// Group `keys` into conversations.
///
/// Conversations are ordered newest activity first; inside one conversation
/// messages are ordered oldest first, each directly below its parent when
/// the parent is known.
pub fn group(keys: &[Key]) -> Vec<Row> {
    let n = keys.len();
    let mut root: Vec<usize> = (0..n).collect();

    let mut by_id: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, k) in keys.iter().enumerate() {
        if !k.message_id.is_empty() {
            by_id.entry(k.message_id).or_insert(i);
        }
    }

    // Both ends of a resolved link belong to an existing conversation,
    // even if the child has only References and no In-Reply-To header.
    let mut linked = alloc::vec![false; n];
    for (i, k) in keys.iter().enumerate() {
        let ids = core::iter::once(k.in_reply_to).chain(k.references.split_whitespace());
        for id in ids {
            if let Some(&parent) = by_id.get(id) {
                union(&mut root, i, parent);
                linked[i] = true;
                linked[parent] = true;
            }
        }
    }

    // Only messages without a resolved link can join by subject.
    let mut by_subject: BTreeMap<String, usize> = BTreeMap::new();
    for (i, k) in keys.iter().enumerate() {
        let (norm, prefixed) = normalize_subject(k.subject);
        if norm.is_empty() {
            continue;
        }
        let reply = prefixed || !k.in_reply_to.is_empty();
        match by_subject.get(&norm) {
            Some(&j) if !linked[i] && (reply || !linked[j]) => union(&mut root, i, j),
            Some(_) => {}
            None => {
                by_subject.insert(norm, i);
            }
        }
    }

    // Collect members per conversation.
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        let r = find(&mut root, i);
        groups.entry(r).or_default().push(i);
    }

    let mut convs: Vec<Vec<usize>> = groups.into_values().collect();
    for c in convs.iter_mut() {
        c.sort_by(|&a, &b| keys[a].date.cmp(keys[b].date).then(a.cmp(&b)));
    }
    convs.sort_by(|a, b| {
        let na = a.iter().map(|&i| keys[i].date).max().unwrap_or("");
        let nb = b.iter().map(|&i| keys[i].date).max().unwrap_or("");
        nb.cmp(na).then(a[0].cmp(&b[0]))
    });

    let mut rows = Vec::with_capacity(n);
    for c in &convs {
        let size = c.len();
        // children[p] = members whose parent is p (oldest first).
        let mut parent: Vec<Option<usize>> = alloc::vec![None; size];
        for (pos, &i) in c.iter().enumerate() {
            let k = &keys[i];
            let mut p = None;
            if !k.in_reply_to.is_empty() {
                p = c.iter().position(|&j| j != i && keys[j].message_id == k.in_reply_to);
            }
            if p.is_none() {
                // Last known entry in References is the closest ancestor.
                for r in k.references.split_whitespace().rev() {
                    if let Some(q) = c.iter().position(|&j| j != i && keys[j].message_id == r) {
                        p = Some(q);
                        break;
                    }
                }
            }
            // Equal timestamps do not imply arrival order. Only reject a
            // same-time link if it closes a chain of already assigned parents.
            if let Some(q) = p {
                if keys[c[q]].date > k.date {
                    p = None;
                } else if keys[c[q]].date == k.date {
                    let mut ancestor = Some(q);
                    while let Some(a) = ancestor {
                        if a == pos {
                            p = None;
                            break;
                        }
                        ancestor = parent[a];
                    }
                }
            }
            parent[pos] = p;
        }
        let mut emitted = alloc::vec![false; size];
        for pos in 0..size {
            if parent[pos].is_none() {
                emit(c, &parent, pos, 0, size, &mut emitted, &mut rows);
            }
        }
    }
    rows
}

fn emit(
    c: &[usize],
    parent: &[Option<usize>],
    pos: usize,
    depth: usize,
    size: usize,
    emitted: &mut [bool],
    rows: &mut Vec<Row>,
) {
    if emitted[pos] {
        return;
    }
    emitted[pos] = true;
    rows.push(Row { index: c[pos], depth: depth.min(6) as u8, size });
    for child in 0..c.len() {
        if parent[child] == Some(pos) {
            emit(c, parent, child, depth + 1, size, emitted, rows);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k<'a>(id: &'a str, irt: &'a str, refs: &'a str, subj: &'a str, date: &'a str) -> Key<'a> {
        Key { message_id: id, in_reply_to: irt, references: refs, subject: subj, date }
    }

    #[test]
    fn normalizes_prefixes() {
        assert_eq!(normalize_subject("Re: AW: Fwd: Hello"), (String::from("hello"), true));
        assert_eq!(normalize_subject("  RE:hello "), (String::from("hello"), true));
        assert_eq!(normalize_subject("Result"), (String::from("result"), false));
    }

    #[test]
    fn groups_by_headers_and_nests() {
        let keys = [
            k("<a>", "", "", "Plan", "2026-01-01 10:00:00"),
            k("<b>", "<a>", "<a>", "Re: Plan", "2026-01-01 11:00:00"),
            k("<c>", "<b>", "<a> <b>", "Re: Plan", "2026-01-01 12:00:00"),
            k("<x>", "", "", "Other", "2026-01-02 09:00:00"),
        ];
        let rows = group(&keys);
        // "Other" is newest, so it comes first.
        assert_eq!(rows[0], Row { index: 3, depth: 0, size: 1 });
        assert_eq!(rows[1], Row { index: 0, depth: 0, size: 3 });
        assert_eq!(rows[2], Row { index: 1, depth: 1, size: 3 });
        assert_eq!(rows[3], Row { index: 2, depth: 2, size: 3 });
    }

    #[test]
    fn subject_fallback_joins_orphan_reply() {
        let keys = [
            k("<a>", "", "", "Invoice", "2026-01-01 10:00:00"),
            k("<z>", "", "", "Re: Invoice", "2026-01-03 10:00:00"),
        ];
        let rows = group(&keys);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.size == 2));
    }

    #[test]
    fn unrelated_same_subject_threads_stay_apart() {
        let keys = [
            k("<a>", "", "", "Hi", "2026-01-01 10:00:00"),
            k("<b>", "<a>", "", "Re: Hi", "2026-01-01 11:00:00"),
            k("<c>", "", "", "Hi", "2026-01-05 10:00:00"),
        ];
        let rows = group(&keys);
        assert_eq!(rows[0], Row { index: 2, depth: 0, size: 1 });
        assert_eq!(rows[1].size, 2);
    }

    #[test]
    fn equal_dates_with_circular_references_keep_every_row_once() {
        let keys = [
            k("<a>", "<b>", "", "A", "01"),
            k("<b>", "<c>", "", "B", "01"),
            k("<c>", "<a>", "", "C", "01"),
        ];
        let mut indices: Vec<_> = group(&keys).into_iter().map(|r| r.index).collect();
        indices.sort_unstable();
        assert_eq!(indices, [0, 1, 2]);
    }

    #[test]
    fn references_only_threads_keep_separate_roots() {
        let keys = [
            k("<a>", "", "", "Plan", "01"),
            k("<b>", "", "<a>", "Re: Plan", "02"),
            k("<c>", "", "", "Plan", "03"),
            k("<d>", "", "<missing> <c>", "Re: Plan", "04"),
        ];
        assert_eq!(group(&keys), [
            Row { index: 2, depth: 0, size: 2 },
            Row { index: 3, depth: 1, size: 2 },
            Row { index: 0, depth: 0, size: 2 },
            Row { index: 1, depth: 1, size: 2 },
        ]);
    }

    #[test]
    fn subjects_follow_visible_ancestors_even_with_only_references() {
        let keys = [
            k("<c>", "", "<a> <b>", "Last", "03"),
            k("<b>", "<a>", "", "Middle", "02"),
            k("<a>", "", "", "First", "01"),
        ];
        let labels = |visible: &[Key]| group(visible).into_iter()
            .map(|r| subject(visible[r.index].subject, r.depth))
            .collect::<Vec<_>>();
        assert_eq!(labels(&keys), ["First", "  ↳ Middle", "    ↳ Last"]);
        assert_eq!(labels(&keys[..2]), ["Middle", "  ↳ Last"]);
        assert_eq!(labels(&keys[..1]), ["Last"]);
    }

    #[test]
    fn changing_utf8_length_does_not_make_a_subject_a_reply() {
        let keys = [
            k("<a>", "", "", "Straße", "01"),
            k("<b>", "<a>", "", "Re: Straße", "02"),
            k("<c>", "", "", "STRAẞE", "03"),
        ];
        assert_eq!(group(&keys)[0], Row { index: 2, depth: 0, size: 1 });
    }

    #[test]
    fn empty_subjects_need_a_header_link() {
        let keys = [
            k("<a>", "", "", "", "01"),
            k("<b>", "", "<a>", "", "02"),
            k("<c>", "", "", "", "03"),
        ];
        let rows = group(&keys);
        assert_eq!(rows[0], Row { index: 2, depth: 0, size: 1 });
        assert_eq!(rows[2], Row { index: 1, depth: 1, size: 2 });
    }

    #[test]
    fn cyclic_headers_do_not_loop() {
        let keys = [
            k("<a>", "<b>", "", "S", "2026-01-01 10:00:00"),
            k("<b>", "<a>", "", "S", "2026-01-01 11:00:00"),
        ];
        let rows = group(&keys);
        assert_eq!(rows.len(), 2);
    }
}
