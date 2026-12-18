use libvcard::merge::*;
use libvcard::model::*;
use libvcard::vcard::*;
use libvcard::*;

const CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:abc-1\r\nFN:Dr. Anna Müller\r\nN:Müller;Anna;Maria;Dr.;\r\nORG:ACME\\, Inc.;Sales\r\nTITLE:CEO\r\nEMAIL;TYPE=INTERNET,WORK,PREF:anna@acme.example\r\nEMAIL;TYPE=HOME:anna@home.example\r\nTEL;TYPE=CELL:+41 79 123 45 67\r\nADR;TYPE=HOME:;;Bahnhofstr. 1;Frauenfeld;TG;8500;Schweiz\r\nBDAY:1985-04-12\r\nCATEGORIES:Familie,Arbeit\r\nNOTE:Zeile1\\nZeile2\r\nX-CUSTOM;FOO=bar:value\r\nitem1.URL:https://acme.example\r\nREV:20240102T030405Z\r\nEND:VCARD\r\n";

#[test]
fn parse_card() {
    let c = &vcard::parse(CARD)[0];
    assert_eq!(c.id, "abc-1");
    assert_eq!(c.family, "Müller");
    assert_eq!(c.given, "Anna");
    assert_eq!(c.prefix, "Dr.");
    assert_eq!(c.org, "ACME, Inc.");
    assert_eq!(c.department, "Sales");
    assert_eq!(c.emails.len(), 2);
    assert_eq!(c.emails[0].label, "work");
    assert!(c.emails[0].pref);
    assert_eq!(c.phones[0].label, "cell");
    assert_eq!(c.addresses[0].city, "Frauenfeld");
    assert_eq!(c.groups, vec!["Arbeit", "Familie"]);
    assert_eq!(c.notes, "Zeile1\nZeile2");
    assert_eq!(c.urls[0].value, "https://acme.example");
    assert_eq!(c.rev, "20240102T030405Z");
    assert_eq!(c.extra.len(), 1);
}

#[test]
fn roundtrip_both_versions() {
    let c = vcard::parse(CARD).remove(0);
    for v in [Version::V3, Version::V4] {
        let text = write(&c, v, false);
        let back = vcard::parse(&text).remove(0);
        assert!(same_content(&c, &back), "version mismatch");
        assert_eq!(back.id, c.id);
        assert!(text.lines().all(|l| l.len() <= 76));
    }
}

#[test]
fn fold_and_photo() {
    let mut c = Contact::new("A", "B");
    c.notes = "ä".repeat(100);
    c.photo = (0..200u8).collect();
    c.photo_mime = "image/png".into();
    for v in [Version::V3, Version::V4] {
        let back = vcard::parse(&write(&c, v, true)).remove(0);
        assert_eq!(back.notes, c.notes);
        assert_eq!(back.photo, c.photo);
        assert_eq!(back.photo_mime, "image/png");
    }
}

#[test]
fn local_props_roundtrip() {
    let mut c = Contact::new("A", "B");
    c.favorite = true;
    c.book = "carddav:x".into();
    c.sync.push(SyncLink { account: "x".into(), href: "/a/b.vcf".into(), etag: "\"e1\"".into() });
    let back = vcard::parse(&write(&c, Version::V3, true)).remove(0);
    assert!(back.favorite);
    assert_eq!(back.book, "carddav:x");
    assert_eq!(back.sync, c.sync);
    // never leak local props to servers
    assert!(!write(&c, Version::V3, false).contains("X-ANYOS"));
}

#[test]
fn vcard21_quoted_printable() {
    let t = "BEGIN:VCARD\nVERSION:2.1\nN;ENCODING=QUOTED-PRINTABLE:M=C3=BCller;Hans\nTEL;CELL:079 111 22 33\nEND:VCARD\n";
    let c = &vcard::parse(t)[0];
    assert_eq!(c.family, "Müller");
    assert_eq!(c.phones[0].label, "cell");
}

#[test]
fn multiple_cards() {
    let t = alloc_two();
    assert_eq!(vcard::parse(&t).len(), 2);
}
fn alloc_two() -> String {
    format!("{CARD}{CARD}")
}

#[test]
fn phones() {
    assert!(phones_match("079 123 45 67", "+41 79 123 45 67"));
    assert!(phones_match("0041 79 123 45 67", "+41791234567"));
    assert!(!phones_match("079 123 45 67", "079 123 45 68"));
    assert!(!phones_match("112", "110"));
}

#[test]
fn duplicates() {
    let a = vcard::parse(CARD);
    let mut b = Contact::new("Anna", "Mueller");
    b.emails.push(Labeled::new("", "ANNA@home.example"));
    assert_eq!(find_duplicate(&a, &b), Some(0));
    let c = Contact::new("Other", "Person");
    assert_eq!(find_duplicate(&a, &c), None);
}

#[test]
fn escape_roundtrip() {
    let s = "a\\b\nc\td";
    assert_eq!(escape::unescape(&escape::escape(s)), s);
    assert_eq!(escape::unhex(&escape::hex(&[1, 2, 255])).unwrap(), vec![1, 2, 255]);
}

