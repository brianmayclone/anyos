// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Documents of embedded frames and what they need.

use super::*;

/// Keep the child module registry independent of the top-level page. The
/// worker loads the graph before the new child's first script runs.
#[derive(Default)]
pub(crate) struct FrameScripts {
    pub entries: Vec<String>,
    pub modules: Vec<(Vec<String>, String)>,
}

pub(super) fn collect_iframe_subresources(
    document_url: &http::Url,
    body: &[u8],
    headers: &str,
    runs_scripts: bool,
    pool: &mut ConnPool,
) -> (Vec<libwebview::css::Stylesheet>, FrameScripts) {
    let html = crate::resources::decode_http_body(body, headers);
    if html.trim().is_empty() {
        return (Vec::new(), FrameScripts::default());
    }
    let dom = libwebview::html::parse(&html);
    let base = http::document_base(document_url, &dom);
    let mut stylesheets = Vec::new();
    for (node_id, node) in dom.nodes.iter().enumerate() {
        if stylesheets.len() >= MAX_IFRAME_STYLESHEETS {
            break;
        }
        if !matches!(
            &node.node_type,
            libwebview::dom::NodeType::Element {
                tag: libwebview::dom::Tag::Link,
                ..
            }
        ) {
            continue;
        }
        let rel = dom.attr(node_id, "rel").unwrap_or("");
        if !rel
            .split_ascii_whitespace()
            .any(|tok| tok.eq_ignore_ascii_case("stylesheet"))
        {
            continue;
        }
        let Some(href) = dom.attr(node_id, "href") else {
            continue;
        };
        if href.trim().is_empty() {
            continue;
        }
        let css_url = http::resolve_url(&base, href);
        if let Some((css_body, css_headers)) =
            fetch_cached_subresource(&css_url, http::FetchDestination::Style, pool)
        {
            let css_text = crate::resources::decode_http_body(&css_body, &css_headers);
            let css_text = crate::resources::resolve_css_resource_urls(&css_text, &css_url);
            stylesheets.push(libwebview::css::parse_stylesheet(&css_text));
        }
    }

    if !runs_scripts {
        return (stylesheets, FrameScripts::default());
    }

    use libwebview::js::{ScriptEntry, ScriptMode};
    let mut scripts = FrameScripts::default();
    let mut dependencies = Vec::new();
    let page_url = crate::module_url_key(document_url);
    let mut seen = alloc::collections::BTreeSet::new();
    let mut schedule_imports = |url: &Url, source: &str| {
        let mut next = Vec::new();
        for spec in libwebview::js::extract_module_specifiers_for_page(source, &page_url) {
            if seen.len() >= MAX_IFRAME_SCRIPTS {
                break;
            }
            let child = http::resolve_url(url, &spec);
            if seen.insert(crate::module_url_key(&child)) {
                next.push((spec, child));
            }
        }
        next
    };
    for entry in libwebview::js::JsRuntime::collect_script_entries(&dom) {
        if scripts.entries.len() >= MAX_IFRAME_SCRIPTS {
            break;
        }
        match entry {
            ScriptEntry::Inline { text, mode: ScriptMode::Module } => {
                let key = alloc::format!("<inline-module-{}>", scripts.entries.len());
                dependencies.extend(schedule_imports(&base, &text));
                scripts.entries.push(crate::module_import_wrapper(&key));
                scripts.modules.push((alloc::vec![key],text));
            }
            ScriptEntry::Inline { text, .. } => scripts.entries.push(text),
            ScriptEntry::External { src, mode } => {
                if src.trim().is_empty() {
                    continue;
                }
                let url = http::resolve_url(&base, &src);
                let Some((body, headers)) =
                    fetch_cached_subresource(&url, http::FetchDestination::Script, pool)
                else {continue};
                let source = crate::resources::decode_http_body(&body, &headers);
                if matches!(mode, ScriptMode::Module) {
                    dependencies.extend(schedule_imports(&url, &source));
                    scripts.entries.push(crate::module_import_wrapper(&crate::module_url_key(&url)));
                    scripts.modules.push((crate::module_source_aliases(&src,&url),source));
                } else {
                    scripts.entries.push(source);
                }
            }
        }
    }
    while let Some((specifier,url)) = dependencies.pop() {
        let Some((body,headers))=fetch_cached_subresource(&url,http::FetchDestination::Script,pool)
        else {continue};
        let source=crate::resources::decode_http_body(&body,&headers);
        dependencies.extend(schedule_imports(&url,&source));
        scripts.modules.push((crate::module_source_aliases(&specifier,&url),source));
    }
    (stylesheets, scripts)
}

pub(super) fn render_iframe_snapshot_offthread(
    url: &http::Url,
    body: &[u8],
    headers: &str,
    width: u32,
    height: u32,
    scale_percent: u32,
    runs_scripts: bool,
    pool: &mut ConnPool,
) -> (Vec<u32>, u32, u32, usize, usize, u32, Option<alloc::boxed::Box<libwebview::WebView>>) {
    let (stylesheets, scripts) = collect_iframe_subresources(url, body, headers, runs_scripts, pool);
    let stylesheet_count = stylesheets.len();
    let script_count = scripts.entries.len();
    let start_ms = anyos_std::sys::uptime_ms();
    let rendered = crate::resources::render_iframe_snapshot_pixels(
        url,
        body,
        headers,
        stylesheets,
        scripts,
        width,
        height,
        scale_percent,
        runs_scripts,
    );
    let render_ms = anyos_std::sys::uptime_ms().wrapping_sub(start_ms);
    match rendered {
        Some((pixels, render_width, render_height, frame)) => (
            pixels,
            render_width,
            render_height,
            stylesheet_count,
            script_count,
            render_ms,
            Some(frame),
        ),
        None => (Vec::new(), 0, 0, stylesheet_count, script_count, render_ms, None),
    }
}

