//! Only independently signed, version-locked libGDX APKs can start this runner.
use super::*;

struct Library {
    member: &'static str,
    file: &'static str,
    size: usize,
    digest: &'static str,
}
pub(crate) struct Game {
    pub id: &'static str,
    pub profile: &'static str,
    pub title: &'static str,
    pub window: &'static str,
    pub version: &'static str,
    size: usize,
    digest: &'static str,
    signer: &'static str,
    libraries: &'static [Library],
}
const GDX: &str = "lib/x86_64/libgdx.so";
const FONT: &str = "lib/x86_64/libgdx-freetype.so";
const GDX_DIGEST: &str = "6b8527a3c338cbf9515462ca5fd3ba1a14ef1f92ad94161e1442eb94270653ca";
// These exact sizes and digests cover Intel binaries only. ARM apps use
// the general installer until matching signed profiles are available.
#[cfg(target_arch = "aarch64")]
const GAMES: &[Game] = &[];
#[cfg(not(target_arch = "aarch64"))]
const GAMES: &[Game] = &[
    Game {
        id: "com.unciv.app",
        profile: "org.anyos.axe.fdroid.unciv",
        title: "Unciv",
        window: "Unciv · AXE (session only)",
        version: "5.0.6",
        size: 27_662_625,
        digest: "fa1b429b5ac3c9698e32c3ab284670aab6ad5ded01e52d047a7fe05ebe1ba71f",
        signer: "cd16e386469f23988fc9cdeca01bfefbd0deaed13a4907bce76e91acc9662c68",
        libraries: &[Library {
            member: GDX,
            file: "AXEStore3.so",
            size: 193_008,
            digest: GDX_DIGEST,
        }],
    },
    Game {
        id: "de.sesu8642.feudaltactics",
        profile: "org.anyos.axe.fdroid.feudal",
        title: "Feudal Tactics",
        window: "Feudal Tactics · AXE (session only)",
        version: "1.5.5",
        size: 9_855_266,
        digest: "29936ee82d344022fb11d2317aba54e8b9ea1a88987c45c882165664abcb9d9e",
        signer: "71e7d6c60f79446fca877e9a5c7a948027b925c4f5ae693c26315f7944a1c1d2",
        libraries: &[
            Library {
                member: GDX,
                file: "AXEStore4.so",
                size: 193_008,
                digest: "5a4c83c5c2dae70aadbd6ed81e023fe7562b9b29927e10ae6fa399f7c12238fd",
            },
            Library {
                member: FONT,
                file: "AXEStore4-freetype.so",
                size: 888_928,
                digest: "2d5c92f093aace92c13ae0ee1369c7f3cda325454582178dd8c1936784e34654",
            },
        ],
    },
    Game {
        id: "com.shatteredpixel.shatteredpixeldungeon",
        profile: "org.anyos.axe.fdroid.shattered",
        title: "Shattered Pixel Dungeon",
        window: "Shattered Pixel Dungeon · AXE",
        version: "4.0.3",
        size: 30_517_605,
        digest: "15b20936887ecd3f3a1895cc890da9e73180ffd6c1dc726d7f9f8aef658f5cbd",
        signer: "92a8d7a96447565aed749b12b03251842d65a7354ba67dc2443f4224d772f61c",
        libraries: &[
            Library {
                member: GDX,
                file: "AXEStore5.so",
                size: 193_008,
                digest: GDX_DIGEST,
            },
            Library {
                member: FONT,
                file: "AXEStore5-freetype.so",
                size: 910_952,
                digest: "7194bab4ed6b2a9d4e4cb1d3d539b48bf3130b60679f6076166bad380ca9f597",
            },
        ],
    },
];

pub fn find(id: &str) -> Option<&'static Game> {
    GAMES.iter().find(|g| g.id == id)
}
pub fn by_profile(profile: &str) -> Option<&'static Game> {
    GAMES.iter().find(|g| g.profile == profile)
}

impl Game {
    pub fn ready(&self) -> bool {
        runtime_ready(self.profile)
            && libaxe::probe("/System/axe/system/lib64/libstdc++.so") == Some(true)
            && libaxe::probe("/System/axe/system/lib64/libsoundpool.so") == Some(true)
    }
    pub fn accepts(&self, size: usize, digest: &str, signer: &str) -> bool {
        self.size == size && self.digest == digest && self.signer == signer && self.ready()
    }
    pub fn prepare(&self, dir: &str) -> Result<()> {
        let bytes = read(&path(dir, self.id), self.size)?;
        let checked = repo::verify_identity(bytes, self.id, self.digest, self.signer)?;
        let zip = libzip::zip::ZipReader::parse(checked).ok_or("Invalid signed APK")?;
        for lib in self.libraries {
            let file = format!("{dir}/{}", lib.file);
            if let Some(s) = info(&file) {
                if s[0] != 0 || s[2] & 1 != 0 {
                    return Err("Invalid game library path");
                }
                if read(&file, lib.size).is_ok_and(|data| repo::hex(&sha256(&data)) == lib.digest) {
                    continue;
                }
            }
            let library = repo::member(&zip, lib.member, lib.size).ok_or("Invalid game library")?;
            if repo::hex(&sha256(&library)) != lib.digest {
                return Err("Invalid game library digest");
            }
            publish(&file, &library)?;
        }
        Ok(())
    }
    pub fn remove(&self, dir: &str) -> Result<()> {
        for lib in self.libraries {
            let file = format!("{dir}/{}", lib.file);
            if info(&file).is_some() && fs::unlink(&file) != 0 {
                return Err("Cannot remove game library");
            }
        }
        Ok(())
    }
}
