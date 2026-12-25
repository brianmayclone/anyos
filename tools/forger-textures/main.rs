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

const THREADS: usize = 4;

fn main() -> std::io::Result<()> {
    let folder = std::path::PathBuf::from(std::env::args_os().nth(1).expect("usage: forger-textures FOLDER"));
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join(store::SMALL), store::pack_small())?;
    std::fs::write(folder.join(logo::FILE), logo::pack(&logo::both(&textures::generate_atlas())))?;
    // Every material on its own, a few at a time.
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new(vec![[vec![], vec![]]; textures::TILE_COUNT]);
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| loop {
                let id = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if id >= textures::TILE_COUNT {
                    break;
                }
                let material = store::squeezed(id);
                done.lock().unwrap()[id] = material;
            });
        }
    });
    let [colors, slopes, coarse] = store::pack_layers(&done.into_inner().unwrap());
    for (name, file) in store::LAYERS.into_iter().chain([store::COARSE]).zip([colors, slopes, coarse]) {
        std::fs::write(folder.join(name), file)?;
    }
    Ok(())
}
