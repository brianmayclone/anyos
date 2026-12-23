//! Data exchanged with the embedding HTTP client. This file is also
//! compiled by Surf's standalone loopback test without the JS engine.
use alloc::{string::String, vec::Vec};

/// Host-owned session, bound to one document origin. Never expose the
/// network view to JS; only document() may return script-readable values.
pub trait FirstPartyCookies: Send + Sync {
    fn document(&self, set: Option<&str>) -> String;
    fn request(&self, address: &str) -> Option<String>;
    fn response(&self, address: &str, headers: &str);
}

/// Validated request. Transports must not follow redirects.
pub struct ScriptRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub origin: Option<String>,
    /// Where the request comes from, see [`Referrer::header`].
    pub referrer: Referrer,
    /// Absent for cross-origin, credential-omitting or untrusted requests.
    pub first_party: Option<alloc::sync::Arc<dyn FirstPartyCookies>>,
    pub cross_origin: bool,
    pub no_cors: bool,
    /// The page asked for nothing special, so a fresh copy will do.
    pub allow_cache: bool,
    /// Set by the engine only, never by author-supplied request headers.
    pub destination: Destination,
}

/// https://fetch.spec.whatwg.org/#concept-request-destination
///
/// The engine consumes everything but [`Destination::Page`] itself. Such a response
/// keeps its body without a CORS permission, and pages never get to read it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Destination {
    /// `fetch()` and XMLHttpRequest.
    #[default]
    Page,
    /// Classic scripts, which use the executable resource cache.
    Script,
    Style,
    Image,
    Font,
}

impl Destination {
    /// The value of the `Sec-Fetch-Dest` header.
    pub fn header(self) -> &'static str {
        match self {
            Self::Page => "empty",
            Self::Script => "script",
            Self::Style => "style",
            Self::Image => "image",
            Self::Font => "font",
        }
    }
}

#[derive(Default)]
pub struct ScriptResponse {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// https://www.w3.org/TR/referrer-policy/#referrer-policies
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReferrerPolicy {
    NoReferrer,
    NoReferrerWhenDowngrade,
    SameOrigin,
    Origin,
    StrictOrigin,
    OriginWhenCrossOrigin,
    #[default]
    StrictOriginWhenCrossOrigin,
    UnsafeUrl,
}

impl ReferrerPolicy {
    /// One policy token. Unknown tokens leave the earlier policy in force.
    pub fn parse(token: &str) -> Option<Self> {
        Some(match token.trim().to_ascii_lowercase().as_str() {
            "no-referrer" => Self::NoReferrer,
            "no-referrer-when-downgrade" => Self::NoReferrerWhenDowngrade,
            "same-origin" => Self::SameOrigin,
            "origin" => Self::Origin,
            "strict-origin" => Self::StrictOrigin,
            "origin-when-cross-origin" => Self::OriginWhenCrossOrigin,
            "strict-origin-when-cross-origin" => Self::StrictOriginWhenCrossOrigin,
            "unsafe-url" => Self::UnsafeUrl,
            _ => return None,
        })
    }

    /// The last known token of all Referrer-Policy fields of a response.
    pub fn of_response(headers: &str) -> Option<Self> {
        headers.lines()
            .filter_map(|line| line.split_once(':'))
            .filter(|(name, _)| name.trim().eq_ignore_ascii_case("referrer-policy"))
            .flat_map(|(_, list)| list.split(','))
            .filter_map(Self::parse)
            .last()
    }
}

/// The document a request comes from and what may be told about it.
/// Without a document nothing is told.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Referrer {
    pub policy: ReferrerPolicy,
    pub document: String,
}

/// Scheme and authority without user information, as written.
fn site(url: &str) -> Option<(&str, &str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    let host = authority.rsplit('@').next()?;
    let default = if scheme.eq_ignore_ascii_case("https") { ":443" } else { ":80" };
    let host = host.strip_suffix(default).unwrap_or(host);
    (!host.is_empty()).then(|| (scheme, host, path.split('#').next().unwrap_or("")))
}

impl Referrer {
    /// Value of the Referer field for a request to `target`,
    /// https://www.w3.org/TR/referrer-policy/#determine-requests-referrer
    pub fn header(&self, target: &str) -> Option<String> {
        use ReferrerPolicy::*;
        let (scheme, host, path) = site(&self.document)?;
        let (to_scheme, to_host, _) = site(target)?;
        let same = scheme.eq_ignore_ascii_case(to_scheme) && host.eq_ignore_ascii_case(to_host);
        let downgrade = scheme.eq_ignore_ascii_case("https") && !to_scheme.eq_ignore_ascii_case("https");
        let full = match self.policy {
            NoReferrer => return None,
            SameOrigin if !same => return None,
            StrictOrigin | StrictOriginWhenCrossOrigin | NoReferrerWhenDowngrade if downgrade => return None,
            Origin | StrictOrigin => false,
            OriginWhenCrossOrigin | StrictOriginWhenCrossOrigin => same,
            SameOrigin | NoReferrerWhenDowngrade | UnsafeUrl => true,
        };
        let mut value = String::from(scheme);
        value.push_str("://");
        value.push_str(host);
        let fits = value.len() + path.len() <= 4096
            && path.bytes().all(|b| b.is_ascii_graphic());
        if full && fits && !path.is_empty() {
            if !path.starts_with('/') {
                value.push('/');
            }
            value.push_str(path);
        } else {
            value.push('/');
        }
        Some(value)
    }

    /// Value of the Sec-Fetch-Site field. Hosts count as one site only if
    /// one contains the other, as there is no list of public suffixes.
    pub fn relation(&self, target: &str) -> &'static str {
        let (Some((scheme, host, _)), Some((to_scheme, to_host, _))) = (site(&self.document), site(target)) else {
            return "none";
        };
        let name = |host: &str| host.split(':').next().unwrap_or("").to_ascii_lowercase();
        let (from, to) = (name(host), name(to_host));
        let below = |inner: &str, outer: &str| inner.strip_suffix(outer).is_some_and(|rest| rest.ends_with('.'));
        if !scheme.eq_ignore_ascii_case(to_scheme) {
            "cross-site"
        } else if host.eq_ignore_ascii_case(to_host) {
            "same-origin"
        } else if from == to || below(&from, &to) || below(&to, &from) {
            "same-site"
        } else {
            "cross-site"
        }
    }
}