#[test]
fn merge_fields_and_lists() {
    let mut base = Contact::new("Anna", "Müller");
    base.emails.push(Labeled::new("work", "a@x.ch"));
    base.phones.push(Labeled::new("cell", "111"));
    let mut local = base.clone();
    local.title = "CEO".into(); // only local
    local.phones.push(Labeled::new("home", "222")); // local add
    let mut remote = base.clone();
    remote.org = "ACME".into(); // only remote
    remote.emails.push(Labeled::new("home", "b@x.ch")); // remote add
    remote.phones.clear(); // remote removed 111
    let (m, cf) = merge::merge(&base, &local, &remote, Policy::NewerWins);
    assert!(cf.is_empty());
    assert_eq!(m.title, "CEO");
    assert_eq!(m.org, "ACME");
    assert_eq!(m.emails.len(), 2);
    assert_eq!(m.phones, vec![Labeled::new("home", "222")]);
}

#[test]
fn merge_conflict_policy() {
    let base = Contact::new("Anna", "A");
    let mut local = base.clone();
    local.given = "Anne".into();
    local.rev = "20240102T000000Z".into();
    let mut remote = base.clone();
    remote.given = "Annika".into();
    remote.rev = "20240101T000000Z".into();
    let (m, cf) = merge::merge(&base, &local, &remote, Policy::NewerWins);
    assert_eq!(m.given, "Anne");
    assert_eq!(cf.len(), 1);
    let (m, _) = merge::merge(&base, &local, &remote, Policy::RemoteWins);
    assert_eq!(m.given, "Annika");
}

#[test]
fn csv_google_and_export() {
    let csv = "First Name,Last Name,E-mail Address,Mobile Phone,Company,Notes\r\nAnna,\"Müller, Dr.\",a@x.ch,079 1,ACME,\"two\nlines\"\r\nBob,B,,,,\r\n";
    let (cs, skipped) = csv::import(csv);
    assert_eq!(cs.len(), 2);
    assert_eq!(skipped, 0);
    assert_eq!(cs[0].family, "Müller, Dr.");
    assert_eq!(cs[0].notes, "two\nlines");
    let out = csv::export(&cs);
    let (back, _) = csv::import(&out);
    assert_eq!(back.len(), 2);
    assert_eq!(back[0].emails[0].value, "a@x.ch");
    assert_eq!(back[0].phones[0].value, "079 1");
}

#[test]
fn csv_semicolon_german() {
    let (cs, _) = csv::import("Vorname;Nachname;E-Mail\nAnna;Muster;a@b.ch\n");
    assert_eq!(cs[0].given, "Anna");
    assert_eq!(cs[0].emails[0].value, "a@b.ch");
}

#[test]
fn initials_and_search() {
    let c = Contact::new("anna", "müller");
    assert_eq!(c.initials(), "AM");
    assert!(c.matches("mül"));
    let mut d = Contact::default();
    d.phones.push(Labeled::new("cell", "+41 79 123 45 67"));
    assert!(d.matches("0791234") == false);
    assert!(d.matches("79 123"));
}

#[test]
fn xml_multistatus() {
    let nextcloud = r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:card="urn:ietf:params:xml:ns:carddav"><d:response><d:href>/remote.php/dav/addressbooks/users/a/contacts/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/><card:addressbook/></d:resourcetype><d:displayname>Contacts</d:displayname></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response><d:response><d:href>/remote.php/dav/addressbooks/users/a/contacts/x%20y.vcf</d:href><d:propstat><d:prop><d:getetag>&quot;abc&quot;</d:getetag><d:resourcetype/></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#;
    let r = xml::elements(nextcloud, "response");
    assert_eq!(r.len(), 2);
    assert!(xml::has_element(&xml::inner(&r[0], "resourcetype"), "addressbook"));
    assert!(!xml::has_element(&xml::inner(&r[1], "resourcetype"), "addressbook"));
    assert_eq!(xml::text_of(&r[0], "displayname"), "Contacts");
    assert_eq!(xml::text_of(&r[1], "getetag"), "\"abc\"");
    // no prefix, uppercase prefix, CDATA address-data
    let icloud = "<multistatus xmlns=\"DAV:\"><response><href>/1/carddavhome/card/a.vcf</href><propstat><prop><getetag>\"1\"</getetag><C:address-data xmlns:C=\"urn:ietf:params:xml:ns:carddav\"><![CDATA[BEGIN:VCARD\r\nFN:A\r\nEND:VCARD\r\n]]></C:address-data></prop></propstat></response></multistatus>";
    let r = xml::elements(icloud, "response");
    assert_eq!(r.len(), 1);
    assert_eq!(vcard::parse(&xml::text_of(&r[0], "address-data"))[0].display(), "A");
    let principal = "<D:multistatus xmlns:D=\"DAV:\"><D:response><D:propstat><D:prop><D:current-user-principal><D:href>/p/me/</D:href></D:current-user-principal></D:prop></D:propstat></D:response></D:multistatus>";
    let r = xml::elements(principal, "response");
    assert_eq!(xml::href_in(&r[0], "current-user-principal").unwrap(), "/p/me/");
    assert!(xml::href_in(&r[0], "addressbook-home-set").is_none());
    assert_eq!(xml::xml_unescape("a &amp; b &#233; &#xe9;"), "a & b é é");
}
