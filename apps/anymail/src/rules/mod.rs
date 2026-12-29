// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Mail filter rules: engine, persistence, application and management dialog.

pub(crate) mod apply;
pub(crate) mod dialog;
mod imap_update;
mod layout;
pub(crate) mod engine;
pub(crate) mod store;
pub(crate) mod log;
pub(crate) mod review;
pub(crate) mod tags;
pub(crate) mod quick;
