// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! What the UI thread asks the network workers for, and what they answer.

use super::*;

pub(crate) struct DecodedCss {
    pub sheet: libwebview::css::Stylesheet,
    /// What the sheet was made from, with complete addresses.
    pub text: String,
}

/// Header line of ours, also in the cache: a redirect led to another origin,
/// so the address of the request does not tell who sent the answer.
pub(crate) const LEFT_ORIGIN: &str = "x-surf-left-origin";

pub(crate) struct DecodedRaster {
    pub pixels: Vec<u32>,
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub suspicious_black_ppm: Option<u32>,
    pub ratio_only: bool,
    pub drawing: Option<libwebview::Drawing>,
}

/// A fetch request submitted by the UI thread.
pub(crate) enum FetchRequest {
    Xhr {
        url: Url,
        job: libwebview::js::XhrJob,
    },
    Video {
        tab_index: usize,
        node_id: usize,
        src: String,
        url: Url,
        generation: u32,
    },
    /// Full page navigation (GET): fetch HTML, return body + headers + cookies.
    Navigate {
        tab_index: usize,
        url: Url,
        cookies: CookieJar,
        generation: u32,
        step: Arc<AtomicU32>,
    },
    /// Full page navigation (POST): fetch HTML with form body.
    NavigatePost {
        tab_index: usize,
        url: Url,
        posted: http::Posted,
        cookies: CookieJar,
        generation: u32,
        step: Arc<AtomicU32>,
    },
    /// External CSS stylesheet fetch.
    Css {
        link_serial: usize,
        source_order: Vec<usize>,
        tab_index: usize,
        href: String,
        url: Url,
        generation: u32,
    },
    /// External image fetch.
    Image {
        tab_index: usize,
        src: String,
        url: Url,
        target_width: Option<u32>,
        target_height: Option<u32>,
        priority: ImagePriority,
        from_deferred: bool,
        generation: u32,
    },
    /// Same-origin/remote iframe document fetch used to render a snapshot into
    /// libwebview's iframe replacement image.
    IframeSnapshot {
        posted: Option<http::Posted>,
        revision: u64,
        tab_index: usize,
        /// Frame elements that lead to the page with the frame.
        within: Vec<usize>,
        node_id: usize,
        src: String,
        url: Url,
        width: u32,
        height: u32,
        scale_percent: u32,
        /// What the `sandbox` of the element permits.
        runs_scripts: bool,
        saves_files: bool,
        generation: u32,
    },
    /// Web font fetch (@font-face src).
    Font {
        tab_index: usize,
        family: String,
        weight: u32,
        italic: bool,
        url: Url,
        display: libwebview::css::FontDisplay,
        generation: u32,
    },
    /// External `<script src="...">` fetch.
    Script {
        tab_index: usize,
        /// Slot index in the tab's `pending_scripts` array (preserves document order).
        slot: usize,
        src: String,
        url: Url,
        generation: u32,
    },
    /// ES module dependency fetch discovered from a script import.
    ModuleScript {
        tab_index: usize,
        specifier: String,
        url: Url,
        generation: u32,
    },
}

