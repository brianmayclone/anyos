// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Choose and schedule frame documents, including named form targets.

use super::{add_iframe_snapshot_from_html, fnv1a64, iframe_style_dimensions,
    page_generation, parse_pxish_i32, starts_with_ignore_case};
use alloc::string::String;
use alloc::vec::Vec;

/// Advertising nests frames without end, and each one is a page.
const MAX_NESTED_FRAMES: usize = 8;

enum IframeSnapshotSource {
    Url(crate::http::Url),
    SrcDoc(String),
}

struct IframeSnapshotCandidate {
    within: Vec<usize>,
    node_id: usize,
    src: String,
    request_key: String,
    source: IframeSnapshotSource,
    width: u32,
    height: u32,
    runs_scripts: bool,
    saves_files: bool,
}

fn frame_source(dom: &libwebview::dom::Dom, node_id: usize, document_base: &crate::http::Url)
    -> Option<(IframeSnapshotSource, String, String)>
{
    let srcdoc = dom.attr(node_id, "srcdoc").unwrap_or("").trim();
    let src_attr = dom.attr(node_id, "src").unwrap_or("").trim();
    let (source, src_label, request_key_suffix) = if !srcdoc.is_empty() {
        (
            IframeSnapshotSource::SrcDoc(String::from(srcdoc)),
            String::from("about:srcdoc"),
            alloc::format!("srcdoc:{:016x}", fnv1a64(srcdoc)),
        )
    } else {
        if src_attr.is_empty()
            || starts_with_ignore_case(src_attr, "about:")
            || starts_with_ignore_case(src_attr, "javascript:")
        {
            return None;
        }
        let url = crate::http::resolve_url(document_base, src_attr);
        let formatted = crate::ui::format_url(&url);
        (
            IframeSnapshotSource::Url(url),
            String::from(src_attr),
            formatted,
        )
    };
    Some((source, src_label, request_key_suffix))
}

/// A form submitted in the same turn as insertion takes precedence over
/// loading the element's initial address.
pub(crate) fn claim_frame_source(tab: &mut crate::tab::TabState, node: usize) {
    let Some(base) = tab.base_url() else { return };
    let Some(dom) = tab.webview.dom() else { return };
    if let Some((_, _, key)) = frame_source(dom, node, &base) {
        let key = alloc::format!("{}:{}", node, key);
        if !tab.requested_iframe_snapshots.contains(&key) {
            tab.requested_iframe_snapshots.push(key);
        }
    }
}

