// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Application state and UI-independent selection models.

use anyos_std::{String, Vec};
use libanyui_client as anyui;

use crate::mail::message::{FullMessage, MessageSummary};
use crate::protocol::imap::SpecialUse;
use crate::storage::account::MailConfig;
use crate::storage::contacts::AddressBook;

pub(crate) struct FolderInfo {
    pub(crate) account_idx: usize,
    pub(crate) folder_name: String,
    pub(crate) special_use: SpecialUse,
    pub(crate) node_id: u32,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum CategoryFilter {
    All,
    Primary,
    Transactions,
    Updates,
    Promotions,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AccountProvider {
    ICloud,
    Gmail,
    Outlook,
    Yahoo,
    Fastmail,
    Gmx,
    WebDe,
    /// Exchange Web Services (Exchange Online or on-premise).
    ExchangeEws,
    /// Microsoft 365 over the Graph REST API.
    MicrosoftGraph,
    Custom,
}

pub(crate) struct AppState {
    pub(crate) base_dir: String,
    pub(crate) config: MailConfig,
    pub(crate) address_book: AddressBook,
    pub(crate) win: anyui::Window,
    pub(crate) toolbar: anyui::Toolbar,
    pub(crate) filter_bar: anyui::View,
    pub(crate) search_field: anyui::SearchField,
    pub(crate) filter_all: anyui::Button,
    pub(crate) filter_primary: anyui::Button,
    pub(crate) filter_transactions: anyui::Button,
    pub(crate) filter_updates: anyui::Button,
    pub(crate) filter_promotions: anyui::Button,
    pub(crate) filter_unread: anyui::Button,
    pub(crate) filter_starred: anyui::Button,
    pub(crate) filter_attach: anyui::Button,
    pub(crate) category_summary: anyui::Label,
    pub(crate) folder_tree: anyui::TreeView,
    pub(crate) menu_bar: anyui::MenuBar,
    pub(crate) row_menu: anyui::ContextMenu,
    pub(crate) msg_grid: anyui::DataGrid,
    /// Id of the preview pane (`ui::msgpane`).
    pub(crate) preview_pane: usize,
    pub(crate) status_label: anyui::Label,
    pub(crate) btn_new: anyui::IconButton,
    pub(crate) btn_reply: anyui::IconButton,
    pub(crate) btn_reply_all: anyui::IconButton,
    pub(crate) btn_forward: anyui::IconButton,
    pub(crate) btn_delete: anyui::IconButton,
    pub(crate) mailbox_title: anyui::Label,
    pub(crate) account_worker: Option<anyos_std::process::Thread>,
    pub(crate) btn_archive: anyui::IconButton,
    pub(crate) btn_getmail: anyui::IconButton,
    pub(crate) folders: Vec<FolderInfo>,
    pub(crate) messages: Vec<MessageSummary>,
    pub(crate) all_messages: Vec<MessageSummary>,
    pub(crate) current_account: usize,
    pub(crate) current_folder: String,
    pub(crate) selected_msg_idx: Option<usize>,
    pub(crate) current_full_msg: Option<FullMessage>,
    pub(crate) filter_text: String,
    pub(crate) category_filter: CategoryFilter,
    pub(crate) filter_unread_on: bool,
    pub(crate) filter_starred_on: bool,
    pub(crate) filter_attach_on: bool,
    pub(crate) check_timer_id: u32,
    pub(crate) sync_poll_timer_id: u32,
    pub(crate) folder_total_count: u32,
    pub(crate) folder_loaded_count: u32,
    pub(crate) has_more_messages: bool,
    pub(crate) loading_more: bool,
    /// New unseen inbox mail found by the running sync (for the notification).
    pub(crate) new_mail_count: u32,
    pub(crate) new_mail_sample: String,
    pub(crate) new_mail_account: String,
    /// False until the first sync after startup finished.
    pub(crate) notify_armed: bool,
}
