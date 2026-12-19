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
    fn exchange(&mut self, realm: &str, p: &[u8]) -> Result<Vec<u8>> {
        let mut s = std::net::TcpStream::connect(match realm {
            "LAB.TEST" => "127.0.0.1:19888",
            "EAST.TEST" => "127.0.0.1:19889",
            _ => panic!("unexpected referral"),
        })
        .unwrap();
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
    lab_login("server.lab.test");
    lab_login("server.east.test");
}

fn lab_login(host: &str) {
    let pass =
        Zeroizing::new(std::fs::read_to_string(std::env::var("RDP_KRB_LAB").unwrap()).unwrap());
    let login = Login {
        realm: "LAB.TEST",
        user: principal(1, &["alice"]),
        time: der(24, Lab.utc().unwrap().as_bytes()),
        usec: random_u31(&mut Lab).unwrap() % 1000000,
    };
    let ticket = login.ticket(&mut Lab, host, "alice", pass.trim()).unwrap();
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
        referral: None,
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

fn dns_answer(records: &[(u16, u16, u16, &[u8])]) -> Vec<u8> {
    let mut p = srv::query("lab.test", 123).unwrap();
    p[2] = 0x81;
    p[7] = records.len() as u8;
    for &(priority, weight, port, target) in records {
        p.extend([0xc0, 12, 0, 33, 0, 1, 0, 0, 0, 60]);
        for x in [6 + target.len() as u16, priority, weight, port] {
            p.extend(x.to_be_bytes())
        }
        p.extend(target);
    }
    p
}
#[test]
fn srv_uses_port_priority_weight_and_compressed_names() {
    let msg = dns_answer(&[
        (20, 50, 88, b"\x03alt\xc0\x1b"),
        (0, 1, 88, b"\x03dc1\xc0\x1b"),
        (0, 9, 8888, b"\x03dc2\xc0\x1b"),
    ]);
    let r = srv::parse(&msg, "LAB.TEST", 123, || Ok(7)).unwrap();
    assert_eq!(
        r.iter()
            .map(|t| (t.name.as_str(), t.port))
            .collect::<Vec<_>>(),
        [
            ("dc2.lab.test", 8888),
            ("dc1.lab.test", 88),
            ("alt.lab.test", 88)
        ]
    );
    for n in 0..msg.len() {
        assert!(srv::parse(&msg[..n], "lab.test", 123, || Ok(0)).is_err())
    }
    assert!(srv::parse(&msg, "lab.test", 321, || Ok(0)).is_err());
    assert!(srv::parse(&msg, "east.test", 123, || Ok(0)).is_err());
}
#[test]
fn srv_distinguishes_absence_from_explicit_unavailability() {
    let empty = dns_answer(&[]);
    assert!(srv::parse(&empty, "lab.test", 123, || Ok(0))
        .unwrap()
        .is_empty());
    let disabled = dns_answer(&[(0, 0, 0, b"\0")]);
    assert_eq!(
        srv::parse(&disabled, "lab.test", 123, || Ok(0)).unwrap_err(),
        srv::UNAVAILABLE
    );
    let pointer = dns_answer(&[(0, 0, 88, b"\xc0\xff")]);
    assert!(srv::parse(&pointer, "lab.test", 123, || Ok(0)).is_err());
}
#[test]
fn only_follow_bounded_tgt_referrals() {
    let mut visited = vec![String::from("LAB.TEST")];
    for bad in [
        ["OTHER", "EAST.TEST"],
        ["krbtgt", "127.0.0.1"],
        ["krbtgt", "east..test"],
    ] {
        assert!(referral_realm(&seq(&[string(bad[0]), string(bad[1])])).is_err());
    }
    let next = referral_realm(&seq(&[string("krbtgt"), string("EAST.TEST")])).unwrap();
    follow(&mut visited, next).unwrap();
    assert!(follow(&mut visited, "lab.test".into()).is_err());
    for i in 0..6 {
        follow(&mut visited, format!("D{i}.TEST")).unwrap();
    }
    assert!(follow(&mut visited, "NINTH.TEST".into()).is_err());
}
