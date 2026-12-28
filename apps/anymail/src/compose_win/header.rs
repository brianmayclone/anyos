// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Keep the compose fields aligned when the window changes size.
use super::*;

pub(super) fn bind_resize(win: &anyui::Window, ui: Ui, state: &Shared) {
    let state = state.clone();
    win.on_resize(move |_| {
        let (w, _) = ui.win.get_size();
        let fw = w.saturating_sub(76 + 16).max(200);
        ui.from_list.set_size(fw, 26);
        ui.to.set_size(fw, 26);
        ui.cc.set_size(fw, 26);
        ui.bcc.set_size(fw, 26);
        ui.subject.set_size(fw, 26);
        ui.attach_list.set_size(w.saturating_sub(150).max(100), 64);
        ui.sig_list.set_size(w.saturating_sub(618 + 16).max(100), 24);
        let _ = &state;
    });
}
