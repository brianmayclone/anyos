// SPDX-License-Identifier: MIT
// Full DER for the same Mozilla trust anchors used by native HTTPS.
// Never fall back to the build machine's store or lose name constraints.
use std::{fmt::Write, path::Path};

pub fn generate(dir: &Path) {
    let roots = webpki_roots::TLS_SERVER_ROOTS;
    let certs = webpki_root_certs::TLS_SERVER_ROOT_CERTS;
    assert_eq!(roots.len(), certs.len());
    let mut list = String::new();
    for (root, cert) in roots.iter().zip(certs) {
        let der = cert.as_ref();
        for field in [root.subject.as_ref(), root.subject_public_key_info.as_ref()] {
            assert!(der.windows(field.len()).any(|part| part == field), "unpaired TLS root");
        }
        if root.name_constraints.is_some() {
            continue;
        }
        list.push_str("{(const u8[]){");
        for byte in der {
            write!(list, "{byte},").unwrap();
        }
        writeln!(list, "}}, {}}},", der.len()).unwrap();
    }
    // Windows programs also trust this one. It has to stay behind the anchors of
    // tls_chain.h, which have the same order.
    write!(list, "{{(const u8[]){{").unwrap();
    let microsoft = include_bytes!("../libtls/src/microsoft_root_2011.crt");
    for byte in microsoft {
        write!(list, "{byte},").unwrap();
    }
    writeln!(list, "}}, {}}},", microsoft.len()).unwrap();
    std::fs::write(dir.join("root_certificates.inc"), list).unwrap();
}