/// The document of an embedded frame, with a picture of it.
pub(super) fn snapshot(req: FetchRequest, ticket: Ticket, pool: &mut ConnPool) {
    let FetchRequest::IframeSnapshot {
        posted,
        revision,
        tab_index,
        within,
        node_id,
        src,
        url,
        width,
        height,
        scale_percent,
        runs_scripts,
        saves_files,
        generation,
    } = req else { return };
    let Ticket { request_id, submitted_ms, dequeued_ms } = ticket;
    if !PAGES.is_valid(generation) {
        return;
    }

    // The generic subresource cache loses the final redirect
    // origin. Only unredirected frame documents use this namespace.
    let key = alloc::format!("frame:{}", cache_key(&url));
    if let Some((body, headers)) = posted.is_none().then(|| cache_get(&key)).flatten() {
        surf_net_log!("iframe cache hit: node={} {}", node_id, src);
        let body_len = body.len();
        let (
            pixels,
            render_width,
            render_height,
            stylesheet_count,
            script_count,
            render_ms,
            child_frame,
        ) = render_iframe_snapshot_offthread(&url, &body, &headers, width, height, scale_percent, runs_scripts, pool);
        surf_net_log!(
            "iframe rendered: node={} css={} scripts={} pixels={} render_ms={} src={}",
            node_id,
            stylesheet_count,
            script_count,
            pixels.len(),
            render_ms,
            src
        );
        enqueue_result(FetchResult::IframeSnapshotDone {
            revision,
            tab_index,
            within,
            node_id,
            src,
            url,
            body_len,
            child_frame,
            pixels,
            render_width,
            render_height,
            stylesheet_count,
            script_count,
            render_ms,
            width,
            height,
            timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
            from_cache: true,
            generation,
        });
        return;
    }

    surf_net_log!("fetching iframe: node={} {}", node_id, src);
    // Only the document itself, not what it needs.
    pool.files = http::Files::HandOver;
    let mut cookies = CookieJar::new();
    let loaded = match &posted {
        Some(body) => http::fetch_post(&url, body, &mut cookies, pool),
        None => http::fetch_with_destination(&url, &mut cookies, pool, http::FetchDestination::Document),
    };
    pool.files = http::Files::Read;
    match loaded {
        Ok(mut resp) if resp.status >= 200 && resp.status < 400 && !matches!(resp.status, 204 | 205) && resp.transfer.is_none() => {
            stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
            if posted.is_none() && resp.timing.redirects == 0 && resp.final_url.is_some() {
                cache_put(key, resp.body.clone(), resp.headers.clone());
            }
            let body_len = resp.body.len();
            let (
                pixels,
                render_width,
                render_height,
                stylesheet_count,
                script_count,
                render_ms,
                child_frame,
            ) = render_iframe_snapshot_offthread(
                resp.final_url.as_ref().unwrap_or(&url),
                &resp.body,
                &resp.headers,
                width,
                height,
                scale_percent,
                runs_scripts,
                pool,
            );
            surf_net_log!(
                "iframe rendered: node={} css={} scripts={} pixels={} render_ms={} src={}",
                node_id,
                stylesheet_count,
                script_count,
                pixels.len(),
                render_ms,
                src
            );
            enqueue_result(FetchResult::IframeSnapshotDone {
                revision,
                tab_index,
                within,
                node_id,
                src,
                url,
                body_len,
                child_frame: resp.final_url.as_ref().and(child_frame),
                pixels,
                render_width,
                render_height,
                stylesheet_count,
                script_count,
                render_ms,
                width,
                height,
                timing: Some(resp.timing),
                from_cache: false,
                generation,
            });
        }
        Ok(mut resp) => {
            stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
            surf_net_log!(
                "iframe without a document: node={} status={} bytes={} src={}",
                node_id,
                resp.status,
                resp.body.len(),
                src
            );
            enqueue_result(FetchResult::IframeSnapshotDone {
                revision,
                tab_index,
                within,
                node_id,
                src: src.clone(),
                url,
                body_len: resp.body.len(),
                child_frame: None,
                pixels: Vec::new(),
                render_width: 0,
                render_height: 0,
                stylesheet_count: 0,
                script_count: 0,
                render_ms: 0,
                width,
                height,
                timing: Some(resp.timing),
                from_cache: false,
                generation,
            });
            if saves_files && resp.transfer.is_some() && http::download::kept_from_frame(&resp.headers) {
                enqueue_result(FetchResult::FrameFile {
                    tab_index, node_id, revision, src, post: posted.is_some(), response: resp, generation,
                });
            }
        }
        Err(e) => {
            surf_net_log!(
                "iframe fetch failed: node={} {} ({})",
                node_id,
                src,
                fetch_error_msg(e)
            );
            enqueue_result(FetchResult::IframeSnapshotDone {
                revision,
                tab_index,
                within,
                node_id,
                src,
                url,
                body_len: 0,
                child_frame: None,
                pixels: Vec::new(),
                render_width: 0,
                render_height: 0,
                stylesheet_count: 0,
                script_count: 0,
                render_ms: 0,
                width,
                height,
                timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                from_cache: false,
                generation,
            });
        }
    }
}
