/// The expected lines come from the same script in another implementation.
/// Where its errors differ from the standard, the standard counts.
fn compare(script: &str, expected: &str) {
    assert!(expected.ends_with("end\n"));
    let mut page = crate::WebView::new(400, 300);
    page.set_url("https://site.test/");
    page.set_html_no_js("<body></body>");
    page.execute_js(&[script.into()]);
    for _ in 0..20 {
        page.tick(16);
    }
    let console = page.js_console();
    let lines: alloc::vec::Vec<&str> = console.iter().map(|line| line.as_str()).collect();
    for (at, expected) in expected.lines().enumerate() {
        assert_eq!(lines.get(at).copied(), Some(expected), "line {at}");
    }
}

#[test]
fn subtle_crypto_agrees_with_other_implementations() {
    compare(include_str!("tests.js"), include_str!("tests.txt"));
}

#[test]
fn rsa_agrees_with_other_implementations() {
    compare(include_str!("rsa_tests.js"), include_str!("rsa_tests.txt"));
}
