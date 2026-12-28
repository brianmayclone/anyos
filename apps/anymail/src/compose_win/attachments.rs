// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Update the list of files attached to the message.
use super::*;

pub(super) fn refresh_attachments(ui: &Ui, st: &State) {
    let mut items = String::new();
    let mut total = 0usize;
    for (i, a) in st.attachments.iter().enumerate() {
        if i > 0 {
            items.push('|');
        }
        items.push_str(&a.filename.replace('|', "_"));
        items.push_str("  (");
        items.push_str(&anyos_std::i18n::size(a.data.len() as u64));
        items.push(')');
        total += a.data.len();
    }
    ui.attach_list.set_items(&items);
    ui.attach_title.set_text(&format!(
        "{}: {}  ({})",
        t("Attachments"),
        st.attachments.len(),
        anyos_std::i18n::size(total as u64)
    ));
    ui.attach_panel.set_visible(!st.attachments.is_empty());
}