pub(super) struct QueuedFetchRequest {
    pub(super) req: FetchRequest,
    pub(super) request_id: u32,
    pub(super) submitted_ms: u32,
    pub(super) referrer: libwebview::js::Referrer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImagePriority {
    Viewport,
    Deferred,
}

/// A completed fetch result returned by the worker thread.
pub(crate) enum FetchResult {
    VideoDone {
        tab_index: usize,
        node_id: usize,
        src: String,
        url: Url,
        response: Option<http::Response>,
        generation: u32,
    },
    /// The address of an embedded page leads to a file to keep.
    FrameFile {
        src: String,
        node_id: usize,
        revision: u64,
        post: bool,
        tab_index: usize,
        response: http::Response,
        generation: u32,
    },
    /// Navigation completed successfully.
    NavDone {
        tab_index: usize,
        response: http::Response,
        url: Url,
        cookies: CookieJar,
        generation: u32,
    },
    /// Navigation failed.
    NavError {
        tab_index: usize,
        error_msg: &'static str,
        unknown_host: bool,
        not_opened: Box<Refusal>,
        generation: u32,
    },
    /// CSS fetch completed successfully.
    CssDone {
        link_serial: usize,
        source_order: Vec<usize>,
        tab_index: usize,
        href: String,
        url: Url,
        body: Vec<u8>,
        headers: String,
        parsed: Option<DecodedCss>,
        timing: Option<http::RequestTiming>,
        from_cache: bool,
        generation: u32,
    },
    /// Image fetch completed successfully.
    ImageDone {
        tab_index: usize,
        src: String,
        url: Url,
        body: Vec<u8>,
        encoded_len: usize,
        headers: String,
        decoded_raster: Option<DecodedRaster>,
        priority: ImagePriority,
        from_deferred: bool,
        timing: Option<http::RequestTiming>,
        from_cache: bool,
        generation: u32,
    },
    /// Iframe document fetch completed.
    IframeSnapshotDone {
        revision: u64,
        tab_index: usize,
        within: Vec<usize>,
        node_id: usize,
        src: String,
        url: Url,
        body_len: usize,
        /// The worker transfers sole ownership of a headless document.
        child_frame: Option<alloc::boxed::Box<libwebview::WebView>>,
        pixels: Vec<u32>,
        render_width: u32,
        render_height: u32,
        stylesheet_count: usize,
        script_count: usize,
        render_ms: u32,
        width: u32,
        height: u32,
        timing: Option<http::RequestTiming>,
        from_cache: bool,
        generation: u32,
    },
    /// Web font fetch completed successfully.
    FontDone {
        tab_index: usize,
        family: String,
        weight: u32,
        italic: bool,
        url: Url,
        body: Vec<u8>,
        display: libwebview::css::FontDisplay,
        timing: Option<http::RequestTiming>,
        from_cache: bool,
        generation: u32,
    },
    /// External script fetch completed successfully.
    ScriptDone {
        tab_index: usize,
        /// Slot index — matches the request's `slot` so the UI thread can
        /// place the fetched text at the correct position in document order.
        slot: usize,
        url: Url,
        body: Vec<u8>,
        headers: String,
        timing: Option<http::RequestTiming>,
        from_cache: bool,
        generation: u32,
    },
    /// ES module dependency fetch completed.
    ModuleScriptDone {
        tab_index: usize,
        specifier: String,
        url: Url,
        body: Vec<u8>,
        headers: String,
        timing: Option<http::RequestTiming>,
        from_cache: bool,
        generation: u32,
    },
}

impl FetchResult {
    pub(crate) fn tab_index(&self) -> usize {
        match self {
            FetchResult::NavDone { tab_index, .. }
            | FetchResult::NavError { tab_index, .. }
            | FetchResult::CssDone { tab_index, .. }
            | FetchResult::ImageDone { tab_index, .. }
            | FetchResult::FrameFile { tab_index, .. }
            | FetchResult::VideoDone { tab_index, .. }
            | FetchResult::IframeSnapshotDone { tab_index, .. }
            | FetchResult::FontDone { tab_index, .. }
            | FetchResult::ScriptDone { tab_index, .. }
            | FetchResult::ModuleScriptDone { tab_index, .. } => *tab_index,
        }
    }

    /// The page this was loaded for.
    pub(crate) fn page(&self) -> u32 {
        match self {
            FetchResult::NavDone { generation, .. }
            | FetchResult::NavError { generation, .. }
            | FetchResult::CssDone { generation, .. }
            | FetchResult::ImageDone { generation, .. }
            | FetchResult::FrameFile { generation, .. }
            | FetchResult::VideoDone { generation, .. }
            | FetchResult::IframeSnapshotDone { generation, .. }
            | FetchResult::FontDone { generation, .. }
            | FetchResult::ScriptDone { generation, .. }
            | FetchResult::ModuleScriptDone { generation, .. } => *generation,
        }
    }

    /// The tab of the page may have moved since the request.
    pub(super) fn set_tab_index(&mut self, index: usize) {
        match self {
            FetchResult::NavDone { tab_index, .. }
            | FetchResult::NavError { tab_index, .. }
            | FetchResult::CssDone { tab_index, .. }
            | FetchResult::ImageDone { tab_index, .. }
            | FetchResult::FrameFile { tab_index, .. }
            | FetchResult::VideoDone { tab_index, .. }
            | FetchResult::IframeSnapshotDone { tab_index, .. }
            | FetchResult::FontDone { tab_index, .. }
            | FetchResult::ScriptDone { tab_index, .. }
            | FetchResult::ModuleScriptDone { tab_index, .. } => *tab_index = index,
        }
    }
}
