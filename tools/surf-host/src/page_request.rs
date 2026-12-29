//! Requests for documents. Redirects are followed one by one, so that each step
//! can set cookies, as sign-ins do.

use super::{parse_host_url, resolve_url, HostCookieJar, SURF_HOST_USER_AGENT};

/// `embedding` is the address that a frame tells about the page around it.
/// Follow redirects one by one: each answer may set cookies for the next step.
pub(crate) fn load(
    url: &str,
    cookies: &mut HostCookieJar,
    embedding: Option<&str>,
) -> Result<ureq::Response, Box<ureq::Error>> {
    const MAX_REDIRECTS: usize = 20;
    let agent = ureq::AgentBuilder::new().redirects(0).build();
    let mut url = url.to_string();
    let mut step = 0;
    loop {
        let mut request = agent.get(&url)
            .set("User-Agent", SURF_HOST_USER_AGENT)
            .set(
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,image/png,image/webp,image/jpeg,image/gif,image/svg+xml,*/*;q=0.8",
            )
            .set("Accept-Language", "de-DE,de;q=0.9,en-US;q=0.8,en;q=0.7")
            .set("Upgrade-Insecure-Requests", "1")
            .set("Sec-Fetch-Dest", if embedding.is_some() { "iframe" } else { "document" })
            .set("Sec-Fetch-Mode", "navigate");
        request = match embedding {
            None => request.set("Sec-Fetch-Site", "none").set("Sec-Fetch-User", "?1"),
            Some("") => request,
            Some(page) => request.set("Referer", page),
        };
        if let Some(cookie_hdr) = cookies.cookie_header_for_url(&url) {
            eprintln!("[surf-host] sending cookies: {} bytes", cookie_hdr.len());
            request = request.set("Cookie", &cookie_hdr);
        }
        let response = request.call().map_err(Box::new)?;
        if let Some(parts) = parse_host_url(&url) {
            for set_cookie in response.all("set-cookie") {
                cookies.store(set_cookie, &parts.host, &parts.path);
            }
        }
        let next = response.header("location").map(|to| resolve_url(&url, to));
        match next {
            Some(next) if (300..400).contains(&response.status()) && step < MAX_REDIRECTS => {
                url = next;
                step += 1;
            }
            _ => return Ok(response),
        }
    }
}
