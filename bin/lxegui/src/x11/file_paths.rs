//! Translate a whole desktop list or refuse it. A partial list would make
//! the sender believe that a different set of files had been accepted.
use alloc::vec::Vec;
use anyos_std::user_dirs::{self, linux, Account};

pub(super) fn to_linux(paths: &[u8]) -> Option<Vec<u8>> {
    translate(paths, &user_dirs::account()?)
}

fn translate(paths: &[u8], user: &Account) -> Option<Vec<u8>> {
    if paths.len() > 65536 {
        return None;
    }
    let mut names = Vec::new();
    for path in paths.strip_suffix(&[0])?.split(|&b| b == 0) {
        let local = linux::shown(core::str::from_utf8(path).ok()?, user)?;
        if names.len() + local.len() >= 65536 {
            return None;
        }
        names.extend_from_slice(local.as_bytes());
        names.push(0);
    }
    let mut list = alloc::vec![0; 65536];
    let len = libdesktop::uri_list::encode(&names, &mut list)?;
    list.truncate(len);
    Some(list)
}
