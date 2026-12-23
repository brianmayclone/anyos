//! Which policy applies to a request, https://www.w3.org/TR/referrer-policy/
use super::{get_bridge, transport::{Referrer, ReferrerPolicy}, Dom, DomMutation, HttpTransport, Tag, Vm};
use alloc::string::String;

/// The last known policy of the meta elements,
/// https://html.spec.whatwg.org/#meta-referrer
fn meta_policy(dom: &Dom) -> Option<ReferrerPolicy> {
    (0..dom.nodes.len()).filter(|&id| dom.tag(id) == Some(Tag::Meta))
        .filter(|&id| dom.attr(id, "name").is_some_and(|name| name.trim().eq_ignore_ascii_case("referrer")))
        .filter_map(|id| {
            let content = dom.attr(id, "content")?.trim().to_ascii_lowercase();
            match content.as_str() {
                "never" => Some(ReferrerPolicy::NoReferrer),
                "default" => Some(ReferrerPolicy::default()),
                "always" => Some(ReferrerPolicy::UnsafeUrl),
                "origin-when-crossorigin" => Some(ReferrerPolicy::OriginWhenCrossOrigin),
                token => ReferrerPolicy::parse(token),
            }
        })
        .last()
}

impl crate::WebView {
    /// Remember the policy of the response the document came with.
    pub fn set_referrer_policy(&mut self, headers: &str) {
        let policy = ReferrerPolicy::of_response(headers).unwrap_or_default();
        self.referrer_policy = policy;
        if let Some(handler) = self.js_runtime.http_get.as_mut() {
            handler.referrer_policy = policy;
        }
    }

    /// Where a request for a resource of this document comes from. `source`
    /// is the address as the element names it, whose own policy wins.
    pub fn referrer(&self, source: Option<&str>) -> Referrer {
        let dom = self.dom_val.as_ref();
        let own = source.zip(dom).and_then(|(source, dom)| {
            (0..dom.nodes.len())
                .filter(|&id| matches!(dom.tag(id), Some(Tag::Img | Tag::Script | Tag::Link | Tag::Iframe)))
                .find_map(|id| {
                    let policy = ReferrerPolicy::parse(dom.attr(id, "referrerpolicy")?)?;
                    let named = ["src", "href"].iter().any(|name| dom.attr(id, name) == Some(source))
                        || dom.image_source(id).is_some_and(|image| image.url == source);
                    named.then_some(policy)
                })
        });
        Referrer {
            policy: own.or_else(|| dom.and_then(meta_policy)).unwrap_or(self.referrer_policy),
            document: self.current_url.clone(),
        }
    }
}

/// What requests of scripts tell by default.
pub(super) fn of_document(vm: &mut Vm, handler: &HttpTransport) -> Referrer {
    let mut referrer = Referrer { policy: handler.referrer_policy, document: handler.document_url.clone() };
    if let Some(bridge) = get_bridge(vm) {
        // A policy set in the same turn is not in the committed DOM yet.
        // Tell nothing until it is.
        let changing = bridge.mutations.iter().any(|change| match change {
            DomMutation::SetAttribute { name, value, .. } => {
                (name.eq_ignore_ascii_case("name") && value.trim().eq_ignore_ascii_case("referrer"))
                    || name.eq_ignore_ascii_case("content")
            }
            DomMutation::SetInnerHTML { html, .. } | DomMutation::SetOuterHTML { html, .. } => {
                html.to_ascii_lowercase().contains("referrer")
            }
            _ => false,
        });
        if changing {
            referrer.policy = ReferrerPolicy::NoReferrer;
        } else if let Some(policy) = meta_policy(bridge.dom()) {
            referrer.policy = policy;
        }
    }
    referrer
}

