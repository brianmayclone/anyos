//! Whose voice reads which words, and the name of the recording. It is made
//! of the speaker and the words as they stand on the picture, so a text that
//! was changed later is silent instead of wrong.

/// The voice of somebody who has no part in the story. Everybody keeps
/// theirs, and there are fewer voices than people.
pub fn villager(name: &str) -> &'static str {
    match name {
        "Elske" | "Ida" | "Lene" | "Nele" | "Sunna" => "Woman",
        "Alma" | "Frida" | "Wanda" | "Tilda" | "Greta" => "OldWoman",
        "Veit" | "Bjarne" | "Arvid" | "Piet" => "OldMan",
        _ => "Man",
    }
}

/// FNV-1a of speaker and words. `tools/forger-voices` does the same.
pub fn key(speaker: &str, words: &str) -> u64 {
    let all = speaker.bytes().chain([b'\n']).chain(words.bytes());
    all.fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01B3))
}

/// Milliseconds an Ogg file at 48 kHz lasts: its last page says how many
/// samples there are.
pub fn lasts(ogg: &[u8]) -> Option<u32> {
    let page = ogg.windows(4).rposition(|w| w == b"OggS")?;
    let samples = u64::from_le_bytes(ogg.get(page + 6..page + 14)?.try_into().ok()?);
    u32::try_from(samples / 48).ok()
}
