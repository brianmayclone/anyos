// SPDX-License-Identifier: MIT
//! Conversation order for both initial and incremental search results.

use crate::{conversation, MessageSummary};
use alloc::vec::Vec;

/// Return the new position of each original row. No UID lookup is needed.
pub(super) fn group(messages: &mut Vec<MessageSummary>) -> Vec<usize> {
    // Keep the sender's date for display. Only the grouping keys use UTC.
    let dates: Vec<_> = messages.iter().map(|m| crate::mail::rfc2822::sort_key(&m.date)).collect();
    let keys: Vec<_> = messages
        .iter()
        .zip(&dates)
        .map(|(m, date)| conversation::Key {
            message_id: &m.message_id,
            in_reply_to: &m.in_reply_to,
            references: &m.references,
            subject: &m.subject,
            date,
        })
        .collect();
    let rows = conversation::group(&keys);
    drop(keys);
    drop(dates);
    let mut positions = alloc::vec![0; messages.len()];
    let mut slots: Vec<_> = messages.drain(..).map(Some).collect();
    for row in rows {
        positions[row.index] = messages.len();
        let mut msg = slots[row.index].take().expect("unique conversation row");
        msg.thread_depth = row.depth;
        messages.push(msg);
    }
    positions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mail(id: &str, date: &str, parent: &str) -> MessageSummary {
        let mut m = MessageSummary::new();
        m.uid = 1;
        m.inbox_account = Some(id.into());
        m.message_id = id.into();
        m.date = date.into();
        m.in_reply_to = parent.into();
        m
    }

    #[test]
    fn late_reply_moves_its_thread_by_utc_and_keeps_original_dates() {
        let parent = mail("<a>", "2026-01-02 00:15:00 +0200", "");
        let other = mail("<b>", "2026-01-01 23:30:00 +0000", "");
        let reply = mail("<c>", "2026-01-01 19:00:00 -0500", "<a>");
        let mut rows = vec![parent.clone(), other];
        assert_eq!(group(&mut rows), [1, 0]);
        rows.push(reply.clone());
        assert_eq!(group(&mut rows), [2, 0, 1]);
        assert_eq!(rows[0].date, parent.date);
        assert_eq!(rows[1].date, reply.date);
        assert_eq!(rows[1].thread_depth, 1);
    }

    #[test]
    fn same_utc_instant_keeps_parent_visible_in_either_arrival_order() {
        let parent = mail("<a>", "2026-01-02 00:15:00 +0200", "");
        let child = mail("<b>", "2026-01-01 22:15:00 +0000", "<a>");
        for mut rows in [vec![parent.clone(), child.clone()], vec![child, parent]] {
            group(&mut rows);
            assert_eq!(rows[0].message_id, "<a>");
            assert_eq!(rows[1].thread_depth, 1);
        }
    }

    #[test]
    fn body_hit_before_or_after_header_hit_keeps_the_original_row() {
        let parent = mail("<a>", "01", "");
        let child = mail("<b>", "03", "<a>");
        for (first, later) in [(parent.clone(), child.clone()), (child, parent)] {
            let mut rows = vec![mail("<other>", "02", ""), first];
            group(&mut rows);
            let selected = rows.iter().position(|m| m.message_id != "<other>").unwrap();
            let original = rows.clone();
            rows.push(later);
            let positions = group(&mut rows);
            assert_eq!(rows[0].message_id, "<a>");
            assert_eq!(rows[1].message_id, "<b>");
            assert_eq!(rows[1].thread_depth, 1);
            assert_eq!(rows[2].thread_depth, 0);
            for i in [selected, 1 - selected] {
                assert_eq!(rows[positions[i]].inbox_account, original[i].inbox_account);
                assert_eq!(rows[positions[i]].uid, original[i].uid);
            }
        }
    }
}
