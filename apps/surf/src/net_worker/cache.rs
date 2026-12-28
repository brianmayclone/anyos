// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Answers that are kept in memory and on disk.

use super::*;

/// Maximum number of cached sub-resource responses.
pub(super) const MAX_CACHE_ENTRIES: usize = 1024;
pub(super) const MAX_CACHE_BYTES: usize = 512 * 1024 * 1024;
pub(super) const MAX_CACHEABLE_BODY_BYTES: usize = 32 * 1024 * 1024;
pub(super) const MAX_CACHEABLE_IMAGE_BODY_BYTES: usize = 16 * 1024 * 1024;
pub(super) const MAX_DISK_CACHEABLE_BODY_BYTES: usize = 32 * 1024 * 1024;
pub(super) const DISK_CACHE_MIN_FREE_BYTES: u64 = 512 * 1024 * 1024;
pub(super) const DISK_CACHE_DEFAULT_MAX_AGE_SECS: u32 = 60 * 60;
pub(super) const MAX_IFRAME_STYLESHEETS: usize = 24;
pub(super) const MAX_IFRAME_SCRIPTS: usize = 96;
/// A cached HTTP response for a sub-resource.
pub(super) struct CacheEntry {
    /// Cache key: fully-qualified URL string.
    url_key: String,
    /// Raw response body.
    body: Vec<u8>,
    /// Response headers.
    headers: String,
    /// Unix timestamp when the response entered the cache.
    stored_secs: u32,
}

/// Shared sub-resource cache for CSS, scripts, images, and fonts.
pub(super) struct SubResourceCache {
    entries: Vec<CacheEntry>,
    total_bytes: usize,
}

impl SubResourceCache {
    pub(super) fn new() -> Self {
        SubResourceCache {
            entries: Vec::new(),
            total_bytes: 0,
        }
    }

    pub(super) fn get(&self, url_key: &str) -> Option<(Vec<u8>, String)> {
        self.entries
            .iter()
            .find(|e| {
                e.url_key == url_key && cache_stored_response_is_fresh(e.stored_secs, &e.headers)
            })
            .map(|e| (e.body.clone(), e.headers.clone()))
    }

    pub(super) fn put(&mut self, url_key: String, body: Vec<u8>, headers: String) {
        if body.len() > MAX_CACHEABLE_BODY_BYTES {
            return;
        }
        if let Some(pos) = self.entries.iter().position(|e| e.url_key == url_key) {
            let old = self.entries.remove(pos);
            self.total_bytes = self.total_bytes.saturating_sub(old.body.len());
        }
        while self.entries.len() >= MAX_CACHE_ENTRIES
            || self.total_bytes.saturating_add(body.len()) > MAX_CACHE_BYTES
        {
            if self.entries.is_empty() {
                break;
            }
            let old = self.entries.remove(0);
            self.total_bytes = self.total_bytes.saturating_sub(old.body.len());
        }
        self.total_bytes = self.total_bytes.saturating_add(body.len());
        self.entries.push(CacheEntry {
            url_key,
            body,
            headers,
            stored_secs: current_unix_secs(),
        });
    }
}

pub(super) fn cache_get(url_key: &str) -> Option<(Vec<u8>, String)> {
    if libwebview::url_privacy::sign_in(url_key) { return None; }
    acquire(&CACHE_LOCK);
    let hit = unsafe {
        SUBRESOURCE_CACHE
            .as_ref()
            .and_then(|cache| cache.get(url_key))
    };
    release(&CACHE_LOCK);
    if hit.is_some() {
        return hit;
    }
    disk_cache_get(url_key).map(|(body, headers)| {
        cache_put_memory_only(String::from(url_key), body.clone(), headers.clone());
        (body, headers)
    })
}

pub(super) fn cache_put(url_key: String, body: Vec<u8>, headers: String) {
    if libwebview::url_privacy::sign_in(&url_key) { return; }
    if body.is_empty() || !headers_cacheable(&headers) {
        return;
    }
    if body.len() <= MAX_DISK_CACHEABLE_BODY_BYTES {
        crate::disk_writer::put(&url_key, &body, &headers);
    }
    cache_put_memory_only(url_key, body, headers);
}

pub(super) fn cache_put_memory_only(url_key: String, body: Vec<u8>, headers: String) {
    acquire(&CACHE_LOCK);
    unsafe {
        if let Some(cache) = SUBRESOURCE_CACHE.as_mut() {
            cache.put(url_key, body, headers);
        }
    }
    release(&CACHE_LOCK);
}

