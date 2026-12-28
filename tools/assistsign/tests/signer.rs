//! The signer as a program, with a key of its own.
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

use serde_json::{json, Value};

const PROJECT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const GOOD: &str = r#"#include "anyos_module.h"
static struct ak_pci card;
int anyos_module_init(void) { ak_log("hello"); return ak_pci_at(0, &card) ? 0 : -19; }
int anyos_module_exit(void) { return 0; }
"#;

struct Signer(Child, PathBuf);
impl Drop for Signer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = std::fs::remove_dir_all(&self.1);
    }
}
impl Signer {
    fn new(name: &str) -> Self {
        // The path of a socket has to be short.
        let folder = std::env::temp_dir().join(format!("assist-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let key = folder.join("key.pem");
        let made = Command::new("openssl").args(["genpkey", "-quiet", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:3072", "-out"]).arg(&key).status();
        assert!(made.unwrap().success());
        std::fs::set_permissions(&key, PermissionsExt::from_mode(0o600)).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_assistsign"))
            .arg("--key").arg(&key).arg("--project").arg(PROJECT).arg("--socket").arg(folder.join("s")).arg("--work").arg(folder.join("work"))
            .stdout(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        assert_eq!(line, "ready\n");
        Self(child, folder)
    }
    fn ask(&self, asked: Value) -> Value {
        let mut stream = UnixStream::connect(self.1.join("s")).unwrap();
        stream.write_all(format!("{asked}\n").as_bytes()).unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
}
fn head() -> String {
    let out = Command::new("git").args(["-C", PROJECT, "rev-parse", "HEAD"]).output().unwrap();
    String::from_utf8(out.stdout).unwrap().trim().into()
}
fn wanted(source: &str) -> Value {
    json!({ "visit": "11".repeat(16), "kernel": head(), "name": "card-reader", "at": [2, 0, 0], "vendor": 0x10ec, "device": 0x525a,
            "class": [0xff, 0], "sources": { "driver.c": source } })
}
fn bytes(v: &Value) -> Vec<u8> {
    let text = v.as_str().unwrap();
    (0..text.len() / 2).map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap()).collect()
}
fn verified(folder: &Path, answer: &Value) -> bool {
    let (sig, permit) = (folder.join("sig"), folder.join("text"));
    std::fs::write(&sig, bytes(&answer["signature"])).unwrap();
    std::fs::write(&permit, answer["permit"].as_str().unwrap()).unwrap();
    Command::new("openssl").args(["dgst", "-sha256", "-prverify"]).arg(folder.join("key.pem")).arg("-signature").arg(sig).arg(permit)
        .stdout(Stdio::null()).status().unwrap().success()
}

#[test]
fn signs_what_it_built_and_nothing_dangerous() {
    let signer = Signer::new("signer");
    let good = signer.ask(wanted(GOOD));
    assert_eq!(good["error"], Value::Null);
    assert!(verified(&signer.1, &good));
    let permit = good["permit"].as_str().unwrap();
    assert!(permit.contains(&format!("kernel {}\nname card-reader\ndevice 020000 10ec525a\n", head())), "{permit}");
    let kept = signer.1.join("work/signed").join("11".repeat(16)).join("001-card-reader/driver.c");
    assert_eq!(std::fs::read_to_string(kept).unwrap(), GOOD);

    let refused = |v: Value, why: &str| {
        let answer = signer.ask(v);
        let error = answer["error"].as_str().unwrap_or_else(|| panic!("signed: {why}"));
        assert!(error.contains(why), "{error}");
        error.to_string()
    };
    let with = |field: &str, value: Value| {
        let mut v = wanted(GOOD);
        v[field] = value;
        v
    };
    refused(wanted(&GOOD.replace("ak_log(\"hello\")", "ak_file(\"/System/users/passwd\", 0)")), "ak_file");
    refused(wanted("int anyos_module_init(void) { return 0; }"), "anyos_module_exit is missing");
    refused(wanted("int x = ;"), "It does not build");
    for class in [[1, 8], [3, 0], [6, 1], [0x0c, 3], [0x0c, 5], [0x0c, 0x80]] {
        refused(with("class", json!(class)), "kind of device");
    }
    for name in ["../a.c", "-o.c", "a b.c", "a.s", "anyos_module.h", "$(id).c", "'.c"] {
        refused(with("sources", json!({ name: GOOD, "driver.c": GOOD })), "no name for a source file");
    }
    for name in ["", "-x", "a\"b", "A", "a/b", "a\nb"] {
        refused(with("name", json!(name)), "The name may only");
    }
    refused(with("kernel", json!("0123456789")), "not here");
    refused(with("kernel", json!("--help00")), "unknown");
    refused(with("visit", json!("11")), "no number");
    refused(json!(null), "missing");
    // To stay: only what was tried, and only for a computer with these services.
    let stays = |source: &str, visit: &str| {
        let mut v = wanted(source);
        (v["visit"], v["computer"], v["interface"]) = (json!(visit.repeat(16)), json!("22".repeat(16)), json!(1));
        v
    };
    let stay = signer.ask(stays(GOOD, "11"));
    assert_eq!(stay["error"], Value::Null);
    assert!(verified(&signer.1, &stay));
    assert_eq!(stay["driver"], good["driver"]);
    assert!(stay["permit"].as_str().unwrap().contains(&format!("computer {}\ninterface 1\nname card-reader\n", "22".repeat(16))));
    refused(stays(GOOD, "33"), "was not tried");
    refused(stays(&GOOD.replace("hello", "other"), "11"), "was not tried");
    for (field, value, why) in [("interface", json!(2), "other services"), ("computer", json!("22"), "no number"), ("class", json!([1, 8]), "kind of device")] {
        let mut v = stays(GOOD, "11");
        v[field] = value;
        refused(v, why);
    }
    // The compiler sees neither the key nor anything else of the user.
    let key = signer.1.join("key.pem");
    let leak = refused(wanted(&format!("{GOOD}\n#include \"{}\"\n", key.display())), "It does not build");
    assert!(leak.contains("not found") && !leak.contains("PRIVATE"), "{leak}");
    let binary = format!("{GOOD}\n__asm__(\".incbin \\\"{}\\\"\");\n", key.display());
    assert!(!refused(wanted(&binary), "It does not build").contains("PRIVATE"));
}
