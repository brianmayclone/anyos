// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Global application state singleton.

use crate::apps::AppEntry;
use crate::search::SearchResult;
use anyos_std::Vec;
use libanyui_client as ui;

pub enum Launch {
    App(anyos_std::String),
    File(anyos_std::String),
}

pub struct RunnerState {
    pub task_active: bool,
    pub launch: Option<Launch>,
    pub apps: Vec<AppEntry>,
    pub results: Vec<SearchResult>,
    pub selected: usize,
    pub field_id: u32,
    pub canvas: ui::Canvas,
    pub win: ui::Window,
    pub current_height: u32,
    pub extra:u32,
    pub first: usize,
    pub end: usize,
    pub width: u32,
    pub limit: u32,
    /// Reads the programs while the window is already open.
    pub scan: Option<crate::apps::Scan>,
    /// Enter was pressed before all programs were known.
    pub submit_after_scan: bool,
    /// Files for the text, and the question that is still open.
    pub files: Vec<crate::searchd::FileResult>,
    pub asked: Option<crate::searchd::Query>,
}

static mut STATE: Option<RunnerState> = None;

pub fn init(
    field_id: u32,
    canvas: ui::Canvas,
    win: ui::Window,
    width: u32,
    limit: u32,
) {
    unsafe {
        STATE = Some(RunnerState {
            launch: None,
            task_active: false,
            apps: Vec::new(),
            results: Vec::new(),
            selected: 0,
            first: 0,
            end: 0,
            width,
            limit,
            field_id,
            canvas,
            win,
            extra:0,
            current_height: crate::render::SEARCH_HEIGHT,
            scan: Some(crate::apps::Scan::new()),
            submit_after_scan: false,
            files: Vec::new(),
            asked: None,
        });
    }
}

pub fn get() -> &'static mut RunnerState {
    unsafe { STATE.as_mut().unwrap() }
}