pub(super) fn disk_cache_get(url_key: &str) -> Option<(Vec<u8>, String)> {
    let (body_path, headers_path) = disk_cache_paths(url_key);
    let headers = anyos_std::fs::read_to_string(&headers_path).ok()?;
    if !disk_cache_is_fresh(&body_path, &headers) {
        let _ = anyos_std::fs::unlink(&body_path);
        let _ = anyos_std::fs::unlink(&headers_path);
        return None;
    }
    let body = anyos_std::fs::read_to_vec(&body_path).ok()?;
    surf_net_log!("disk cache hit: {} ({} bytes)", url_key, body.len());
    Some((body, headers))
}

pub(crate) fn disk_cache_put(url_key: &str, body: &[u8], headers: &str) {
    if body.is_empty() || body.len() > MAX_DISK_CACHEABLE_BODY_BYTES || !headers_cacheable(headers)
    {
        return;
    }
    if !disk_cache_has_space_for(body.len()) {
        return;
    }

    let (body_path, headers_path) = disk_cache_paths(url_key);
    if !ensure_disk_cache_dir(url_key) {
        return;
    }
    if anyos_std::fs::write_bytes(&body_path, body).is_err() {
        return;
    }
    let _ = anyos_std::fs::write_bytes(&headers_path, headers.as_bytes());
}

pub(super) fn ensure_disk_cache_dir(url_key: &str) -> bool {
    let root = disk_cache_root();
    if !ensure_dir_recursive(&root) {
        return false;
    }
    let mut dir = root;
    dir.push('/');
    append_hex64(&mut dir, hash_str64(url_key));
    ensure_dir_recursive(&dir)
}

pub(super) fn disk_cache_paths(url_key: &str) -> (String, String) {
    let mut dir = disk_cache_root();
    dir.push('/');
    append_hex64(&mut dir, hash_str64(url_key));
    dir.push('/');
    let mut name = cache_file_name(url_key);
    if name.is_empty() {
        name.push_str("asset.bin");
    }
    if name.len() > 72 {
        name.truncate(72);
    }
    let mut body = dir;
    body.push_str(&name);
    let mut headers = body.clone();
    headers.push_str(".headers");
    (body, headers)
}

pub(super) fn disk_cache_root() -> String {
    let mut home_buf = [0u8; 256];
    let home_len = anyos_std::env::get("HOME", &mut home_buf);
    let home = if home_len != u32::MAX && home_len > 0 {
        String::from(core::str::from_utf8(&home_buf[..home_len as usize]).unwrap_or("/Users/root"))
    } else {
        let uid = anyos_std::process::getuid();
        let mut name_buf = [0u8; 64];
        let name_len = anyos_std::process::getusername(uid, &mut name_buf);
        let username = if name_len != u32::MAX && name_len > 0 {
            core::str::from_utf8(&name_buf[..name_len as usize]).unwrap_or("root")
        } else {
            "root"
        };
        let mut fallback = String::from("/Users/");
        fallback.push_str(username);
        fallback
    };
    let mut root = String::from(home.trim_end_matches('/'));
    root.push_str("/.cache/surf/http");
    root
}

/// statfs result cache for the disk cache writer.
///
/// Asset bursts write dozens of cache files per page; issuing a statfs
/// syscall per file hammered the kernel VFS from every network worker at
/// once. The free-space estimate only needs to be approximately right (we
/// keep a 512 MB safety floor), so refresh it at most every few seconds and
/// decrement the estimate locally as bytes are written.
pub(super) const DISK_FREE_REFRESH_MS: u32 = 5_000;
pub(super) static DISK_FREE_ESTIMATE: AtomicU64 = AtomicU64::new(0);
pub(super) static DISK_FREE_CHECKED_AT_MS: AtomicU32 = AtomicU32::new(0);

pub(super) fn disk_cache_free_bytes_uncached() -> Option<u64> {
    let mut candidate = disk_cache_root();
    loop {
        if let Some(stats) = anyos_std::fs::statfs(&candidate) {
            return Some(stats.free_bytes);
        }
        if candidate == "/" {
            return None;
        }
        while candidate.len() > 1 && candidate.ends_with('/') {
            candidate.pop();
        }
        match candidate.rfind('/') {
            Some(0) | None => {
                candidate.truncate(1);
            }
            Some(idx) => candidate.truncate(idx),
        }
    }
}

pub(super) fn disk_cache_has_space_for(bytes: usize) -> bool {
    let needed = (bytes as u64).saturating_add(DISK_CACHE_MIN_FREE_BYTES);
    let now = anyos_std::sys::uptime_ms();
    let checked_at = DISK_FREE_CHECKED_AT_MS.load(Ordering::Relaxed);
    if checked_at != 0 && now.wrapping_sub(checked_at) < DISK_FREE_REFRESH_MS {
        let estimate = DISK_FREE_ESTIMATE.load(Ordering::Relaxed);
        if estimate >= needed {
            DISK_FREE_ESTIMATE.fetch_sub(bytes as u64, Ordering::Relaxed);
            return true;
        }
        // Estimate says we are short — fall through and confirm with a real
        // statfs before rejecting the write.
    }

    let Some(free) = disk_cache_free_bytes_uncached() else {
        // No statfs info for any ancestor (e.g. exotic mount): keep the old
        // permissive behaviour.
        return true;
    };
    DISK_FREE_ESTIMATE.store(free.saturating_sub(bytes as u64), Ordering::Relaxed);
    DISK_FREE_CHECKED_AT_MS.store(now.max(1), Ordering::Relaxed);
    free >= needed
}

