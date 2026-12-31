//! What older versions installed for Windows programs gets the owner and the
//! rights that it has today.
use crate::rootfs::path_exists;
use anyos_std::{fs, log_warn, println, process};

/// Only the system may do this, at every start.
pub(crate) fn take_over() {
    adopt();
    close();
}

pub(crate) fn finished() -> bool {
    path_exists(ADOPTED) && path_exists(CLOSED)
}

/// After a repair
pub(crate) fn look_again() {
    fs::unlink(ADOPTED);
}

/// All older installations were looked through. Only administrators change this folder.
const ADOPTED: &str = "/System/var/wxe/db/adopted";

/// Files that installations closed for others while they still ran as root.
/// Services update them with an account of their own. A large installation
/// takes a while, so this is only done until it is complete. What is closed
/// later gets the right owner at once. After `wxe repair` it is done again, for
/// example for a restored backup.
fn adopt() {
    if path_exists(ADOPTED) {
        return;
    }
    let started = anyos_std::sys::uptime_ms();
    match process::wxe_adopt() {
        None => log_warn!("wxe: the files of older installations keep their owner"),
        Some([changed, linked, unread]) => {
            if unread == 0 && fs::write_bytes(ADOPTED, b"1\n").is_err() {
                log_warn!("wxe: the next start looks through the installations again");
            }
            if changed + linked + unread == 0 {
                return;
            }
            let seconds = anyos_std::sys::uptime_ms().wrapping_sub(started) / 1000;
            println!("[OK]\twxe: {} files of older installations belong to {} now, after {} s", changed, "windows-setup", seconds);
            if linked + unread != 0 {
                log_warn!("wxe: {} files with several names and {} folders stay as they are", linked, unread);
            }
        }
    }
}

/// The programs of older versions were closed. That is done only once: what
/// somebody opens later stays open.
const CLOSED: &str = "/System/var/wxe/db/programs-closed";

/// In older versions every account could change the programs of all others.
/// After a power failure the next start goes on with what is left.
fn close() {
    if path_exists(CLOSED) {
        return;
    }
    let Some([changed, linked, open]) = process::wxe_close_programs() else {
        log_warn!("wxe: the programs of older versions stay open, the next start tries again");
        return;
    };
    fs::sync();
    if fs::write_bytes(CLOSED, b"1\n").is_err() {
        log_warn!("wxe: the next start looks through the programs again");
    }
    if changed + linked + open != 0 {
        println!("[OK]\twxe: {} files of programs closed, {} with several names and {} programs stay open", changed, linked, open);
    }
}
