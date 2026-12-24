//! anyOS Studio was called anyOS Code. An update adds the new program but
//! cannot remove the old one. Runs before login, when nobody uses either.

use crate::retire_asl::{directory, metadata, regular_size, stock_file};
use anyos_std::{fs, println};

const OLD: &str = "/Applications/anyOS Code.app";
/// Out of sight of all lists of programs. A deletion that was interrupted
/// goes on from here with the next start.
const LEAVING: &str = "/System/.retired-code";

/// The bundle belongs to anyOS and its program is there.
fn complete(bundle: &str, name: &str) -> Result<bool, ()> {
    if !directory(bundle)? || regular_size(&anyos_std::format!("{bundle}/{name}"))?.unwrap_or(0) == 0 {
        return Ok(false);
    }
    stock_file(&anyos_std::format!("{bundle}/Info.conf"), 4096, |data| {
        core::str::from_utf8(data).is_ok_and(|info| {
            let has = |key: &str, value: &str| {
                let mut found = info.lines().filter_map(|line| line.trim().strip_prefix(key));
                found.next() == Some(value) && found.next().is_none()
            };
            has("id=", "com.anyos.code") && has("exec=", name)
        })
    })
}

fn retire() -> Result<(), ()> {
    if metadata(LEAVING)?.is_none() {
        // Nothing is written if there is no old program.
        if metadata(OLD)?.is_none()
            || !complete("/Applications/anyOS Studio.app", "anyOS Studio")?
            || !complete(OLD, "anyOS Code")?
        {
            return Ok(());
        }
        if fs::rename(OLD, LEAVING) != 0 {
            return Err(());
        }
    }
    if !fs::remove_tree(LEAVING) {
        return Err(());
    }
    fs::sync();
    println!("init: anyOS Code was replaced by anyOS Studio");
    Ok(())
}

pub fn migrate(recovering: bool) {
    if !recovering && retire().is_err() {
        println!("init: the old anyOS Code is still there, retrying on next boot");
    }
}