pub(super) fn ensure_dir_recursive(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    let mut current = String::new();
    let mut saw_component = false;
    for part in path.split('/') {
        if part.is_empty() {
            if current.is_empty() {
                current.push('/');
            }
            continue;
        }
        if current.len() > 1 && !current.ends_with('/') {
            current.push('/');
        }
        current.push_str(part);
        saw_component = true;

        let mut stat = [0u32; 7];
        if anyos_std::fs::stat(&current, &mut stat) == 0 {
            if stat[0] != 1 {
                return false;
            }
            continue;
        }
        if anyos_std::fs::mkdir(&current) != 0 {
            let mut stat_after = [0u32; 7];
            if anyos_std::fs::stat(&current, &mut stat_after) != 0 || stat_after[0] != 1 {
                return false;
            }
        }
    }
    saw_component
}

pub(super) fn cache_file_name(url_key: &str) -> String {
    let path_part = url_key
        .split('?')
        .next()
        .unwrap_or(url_key)
        .rsplit('/')
        .next()
        .unwrap_or("asset.bin");
    let mut out = String::new();
    for ch in path_part.chars() {
        let keep = ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_');
        out.push(if keep { ch } else { '_' });
    }
    if out.is_empty() || out == "." || out == ".." {
        String::from("asset.bin")
    } else {
        out
    }
}

pub(super) fn disk_cache_is_fresh(body_path: &str, headers: &str) -> bool {
    let mut stat = [0u32; 7];
    if anyos_std::fs::stat(body_path, &mut stat) != 0 {
        return false;
    }
    cache_stored_response_is_fresh(stat[6], headers)
}

pub(super) fn cache_stored_response_is_fresh(stored_secs: u32, headers: &str) -> bool {
    let max_age = match cache_max_age_secs(headers) {
        Some(age) => age,
        None if headers_cacheable(headers) => DISK_CACHE_DEFAULT_MAX_AGE_SECS,
        None => return false,
    };
    let now = current_unix_secs();
    now == 0 || stored_secs == 0 || now <= stored_secs || now.saturating_sub(stored_secs) <= max_age
}

pub(super) fn headers_cacheable(headers: &str) -> bool {
    let cc = header_value(headers, "cache-control").unwrap_or_default();
    let lower = cc.to_ascii_lowercase();
    !lower.contains("no-store") && !lower.contains("no-cache") && !lower.contains("must-revalidate")
}

pub(super) fn cache_max_age_secs(headers: &str) -> Option<u32> {
    let value = header_value(headers, "cache-control")?;
    for part in value.split(',') {
        let part = part.trim();
        let lower = part.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("max-age=") {
            if let Ok(v) = rest.parse::<u32>() {
                return Some(v);
            }
        }
    }
    None
}

pub(super) fn header_value(headers: &str, name: &str) -> Option<String> {
    for line in headers.lines() {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case(name) {
                return Some(String::from(v.trim()));
            }
        }
    }
    None
}

pub(crate) fn current_unix_secs() -> u32 {
    let mut buf = [0u8; 8];
    if anyos_std::sys::time(&mut buf) == u32::MAX {
        return 0;
    }
    let year = u16::from_le_bytes([buf[0], buf[1]]) as i32;
    let month = buf[2] as i32;
    let day = buf[3] as i32;
    let hour = buf[4] as i32;
    let minute = buf[5] as i32;
    let second = buf[6] as i32;
    if year < 1970 || month < 1 || month > 12 || day < 1 || day > 31 {
        return 0;
    }
    let days = http::days_from_civil(year, month, day);
    let secs = days
        .saturating_mul(86_400)
        .saturating_add(hour.saturating_mul(3_600))
        .saturating_add(minute.saturating_mul(60))
        .saturating_add(second);
    if secs < 0 {
        0
    } else {
        secs as u32
    }
}

pub(super) fn hash_str64(s: &str) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &b in s.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub(super) fn append_hex64(out: &mut String, value: u64) {
    for shift in (0..64).step_by(4).rev() {
        let n = ((value >> shift) & 0xF) as u8;
        out.push(if n < 10 {
            (b'0' + n) as char
        } else {
            (b'a' + (n - 10)) as char
        });
    }
}
