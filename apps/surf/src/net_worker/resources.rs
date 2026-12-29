// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! What a page needs: style sheets, pictures, videos, fonts and scripts.

use super::*;

/// Added to the header of a picture whose redirects led to another origin. A
/// server that sends it itself only keeps scripts from reading its picture.
const OTHER_ORIGIN: &str = "\r\nX-Surf-Other-Origin: 1\r\n";

pub(crate) fn from_other_origin(headers: &str) -> bool {
    header_value(headers, "x-surf-other-origin").is_some()
}

/// A style sheet, parsed.
pub(super) fn style_sheet(req: FetchRequest, ticket: Ticket, pool: &mut ConnPool) {
    let FetchRequest::Css {
        link_serial,
        source_order,
        tab_index,
        href,
        url,
        generation,
    } = req else { return };
    let Ticket { request_id, submitted_ms, dequeued_ms } = ticket;
    if !PAGES.is_valid(generation) {
        return;
    }

    let key = cache_key(&url);

    // Check sub-resource cache first.
    if let Some((body_vec, headers_string)) = cache_get(&key) {
        surf_net_log!("CSS cache hit: {}", href);
        let css_text = crate::resources::decode_http_body(&body_vec, &headers_string);
        let css_text = crate::resources::resolve_css_resource_urls(&css_text, &url);
        let parsed = Some(DecodedCss {
            sheet: libwebview::css::parse_stylesheet(&css_text),
    text: css_text,
        });
        enqueue_result(FetchResult::CssDone {
            link_serial,
            source_order,
            tab_index,
            href,
            url,
            body: body_vec,
            headers: headers_string,
            parsed,
            timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
            from_cache: true,
            generation,
        });
        return;
    }

    surf_net_log!("fetching CSS: {}", href);
    let mut css_cookies = CookieJar::new();
    match http::fetch_with_destination(
        &url,
        &mut css_cookies,
        pool,
        http::FetchDestination::Style,
    ) {
        Ok(mut resp) if resp.status >= 200 && resp.status < 400 => {
            stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
            if !resp.final_url.as_ref().is_some_and(|last| http::same_origin(last, &url)) {
                resp.headers.push_str(&alloc::format!("\r\n{LEFT_ORIGIN}: 1\r\n"));
            }
            // Cache the response for future requests.
            cache_put(key, resp.body.clone(), resp.headers.clone());
            let css_text = crate::resources::decode_http_body(&resp.body, &resp.headers);
            let css_text = crate::resources::resolve_css_resource_urls(&css_text, &url);
            let parsed = Some(DecodedCss {
                sheet: libwebview::css::parse_stylesheet(&css_text),
    text: css_text,
            });
            enqueue_result(FetchResult::CssDone {
                link_serial,
                source_order,
                tab_index,
                href,
                url,
                body: resp.body,
                headers: resp.headers,
                parsed,
                timing: Some(resp.timing),
                from_cache: false,
                generation,
            });
        }
        Ok(mut resp) => {
            stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
            surf_net_log!("CSS fetch failed: {} ({})", href, key);
            // Do not leave the page stuck waiting forever on a failed
            // stylesheet; the UI thread still needs a completion signal
            // so it can decrement `pending_stylesheet_count`.
            enqueue_result(FetchResult::CssDone {
                link_serial,
                source_order,
                tab_index,
                href,
                url,
                body: Vec::new(),
                headers: resp.headers,
                parsed: None,
                timing: Some(resp.timing),
                from_cache: false,
                generation,
            });
        }
        Err(_) => {
            surf_net_log!("CSS fetch failed: {} ({})", href, key);
            enqueue_result(FetchResult::CssDone {
                link_serial,
                source_order,
                tab_index,
                href,
                url,
                body: Vec::new(),
                headers: String::new(),
                parsed: None,
                timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                from_cache: false,
                generation,
            });
        }
    }
}

