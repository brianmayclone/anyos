//! Host tests of the product identification (no network).
//! rustc --edition=2021 --test tests/anysonar_devid.rs -o /tmp/anysonar-devid
extern crate alloc;
#[macro_use]
#[path = "../apps/anysonar/src/tr.rs"]
mod tr;
#[path = "../apps/anysonar/src/devid.rs"]
mod devid;
use devid::*;

fn page(port: u16, title: &str, server: &str, body: &str) -> Page {
    let raw = format!("HTTP/1.0 200 OK\r\nServer: {server}\r\nContent-Type: text/html\r\n\r\n<html><head><title>{title}</title></head><body>{body}</body></html>");
    Page::from_response(port, raw.as_bytes())
}

#[test]
fn parses_a_response() {
    let p = Page::from_response(80, b"HTTP/1.1 302 Found\r\nServer: lighttpd\r\nLocation: https://x/\r\n\r\n<TITLE>\n  Hi   there </TITLE>");
    assert_eq!((p.status, p.server.as_str(), p.location.as_str(), p.title.as_str()), (302, "lighttpd", "https://x/", "Hi there"));
}

#[test]
fn garbage_is_not_a_page() {
    let p = Page::from_response(80, &[0xff, 0x00, 0x13, 0x80, b'<', b't']);
    assert_eq!(p.status, 0);
    assert!(p.title.is_empty());
    assert!(Page::from_response(80, b"").body.is_empty());
    let big = vec![b'a'; 200_000];
    let mut raw = b"HTTP/1.0 200 OK\r\n\r\n".to_vec();
    raw.extend(big);
    assert!(Page::from_response(80, &raw).body.len() <= 6000);
}

#[test]
fn fritzbox_from_upnp_model_and_page() {
    let pages = [page(80, "FRITZ!Box", "", "")];
    let ev = Evidence { vendor: "AVM GmbH", name: "fritz.box", model: "AVM FRITZ!Box 7590", ports: &[53, 80, 443, 49000], pages: &pages, ..Default::default() };
    let id = identify(&ev).unwrap();
    assert_eq!(id.product, "AVM FRITZ!Box 7590");
    assert_eq!(id.class, Class::Router);
    assert!(id.confidence >= 90, "{}", id.confidence);
    assert_eq!(id.admin, Some((80, false)));
}

#[test]
fn fritzbox_model_from_title_alone() {
    let pages = [page(80, "FRITZ!Box 7530 AX", "", "")];
    let ev = Evidence { ports: &[80], pages: &pages, ..Default::default() };
    let id = identify(&ev).unwrap();
    assert!(id.product.starts_with("AVM FRITZ!Box 7530"), "{}", id.product);
    assert!((55..=75).contains(&id.confidence), "{}", id.confidence);
}

#[test]
fn fritz_repeater_is_named_as_such() {
    let ev = Evidence { vendor: "AVM", model: "AVM FRITZ!Repeater 6000", ports: &[80], ..Default::default() };
    let id = identify(&ev).unwrap();
    assert_eq!(id.product, "AVM FRITZ!Repeater 6000");
}

#[test]
fn synology_via_certificate_and_port() {
    let mut p = Page::default();
    p.port = 5001;
    p.https = true;
    p.cert = "CN: synology · SAN: synology.com".into();
    let ev = Evidence { vendor: "Synology Incorporated", ports: &[22, 445, 5000, 5001], pages: &[p], ..Default::default() };
    let id = identify(&ev).unwrap();
    assert_eq!(id.class, Class::Nas);
    assert!(id.product.starts_with("Synology"));
    assert_eq!(id.admin, Some((5000, false)));
}

#[test]
fn samsung_tv_needs_more_than_the_vendor() {
    let vendor_only = Evidence { vendor: "Samsung Electronics", ports: &[], ..Default::default() };
    assert!(identify(&vendor_only).is_none(), "a Samsung phone must not become a TV");
    let tv = Evidence { vendor: "Samsung Electronics", model: "Samsung", ports: &[8001, 8002], ..Default::default() };
    let id = identify(&tv).unwrap();
    assert_eq!(id.class, Class::Tv);
}

#[test]
fn hue_bridge_and_homeassistant() {
    let hue = Evidence { model: "Philips hue bridge 2015", ..Default::default() };
    assert_eq!(identify(&hue).unwrap().class, Class::Iot);
    let pages = [page(8123, "Home Assistant", "", "")];
    let ha = Evidence { ports: &[8123], pages: &pages, ..Default::default() };
    let id = identify(&ha).unwrap();
    assert_eq!(id.product, "Home Assistant Smart home hub");
    assert_eq!(id.admin, Some((8123, false)));
}

#[test]
fn printer_and_camera() {
    let pages = [page(80, "Brother HL-L2350DW series", "debut/1.20", "")];
    let id = identify(&Evidence { ports: &[80, 631, 9100], pages: &pages, ..Default::default() }).unwrap();
    assert_eq!(id.class, Class::Printer);
    assert!(id.product.contains("HL-L2350DW"), "{}", id.product);
    let cam = [page(80, "", "App-webs/", "")];
    assert_eq!(identify(&Evidence { ports: &[80, 554], pages: &cam, ..Default::default() }).unwrap().class, Class::Camera);
}

#[test]
fn ports_alone_do_not_identify_weakly() {
    // 5000 is also used by many unrelated services.
    assert!(identify(&Evidence { ports: &[5000, 8080, 3000, 80, 443], ..Default::default() }).is_none());
    assert!(identify(&Evidence::default()).is_none());
    // A distinctive port is enough for a hint.
    let id = identify(&Evidence { ports: &[8123], ..Default::default() }).unwrap();
    assert!(id.confidence < 60);
}

#[test]
fn the_strongest_rule_wins_and_confidence_is_capped() {
    let pages = [page(80, "FRITZ!Box", "", "<p>fritz!os</p>")];
    let mut cert = Page::default();
    cert.port = 443;
    cert.cert = "fritz.box myfritz.net".into();
    let all = [pages[0].clone(), cert];
    let ev = Evidence { vendor: "AVM", name: "fritz.box", model: "AVM FRITZ!Box 6591", services: "fritz", ports: &[80, 443, 49000], pages: &all };
    let id = identify(&ev).unwrap();
    assert!(id.confidence <= 95);
    assert!(id.product.contains("FRITZ!Box"));
}

#[test]
fn hostile_text_cannot_break_model_extraction() {
    let pages = [page(80, "FRITZ!Box \u{202e}\u{0}\u{1b}[31m ünï", "", "")];
    let ev = Evidence { name: "ä\u{0}fritz!box", ports: &[80], pages: &pages, ..Default::default() };
    let id = identify(&ev).unwrap();
    assert!(id.product.len() < 80);
}
