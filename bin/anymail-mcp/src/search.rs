// SPDX-License-Identifier: MIT
use crate::mail::{message::MessageSummary, rfc2822::sort_key};
use alloc::vec::Vec;
use core::cmp::Reverse;

/// The first read of a legacy folder can return the original, unsorted index.
pub(crate) fn page(
    mut rows: Vec<MessageSummary>,
    query: &str,
    limit: usize,
) -> (usize, Vec<MessageSummary>) {
    rows.retain(|row| row.matches_summary(query));
    rows.sort_by_cached_key(|row| Reverse((sort_key(&row.date), row.uid)));
    let total = rows.len();
    rows.truncate(limit);
    (total, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_counts_before_limiting_and_orders_by_instant_then_uid() {
        let row = |uid, date: &str| {
            let mut msg = MessageSummary::new();
            msg.uid = uid;
            msg.date = date.into();
            msg
        };
        let mut early = row(9, "2026-01-03 12:00:00 +0300");
        early.subject = "Meeting".into();
        let mut sender = row(2, "2026-01-03 10:00:00 +0000");
        sender.from.name = "Team".into();
        sender.from.address = "meeting@example.invalid".into();
        let mut preview = row(3, "2026-01-03 11:00:00 +0100");
        preview.preview = "MEETING".into();
        let other = row(4, "2026-01-04 10:00:00 +0000");
        let (total, rows) = page(vec![early, sender, other, preview], "meeting", 2);
        assert_eq!(total, 3);
        assert_eq!(rows.iter().map(|m| m.uid).collect::<Vec<_>>(), [3, 2]);
        assert_eq!(page(rows, "absent", 2).0, 0);
    }
}
