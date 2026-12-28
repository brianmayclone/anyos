//! Builds and signs drivers for visits of Remote Driver Assistance. A process
//! of its own, because only it can read the key. The desk asks it over a Unix
//! socket, one request for each connection. It takes sources, never a finished
//! driver, and decides by itself what it signs.
extern crate alloc;

mod build;
mod rules;

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{fs::PermissionsExt, net::{UnixListener, UnixStream}},
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

use serde_json::{json, Value};

use build::{hex, Builder};
use rules::Wanted;

const USAGE: &str = "assistsign --key FILE --project FOLDER --socket FILE --work FOLDER

  --key      private key for drivers of visits (PEM, RSA with 3072 bits), or
             FILE.cred, encrypted with systemd-creds under the name
             anyos-visit-driver
  --project  checkout of anyOS, for the header of the tester's version
  --socket   where the desk asks, readable only for this user
  --work     folder for building, and for the sources of all that was signed";

/// Longest request.
const MOST: u64 = 4 << 20;
/// Signatures for one visit. Many devices need many attempts.
const EACH: u32 = 400;

struct Signer {
    /// Only in memory, and in the pipe to openssl.
    key: Vec<u8>,
    /// The text that is being signed. It is no secret.
    text: PathBuf,
    builder: Builder,
    count: HashMap<String, u32>,
}

impl Signer {
    fn sign(&self, text: &[u8]) -> Result<Vec<u8>, String> {
        std::fs::write(&self.text, text).map_err(|e| e.to_string())?;
        let mut child = Command::new("openssl")
            .args(["dgst", "-sha256", "-sign", "/dev/stdin"])
            .arg(&self.text)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("openssl: {e}"))?;
        child.stdin.take().unwrap().write_all(&self.key).map_err(|e| e.to_string())?;
        let done = child.wait_with_output().map_err(|e| e.to_string())?;
        if done.status.success() && done.stdout.len() == 384 { Ok(done.stdout) } else { Err("The key cannot sign".into()) }
    }

    fn answer(&mut self, asked: &Value) -> Result<Value, String> {
        let wanted = Wanted::read(asked)?;
        let visit = hex(&wanted.visit);
        let count = self.count.entry(visit.clone()).or_default();
        if *count >= EACH {
            return Err("Enough was signed for this visit".into());
        }
        *count += 1;
        let number = *count;
        let built = self.builder.build(&wanted)?;
        rules::services(&built.file)?;
        // Only what was tried there, byte for byte.
        if wanted.stay.is_some() && !self.builder.signed(&visit, &wanted.tried(built.sum)?) {
            return Err("This driver was not tried in this start of the visit as it is now".into());
        }
        let permit = wanted.permit(built.sum)?;
        // Kept before the signature exists, so that none is without its sources.
        self.builder.keep(&visit, number, &wanted, &permit).map_err(|e| format!("The sources could not be kept: {e}"))?;
        let signature = self.sign(permit.as_bytes())?;
        // Nobody has to listen.
        let _ = writeln!(std::io::stdout(), "signed {}{} for {:04x}:{:04x}, visit {}, number {number}", wanted.name, if wanted.stay.is_some() { " to stay" } else { "" }, wanted.vendor, wanted.device, &visit[..8]);
        Ok(json!({ "permit": permit, "signature": hex(&signature), "driver": hex(&built.file), "notes": built.notes }))
    }

    fn serve(&mut self, stream: UnixStream) -> std::io::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.set_write_timeout(Some(Duration::from_secs(10)))?;
        let mut line = String::new();
        BufReader::new((&stream).take(MOST)).read_line(&mut line)?;
        let asked: Value = serde_json::from_str(&line).unwrap_or_default();
        let answer = self.answer(&asked).unwrap_or_else(|why| json!({ "error": why }));
        (&stream).write_all(format!("{answer}\n").as_bytes())
    }
}

fn key(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let mode = std::fs::metadata(path).map_err(|e| format!("The key cannot be read: {e}"))?.permissions().mode();
    if mode & 0o077 != 0 {
        return Err("Others can read the key".into());
    }
    if path.extension().is_none_or(|e| e != "cred") {
        return std::fs::read(path).map_err(|e| format!("The key cannot be read: {e}"));
    }
    let done = Command::new("systemd-creds").args(["decrypt", "--user", "--name=anyos-visit-driver"]).arg(path).arg("-").output();
    let done = done.map_err(|e| format!("systemd-creds: {e}"))?;
    if done.status.success() { Ok(done.stdout) } else { Err("The key cannot be decrypted".into()) }
}

fn start() -> Result<(), String> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let need = |name: &str| {
        let value = arguments.iter().position(|a| a == name).and_then(|i| arguments.get(i + 1));
        value.and_then(|v| std::path::absolute(v).ok()).ok_or(USAGE.to_string())
    };
    let (key, socket, work) = (key(&need("--key")?)?, need("--socket")?, need("--work")?);
    let builder = Builder::new(need("--project")?, work.clone())?;
    let mut signer = Signer { key, text: work.join("to-sign"), builder, count: HashMap::new() };
    signer.sign(b"test")?;
    if UnixStream::connect(&socket).is_ok() {
        return Err("The signer runs already".into());
    }
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).map_err(|e| format!("{}: {e}", socket.display()))?;
    std::fs::set_permissions(&socket, PermissionsExt::from_mode(0o600)).map_err(|e| e.to_string())?;
    println!("ready");
    for stream in listener.incoming().flatten() {
        if let Err(e) = signer.serve(stream) {
            eprintln!("{e}");
        }
    }
    Ok(())
}

fn main() {
    if let Err(why) = start() {
        eprintln!("{why}");
        std::process::exit(1);
    }
}
