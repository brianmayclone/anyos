//! Answers: files, redirects and errors.
use anyos_std::{format, fs, net, vec};

use crate::request::{apply_rewrites, is_safe_path, parse_request};
use crate::sites::SiteConfig;
use crate::{FILE_READ_BUF, MAX_REQUEST_SIZE, REQUEST_MS, SERVER_NAME};

fn mime_type_for(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("");
    match ext {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "xml" => "application/xml; charset=utf-8",
        "txt" | "log" => "text/plain; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "gz" | "gzip" => "application/gzip",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn send_error(sock: u32, code: u16, reason: &str) {
    let body = format!(
        "<!DOCTYPE html><html><head><title>{} {}</title></head>\
         <body><h1>{} {}</h1><hr><p>{}</p></body></html>",
        code, reason, code, reason, SERVER_NAME
    );
    let header = format!(
        "HTTP/1.1 {} {}\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Server: {}\r\n\
         Connection: close\r\n\r\n",
        code,
        reason,
        body.len(),
        SERVER_NAME
    );
    if net::tcp_send_all(sock, header.as_bytes()) {
        net::tcp_send_all(sock, body.as_bytes());
    }
}

fn send_redirect(sock: u32, location: &str) {
    let body = format!(
        "<!DOCTYPE html><html><head><title>301 Moved</title></head>\
         <body><h1>301 Moved Permanently</h1><p><a href=\"{}\">{}</a></p></body></html>",
        location, location
    );
    let header = format!(
        "HTTP/1.1 301 Moved Permanently\r\n\
         Location: {}\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Server: {}\r\n\
         Connection: close\r\n\r\n",
        location,
        body.len(),
        SERVER_NAME
    );
    if net::tcp_send_all(sock, header.as_bytes()) {
        net::tcp_send_all(sock, body.as_bytes());
    }
}

fn serve_file(sock: u32, file_path: &str, file_size: u64) {
    let content_type = mime_type_for(file_path);
    let header = format!(
        "HTTP/1.1 200 OK\r\n\
         Content-Type: {}\r\n\
         Content-Length: {}\r\n\
         Server: {}\r\n\
         Connection: close\r\n\r\n",
        content_type, file_size, SERVER_NAME
    );
    if !net::tcp_send_all(sock, header.as_bytes()) {
        return;
    }

    // Stream file content in chunks
    let fd = fs::open(file_path, 0);
    if fd == u32::MAX {
        return;
    }
    let mut buf = vec![0u8; FILE_READ_BUF];
    loop {
        let n = fs::read(fd, &mut buf);
        if n == 0 || n == u32::MAX {
            break;
        }
        if !net::tcp_send_all(sock, &buf[..n as usize]) {
            break;
        }
    }
    fs::close(fd);
}

pub fn handle_request(sock: u32, sites: &[SiteConfig], port: u16) {
    let mut buf = [0u8; MAX_REQUEST_SIZE];
    let mut total = 0usize;

    // Read request (may arrive in multiple tcp_recv calls)
    let begun = anyos_std::sys::uptime_ms();
    loop {
        if total >= MAX_REQUEST_SIZE {
            break;
        }
        // A client that never finishes must not keep its place.
        if anyos_std::sys::uptime_ms().wrapping_sub(begun) >= REQUEST_MS {
            send_error(sock, 408, "Request Timeout");
            return;
        }
        let n = net::tcp_recv(sock, &mut buf[total..]);
        if n == 0 || n == u32::MAX {
            if total == 0 {
                return; // No data at all
            }
            break;
        }
        total += n as usize;

        // Check if we have the full headers (ends with \r\n\r\n)
        if total >= 4 {
            let tail = &buf[..total];
            if tail.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
    }

    if total == 0 {
        return;
    }

    let request = match parse_request(&buf, total) {
        Some(r) => r,
        None => {
            send_error(sock, 400, "Bad Request");
            return;
        }
    };

    // Only support GET and HEAD
    if request.method != "GET" && request.method != "HEAD" {
        send_error(sock, 405, "Method Not Allowed");
        return;
    }

    // Find matching site for this port (first match wins; if multiple sites
    // share a port, match by Host header)
    let site = sites.iter().find(|s| {
        if s.port != port {
            return false;
        }
        // If there's only one site on this port, always match
        // Otherwise match by host header
        request.host.is_empty()
            || sites.iter().filter(|x| x.port == port).count() == 1
            || request.host.eq_ignore_ascii_case(&s.name)
    });

    let site = match site {
        Some(s) => s,
        None => {
            // Fallback: first site on this port
            match sites.iter().find(|s| s.port == port) {
                Some(s) => s,
                None => {
                    send_error(sock, 404, "Not Found");
                    return;
                }
            }
        }
    };

    // Apply rewrite rules
    let path = apply_rewrites(&request.path, &site.rewrites);

    // Security check
    if !is_safe_path(&path) {
        send_error(sock, 403, "Forbidden");
        return;
    }

    // Build filesystem path
    let mut fs_path = format!("{}{}", site.root, path);

    // Check if it's a directory
    let mut stat_buf = [0u32; 7];
    if fs::stat(&fs_path, &mut stat_buf) == 0 {
        if stat_buf[0] == 1 {
            // Directory — redirect if no trailing slash
            if !path.ends_with('/') {
                send_redirect(sock, &format!("{}/", path));
                return;
            }
            // Try index files
            let mut found = false;
            for idx in &site.index_files {
                let idx_path = format!("{}{}", fs_path, idx);
                if fs::stat(&idx_path, &mut stat_buf) == 0 && stat_buf[0] == 0 {
                    fs_path = idx_path;
                    found = true;
                    break;
                }
            }
            if !found {
                send_error(sock, 403, "Forbidden");
                return;
            }
        }
    } else {
        send_error(sock, 404, "Not Found");
        return;
    }

    // Verify it's a regular file and get size
    if fs::stat(&fs_path, &mut stat_buf) != 0 || stat_buf[0] != 0 {
        send_error(sock, 404, "Not Found");
        return;
    }

    let file_size = fs::full_size(&fs_path, stat_buf[1]);

    if request.method == "HEAD" {
        let content_type = mime_type_for(&fs_path);
        let header = format!(
            "HTTP/1.1 200 OK\r\n\
             Content-Type: {}\r\n\
             Content-Length: {}\r\n\
             Server: {}\r\n\
             Connection: close\r\n\r\n",
            content_type, file_size, SERVER_NAME
        );
        net::tcp_send_all(sock, header.as_bytes());
    } else {
        serve_file(sock, &fs_path, file_size);
    }
}
