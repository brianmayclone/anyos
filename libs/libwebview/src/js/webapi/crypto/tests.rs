/// The expected lines come from the same script in another implementation.
#[test]
fn subtle_crypto_agrees_with_other_implementations() {
    let mut page = crate::WebView::new(400, 300);
    page.set_url("https://site.test/");
    page.set_html_no_js("<body></body>");
    page.execute_js(&[include_str!("tests.js").into()]);
    for _ in 0..20 {
        page.tick(16);
    }
    let console = page.js_console();
    let lines: alloc::vec::Vec<&str> = console.iter().map(|line| line.as_str()).collect();
    for (at, expected) in include_str!("tests.txt").lines().enumerate() {
        assert_eq!(lines.get(at).copied(), Some(expected), "line {at}");
    }
}
