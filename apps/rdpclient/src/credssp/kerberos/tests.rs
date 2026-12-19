use super::*;
use std::io::{Read, Write};
struct Lab;
impl Realm for Lab {
    fn random(&mut self, out: &mut [u8]) -> Result<()> {
        std::fs::File::open("/dev/urandom")
            .unwrap()
            .read_exact(out)
            .unwrap();
        Ok(())
    }
    fn utc(&self) -> Result<String> {
        Ok(String::from_utf8(
            std::process::Command::new("date")
                .args(["-u", "+%Y%m%d%H%M%SZ"])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .into())
    }
    fn exchange(&mut self, _: &str, p: &[u8]) -> Result<Vec<u8>> {
        let mut s = std::net::TcpStream::connect("127.0.0.1:19888").unwrap();
        s.write_all(&(p.len() as u32).to_be_bytes()).unwrap();
        s.write_all(p).unwrap();
        let mut b = [0; 4];
        s.read_exact(&mut b).unwrap();
        let n = u32::from_be_bytes(b);
        assert!(n < 65536);
        let mut v = vec![0; n as usize];
        s.read_exact(&mut v).unwrap();
        Ok(v)
    }
}
#[test]
#[ignore = "requires an isolated MIT KDC and a GSSAPI acceptor"]
fn kerberos_lab() {
    let pass =
        Zeroizing::new(std::fs::read_to_string(std::env::var("RDP_KRB_LAB").unwrap()).unwrap());
    let login = Login {
        realm: "LAB.TEST",
        user: principal(1, &["alice"]),
        time: der(24, Lab.utc().unwrap().as_bytes()),
        usec: random_u31(&mut Lab).unwrap() % 1000000,
    };
    let ticket = login
        .ticket(&mut Lab, "server.lab.test", "alice", pass.trim())
        .unwrap();
    use std::io::BufRead;
    use std::process::{Command, Stdio};
    let mut child = Command::new("python3")
        .arg("-c")
        .arg(include_str!("../../../../../tests/rdp_kerberos_peer.py"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut read = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut peer = |data: &[u8]| {
        let stdin = child.stdin.as_mut().unwrap();
        for b in data {
            write!(stdin, "{b:02x}").unwrap();
        }
        writeln!(stdin).unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        read.read_line(&mut line).unwrap();
        let text = line.trim();
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect::<Vec<_>>()
    };
    let mut flags = [0; 24];
    flags[0] = 16;
    flags[20] = 0x3e;
    let check = seq(&[num(0, 0x8003), explicit(1, &flags)]);
    let ap = login.ap(&mut Lab, &ticket, &check, Some(12345)).unwrap();
    let answer = peer(&init_token(&ap));
    let mut context = Context::accept(&answer, &login, &ticket, 12345).unwrap();
    let data = [34; 32];
    assert_eq!(peer(&context.wrap(&mut Lab, &data).unwrap()), data);
    let response = peer(&data);
    context.verify(&response, &data).unwrap();
    assert!(context.verify(&response, &[0; 32]).is_err());
    assert!(child.wait().unwrap().success());
}

#[test]
fn validate_realm_and_server_names() {
    assert!(dns("dc01.example.org"));
    for s in [
        "localhost",
        "127.0.0.1",
        "::1",
        "x..org",
        "-a.org",
        "a.org:88",
        "a.org/OTHER",
        "a.org.",
    ] {
        assert!(!dns(s));
    }
}

#[test]
fn aes_profile_checks_integrity_and_key_usage() {
    let k = Key::new([42; 32]);
    for n in [1, 15, 16, 17, 31, 32, 63, 64, 1000] {
        let p = vec![55; n];
        let mut ciphertext = seal(&k, 24, &p, &mut Lab).unwrap();
        assert_eq!(&*open(&k, 24, &ciphertext).unwrap(), &p);
        assert!(open(&k, 22, &ciphertext).is_err());
        ciphertext[n] ^= 1;
        assert!(open(&k, 24, &ciphertext).is_err());
    }
}

#[test]
fn invalid_negotiation_and_truncated_tokens_are_rejected() {
    let ctx = Context {
        key: Key::new([0; 32]),
        send: 1,
        recv: 1,
        subkey: true,
    };
    let login = Login {
        realm: "LAB.TEST",
        user: vec![],
        time: vec![],
        usec: 0,
    };
    let ticket = Ticket {
        raw: vec![],
        key: Key::new([0; 32]),
    };
    for n in 0..96 {
        let mut token = vec![5, 4, 7, 255, 0, 0, 0, 0];
        token.extend(1u64.to_be_bytes());
        token.resize(n, 0);
        assert!(ctx.verify(&token, &[0; 32]).is_err());
        assert!(Context::accept(&token, &login, &ticket, 1).is_err());
        assert!(hints(&token, &[]).is_err());
    }
    assert!(password_key("test", b"salt", 0).is_err());
    assert!(password_key("test", b"salt", u32::MAX).is_err());
}
