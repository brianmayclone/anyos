// SPDX-License-Identifier: MIT
use std::path::Path;

// webpki-roots stores the contents of the subject and SPKI sequences.
// Only the pinned build dependency is parsed here, never network data.
fn tlv<'a>(input: &mut &'a [u8], tag: u8) -> &'a [u8] {
    assert_eq!(input[0], tag);
    let (len, start) = match input[1] {
        0..=127 => (input[1] as usize, 2),
        129 => (input[2] as usize, 3),
        130 => (u16::from_be_bytes([input[2], input[3]]) as usize, 4),
        _ => panic!("unsupported DER length"),
    };
    let (value, rest) = input[start..].split_at(len);
    *input = rest;
    value
}
fn bytes(data: &[u8]) -> String {
    let literal: String = data.iter().map(|b| format!("\\x{b:02x}")).collect();
    format!("(unsigned char*)\"{literal}\",{}", data.len())
}
pub fn generate(out: &Path) {
    let mut list = String::new();
    for cert in webpki_roots::TLS_SERVER_ROOTS {
        // Never silently remove a root's name constraints.
        if cert.name_constraints.is_some() {
            continue;
        }
        let mut spki = cert.subject_public_key_info.as_ref();
        let mut alg = tlv(&mut spki, 0x30);
        let oid = tlv(&mut alg, 6);
        let key = tlv(&mut spki, 3).strip_prefix(&[0]).unwrap();
        let pk = match oid {
            b"\x2a\x86\x48\x86\xf7\x0d\x01\x01\x01" => {
                let mut rsa = tlv(&mut &key[..], 0x30);
                let n = tlv(&mut rsa, 2);
                let n = bytes(n.strip_prefix(&[0]).unwrap_or(n));
                let e = bytes(tlv(&mut rsa, 2));
                format!("BR_KEYTYPE_RSA,{{.rsa={{{n},{e}}}}}")
            }
            b"\x2a\x86\x48\xce\x3d\x02\x01" => {
                let curve = match tlv(&mut alg, 6) {
                    b"\x2a\x86\x48\xce\x3d\x03\x01\x07" => "BR_EC_secp256r1",
                    b"\x2b\x81\x04\x00\x22" => "BR_EC_secp384r1",
                    b"\x2b\x81\x04\x00\x23" => "BR_EC_secp521r1",
                    _ => continue,
                };
                format!("BR_KEYTYPE_EC,{{.ec={{{curve},{}}}}}", bytes(key))
            }
            _ => continue,
        };
        let len = cert.subject.len();
        let mut dn = match len {
            0..=127 => vec![0x30, len as u8],
            128..=255 => vec![0x30, 0x81, len as u8],
            _ => vec![0x30, 0x82, (len >> 8) as u8, len as u8],
        };
        dn.extend_from_slice(cert.subject.as_ref());
        list.push_str(&format!("{{{{{}}},BR_X509_TA_CA,{{{pk}}}}},\n", bytes(&dn)));
    }
    assert!(list.lines().count() > 80);
    std::fs::write(out.join("anchors.inc"), list).unwrap();
}
