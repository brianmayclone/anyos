//! Carries saved games between the game and files the player chooses.

use alloc::vec;

use anyos_std::fs::{self, Read};

use libanysky::play::parcel::{Parcel, Reply, KIND, LARGEST};
use libanysky::words::t;
use libanyui_client as ui;

/// Waits for the player. The window goes on meanwhile, so nothing of the game
/// may be borrowed here.
pub fn carry(parcel: Parcel, window: u32) -> Reply {
    let types = [("anySky", KIND), (t("Alle Dateien"), "")];
    let (save, name) = match &parcel {
        Parcel::Send { name, .. } => (true, name.as_str()),
        Parcel::Fetch => (false, ""),
    };
    let panel = ui::FilePanel { owner: window, files: true, save, name, title: parcel.title(), types: &types, first_type: 1, complete: save, ..Default::default() };
    let Some(path) = panel.run().pop() else { return Reply::Cancelled };
    match parcel {
        Parcel::Send { data, .. } => fs::write_bytes(&path, &data).map_or(Reply::Failed, |()| Reply::Sent(path.rsplit('/').next().unwrap_or(&path).into())),
        Parcel::Fetch => {
            let Ok(mut file) = fs::File::open(&path) else { return Reply::Failed };
            let Some(size) = file.metadata().ok().map(|m| m[1] as usize).filter(|n| *n as u64 <= LARGEST) else { return Reply::Failed };
            let (mut data, mut at) = (vec![0; size], 0);
            while at < size {
                match file.read(&mut data[at..]) {
                    Ok(0) | Err(_) => return Reply::Failed,
                    Ok(n) => at += n,
                }
            }
            Reply::Fetched(data)
        }
    }
}