/// A picture, decoded.
pub(super) fn image(req: FetchRequest, ticket: Ticket, pool: &mut ConnPool) {
    let FetchRequest::Image {
        tab_index,
        src,
        url,
        target_width,
        target_height,
        priority,
        from_deferred,
        generation,
    } = req else { return };
    let Ticket { request_id, submitted_ms, dequeued_ms } = ticket;
    if !PAGES.is_valid(generation) {
        return;
    }

    let key = cache_key(&url);

    // A sprite is a document of symbol definitions. Decoding the
    // entire file into one bitmap loses the individual <use> targets.
    let decode = |body: Vec<u8>, headers: &str| {
        if src.starts_with(crate::svg_sprites::PREFIX) {
            if body.len() <= crate::svg_sprites::MAX_BYTES
                && crate::resources::is_svg(&src, headers)
            {
                return (None, body);
            }
            return (None, Vec::new());
        }
        let raster = decode_image_in_worker(
            &src, &body, headers, target_width, target_height,
        );
        (raster, Vec::new())
    };
    // Check sub-resource cache first.
    if let Some((body_vec, headers_string)) = cache_get(&key) {
        surf_net_log!("image cache hit: {}", src);
        let encoded_len = body_vec.len();
        let (decoded_raster, body) = decode(body_vec, &headers_string);
        enqueue_result(FetchResult::ImageDone {
            tab_index,
            src,
            url,
            encoded_len,
            body,
            headers: headers_string,
            decoded_raster,
            priority,
            from_deferred,
            timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
            from_cache: true,
            generation,
        });
        return;
    }

    match http::fetch_with_destination(
        &url,
        &mut CookieJar::new(),
        pool,
        http::FetchDestination::Image,
    ) {
        Ok(mut resp) if resp.status >= 200 && resp.status < 400 => {
            stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
            let is_svg = crate::resources::is_svg(&src, &resp.headers);
            let encoded_len = resp.body.len();
            if !resp.final_url.as_ref().is_some_and(|last| http::same_origin(last, &url)) {
                // Kept with the picture in the cache. Scripts may not read it.
                resp.headers.push_str(OTHER_ORIGIN);
            }
            if is_svg || encoded_len <= MAX_CACHEABLE_IMAGE_BODY_BYTES {
                cache_put(key, resp.body.clone(), resp.headers.clone());
            }
            let (decoded_raster, body) = decode(resp.body, &resp.headers);
            enqueue_result(FetchResult::ImageDone {
                tab_index,
                src,
                url,
                encoded_len,
                body,
                headers: resp.headers,
                decoded_raster,
                priority,
                from_deferred,
                timing: Some(resp.timing),
                from_cache: false,
                generation,
            });
        }
        Ok(mut resp) => {
            stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
            // The record with the address may be left out of the log.
            surf_net_log!("image fetch HTTP failure: status={} bytes={}", resp.status, resp.body.len());
            surf_net_log!("image without picture: {}", src);
            enqueue_result(FetchResult::ImageDone {
                tab_index,
                src,
                url,
                body: Vec::new(),
                encoded_len: resp.body.len(),
                headers: resp.headers,
                decoded_raster: None,
                priority,
                from_deferred,
                timing: Some(resp.timing),
                from_cache: false,
                generation,
            });
        }
        Err(e) => {
            surf_net_log!("image fetch failed: {}", fetch_error_msg(e));
            surf_net_log!("image without picture: {}", src);
            enqueue_result(FetchResult::ImageDone {
                tab_index,
                src,
                url,
                body: Vec::new(),
                encoded_len: 0,
                headers: String::new(),
                decoded_raster: None,
                priority,
                from_deferred,
                timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                from_cache: false,
                generation,
            });
        }
    }
}

/// A video of the page.
pub(super) fn video(req: FetchRequest, _ticket: Ticket, pool: &mut ConnPool) {
    let FetchRequest::Video { tab_index, node_id, src, url, generation } = req else { return };
    let response = http::fetch_with_destination(
        &url, &mut CookieJar::new(), pool, http::FetchDestination::Video,
    ).ok();
    enqueue_result(FetchResult::VideoDone { tab_index, node_id, src, url, response, generation });
}

