//! Data exchanged with the embedding HTTP client. This file is also
//! compiled by Surf's standalone loopback test without the JS engine.
use alloc::{string::String, vec::Vec};

/// One validated, credential-free request. Transports must not follow redirects.
pub struct ScriptRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub origin: Option<String>,
    /// If true the embedder may repeat the already transmitted Origin
    /// with a trailing slash as Referer. Never accept a URL from script.
    pub origin_referrer: bool,
    pub cross_origin: bool,
    pub no_cors: bool,
    /// Only external classic scripts use the executable resource cache.
    /// This flag cannot be set by author-supplied request headers.
    pub classic_script: bool,
}

#[derive(Default)]
pub struct ScriptResponse {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}
