// SPDX-License-Identifier: MIT
// Local OpenSSL peer shared by the integration tests and offline recorder.
use libwifi::{
    eap::TlsClient,
    tls::{BearSslClient, ClientConfig},
};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

const SERVER: &str = "radius.test";

struct Fixtures(PathBuf);
impl Drop for Fixtures {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Fixtures {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "anyos-eaptls-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let data = Self(dir);
        let fixture = Command::new("sh")
            .arg(FIXTURE_SCRIPT)
            .current_dir(&data.0)
            .output()
            .unwrap();
        assert!(
            fixture.status.success(),
            "{}",
            String::from_utf8_lossy(&fixture.stderr)
        );
        data
    }

    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap()
    }

    fn peer(&self, mutual: bool) -> Peer {
        Peer(
            Command::new(self.0.join("peer"))
                .current_dir(&self.0)
                .arg(if mutual { "mutual" } else { "server-only" })
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        )
    }
}

struct Peer(Child);
impl Drop for Peer {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ = self.0.wait();
    }
}

impl Peer {
    fn feed(&mut self, data: &[u8]) -> (Vec<u8>, Option<Zeroizing<[u8; 64]>>) {
        let tx = self.0.stdin.as_mut().unwrap();
        tx.write_all(&(data.len() as u32).to_be_bytes()).unwrap();
        tx.write_all(data).unwrap();
        let rx = self.0.stdout.as_mut().unwrap();
        let mut h = [0; 5];
        rx.read_exact(&mut h).unwrap();
        let n = u32::from_be_bytes(h[1..].try_into().unwrap()) as usize;
        assert!((1..=65536).contains(&n));
        let mut flight = vec![0; n];
        rx.read_exact(&mut flight).unwrap();
        let exporter = if h[0] == 1 {
            let mut out = Zeroizing::new([0; 64]);
            rx.read_exact(&mut *out).unwrap();
            assert!(self.0.wait().unwrap().success());
            Some(out)
        } else {
            None
        };
        (flight, exporter)
    }
}

fn config<'a>(ca: &'a [u8], chain: &'a [&'a [u8]], key: &'a [u8]) -> ClientConfig<'a> {
    ClientConfig {
        server_name: SERVER,
        ca_der: ca,
        chain_der: chain,
        key_der: key,
        unix_seconds: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs(),
        entropy: &[37; 32], // deterministic and strictly test-only
    }
}
