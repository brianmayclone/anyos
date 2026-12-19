//! Dedicated trusted anyOS side of the AXE app data channel. Only ciphertext
//! may reach disk. Bind the release and the caller's UID as associated data.
use super::{info, path, publish, read, Result, TWO_FAS};
use anyos_std::{format, fs, ipc, println, process, sys, vec, String, Vec};
use libkeyring::{Error, Keyring};
use libtls::crypto::gcm::AesGcm;

const KEY: &str = "org.anyos.axe.com.twofasapp.profile.v1";
const MAX: usize = 9 << 20;
const HEADER: usize = 28;
fn erase(bytes: &mut [u8]) {
    for b in bytes {
        unsafe { core::ptr::write_volatile(b, 0) }
    }
}
pub(crate) fn remove(dir: &str) -> Result<()> {
    let path = format!("{dir}/AXEStore2.dat");
    if info(&path).is_some() {
        let mut keyring = Keyring::connect().map_err(|_| "Keyring unavailable")?;
        if fs::unlink(&path) != 0 {
            return Err("Cannot remove 2FAS data");
        }
        keyring.delete(KEY).map_err(|_| "Cannot remove 2FAS key")?;
    }
    Ok(())
}
pub(crate) struct Profile {
    _guard: fs::File,
    path: String,
    aad: Vec<u8>,
    key: [u8; 32],
    bytes: Vec<u8>,
}
impl Drop for Profile {
    fn drop(&mut self) {
        erase(&mut self.key);
        erase(&mut self.bytes);
    }
}
impl Profile {
    pub fn open(dir: &str) -> Result<Self> {
        let guard = fs::File::open_with(&path(dir, TWO_FAS), fs::O_EXLOCK)
            .map_err(|_| "2FAS already running")?;
        let mut profile = Profile {
            _guard: guard,
            path: format!("{dir}/AXEStore2.dat"),
            aad: format!("AXE-v1/{}/{}", process::getuid(), TWO_FAS).into_bytes(),
            key: [0; 32],
            bytes: Vec::new(),
        };
        profile
            .aad
            .extend_from_slice(crate::repo::original().digest.as_bytes());
        let exists = info(&profile.path).is_some();
        let mut keyring = Keyring::connect().map_err(|_| "Keyring unavailable")?;
        match keyring.load(KEY) {
            Ok(mut secret) if secret.len() == 32 => {
                profile.key.copy_from_slice(&secret);
                erase(&mut secret);
            }
            Err(Error::NotFound) if !exists => {
                if !sys::random_strong(&mut profile.key) {
                    return Err("No secure random source");
                }
                keyring
                    .store(KEY, &profile.key)
                    .map_err(|_| "Keyring write failed")?;
                let mut check = keyring.load(KEY).map_err(|_| "Keyring read failed")?;
                let valid = check == profile.key;
                erase(&mut check);
                if !valid {
                    return Err("Keyring check failed");
                }
            }
            _ => return Err("Cannot unlock 2FAS profile"),
        }
        if exists {
            let mut stored = read(&profile.path, MAX + HEADER)?;
            if stored.len() <= HEADER {
                return Err("Truncated 2FAS profile");
            }
            let (head, body) = stored.split_at_mut(HEADER);
            let aes = AesGcm::new_256(&profile.key);
            if !aes.decrypt(
                head[..12].try_into().unwrap(),
                &profile.aad,
                body,
                head[12..].try_into().unwrap(),
            ) {
                return Err("2FAS profile authentication failed");
            }
            profile.bytes.extend_from_slice(body);
            println!("AXE_PROFILE_AUTHENTICATED");
            erase(body);
        }
        Ok(profile)
    }
    pub fn restore(&mut self, pipes: &process::AxeProfile) -> Result<()> {
        let size = (self.bytes.len() as u32).to_le_bytes();
        for mut buf in [&size[..], self.bytes.as_slice()] {
            while !buf.is_empty() {
                let n = fs::write(pipes.restore, &buf[..buf.len().min(4096)]) as usize;
                if n == 0 || n > buf.len() {
                    return Err("2FAS restore failed");
                }
                buf = &buf[n..];
            }
        }
        erase(&mut self.bytes);
        self.bytes.clear();
        Ok(())
    }
    pub fn receive(&mut self, pipes: &process::AxeProfile) -> Result<()> {
        for _ in 0..64 {
            let n = ipc::pipe_bytes_available_fd(pipes.save);
            if n == 0 || n >= u32::MAX - 1 {
                break;
            }
            let n = (n as usize).min(65536);
            if self.bytes.len() + n > MAX + 4 {
                return Err("2FAS profile too large");
            }
            let start = self.bytes.len();
            self.bytes.resize(start + n, 0);
            let got = fs::read(pipes.save, &mut self.bytes[start..]) as usize;
            if got == 0 || got > n {
                return Err("2FAS profile read failed");
            }
            self.bytes.truncate(start + got);
        }
        Ok(())
    }
    pub fn save(mut self, pipes: &process::AxeProfile) -> Result<()> {
        self.receive(pipes)?;
        if self.bytes.len() <= 4
            || u32::from_le_bytes(self.bytes[..4].try_into().unwrap()) as usize
                != self.bytes.len() - 4
        {
            return Err("Incomplete 2FAS save");
        }
        let mut nonce = [0u8; 12];
        if !sys::random_strong(&mut nonce) {
            return Err("No secure random source");
        }
        let mut tag = [0u8; 16];
        AesGcm::new_256(&self.key).encrypt(&nonce, &self.aad, &mut self.bytes[4..], &mut tag);
        let mut stored = vec![0; HEADER];
        stored[..12].copy_from_slice(&nonce);
        stored[12..].copy_from_slice(&tag);
        stored.extend_from_slice(&self.bytes[4..]);
        publish(&self.path, &stored)?;
        println!("AXE_PROFILE_SAVED");
        Ok(())
    }
}
