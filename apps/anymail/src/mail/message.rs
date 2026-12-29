// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Email message data model.

use super::rfc2822::EmailAddress;
use alloc::string::String;
use alloc::vec::Vec;

/// Flags on a message (bitfield).
pub const FLAG_SEEN: u32 = 1;
pub const FLAG_ANSWERED: u32 = 2;
pub const FLAG_FLAGGED: u32 = 4;
pub const FLAG_DELETED: u32 = 8;
pub const FLAG_DRAFT: u32 = 16;
pub const FLAG_JUNK: u32 = 32;
pub const FLAG_HAS_ATTACHMENT: u32 = 64;

/// Summary of a message (stored in index, displayed in grid).
#[derive(Clone)]
pub struct MessageSummary {
    /// Source account of a unified inbox row. Never serialized in folder indexes.
    pub inbox_account: Option<String>,
    /// Display depth in the filtered conversation list. Never stored in the index.
    pub thread_depth: u8,
    pub uid: u32,
    pub message_id: String,
    pub from: EmailAddress,
    pub to: Vec<EmailAddress>,
    pub subject: String,
    pub date: String, // Sortable: YYYY-MM-DD HH:MM:SS
    pub size: u64,
    pub flags: u32,
    pub category: String,
    pub in_reply_to: String,
    pub references: String,
    pub preview: String, // First ~100 chars of plain text body
}

impl MessageSummary {
    pub fn new() -> Self {
        Self {
            inbox_account: None,
            thread_depth: 0,
            uid: 0,
            message_id: String::new(),
            from: EmailAddress::new(""),
            to: Vec::new(),
            subject: String::new(),
            date: String::new(),
            size: 0,
            flags: 0,
            category: String::new(),
            in_reply_to: String::new(),
            references: String::new(),
            preview: String::new(),
        }
    }

    /// Match the visible folder's complete row without querying header and
    /// metadata tables independently. Keep the existing ASCII case folding.
    pub fn matches_summary(&self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let matches = |s: &str| s.as_bytes().windows(query.len())
            .any(|w| w.eq_ignore_ascii_case(query.as_bytes()));
        let address = |a: &EmailAddress| matches(&a.name) || matches(&a.address);
        matches(&self.subject) || address(&self.from) || matches(&self.preview)
            || matches(&self.references) || self.to.iter().any(address)
    }

    pub fn is_seen(&self) -> bool {
        self.flags & FLAG_SEEN != 0
    }
    pub fn is_flagged(&self) -> bool {
        self.flags & FLAG_FLAGGED != 0
    }
    pub fn is_answered(&self) -> bool {
        self.flags & FLAG_ANSWERED != 0
    }
    pub fn is_deleted(&self) -> bool {
        self.flags & FLAG_DELETED != 0
    }
    pub fn is_draft(&self) -> bool {
        self.flags & FLAG_DRAFT != 0
    }
    pub fn is_junk(&self) -> bool {
        self.flags & FLAG_JUNK != 0
    }
    pub fn has_attachment(&self) -> bool {
        self.flags & FLAG_HAS_ATTACHMENT != 0
    }
}

/// A parsed attachment.
#[derive(Clone)]
pub struct Attachment {
    pub filename: String,
    pub content_type: String,
    pub data: Vec<u8>,
    pub size: u64,
    pub content_id: String,
    /// A Content-ID can also belong to a regular file attachment.
    pub inline_resource: bool,
}

/// A fully parsed message with body parts.
/// Result line of a signature / encryption check. `level`: 0 info, 1 good,
/// 2 warning, 3 bad.
#[derive(Clone)]
pub struct SecurityNote {
    pub level: u8,
    pub text: String,
}

pub struct FullMessage {
    pub summary: MessageSummary,
    pub cc: Vec<EmailAddress>,
    pub bcc: Vec<EmailAddress>,
    pub reply_to: Vec<EmailAddress>,
    pub text_body: String, // Plain text body
    pub html_body: String, // HTML body (may be empty)
    pub attachments: Vec<Attachment>,
    pub(crate) attachment_scan_complete: bool,
    pub raw: Vec<u8>, // Raw RFC 2822 source
    /// Text of a `text/calendar` part (invitation), empty if none.
    pub calendar: String,
    /// `List-Unsubscribe` header (RFC 2369), empty if none.
    pub list_unsubscribe: String,
    /// `List-Unsubscribe-Post` header (RFC 8058).
    pub list_unsubscribe_post: String,
    /// Headers that mark bulk / automatic mail (no auto reply to those).
    pub auto_submitted: String,
    pub precedence: String,
    pub list_id: String,
    /// Results of signature checks / decryption (filled by `secure`).
    pub security: Vec<SecurityNote>,
}

impl FullMessage {
    pub fn new() -> Self {
        Self {
            summary: MessageSummary::new(),
            cc: Vec::new(),
            bcc: Vec::new(),
            reply_to: Vec::new(),
            text_body: String::new(),
            html_body: String::new(),
            attachments: Vec::new(),
            attachment_scan_complete: false,
            raw: Vec::new(),
            calendar: String::new(),
            list_unsubscribe: String::new(),
            list_unsubscribe_post: String::new(),
            auto_submitted: String::new(),
            precedence: String::new(),
            list_id: String::new(),
            security: Vec::new(),
        }
    }

    /// Reconcile the header hint with the attachment list shown in the message pane.
    pub fn body_flags(&self, flags: u32) -> u32 {
        if !self.attachment_scan_complete {
            return flags;
        }
        if self.attachments.is_empty() {
            flags & !FLAG_HAS_ATTACHMENT
        } else {
            flags | FLAG_HAS_ATTACHMENT
        }
    }

    pub fn update_summary(&self, summary: &mut MessageSummary) {
        summary.flags = self.body_flags(summary.flags);
        if summary.preview.is_empty() {
            summary.preview = self.list_preview();
        }
    }

    /// The MIME parser already selected plain text or stripped HTML for the preview.
    pub fn list_preview(&self) -> String {
        self.summary.preview.chars().take(100).collect()
    }

    /// Mail that must not get an automatic answer (lists, bulk, robots).
    pub fn is_automatic(&self) -> bool {
        let auto = self.auto_submitted.trim();
        let prec = self.precedence.trim();
        (!auto.is_empty() && !auto.eq_ignore_ascii_case("no"))
            || !self.list_id.trim().is_empty()
            || !self.list_unsubscribe.trim().is_empty()
            || prec.eq_ignore_ascii_case("bulk")
            || prec.eq_ignore_ascii_case("list")
            || prec.eq_ignore_ascii_case("junk")
    }

    /// Get the best body for display (HTML preferred, text as fallback).
    pub fn display_body(&self) -> &str {
        if !self.html_body.is_empty() {
            &self.html_body
        } else {
            &self.text_body
        }
    }

    /// Check if this is an HTML email.
    pub fn is_html(&self) -> bool {
        !self.html_body.is_empty()
    }
}

/// Mode for composing a message.
#[derive(Clone, Copy, PartialEq)]
pub enum ComposeMode {
    New,
    Reply,
    ReplyAll,
    Forward,
    Draft,
    /// Copy a received/sent message into a new, freely editable one.
    EditAsNew,
}
