//! rustc --test --edition=2021 tests/certdialog.rs
extern crate alloc;
#[path = "../system/compositor/certdialog/src/request.rs"]
mod request;
use request::*;

const SHA: &str = "00112233445566778899aabbccddeeff00112233445566778899AABBCCDDEEFF";

fn args(host: &str, code: &str, sha: &str, owner: &str) -> String {
    [host, code, sha, owner, "Issuer", "100", "200"].join("\x1F")
}

#[test]
fn reads_a_question() {
    let r = parse(&args("NAS.local", "20", SHA, "nas")).unwrap();
    assert_eq!((r.host.as_str(), r.problem, r.from, r.until), ("nas.local", Problem::SelfSigned, 100, 200));
    assert_eq!(r.sha256, SHA.to_ascii_lowercase());
    for (code, problem) in [("16", Problem::Expired), ("17", Problem::NotYetValid), ("18", Problem::WrongName), ("19", Problem::UnknownIssuer)] {
        assert_eq!(parse(&args("a", code, SHA, "")).unwrap().problem, problem);
    }
}

#[test]
fn refuses_what_has_no_exception_or_is_broken() {
    for code in ["9", "10", "0", "-16", "21", ""] {
        assert!(parse(&args("a", code, SHA, "")).is_none(), "{code}");
    }
    for host in ["", "a b", "a\nb", "exämple.de", "a/b", &"a".repeat(254)] {
        assert!(parse(&args(host, "16", SHA, "")).is_none(), "{host}");
    }
    assert!(parse(&args("a", "16", &SHA[1..], "")).is_none());
    assert!(parse(&args("a", "16", SHA, "x\x1Fy")).is_none());
    assert!(parse("").is_none());
}

#[test]
fn text_of_the_server_stays_one_harmless_line() {
    let r = parse(&args("a", "16", SHA, " Good\n\u{202E}Bank\u{200B}  Ltd\t")).unwrap();
    assert_eq!(r.owner, "Good Bank Ltd");
    let r = parse(&args("a", "16", SHA, &"ä".repeat(500))).unwrap();
    assert_eq!(r.owner.chars().count(), 81);
    assert!(r.owner.ends_with('…'));
}

#[test]
fn long_names_keep_their_end() {
    let name = "www.my-bank.example.com.login.evil.test";
    assert_eq!(end_of_name(name, |_| true), name);
    assert_eq!(end_of_name(name, |s| s.chars().count() <= 10), "…evil.test");
}

#[test]
fn fingerprint_has_two_even_lines() {
    let text = fingerprint(SHA);
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], "0011 2233 4455 6677 8899 AABB CCDD EEFF");
    assert_eq!(lines[0].len(), lines[1].len());
}

#[test]
fn names_match_the_keyring() {
    let of = |host: &str| {
        let args = [host, "20", &"a".repeat(64), "", "", "0", "1"].join("\x1F");
        parse(&args).map(|request| request.host)
    };
    assert_eq!(of("NAS.Local.").as_deref(), Some("nas.local"));
    assert_eq!(of("[fe80::1]").as_deref(), Some("fe80::1"));
    assert!(of("a b").is_none());
}

#[test]
fn an_authority_is_a_path() {
    assert_eq!(authority("authority\x1F/Users/a/My Company.crt"), Some("/Users/a/My Company.crt"));
    for bad in ["authority", "authority\x1F", "authority\x1Fa.crt", "authority\x1F/a\nb", "/a.crt"] {
        assert_eq!(authority(bad), None, "{bad:?}");
    }
    assert!(authority(&format!("authority\x1F/{}", "a".repeat(256))).is_none());
    // Neither is taken for the other.
    assert!(parse("authority\x1F/a.crt").is_none());
    assert!(authority(&args("authority", "16", SHA, "")).is_none());
}
