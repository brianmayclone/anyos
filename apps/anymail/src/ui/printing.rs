// SPDX-License-Identifier: MIT
//! Print the message being read as text through the system print dialog.

use crate::mail::{message::FullMessage, mime::html_text::html_to_text};
use super::header;
use alloc::string::String;

pub(crate) fn document(full: &FullMessage) -> String {
    let mut text = header::header_text(full);
    text.push_str("\n\n");
    if full.text_body.trim().is_empty() && !full.html_body.is_empty() {
        text.push_str(&html_to_text(&full.html_body));
    } else {
        text.push_str(&full.text_body);
    }
    text
}

pub(crate) fn show(owner: &libanyui_client::Window, full: &FullMessage) {
    // The selection can change while the dialog is open. Keep message data
    // out of the suggested filename and the spooler's job title.
    let text = document(full);
    libprint::print(Some(owner), "anyMail", move |options| {
        libprint::text("anyMail", &text, 4, options)
    });
}
