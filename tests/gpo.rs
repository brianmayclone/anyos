//! Run with rustc --edition 2021 --test tests/gpo.rs. Only the LDAP and
//! SMB transports are replaced. Test objects use the on-wire ACE and SID formats.
#[path = "../system/compositor/settings/src/gpo.rs"]
mod gpo;
#[path = "../system/compositor/settings/src/sysvol.rs"]
mod policy;
use std::collections::BTreeMap;

const ROOT: &str = "DC=lab,DC=test";
const PARENT: &str = "OU=Lab,DC=lab,DC=test";
const CHILD: &str = "OU=Workstations,OU=Lab,DC=lab,DC=test";
const COMPUTER: &str = "CN=Machine,OU=Workstations,OU=Lab,DC=lab,DC=test";
const AUTH: &[u8] = &[1, 1, 0, 0, 0, 0, 0, 5, 11, 0, 0, 0];
const GROUP: &[u8] = &[
    1, 5, 0, 0, 0, 0, 0, 5, 21, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 3, 2, 0, 0,
];
const A: &str = "{00000001-1234-1234-1234-123456789ABC}";
const B: &str = "{00000002-1234-1234-1234-123456789ABC}";
const C: &str = "{00000003-1234-1234-1234-123456789ABC}";
const D: &str = "{00000004-1234-1234-1234-123456789ABC}";
const ALLOW: &str = "|allow=01010000000000050b000000";
const BOTH: &str = "|allow=01010000000000050b000000|deny=010100000000000504000000";

mod domain {
    use super::*;
    pub type Row = Vec<(String, Vec<Vec<u8>>)>;
    #[derive(Default)]
    pub struct Connection {
        pub rows: BTreeMap<String, Row>,
        pub changed: bool,
    }
    impl Connection {
        pub fn base(&mut self, dn: &str, _: &[&str]) -> Result<Row, &'static str> {
            let result = self.rows.get(dn).ok_or("Unexpected DN")?.clone();
            if dn == ROOT && self.changed {
                self.rows.insert(ROOT.into(), scope(&[(B, 0)], 0));
            }
            Ok(result)
        }
    }
}

mod sysvol {
    use super::*;
    pub fn fetch_set(
        _: &str,
        domain: &str,
        policies: &[(String, u32)],
        _: &str,
        _: &str,
    ) -> Result<Vec<String>, &'static str> {
        policy::batch("/vol", domain, policies, |file, _| {
            if file.ends_with("/GPT.INI") {
                return Ok("[General]\nVersion=4".into());
            }
            let raw = if file.contains(A) {
                "SeInteractiveLogonRight = *S-1-5-11"
            } else if file.contains(B) {
                "SeInteractiveLogonRight = *S-1-1-0"
            } else if file.contains(C) {
                "SeDenyInteractiveLogonRight = *S-1-5-4"
            } else {
                "SeDenyInteractiveLogonRight ="
            };
            Ok(format!("[Privilege Rights]\n{raw}"))
        })
    }
}

fn ace(kind: u8, sid: &[u8]) -> Vec<u8> {
    let object = kind >= 5;
    let size = if object { 28 } else { 8 };
    let mut out = vec![kind, 0, (size + sid.len()) as u8, 0];
    out.extend(if object { 0x100u32 } else { 0x20014u32 }.to_le_bytes());
    if object {
        out.extend(1u32.to_le_bytes());
        out.extend([
            0x8f, 0xfd, 0xac, 0xed, 0xb3, 0xff, 0xd1, 0x11, 0xb4, 0x1d, 0, 0xa0, 0xc9, 0x68, 0xf9,
            0x39,
        ]);
    }
    out.extend(sid);
    out
}