/// A font of the page.
pub(super) fn font(req: FetchRequest, ticket: Ticket, pool: &mut ConnPool) {
    let FetchRequest::Font {
        tab_index,
        family,
        weight,
        italic,
        url,
        display,
        generation,
    } = req else { return };
    let Ticket { request_id, submitted_ms, dequeued_ms } = ticket;
    if !PAGES.is_valid(generation) {
        return;
    }

    let key = cache_key(&url);

    if let Some((body, _headers)) = cache_get(&key) {
        surf_net_log!("font cache hit: {}", family);
        enqueue_result(FetchResult::FontDone {
            tab_index,
            family,
            weight,
            italic,
            url,
            body,
            display,
            timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
            from_cache: true,
            generation,
        });
        return;
    }

    match http::fetch_with_destination(
        &url,
        &mut CookieJar::new(),
        pool,
        http::FetchDestination::Font,
    ) {
        Ok(mut resp) if resp.status >= 200 && resp.status < 400 => {
            stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
            cache_put(key, resp.body.clone(), resp.headers.clone());
            enqueue_result(FetchResult::FontDone {
                tab_index,
                family,
                weight,
                italic,
                url,
                body: resp.body,
                display,
                timing: Some(resp.timing),
                from_cache: false,
                generation,
            });
        }
        Ok(mut resp) => {
            stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
            surf_net_log!(
                "font fetch HTTP failure: status={} bytes={} family={}",
                resp.status,
                resp.body.len(),
                family
            );
            enqueue_result(FetchResult::FontDone {
                tab_index,
                family,
                weight,
                italic,
                url,
                body: Vec::new(),
                display,
                timing: Some(resp.timing),
                from_cache: false,
                generation,
            });
        }
        Err(e) => {
            surf_net_log!("font fetch failed: {} ({})", family, fetch_error_msg(e));
            enqueue_result(FetchResult::FontDone {
                tab_index,
                family,
                weight,
                italic,
                url,
                body: Vec::new(),
                display,
                timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                from_cache: false,
                generation,
            });
        }
    }
}

/// A classic script.
pub(super) fn script(req: FetchRequest, ticket: Ticket, pool: &mut ConnPool) {
    let FetchRequest::Script {
        tab_index,
        slot,
        src,
        url,
        generation,
    } = req else { return };
    let Ticket { request_id, submitted_ms, dequeued_ms } = ticket;
    if !PAGES.is_valid(generation) {
        return;
    }

    let key = cache_key(&url);

    if let Some((body, headers)) = cache_get(&key) {
        surf_net_log!("script cache hit: {}", src);
        enqueue_result(FetchResult::ScriptDone {
            tab_index,
            slot,
            url,
            body: body.to_vec(),
            headers: String::from(headers),
            timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
            from_cache: true,
            generation,
        });
        return;
    }

    surf_net_log!("fetching script: {}", src);
    match http::fetch_with_destination(
        &url,
        &mut CookieJar::new(),
        pool,
        http::FetchDestination::Script,
    ) {
        Ok(mut resp) if resp.status >= 200 && resp.status < 400 => {
            stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
            surf_net_log!(
                "script fetch OK: slot={} status={} bytes={} src={}",
                slot,
                resp.status,
                resp.body.len(),
                src
            );
            cache_put(key, resp.body.clone(), resp.headers.clone());
            enqueue_result(FetchResult::ScriptDone {
                tab_index,
                slot,
                url,
                body: resp.body,
                headers: resp.headers,
                timing: Some(resp.timing),
                from_cache: false,
                generation,
            });
        }
        Ok(mut resp) => {
            stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
            surf_net_log!(
                "script fetch HTTP failure: slot={} status={} bytes={} src={}",
                slot,
                resp.status,
                resp.body.len(),
                src
            );
            enqueue_result(FetchResult::ScriptDone {
                tab_index,
                slot,
                url,
                body: libwebview::js::FAILED_SCRIPT.into(),
                headers: resp.headers,
                timing: Some(resp.timing),
                from_cache: false,
                generation,
            });
        }
        _ => {
            surf_net_log!("script fetch failed: {} ({})", src, key);
            // Fill the slot, or the scripts after it wait forever.
            enqueue_result(FetchResult::ScriptDone {
                tab_index,
                slot,
                url,
                body: libwebview::js::FAILED_SCRIPT.into(),
                headers: String::new(),
                timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                from_cache: false,
                generation,
            });
        }
    }
}

