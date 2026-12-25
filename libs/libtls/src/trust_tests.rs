//! Chains with gaps, revoked certificates and own authorities.
extern crate std;
use crate::{authority, check_server, may_be_trusted, set_fetch_for_tests, trust::trust_root_for_tests};
use rcgen::*;
use std::{collections::BTreeMap, string::String, sync::Mutex, vec, vec::Vec};

static FILES: Mutex<BTreeMap<String, Vec<u8>>> = Mutex::new(BTreeMap::new());
static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn offer(url: &str, file: &[u8]) {
    set_fetch_for_tests(|url| {
        ASKED.lock().unwrap().push(url.into());
        FILES.lock().unwrap().get(url).cloned()
    });
    FILES.lock().unwrap().insert(url.into(), file.into());
}

struct Party {
    cert: Certificate,
    key: KeyPair,
}

/// `more` changes the certificate before the issuer signs it.
fn party(name: &str, ca: bool, issuer: Option<&Party>, more: impl FnOnce(&mut CertificateParams)) -> Party {
    let key = KeyPair::generate().unwrap();
    let mut params = CertificateParams::new(if ca { vec![] } else { vec![name.into()] }).unwrap();
    params.distinguished_name = DistinguishedName::new();
    params.distinguished_name.push(DnType::CommonName, name);
    if ca {
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    }
    more(&mut params);
    let cert = match issuer {
        Some(issuer) => params.signed_by(&key, &issuer.cert, &issuer.key),
        None => params.self_signed(&key),
    };
    Party { cert: cert.unwrap(), key }
}

fn sequence(tag: u8, parts: &[&[u8]]) -> Vec<u8> {
    let body = parts.concat();
    assert!(body.len() < 128);
    [&[tag, body.len() as u8][..], &body].concat()
}

/// Where the certificate of the issuer is.
fn issuer_at(params: &mut CertificateParams, url: &str) {
    let kind = sequence(6, &[&[0x2b, 6, 1, 5, 5, 7, 0x30, 2]]);
    let entry = sequence(0x30, &[&kind, &sequence(0x86, &[url.as_bytes()])]);
    let extension = CustomExtension::from_oid_content(&[1, 3, 6, 1, 5, 5, 7, 1, 1], sequence(0x30, &[&entry]));
    params.custom_extensions.push(extension);
}

fn list_at(params: &mut CertificateParams, url: &str) {
    params.crl_distribution_points.push(CrlDistributionPoint { uris: vec![url.into()] });
}

fn list(issuer: &Party, serials: &[u64]) -> Vec<u8> {
    let revoked = |&serial: &u64| RevokedCertParams {
        serial_number: serial.into(),
        revocation_time: date_time_ymd(2025, 1, 1),
        reason_code: None,
        invalidity_date: None,
    };
    let params = CertificateRevocationListParams {
        this_update: date_time_ymd(2025, 1, 1),
        next_update: date_time_ymd(2025, 2, 1),
        crl_number: 1.into(),
        issuing_distribution_point: None,
        revoked_certs: serials.iter().map(revoked).collect(),
        key_identifier_method: KeyIdMethod::Sha256,
    };
    params.signed_by(&issuer.cert, &issuer.key).unwrap().der().to_vec()
}

#[test]
fn gets_what_the_server_left_out() {
    let root = party("Gap root", true, None, |_| {});
    trust_root_for_tests(root.cert.der());
    let upper = party("Gap upper", true, Some(&root), |_| {});
    let lower = party("Gap lower", true, Some(&upper), |p| issuer_at(p, "http://gap/upper"));
    let leaf = party("gap.test", false, Some(&lower), |p| issuer_at(p, "http://gap/lower"));
    assert_eq!(check_server(&[leaf.cert.der()], "gap.test"), -19);
    // A wrong file is not used.
    offer("http://gap/lower", root.cert.der());
    assert_eq!(check_server(&[leaf.cert.der()], "gap.test"), -19);
    offer("http://gap/lower", lower.cert.der());
    offer("http://gap/upper", upper.cert.der());
    assert_eq!(check_server(&[leaf.cert.der()], "gap.test"), 0);
    // The first gap can also be in the middle.
    assert_eq!(check_server(&[leaf.cert.der(), lower.cert.der()], "gap.test"), 0);
    assert_eq!(check_server(&[leaf.cert.der()], "other.test"), -18);
}

#[test]
fn refuses_what_the_authority_revoked() {
    let root = party("List root", true, None, |_| {});
    trust_root_for_tests(root.cert.der());
    let leaf = |name: &str, serial: u64, url: &str| {
        party(name, false, Some(&root), |p| {
            p.serial_number = Some(serial.into());
            list_at(p, url);
        })
    };
    offer("http://list/a", &list(&root, &[7]));
    let bad = leaf("bad.test", 7, "http://list/a");
    assert_eq!(check_server(&[bad.cert.der()], "bad.test"), -21);
    assert!(!may_be_trusted(-21));
    assert_eq!(check_server(&[leaf("good.test", 8, "http://list/a").cert.der()], "good.test"), 0);
    // Nobody else can revoke it, and a missing or damaged list stops nobody.
    let foreign = party("List root", true, None, |_| {});
    offer("http://list/b", &list(&foreign, &[7]));
    offer("http://list/c", b"<html>");
    for (serial, url) in [(7, "http://list/b"), (7, "http://list/c"), (7, "http://list/none")] {
        assert_eq!(check_server(&[leaf("some.test", serial, url).cert.der()], "some.test"), 0, "{url}");
    }
    // Nobody asks twice within the hour, nor for an address without HTTP.
    let count = |url: &str| ASKED.lock().unwrap().iter().filter(|asked| *asked == url).count();
    let once = leaf("once.test", 9, "http://list/a");
    let before = count("http://list/a");
    for _ in 0..3 {
        assert_eq!(check_server(&[once.cert.der()], "once.test"), 0);
    }
    assert_eq!(count("http://list/a"), before + 1);
    let ldap = leaf("ldap.test", 7, "ldap://list/a");
    assert_eq!(check_server(&[ldap.cert.der()], "ldap.test"), 0);
    assert_eq!(count("ldap://list/a"), 0);
}

#[test]
fn reads_files_with_authorities() {
    let root = party("Company \u{202e} root", true, None, |_| {});
    let read = authority(root.cert.der()).unwrap();
    assert!(read.name.starts_with("Company") && !read.name.contains('\u{202e}'), "{}", read.name);
    assert_eq!(authority(root.cert.pem().as_bytes()).unwrap().der, root.cert.der().to_vec());
    let windows = root.cert.pem().replace('\n', "\r\n");
    assert_eq!(authority(windows.as_bytes()).unwrap().der, read.der);
    let leaf = party("server.test", false, Some(&root), |_| {});
    assert!(authority(leaf.cert.der()).is_none(), "the certificate of a server");
    assert!(authority(&read.der[..read.der.len() - 1]).is_none());
    assert!(authority(&[&read.der[..], b"x"].concat()).is_none());
    assert!(authority(b"").is_none() && authority(b"-----BEGIN CERTIFICATE-----\n?").is_none());
}
