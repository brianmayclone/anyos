//! The key for the kept translation of a program. It lies in the anyOS keyring,
//! which gives it to `mxe` only. The program gets it over a socket that takes
//! none but the processes this `mxe` has started, never in its environment,
//! which others of the user can read. `system/mxe/runtime/src/code_key.rs` is
//! the other side.
use anyos_std::{format, net::LxeStream, process, sys, String};
use libkeyring::records::{self, Records};

const SIZE: usize = 32;

pub struct Keys {
    listener: LxeStream,
    folder: String,
    /// Asked for by the first process that wants it.
    key: Option<Option<[u8; SIZE]>>,
}

impl Keys {
    /// And the name for the program. None if nothing is kept for it.
    pub fn listen(program: &str) -> Option<(Self, String)> {
        let folder = records::folder("mxe-code", crate::secrets::installed(program)?);
        let name = format!("@mxe-{}-code", process::getpid());
        Some((Self { listener: LxeStream::listen(&name).ok()?, folder, key: None }, name))
    }

    pub fn tend(&mut self) {
        while let Ok(Some(stream)) = self.listener.accept() {
            let folder = &self.folder;
            // Without a key the end of the connection is the answer.
            if let Some(key) = self.key.get_or_insert_with(|| load(folder, &mut libkeyring::System)) {
                stream.write(key);
            }
        }
    }
}

/// Every account has its own, as every account has its own keyring.
fn load(folder: &str, records: &mut impl Records) -> Option<[u8; SIZE]> {
    let name = format!("{folder}/key");
    if let Some(key) = records.load(&name).ok()? {
        if let Ok(key) = key.try_into() {
            return Some(key);
        }
    }
    let mut key = [0; SIZE];
    if !sys::random_strong(&mut key) {
        return None;
    }
    records.store(&name, &key).ok()?;
    Some(key)
}
