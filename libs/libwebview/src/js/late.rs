//! The network side of [`crate::late`].

use alloc::{string::String, vec::Vec};

use libjs::JsValue;

use super::{http, xhr_async::Target, Destination, JsRuntime};
use crate::dom::Dom;

#[derive(Default)]
pub(super) struct Late {
    wanted: Vec<(u32, Destination, String)>,
    replies: Vec<(u32, Option<LateReply>)>,
}

impl Late {
    pub(super) fn pending(&self) -> bool {
        !self.wanted.is_empty() || !self.replies.is_empty()
    }

    pub(super) fn finish(&mut self, serial: u32, reply: Option<http::Reply>) {
        let reply = reply.filter(|reply| (200..300).contains(&reply.response.status)).map(|reply| LateReply {
            url: reply.url,
            headers: reply.response.headers,
            body: reply.response.body,
        });
        self.replies.push((serial, reply));
    }
}

pub(crate) struct LateReply {
    url: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl LateReply {
    /// A server that forbids guessing must name the type.
    pub fn is_style_sheet(&self) -> bool {
        let field = |name: &str| self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map_or("", |(_, value)| value.trim());
        !field("x-content-type-options").eq_ignore_ascii_case("nosniff")
            || field("content-type").split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("text/css")
    }

    /// An address inside this file. References to the page itself stay.
    pub fn resolve(&self, url: &str) -> String {
        let url = url.trim();
        if url.starts_with('#') {
            return String::from(url);
        }
        http::resolve_from_base(&self.url, url)
    }
}

impl JsRuntime {
    /// The request leaves with the next turn of the event loop.
    pub(crate) fn request_late(&mut self, serial: u32, kind: Destination, url: &str) {
        self.late.wanted.push((serial, kind, String::from(url)));
    }

    pub(crate) fn take_late_replies(&mut self) -> Vec<(u32, Option<LateReply>)> {
        core::mem::take(&mut self.late.replies)
    }

    pub(super) fn submit_late(&mut self, dom: &Dom) {
        for (serial, kind, url) in core::mem::take(&mut self.late.wanted) {
            let mut request = None;
            if self.http_get.as_ref().is_some_and(|handler| handler.request.is_some()) {
                self.run_with_dom(dom, |engine| {
                    let headers = JsValue::new_object();
                    let accept = match kind {
                        Destination::Style => "text/css,*/*;q=0.1",
                        Destination::Image => "image/png,image/jpeg,image/svg+xml,image/*;q=0.8,*/*;q=0.5",
                        _ => "*/*",
                    };
                    headers.set_property("Accept".into(), JsValue::String(accept.into()));
                    request = http::prepare_request(engine.vm(), http::RequestOptions {
                        needs_response_headers: true,
                        method: "GET".into(),
                        url,
                        headers: &headers,
                        body: Default::default(),
                        // Fonts always need a permission from other servers.
                        mode: if kind == Destination::Font { "cors" } else { "no-cors" },
                        include_credentials: false,
                        omit_credentials: true,
                        allow_cache: false,
                        redirect: http::Redirect::Follow,
                        destination: kind,
                    });
                    JsValue::Undefined
                });
            }
            match self.xhr_queue().cloned() {
                Some(queue) if queue.submit(Target::Late(serial), request.take()) => {}
                Some(_) => self.late.finish(serial, None),
                None => self.late.finish(serial, request.and_then(http::Prepared::run)),
            }
        }
    }
}