pub(crate) fn queue_iframe_snapshots(base_url: &crate::http::Url, tab_index: usize) -> usize {
    let generation = page_generation(tab_index);
    let mut candidates: Vec<IframeSnapshotCandidate> = Vec::new();

    {
        let st = crate::state();
        if tab_index >= st.tabs.len() {
            return 0;
        }
        // Embedded pages can hold frames of their own.
        let mut places = st.tabs[tab_index].webview.changed_embedded_pages();
        places.insert(0, Vec::new());
        let tab = &st.tabs[tab_index];
        for within in places {
        let Some(page) = tab.webview.embedded_page(&within) else { continue };
        let Some(dom) = page.dom() else { continue };
        let own_url = if within.is_empty() { None } else {
            let nested = tab.requested_iframe_snapshots.iter().filter(|key| key.starts_with('/')).count();
            if nested >= MAX_NESTED_FRAMES { break; }
            match crate::http::parse_url(page.current_url()) {
                Ok(url) => Some(url),
                Err(_) => continue,
            }
        };
        let document_base = crate::http::document_base(own_url.as_ref().unwrap_or(base_url), dom);
        for node_id in 0..dom.nodes.len() {
            if !matches!(dom.tag(node_id), Some(libwebview::dom::Tag::Iframe)) {
                continue;
            }

            // Detached nodes are still in the arena. Wait for insertion before
            // claiming the request key, otherwise completion can be discarded
            // before a script appends the iframe's parent.
            let mut ancestor = node_id;
            for _ in 0..dom.nodes.len() {
                let Some(parent) = dom.nodes.get(ancestor).and_then(|n| n.parent) else { break };
                ancestor = parent;
                if ancestor == 0 { break; }
            }
            if ancestor != 0 {
                continue;
            }

            let Some((source, src_label, request_key_suffix)) = frame_source(dom, node_id, &document_base) else {
                continue;
            };
            let request_key = if within.is_empty() {
                alloc::format!("{}:{}", node_id, request_key_suffix)
            } else {
                if matches!(source, IframeSnapshotSource::SrcDoc(_)) {
                    continue;
                }
                alloc::format!("/{:?}{}:{}:{}", within, page.current_url(), node_id, request_key_suffix)
            };
            if tab
                .requested_iframe_snapshots
                .iter()
                .any(|existing| existing == &request_key)
                || candidates
                    .iter()
                    .any(|candidate| candidate.request_key == request_key)
            {
                continue;
            }

            let (mut w, mut h) = page
                .node_bounds(node_id)
                .map(|(_, _, w, h)| (w, h))
                .unwrap_or((300, 150));
            let (style_w, style_h) = iframe_style_dimensions(dom.attr(node_id, "style"));
            if w <= 300 {
                if let Some(style_w) = style_w {
                    w = style_w;
                }
            }
            if h <= 150 {
                if let Some(style_h) = style_h {
                    h = style_h;
                }
            }
            if w <= 0 {
                w = dom
                    .attr(node_id, "width")
                    .and_then(parse_pxish_i32)
                    .unwrap_or(300);
            }
            if h <= 0 {
                h = dom
                    .attr(node_id, "height")
                    .and_then(parse_pxish_i32)
                    .unwrap_or(150);
            }

            candidates.push(IframeSnapshotCandidate {
                within: within.clone(),
                node_id,
                src: src_label,
                request_key,
                source,
                width: w.max(1).min(1920) as u32,
                height: h.max(1).min(1200) as u32,
                runs_scripts: libwebview::sandbox::runs_scripts(dom, node_id),
                // Advertisements often lie in frames within frames.
                saves_files: within.is_empty() && libwebview::sandbox::saves_files(dom, node_id),
            });
        }
        }
    }

    if candidates.is_empty() {
        return 0;
    }

    {
        let st = crate::state();
        if tab_index >= st.tabs.len() {
            return 0;
        }
        for candidate in &candidates {
            st.tabs[tab_index]
                .requested_iframe_snapshots
                .push(candidate.request_key.clone());
        }
    }

    let scale_percent = crate::state().tabs[tab_index].webview.scale_percent();
    let mut submitted = 0usize;
    let mut rendered_inline = 0usize;
    for candidate in candidates {
        let revision = if candidate.within.is_empty() {
            crate::state().tabs[tab_index].begin_frame_navigation(candidate.node_id)
        } else { 0 };
        match candidate.source {
            IframeSnapshotSource::Url(url) => {
                crate::net_worker::submit(crate::net_worker::FetchRequest::IframeSnapshot {
                    posted: None,
                    revision,
                    tab_index,
                    within: candidate.within,
                    node_id: candidate.node_id,
                    src: candidate.src,
                    url,
                    width: candidate.width,
                    height: candidate.height,
                    scale_percent,
                    runs_scripts: candidate.runs_scripts,
                    saves_files: candidate.saves_files,
                    generation,
                });
                submitted += 1;
            }
            IframeSnapshotSource::SrcDoc(html) => {
                if add_iframe_snapshot_from_html(
                    tab_index,
                    candidate.node_id,
                    base_url,
                    html.as_bytes(),
                    "content-type: text/html; charset=utf-8",
                    Vec::new(),
                    Vec::new(),
                    candidate.width,
                    candidate.height,
                    candidate.runs_scripts,
                    generation,
                ) {
                    rendered_inline += 1;
                }
            }
        }
    }

    if submitted > 0 {
        crate::surf_log!(
            "[surf] queued {} iframe snapshot request(s) for tab {}",
            submitted,
            tab_index
        );
        crate::ensure_net_poll_timer();
    }
    if rendered_inline > 0 {
        crate::surf_log!(
            "[surf] rendered {} inline iframe snapshot(s) for tab {}",
            rendered_inline,
            tab_index
        );
        crate::request_image_refresh(tab_index);
    }
    submitted + rendered_inline
}
