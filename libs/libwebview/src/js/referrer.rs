//! Narrow, origin-only Fetch policy. The document owner must opt in on a
//! direct network navigation. A request may opt out, never expand the
//! document policy. XHR, script resources and no-CORS loads do not opt in.
use super::{get_bridge, Dom, DomMutation, Tag, Vm};

fn permits_origin(policy: &str) -> bool {
    matches!(
        policy,
        "origin"
            | "origin-when-cross-origin"
            | "strict-origin"
            | "strict-origin-when-cross-origin"
            | "no-referrer-when-downgrade"
            | "unsafe-url"
    )
}

fn meta_allows(dom: &Dom) -> bool {
    (0..dom.nodes.len()).all(|i| {
        dom.tag(i) != Some(Tag::Meta)
            || !dom
                .attr(i, "name")
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("referrer"))
            || dom
                .attr(i, "content")
                .is_some_and(|s| permits_origin(&s.trim().to_ascii_lowercase()))
    })
}

impl crate::WebView {
    /// Only call for a directly loaded document whose response policy is
    /// available. Ignore ambiguous policy lists rather than sending more.
    pub fn enable_fetch_origin_referrer(&mut self, headers: &str) {
        let Some(handler) = self.js_runtime.http_get.as_mut() else {
            return;
        };
        handler.origin_referrer = false;
        let mut policy = None;
        for line in headers.lines().skip(1).filter(|s| !s.is_empty()) {
            let Some((key, value)) = line.split_once(':') else {
                return;
            };
            if key.trim().eq_ignore_ascii_case("referrer-policy") {
                if policy.is_some() || !permits_origin(&value.trim().to_ascii_lowercase()) {
                    return;
                }
                policy = Some(());
            }
        }
        handler.origin_referrer =
            headers.starts_with("HTTP/") && self.dom_val.as_ref().is_some_and(meta_allows);
    }
}

pub(super) fn allows(vm: &mut Vm, policy: &str) -> bool {
    if !policy.is_empty() && !permits_origin(policy) {
        return false;
    }
    let Some(bridge) = get_bridge(vm) else {
        return false;
    };
    if !bridge.http_get.as_ref().is_some_and(|h| h.origin_referrer) {
        return false;
    }
    // A same-turn policy edit may not be reflected in the committed DOM yet.
    !bridge.mutations.iter().any(|change| match change {
        DomMutation::SetAttribute { name, value, .. } => {
            (name.eq_ignore_ascii_case("name") && value.trim().eq_ignore_ascii_case("referrer"))
                || name.eq_ignore_ascii_case("content")
        }
        DomMutation::SetInnerHTML { html, .. } | DomMutation::SetOuterHTML { html, .. } => {
            html.to_ascii_lowercase().contains("referrer")
        }
        _ => false,
    }) && meta_allows(bridge.dom())
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::{js::ScriptResponse, WebView};

    fn document(markup: &str, headers: &str) -> WebView {
        let mut page = WebView::new(300, 180);
        let source = "https://example.test:9443/private?q=secret#section";
        page.set_url(source);
        page.set_html_no_js(markup);
        page.js_runtime().set_script_transport(source, |req| {
            assert_eq!(req.origin.as_deref(), Some("https://example.test:9443"));
            assert_eq!(
                req.origin_referrer,
                req.url.ends_with("/allowed"),
                "{}",
                req.url
            );
            assert!(!req
                .headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("referer")));
            Some(ScriptResponse {
                status: 200,
                headers: vec![("Access-Control-Allow-Origin".into(), "*".into())],
                ..Default::default()
            })
        });
        if !headers.is_empty() {
            page.enable_fetch_origin_referrer(headers);
        }
        page
    }

    #[test]
    fn only_a_direct_known_policy_permits_the_network_origin() {
        for (markup, header, path) in [
            ("<body>", "", "denied"),
            ("<body>", "HTTP/1.1 200 OK\r\n", "allowed"),
            (
                "<body>",
                "HTTP/1.1 200 OK\r\nReferrer-Policy: strict-origin\r\n",
                "allowed",
            ),
            (
                "<body>",
                "HTTP/1.1 200 OK\r\nReferrer-Policy: same-origin\r\n",
                "denied",
            ),
            (
                "<body>",
                "HTTP/1.1 200 OK\r\nReferrer-Policy: no-referrer\r\n",
                "denied",
            ),
            (
                "<body>",
                "HTTP/1.1 200 OK\r\nReferrer-Policy: unknown\r\n",
                "denied",
            ),
            (
                "<body>",
                "HTTP/1.1 200 OK\r\nReferrer-Policy: origin, strict-origin\r\n",
                "denied",
            ),
            (
                "<body>",
                "HTTP/1.1 200 OK\r\nReferrer-Policy: origin\r\nReferrer-Policy: origin\r\n",
                "denied",
            ),
            (
                "<meta name=referrer content=no-referrer><body>",
                "HTTP/1.1 200 OK\r\n",
                "denied",
            ),
        ] {
            let mut page = document(markup, header);
            page.execute_js(&[format!("fetch('https://media.test/{path}',{{method:'POST'}}).then(r=>console.log(r.status));")]);
            assert_eq!(page.js_console().join(" "), "200");
        }
    }

    #[test]
    fn request_and_live_meta_may_restrict_but_never_supply_a_referrer() {
        let mut page = document(
            "<meta id=m name=referrer content=origin><body>",
            "HTTP/1.1 200 OK\r\n",
        );
        page.execute_js(&[r#"
            const init={method:'POST',referrerPolicy:'no-referrer'};
            const original=new Request("https://media.test/denied",init);
            console.log(original.clone().referrerPolicy);
            function submit(...args){fetch(...args).then(r=>console.log(r.status))}
            submit(original);
            submit('/denied',{method:'POST',referrer:''});
            submit('/denied',{method:'POST',referrer:'https://other.test/x'});
            submit('/allowed',{method:'POST',referrerPolicy:'strict-origin'});
            document.getElementById('m').setAttribute('content','no-referrer');
            submit('/denied',{method:'POST'});
        "#
        .into()]);
        assert_eq!(
            page.js_console().join(" "),
            "no-referrer 200 200 200 200 200"
        );
    }

    #[test]
    fn request_dictionary_getters_can_opt_out_before_transport() {
        let mut page = document("<body>", "HTTP/1.1 200 OK\r\n");
        page.execute_js(&[r#"
            let reads=0;
            const options={method:"POST",get referrerPolicy(){reads++;return "no-referrer"}};
            fetch("/denied",options).then(r=>console.log(r.status));
            const req=new Request("/denied", options);
            fetch(req.clone()).then(r=>console.log(r.status));
            const inherited=Object.create({get referrer(){reads++;return ""}});
            inherited.method="POST";
            fetch("/denied",inherited).then(r=>console.log(r.status));
            console.log(reads,req.referrerPolicy);
        "#.into()]);
        assert_eq!(page.js_console().join(" "), "3 no-referrer 200 200 200");
    }
}