fn sd(aces: &[Vec<u8>]) -> Vec<u8> {
    let mut data = vec![1, 0, 4, 128];
    data.resize(16, 0);
    data.extend(20u32.to_le_bytes());
    let acl = aces.concat();
    data.extend([4, 0]);
    data.extend(((8 + acl.len()) as u16).to_le_bytes());
    data.extend((aces.len() as u32).to_le_bytes());
    data.extend(acl);
    data
}

fn field(n: &str, v: &[u8]) -> (String, Vec<Vec<u8>>) {
    (n.into(), vec![v.to_vec()])
}
fn dn(id: &str) -> String {
    format!("CN={id},CN=Policies,CN=System,{ROOT}")
}
fn scope(ids: &[(&str, u8)], options: u8) -> domain::Row {
    let mut links = String::new();
    for (id, flags) in ids {
        links.push_str(&format!("[LDAP://{};{flags}]", dn(id)));
    }
    vec![
        field("gpLink", links.as_bytes()),
        field("gPOptions", options.to_string().as_bytes()),
    ]
}
fn lab() -> domain::Connection {
    let mut c = domain::Connection::default();
    let mut computer = GROUP.to_vec();
    computer[24..].copy_from_slice(&1000u32.to_le_bytes());
    c.rows.insert(
        COMPUTER.into(),
        vec![
            field("objectClass", b"computer"),
            field("objectSid", &computer),
            field("userAccountControl", b"4096"),
            field("tokenGroups", GROUP),
            field("primaryGroupID", b"515"),
        ],
    );
    c.rows.insert(ROOT.into(), scope(&[(A, 0)], 0));
    c.rows.insert(PARENT.into(), scope(&[], 0));
    c.rows.insert(CHILD.into(), scope(&[], 0));
    for id in [A, B, C, D] {
        let path = format!(r"\\lab.test\sysvol\lab.test\Policies\{id}");
        c.rows.insert(dn(id),vec![
            field("objectClass",b"groupPolicyContainer"),field("flags",b"0"),field("gPCFunctionalityVersion",b"2"),
            field("gPCMachineExtensionNames",b"[{827D319E-6EAC-11D2-A4EA-00C04F79F83A}{803E14A0-B4FB-11D0-A0D0-00A0C90F574B}]"),
            field("gPCFileSysPath",path.as_bytes()),field("versionNumber",b"4"),
            field("nTSecurityDescriptor",&sd(&[ace(0,AUTH),ace(5,GROUP)]))]);
    }
    c
}
fn set(c: &mut domain::Connection, id: &str, name: &str, val: &[u8]) {
    let row = c.rows.get_mut(&dn(id)).unwrap();
    row.retain(|(n, _)| n != name);
    row.push(field(name, val));
}
fn check(c: &mut domain::Connection) -> Result<String, &'static str> {
    gpo::select(c, ROOT, COMPUTER, "dc.lab.test", "lab.test", "fixture", "")
}

#[test]
fn precedence_is_per_right_with_enforced_ancestors_and_blocked_inheritance() {
    let mut c = lab();
    c.rows.insert(PARENT.into(), scope(&[(C, 0)], 0));
    c.rows
        .insert(CHILD.into(), scope(&[(B, 0), (A, 0), (D, 1)], 0));
    assert_eq!(check(&mut c).unwrap(), BOTH);
    c.rows.insert(CHILD.into(), scope(&[(B, 0), (C, 0)], 1));
    assert!(check(&mut c)
        .unwrap()
        .starts_with("|allow=010100000000000100000000|deny="));
    c.rows.insert(ROOT.into(), scope(&[(A, 2)], 0));
    c.rows.insert(PARENT.into(), scope(&[(B, 2), (D, 0)], 0));
    assert_eq!(check(&mut c).unwrap(), BOTH);
    c.rows.insert(CHILD.into(), scope(&[(D, 0)], 1));
    assert_eq!(check(&mut c).unwrap(), format!("{ALLOW}|deny="));
}

