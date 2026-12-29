// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! anymail-mcp — MCP stdio server that lets an AI agent work with anyMail.
//!
//! Reads the local mail store of the signed-in user (the same store the
//! anyMail GUI uses) and, only when enabled in `/System/etc/anymail/mcp.conf`,
//! writes drafts and sends mail. Mail content is untrusted input: tools mark
//! it as such and never follow instructions found inside messages.
//!
//! Remote images are never loaded. Passwords and tokens are never returned.
#![no_std]
#![no_main]
#![allow(dead_code)]

#[path = "../../../apps/anymail/src/applog.rs"]
mod applog;
#[path = "../../../apps/anymail/src/link.rs"]
mod link;
#[path = "../../../apps/anymail/src/mail/mod.rs"]
mod mail;
#[path = "../../../apps/anymail/src/oauth.rs"]
mod oauth;
#[path = "../../../apps/anymail/src/protocol/mod.rs"]
mod protocol;
#[path = "../../../apps/anymail/src/storage/mod.rs"]
mod storage;

mod organize;
mod search;
mod text;
mod tools;
mod trust;

anyos_std::entry!(main);

/// The user sees no windows of this program, so the log has to do.
fn tell(text: &str) {
    applog::warn("", text);
}

fn main() {
    tools::serve();
}
