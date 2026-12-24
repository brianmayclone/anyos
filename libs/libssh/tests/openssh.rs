//! Against the OpenSSH server of this computer. It listens on the loopback
//! address only, with its own keys and settings. Skipped without `sshd`.

use libssh::keys::KeyPair;
use libssh::{known_hosts, Client, Error, Event};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::Duration;

const SSHD: &str = "/usr/sbin/sshd";

fn random(buf: &mut [u8]) -> bool {
    std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(buf)).is_ok()
}

struct Server {
    child: Child,
    port: u16,
    dir: PathBuf,
    key: KeyPair,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn server(name: &str, host_key: &[&str], settings: &str) -> Option<Server> {
    use std::os::unix::fs::PermissionsExt;
    if !std::path::Path::new(SSHD).exists() {
        eprintln!("skipped, there is no {SSHD}");
        return None;
    }
    let dir = std::env::temp_dir().join(format!("libssh-{}-{name}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = |name: &str| dir.join(name).display().to_string();
    let made = Command::new("ssh-keygen").args(["-q", "-N", "", "-f", &path("host"), "-t"]).args(host_key).status().unwrap();
    assert!(made.success());
    let key = KeyPair::generate("test", random).unwrap();
    std::fs::write(path("authorized"), key.public_line()).unwrap();
    // Outside the ports that outgoing connections get.
    static NEXT: AtomicU16 = AtomicU16::new(0);
    let port = loop {
        let port = 20_000 + (std::process::id() as u16 % 1000) * 10 + NEXT.fetch_add(1, Ordering::Relaxed);
        if TcpListener::bind(("127.0.0.1", port)).is_ok() {
            break port;
        }
    };
    let config = format!(
        "ListenAddress 127.0.0.1:{port}\nHostKey {}\nAuthorizedKeysFile {}\nPidFile none\nStrictModes no\n\
         UsePAM no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nSubsystem sftp internal-sftp\n{settings}\n",
        path("host"), path("authorized")
    );
    std::fs::write(path("config"), config).unwrap();
    let child = Command::new(SSHD).args(["-D", "-e", "-f", &path("config")]).stderr(Stdio::null()).spawn().unwrap();
    let server = Server { child, port, dir, key };
    for _ in 0..100 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Some(server);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("sshd did not start");
}

struct Connection {
    client: Client,
    stream: TcpStream,
}

impl Connection {
    fn new(port: u16) -> Self {
        let user = String::from_utf8(Command::new("id").arg("-un").output().unwrap().stdout).unwrap();
        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        Self { client: Client::new(user.trim(), &[], random), stream }
    }

    fn flush(&mut self) {
        let output = std::mem::take(self.client.output());
        self.stream.write_all(&output).unwrap();
    }

    fn event(&mut self) -> Result<Event, Error> {
        loop {
            if let Some(event) = self.client.next()? {
                return Ok(event);
            }
            self.flush();
            let mut buf = [0; 5000];
            let count = self.stream.read(&mut buf).unwrap();
            assert!(count > 0, "connection closed");
            self.client.feed(&buf[..count]);
        }
    }

    fn sign_in(server: &Server) -> Self {
        let mut this = Self::new(server.port);
        let Event::HostKey(key) = this.event().unwrap() else { panic!() };
        let public = std::fs::read_to_string(server.dir.join("host.pub")).unwrap();
        let stored = format!("host {public}");
        assert_eq!(known_hosts::find(&stored, "host", &key), known_hosts::Known::Yes);
        this.client.accept().unwrap();
        let Event::SignIn { methods, partial: false } = this.event().unwrap() else { panic!() };
        assert_eq!(methods, ["publickey"]);
        // A key the server does not know, then the right one.
        this.client.key(&KeyPair::generate("", random).unwrap()).unwrap();
        assert!(matches!(this.event().unwrap(), Event::SignIn { .. }));
        this.client.key(&server.key).unwrap();
        assert_eq!(this.event().unwrap(), Event::SignedIn);
        this
    }

    /// Runs a program with this input: output, errors, exit code.
    fn run(&mut self, command: &str, mut input: &[u8], rekey: bool) -> (Vec<u8>, Vec<u8>, Option<u32>) {
        let id = self.client.open().unwrap();
        assert_eq!(self.event().unwrap(), Event::Opened(id));
        self.client.exec(id, command).unwrap();
        assert_eq!(self.event().unwrap(), Event::Done(id));
        let (mut out, mut errors, mut code, mut events) = (Vec::new(), Vec::new(), None, 0);
        loop {
            let count = self.client.write(id, input).unwrap();
            input = &input[count..];
            if input.is_empty() {
                self.client.eof(id).unwrap();
            }
            events += 1;
            if rekey && events % 50 == 0 {
                self.client.rekey().unwrap();
            }
            self.flush();
            match self.event().unwrap() {
                Event::Data(_, data) => out.extend(data),
                Event::Errors(_, data) => errors.extend(data),
                Event::Exit(_, value) => code = Some(value),
                Event::Closed(_) => return (out, errors, code),
                Event::Eof(_) => {}
                other => panic!("{other:?}"),
            }
        }
    }
}

#[test]
fn programs() {
    let kinds: [&[&str]; 3] = [&["ed25519"], &["ecdsa", "-b", "256"], &["rsa", "-b", "2048"]];
    for (host_key, cipher) in kinds.iter().zip(["aes256-gcm@openssh.com", "chacha20-poly1305@openssh.com", "aes256-gcm@openssh.com"]) {
        let Some(server) = server(host_key[0], host_key, &format!("Ciphers {cipher}")) else { return };
        let mut connection = Connection::sign_in(&server);
        let (out, errors, code) = connection.run("cat; echo wrong >&2; exit 7", b"hello", false);
        assert_eq!((&out[..], &errors[..], code), (&b"hello"[..], &b"wrong\n"[..], Some(7)));
        // A second one in the same connection
        assert_eq!(connection.run("echo two", b"", false).0, b"two\n");
        connection.client.disconnect().unwrap();
        connection.flush();
    }
}

#[test]
fn large_transfer_with_new_keys() {
    // The server changes the keys after 1 MiB, the client now and then too.
    let Some(server) = server("large", &["ed25519"], "RekeyLimit 1M") else { return };
    let mut connection = Connection::sign_in(&server);
    // Works without waiting for the server's output, which is only a sum.
    let input: Vec<u8> = (0..12_000_000u32).map(|i| (i * 7 / 5) as u8).collect();
    let start = std::time::Instant::now();
    let (out, _, code) = connection.run("sha256sum", &[], false);
    assert!(out.starts_with(b"e3b0c442") && code == Some(0));
    let (out, _, code) = connection.run("head -c 12000000 /dev/zero | tr '\\0' x", &[], true);
    assert_eq!((out.len(), code), (12_000_000, Some(0)));
    assert!(out.iter().all(|byte| *byte == b'x'));
    let (out, _, code) = connection.run("cat", &input, true);
    assert!(out == input && code == Some(0));
    eprintln!("36 MB in {:?}", start.elapsed());
}

#[test]
fn terminal() {
    let Some(server) = server("terminal", &["ed25519"], "") else { return };
    let mut connection = Connection::sign_in(&server);
    let id = connection.client.open().unwrap();
    assert_eq!(connection.event().unwrap(), Event::Opened(id));
    connection.client.terminal(id, "xterm-256color", 91, 23).unwrap();
    connection.client.exec(id, "stty size; echo $TERM; read x; stty size").unwrap();
    let mut out = String::new();
    let mut resized = false;
    loop {
        match connection.event().unwrap() {
            Event::Data(_, data) => out += &String::from_utf8(data).unwrap(),
            Event::Closed(_) => break,
            _ => {}
        }
        if !resized && out.contains("xterm-256color") {
            resized = true;
            connection.client.resize(id, 100, 40).unwrap();
            connection.client.write(id, b"\r").unwrap();
        }
    }
    assert!(out.contains("23 91") && out.contains("40 100"), "{out:?}");
}

#[test]
fn no_common_method() {
    let Some(server) = server("old", &["ed25519"], "Ciphers aes128-ctr") else { return };
    assert_eq!(Connection::new(server.port).event(), Err(Error::NoCommon("encryption")));
}
