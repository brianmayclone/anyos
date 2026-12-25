//! Paints the materials of Forger while anyOS is built, so the game only has
//! to load them. Usage: forger-textures FOLDER
#![allow(dead_code)]
extern crate alloc;

#[path = "../../apps/forger/src/block.rs"]
mod block;
#[path = "../../apps/forger/src/logo.rs"]
mod logo;
#[path = "../../apps/forger/src/math.rs"]
mod math;
#[path = "../../apps/forger/src/textures.rs"]
mod textures;

use textures::store;

fn main() -> std::io::Result<()> {
    let folder = std::path::PathBuf::from(std::env::args_os().nth(1).expect("usage: forger-textures FOLDER"));
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join(store::SMALL), store::pack_small())?;
    std::fs::write(folder.join(logo::FILE), logo::pack(&logo::both(&textures::generate_atlas())))?;
    let large = store::paint_large();
    std::fs::write(folder.join(store::COARSE), store::pack_coarse(&large))?;
    for (name, picture) in store::LARGE.iter().zip(&large) {
        std::fs::write(folder.join(name), store::pack(&[picture]))?;
    }
    Ok(())
}
