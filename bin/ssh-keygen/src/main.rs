//! ssh-keygen: creates a key for signing in without a password.

#![no_std]
#![no_main]

use anyos_std::{args, env, format, fs, process, sys, users, String};
use libssh::keys::{fingerprint, KeyPair};
use libssh::terminal::{ask, folder, show, write_private};

anyos_std::entry!(main);

const USAGE: &str = "ssh-keygen - Create a key for signing in with ssh\n\n\
Usage: ssh-keygen [-t ed25519] [-f FILE] [-C COMMENT] [-N PASSPHRASE]\n\n\
Options:\n\
  -f FILE        File of the private key, ~/.ssh/id_ed25519 by default\n\
  -C COMMENT     Text at the end of the public key\n\
  -N PASSPHRASE  Passphrase instead of asking\n";

fn main() -> u32 {
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = process::args(&mut buf);
    if raw.trim() == "--help" {
        anyos_std::print!("{}", USAGE);
        return 0;
    }
    match create(raw) {
        Ok(()) => 0,
        Err(error) => {
            show(&format!("ssh-keygen: {error}\n"));
            1
        }
    }
}

fn create(raw: &str) -> Result<(), String> {
    let tokens = args::tokenize(raw);
    let mut tokens = tokens.iter();
    let (mut path, mut comment, mut passphrase) = (format!("{}/id_ed25519", folder()), None, None);
    while let Some(token) = tokens.next() {
        let value = tokens.next().ok_or(USAGE)?;
        match &token[..] {
            "-f" => path = value.clone(),
            "-C" => comment = Some(value.clone()),
            "-N" => passphrase = Some(value.clone()),
            "-t" if value == "ed25519" => {}
            "-t" => return Err("only keys of the type ed25519 are supported".into()),
            _ => return Err(USAGE.into()),
        }
    }
    if fs::stat(&path, &mut [0; 7]) == 0 {
        let answer = ask(&format!("{path} exists. Replacing it cannot be undone. Replace? (yes/no) "));
        if answer.as_deref().map(str::trim) != Some("yes") {
            return Err("nothing was changed".into());
        }
    }
    let passphrase = match passphrase {
        Some(passphrase) => passphrase,
        None => {
            let first = users::read_password("Passphrase (empty for none): ").ok_or("cancelled")?;
            if users::read_password("Repeat the passphrase: ").ok_or("cancelled")? != first {
                return Err("the passphrases do not match".into());
            }
            first
        }
    };
    let comment = comment.unwrap_or_else(|| {
        let mut buf = [0; 64];
        let user = match process::getusername(process::getuid(), &mut buf) {
            n @ 1..=64 => String::from_utf8_lossy(&buf[..n as usize]).into_owned(),
            _ => String::from("user"),
        };
        let mut buf = [0; 64];
        let host = match env::get("HOSTNAME", &mut buf) {
            n @ 1..=64 => String::from_utf8_lossy(&buf[..n as usize]).into_owned(),
            _ => String::from("anyOS"),
        };
        format!("{user}@{host}")
    });
    let key = KeyPair::generate(&comment, sys::random_strong).ok_or("no random numbers available")?;
    let text = key.to_file(&passphrase, sys::random_strong).ok_or("no random numbers available")?;
    if !write_private(&path, &text) {
        return Err(format!("cannot write {path}"));
    }
    fs::write_bytes(&format!("{path}.pub"), key.public_line().as_bytes()).map_err(|_| format!("cannot write {path}.pub"))?;
    anyos_std::println!("Private key: {path}\nPublic key:  {path}.pub\nFingerprint: {}", fingerprint(&key.public_blob()));
    anyos_std::println!("\nAdd this line to ~/.ssh/authorized_keys on the server:\n{}", key.public_line().trim_end());
    Ok(())
}
