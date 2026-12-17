// SPDX-License-Identifier: MIT
use std::path::{Path, PathBuf};
use std::process::Command;

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in dir.read_dir().unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "c") {
            out.push(path);
        }
    }
}

fn run(command: &mut Command) {
    assert!(
        command
            .status()
            .expect("launch BearSSL build tool")
            .success(),
        "{command:?}"
    );
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let here = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = here.parent().unwrap().parent().unwrap();
    let ssl = root.join("third_party/bearssl");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    anchors(&out);
    let inc = root.join("libs/libc64/include");
    println!("cargo:rerun-if-changed=https.c");
    println!("cargo:rerun-if-changed={}", ssl.join("inc").display());
    let mut cc = Command::new("clang");
    cc.current_dir(&out)
        .arg("-I")
        .arg(&out)
        .args([
            "-std=c11",
            "-O2",
            "-fPIC",
            "-ffreestanding",
            "-fno-builtin",
            "-nostdinc",
            "-fno-stack-protector",
            "-DBR_AES_X86NI=0",
            "-DBR_SSE2=0",
            "-DBR_RDRAND=0",
            "-DBR_64=1",
            "-DBR_LE_UNALIGNED=1",
            "-DBR_USE_URANDOM=0",
            "-DBR_USE_UNIX_TIME=0",
            "-DBR_USE_GETENTROPY=0",
            "-c",
        ])
        .arg("-I")
        .arg(inc)
        .arg("-I")
        .arg(ssl.join("inc"))
        .arg("-I")
        .arg(ssl.join("src"))
        .arg(here.join("https.c"));
    let mut files = Vec::new();
    if target == "none" {
        assert_eq!(std::env::var("CARGO_CFG_TARGET_ARCH").unwrap(), "x86_64");
        cc.args([
            "--target=x86_64-unknown-none-elf",
            "-mno-red-zone",
            "-DANYOS_NATIVE",
        ]);
    } else {
        // The anyOS archive is non-PIC. Build the vendored code privately
        // for PIE test binaries without introducing a host TLS dependency.
        println!("cargo:rerun-if-changed={}", ssl.join("src").display());
        sources(&ssl.join("src"), &mut files);
        files.sort();
        cc.args(&files);
    }
    run(&mut cc);
    let mut ar = Command::new("ar");
    ar.current_dir(&out).args(["rcs", "libhttps_tls.a", "https.o"]);
    for source in files {
        ar.arg(Path::new(source.file_name().unwrap()).with_extension("o"));
    }
    run(&mut ar);
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=https_tls");
    if target == "none" {
        let native = ssl.join("build_x64");
        println!(
            "cargo:rerun-if-changed={}",
            native.join("libbearssl_x64.a").display()
        );
        println!("cargo:rustc-link-search=native={}", native.display());
        println!("cargo:rustc-link-lib=static=bearssl_x64");
    }
}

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
fn anchors(out: &Path) {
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