/// A module script.
pub(super) fn module(req: FetchRequest, ticket: Ticket, pool: &mut ConnPool) {
    let FetchRequest::ModuleScript {
        tab_index,
        specifier,
        url,
        generation,
    } = req else { return };
    let Ticket { request_id, submitted_ms, dequeued_ms } = ticket;
    if !PAGES.is_valid(generation) {
        return;
    }

    let key = cache_key(&url);

    if let Some((body, headers)) = cache_get(&key) {
        surf_net_log!("module script cache hit: {}", specifier);
        enqueue_result(FetchResult::ModuleScriptDone {
            tab_index,
            specifier,
            url,
            body: body.to_vec(),
            headers: String::from(headers),
            timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
            from_cache: true,
            generation,
        });
        return;
    }

    surf_net_log!("fetching module script: {}", specifier);
    match http::fetch_with_destination(
        &url,
        &mut CookieJar::new(),
        pool,
        http::FetchDestination::Script,
    ) {
        Ok(mut resp) if resp.status >= 200 && resp.status < 400 => {
            stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
            cache_put(key, resp.body.clone(), resp.headers.clone());
            enqueue_result(FetchResult::ModuleScriptDone {
                tab_index,
                specifier,
                url,
                body: resp.body,
                headers: resp.headers,
                timing: Some(resp.timing),
                from_cache: false,
                generation,
            });
        }
        Ok(mut resp) => {
            stamp_worker_timing(&mut resp.timing, request_id, submitted_ms, dequeued_ms);
            surf_net_log!(
                "module script HTTP failure: status={} bytes={} specifier={}",
                resp.status,
                resp.body.len(),
                specifier
            );
            enqueue_result(FetchResult::ModuleScriptDone {
                tab_index,
                specifier,
                url,
                body: Vec::new(),
                headers: resp.headers,
                timing: Some(resp.timing),
                from_cache: false,
                generation,
            });
        }
        Err(e) => {
            surf_net_log!(
                "module script fetch failed: {} ({})",
                specifier,
                fetch_error_msg(e)
            );
            enqueue_result(FetchResult::ModuleScriptDone {
                tab_index,
                specifier,
                url,
                body: Vec::new(),
                headers: String::new(),
                timing: Some(instant_timing(request_id, submitted_ms, dequeued_ms)),
                from_cache: false,
                generation,
            });
        }
    }
}

pub(super) fn decode_image_in_worker(
    src: &str,
    body: &[u8],
    headers: &str,
    target_width: Option<u32>,
    target_height: Option<u32>,
) -> Option<DecodedRaster> {
    let is_svg = crate::resources::is_svg(src, headers);
    let decoded = if is_svg {
        crate::resources::decode_svg_to_image(body).map_err(|_| {
            surf_net_log!("worker svg decode failed: src={} bytes={}", src, body.len());
            libimage_client::ImageError::InvalidData
        })
    } else {
        crate::resources::decode_raster_to_image(body, target_width, target_height).map_err(|err| {
            surf_net_log!(
                "worker image decode failed: src={} bytes={} err={:?}",
                src,
                body.len(),
                err
            );
            err
        })
    };

    match decoded {
        Ok(image) => Some(DecodedRaster {
            pixels: image.pixels,
            width: image.width,
            height: image.height,
            format: image.format,
            suspicious_black_ppm: image.suspicious_black_ppm,
            ratio_only: image.ratio_only,
            drawing: image.drawing,
        }),
        Err(_) => None,
    }
}
