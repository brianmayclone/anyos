use libpublicsuffix::{public_suffix, registrable_domain, same_site};

/// Examples published with the list.
#[test]
fn domains_match_the_published_examples() {
    for (host, domain) in [
        ("com", None),
        ("example.com", Some("example.com")),
        ("a.b.example.com", Some("example.com")),
        ("a.b.Example.Com", Some("Example.Com")),
        ("biz", None),
        ("b.domain.biz", Some("domain.biz")),
        ("uk.com", None),
        ("a.b.example.uk.com", Some("example.uk.com")),
        ("c.mm", None),
        ("a.b.c.mm", Some("b.c.mm")),
        ("jp", None),
        ("test.jp", Some("test.jp")),
        ("ac.jp", None),
        ("www.test.ac.jp", Some("test.ac.jp")),
        ("ide.kyoto.jp", None),
        ("b.ide.kyoto.jp", Some("b.ide.kyoto.jp")),
        ("c.kobe.jp", None),
        ("a.b.c.kobe.jp", Some("b.c.kobe.jp")),
        ("www.city.kobe.jp", Some("city.kobe.jp")),
        ("ck", None),
        ("test.ck", None),
        ("b.test.ck", Some("b.test.ck")),
        ("www.www.ck", Some("www.ck")),
        ("k12.ak.us", None),
        ("www.test.k12.ak.us", Some("test.k12.ak.us")),
        ("shishi.xn--55qx5d.cn", Some("shishi.xn--55qx5d.cn")),
        ("xn--55qx5d.cn", None),
        ("www.commerzbank.de", Some("commerzbank.de")),
        ("someone.github.io", Some("someone.github.io")),
        ("example.unlisted", Some("example.unlisted")),
    ] {
        assert_eq!(registrable_domain(host), domain, "{host}");
    }
}

#[test]
fn addresses_and_nonsense_have_no_domain() {
    for host in ["", ".", "localhost.", ".com", "a..com", "192.168.1.20", "127.0.0.1", "[::1]", "a b.com", "ä.de"] {
        assert_eq!(registrable_domain(host), None, "{host}");
    }
    assert_eq!(registrable_domain("localhost"), None);
    assert_eq!(public_suffix("1.2.3.4"), None);
}

#[test]
fn sites_are_told_apart() {
    assert!(same_site("www.example.co.uk", "login.example.co.uk"));
    assert!(same_site("127.0.0.1", "127.0.0.1"));
    assert!(same_site("localhost", "LOCALHOST"));
    assert!(!same_site("a.co.uk", "b.co.uk"));
    assert!(!same_site("one.github.io", "two.github.io"));
    assert!(!same_site("127.0.0.1", "1.0.0.1"));
}

#[test]
fn every_rule_is_found() {
    let rules = include_str!("../src/rules.txt");
    assert!(rules.lines().is_sorted());
    for rule in rules.lines().filter(|r| !r.starts_with(['!', '*'])) {
        assert!(public_suffix(rule).is_some_and(|s| s == rule), "{rule}");
    }
}