/// Apply `referrer` and `referrerPolicy` of a request. An address of another
/// origin counts as the document itself (Fetch 5.4, step 14).
pub(super) fn apply_options(vm: &mut Vm, referrer: &mut Referrer, address: &str, policy: &str) {
    if let Some(policy) = ReferrerPolicy::parse(policy) {
        referrer.policy = policy;
    }
    if address.is_empty() {
        referrer.document = String::new();
    } else if address != "about:client" {
        let address = super::http::resolve_request_url(vm, address);
        if super::element::live_frame::same_origin(&referrer.document, &address) {
            referrer.document = address;
        }
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::{js::{Referrer, ReferrerPolicy, ScriptResponse}, WebView};

    const PAGE: &str = "https://example.test:9443/private?q=secret#section";
    const FULL: &str = "https://example.test:9443/private?q=secret";
    const ORIGIN: &str = "https://example.test:9443/";

    /// The script asks for addresses and logs what the transport would send.
    fn document(markup: &str, headers: &str) -> WebView {
        let mut page = WebView::new(300, 180);
        page.set_url(PAGE);
        page.set_html_no_js(markup);
        page.js_runtime().set_script_transport(PAGE, |request| {
            assert!(!request.headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("referer")));
            Some(ScriptResponse {
                status: 200,
                headers: vec![("Access-Control-Allow-Origin".into(), "*".into())],
                status_text: request.referrer.header(&request.url).unwrap_or("none".into()),
                ..Default::default()
            })
        });
        page.set_referrer_policy(headers);
        page
    }

    #[test]
    fn each_policy_tells_what_the_standard_allows() {
        use ReferrerPolicy::*;
        // Same origin, other origin, other origin without encryption.
        for (policy, same, other, plain) in [
            (NoReferrer, "", "", ""),
            (NoReferrerWhenDowngrade, FULL, FULL, ""),
            (SameOrigin, FULL, "", ""),
            (Origin, ORIGIN, ORIGIN, ORIGIN),
            (StrictOrigin, ORIGIN, ORIGIN, ""),
            (OriginWhenCrossOrigin, FULL, ORIGIN, ORIGIN),
            (StrictOriginWhenCrossOrigin, FULL, ORIGIN, ""),
            (UnsafeUrl, FULL, FULL, FULL),
        ] {
            let referrer = Referrer { policy, document: PAGE.replace("//", "//user:pw@") };
            let sent = |target: &str| referrer.header(target).unwrap_or_default();
            assert_eq!(sent("https://example.test:9443/x"), same, "{policy:?}");
            assert_eq!(sent("https://example.test/x"), other, "{policy:?}");
            assert_eq!(sent("http://media.test/x"), plain, "{policy:?}");
        }
        for document in ["", "about:blank", "data:text/html,x", "file:///x"] {
            let referrer = Referrer { policy: UnsafeUrl, document: document.into() };
            assert_eq!(referrer.header("https://example.test/x"), None);
        }
    }

    #[test]
    fn the_last_known_policy_of_response_and_document_wins() {
        for (markup, header, sent) in [
            ("<body>", "", ORIGIN),
            ("<body>", "Referrer-Policy: same-origin\r\n", "none"),
            ("<body>", "Referrer-Policy: no-referrer\r\n", "none"),
            ("<body>", "Referrer-Policy: unknown\r\n", ORIGIN),
            ("<body>", "Referrer-Policy: no-referrer, unsafe-url, future\r\n", FULL),
            ("<meta name=referrer content=no-referrer><body>", "Referrer-Policy: unsafe-url\r\n", "none"),
            ("<meta name=referrer content=always><body>", "", FULL),
        ] {
            let mut page = document(markup, header);
            page.execute_js(&["fetch('https://media.test/x').then(r=>console.log(r.statusText))".into()]);
            assert_eq!(page.js_console().join(" "), sent, "{markup} {header}");
        }
    }

    #[test]
    fn a_request_chooses_its_policy_but_no_foreign_address() {
        let mut page = document("<meta id=m name=referrer content=origin><body>", "");
        page.execute_js(&[r#"
            const ask=(...args)=>fetch(...args).then(r=>console.log(r.statusText));
            const init={method:'POST',referrerPolicy:'no-referrer'};
            const original=new Request("https://media.test/a",init);
            console.log(original.clone().referrerPolicy);
            ask(original);
            ask('/b',{method:'POST',referrer:''});
            ask('/c',{method:'POST',referrer:'https://other.test/x'});
            ask('/d',{method:'POST',referrer:'/sub?x#y',referrerPolicy:'unsafe-url'});
            document.getElementById('m').setAttribute('content','no-referrer');
            ask('/e',{method:'POST'});
        "#.into()]);
        assert_eq!(page.js_console().join(" "), alloc::format!(
            "no-referrer none none {ORIGIN} https://example.test:9443/sub?x none"
        ));
    }

    #[test]
    fn dictionary_getters_are_read_once() {
        let mut page = document("<body>", "");
        page.execute_js(&[r#"
            let reads=0;
            const ask=(...args)=>fetch(...args).then(r=>console.log(r.statusText));
            const options={method:"POST",get referrerPolicy(){reads++;return "no-referrer"}};
            ask("/a",options);
            const req=new Request("/a", options);
            ask(req.clone());
            const inherited=Object.create({get referrer(){reads++;return ""}});
            inherited.method="POST";
            ask("/a",inherited);
            console.log(reads,req.referrerPolicy);
        "#.into()]);
        assert_eq!(page.js_console().join(" "), "3 no-referrer none none none");
    }

    #[test]
    fn an_element_may_have_its_own_policy() {
        let page = document("<img src=a.png><img src=b.png referrerpolicy=no-referrer><link href=c.css referrerpolicy=origin>", "");
        let sent = |source| page.referrer(Some(source)).header("https://example.test:9443/x");
        assert_eq!(sent("a.png").as_deref(), Some(FULL));
        assert_eq!(sent("b.png"), None);
        assert_eq!(sent("c.css").as_deref(), Some(ORIGIN));
    }

    #[test]
    fn hosts_are_related_only_when_one_contains_the_other() {
        let page = Referrer { document: "https://www.example.test/a".into(), ..Default::default() };
        for (target, relation) in [
            ("https://www.example.test/b", "same-origin"),
            ("https://example.test/b", "same-site"),
            ("https://www.example.test:8443/b", "same-site"),
            ("http://www.example.test/b", "cross-site"),
            ("https://notexample.test/b", "cross-site"),
            ("https://cdn.test/b", "cross-site"),
        ] {
            assert_eq!(page.relation(target), relation, "{target}");
        }
        assert_eq!(Referrer::default().relation("https://a.test/"), "none");
    }
}
