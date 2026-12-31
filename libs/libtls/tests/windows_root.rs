//! The authority for Windows programs counts only in a process that works for
//! one. The switch has no way back, so this is a test with its own process.
use libtls::windows_root::{replace_windows_root_for_tests, serve_windows_program};
use libtls::{check_server, set_fetch_for_tests};
use rcgen::*;

struct Party {
    cert: Certificate,
    key: KeyPair,
}

fn party(name: &str, issuer: Option<&Party>, to: i32) -> Party {
    let ca = issuer.is_none();
    let key = KeyPair::generate().unwrap();
    let names = if ca { vec![] } else { vec![name.to_string()] };
    let mut params = CertificateParams::new(names).unwrap();
    params.distinguished_name = DistinguishedName::new();
    params.distinguished_name.push(DnType::CommonName, name);
    params.not_before = date_time_ymd(2020, 1, 1);
    params.not_after = date_time_ymd(to, 1, 1);
    if ca {
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    }
    let cert = match issuer {
        Some(issuer) => params.signed_by(&key, &issuer.cert, &issuer.key),
        None => params.self_signed(&key),
    };
    Party { cert: cert.unwrap(), key }
}

#[test]
fn counts_for_windows_programs_only() {
    set_fetch_for_tests(|_| None);
    let root = party("Root for Windows", None, 2060);
    let other = party("Other root", None, 2060);
    let forged = party("Root for Windows", None, 2060);
    replace_windows_root_for_tests(root.cert.der());
    let good = party("good.test", Some(&root), 2060);
    let old = party("old.test", Some(&root), 2021);
    let foreign = party("foreign.test", Some(&other), 2060);
    let fake = party("fake.test", Some(&forged), 2060);
    let ask = |leaf: &Party, root: &Party, host| check_server(&[leaf.cert.der(), root.cert.der()], host);

    // Surf, curl, Mac programs and everything else: an unknown authority.
    assert_eq!(ask(&good, &root, "good.test"), -19);

    serve_windows_program();
    assert_eq!(ask(&good, &root, "good.test"), 0);
    // Everything else about the certificate still has to be right.
    assert_eq!(ask(&good, &root, "wrong.test"), -18);
    assert_eq!(ask(&old, &root, "old.test"), -16);
    assert_eq!(ask(&foreign, &other, "foreign.test"), -19);
    // The same name with another key is damaged, without an exception.
    assert_eq!(ask(&fake, &forged, "fake.test"), -9);
    // The authority itself is no server.
    assert_ne!(check_server(&[root.cert.der()], "good.test"), 0);
}