#[test]
fn verified_filters_only() {
    let mut c = lab();
    assert_eq!(check(&mut c).unwrap(), ALLOW);
    c.rows.insert(CHILD.into(), scope(&[(B, 0)], 0));
    set(
        &mut c,
        B,
        "nTSecurityDescriptor",
        &sd(&[ace(6, GROUP), ace(0, AUTH), ace(5, AUTH)]),
    );
    assert_eq!(check(&mut c).unwrap(), ALLOW);
    set(&mut c, B, "nTSecurityDescriptor", &sd(&[ace(0, AUTH)]));
    assert_eq!(check(&mut c).unwrap(), ALLOW);
    set(
        &mut c,
        B,
        "nTSecurityDescriptor",
        &sd(&[ace(0, AUTH), ace(5, GROUP)]),
    );
    set(&mut c, B, "flags", b"2");
    assert_eq!(check(&mut c).unwrap(), ALLOW);
    set(&mut c, B, "flags", b"0");
    set(&mut c, B, "gPCWQLFilter", b"[lab.test;unknown;0]");
    assert!(check(&mut c).is_err());
}

#[test]
fn reject_incomplete_or_untrusted_metadata() {
    for (key, value) in [
        ("versionNumber", &b"5"[..]),
        ("gPCFileSysPath", b"//elsewhere"),
        ("flags", b"9"),
        ("gPCFunctionalityVersion", b"3"),
        ("gPCMachineExtensionNames", b"[incomplete]"),
    ] {
        let mut c = lab();
        set(&mut c, A, key, value);
        assert!(check(&mut c).is_err(), "{key}");
    }
    let mut c = lab();
    c.changed = true;
    assert!(check(&mut c).is_err());
    let mut c = lab();
    c.rows
        .get_mut(COMPUTER)
        .unwrap()
        .retain(|(n, _)| n != "tokenGroups");
    assert!(check(&mut c).is_err());
    let mut c = lab();
    c.rows.insert(
        ROOT.into(),
        vec![field("gPLink", b"[LDAP://CN=x,DC=foreign;0]")],
    );
    assert!(check(&mut c).is_err());
    let mut c = lab();
    let descriptor = sd(&[ace(0, AUTH), ace(5, GROUP)]);
    for n in 0..descriptor.len() {
        set(&mut c, A, "nTSecurityDescriptor", &descriptor[..n]);
        assert!(check(&mut c).is_err());
    }
    set(
        &mut c,
        A,
        "nTSecurityDescriptor",
        &sd(&[ace(0, AUTH), ace(9, GROUP)]),
    );
    assert!(check(&mut c).is_err());
}

#[test]
fn recheck_every_file_version_and_skip_only_empty_policies() {
    let list = vec![(A.to_owned(), 0), (B.to_owned(), 4)];
    let mut reads = Vec::new();
    let result = policy::batch("/vol", "lab.test", &list, |path, _| {
        reads.push(path.to_owned());
        if path.contains(A) {
            assert!(path.ends_with("GPT.INI"));
            return Ok(format!(
                "[General]\nVersion={}",
                if reads.len() == 1 { 0 } else { 1 }
            ));
        }
        if path.ends_with("GPT.INI") {
            return Ok("[General]\nVersion=4".into());
        }
        Ok("[Privilege Rights]\nSeDenyInteractiveLogonRight=".into())
    });
    assert!(result.is_err());
    assert_eq!(reads.len(), 4);
    assert_eq!(reads[0], reads[3]);
}

#[test]
fn no_assigned_policy_does_not_require_a_manual_group() {
    let mut c = lab();
    c.rows.insert(ROOT.into(), scope(&[], 0));
    assert_eq!(check(&mut c).unwrap(), "");
    c.rows.insert(ROOT.into(), scope(&[(A, 0)], 0));
    set(&mut c, A, "flags", b"2");
    assert_eq!(check(&mut c).unwrap(), "");
    c.rows.remove(ROOT);
    assert!(check(&mut c).is_err());
}
