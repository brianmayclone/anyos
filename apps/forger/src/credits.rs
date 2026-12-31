//! Who and what made the game, as a list. The page about the game shows it,
//! and the end of the campaign can let the same lines roll by.

use alloc::vec::Vec;
use anyos_std::i18n::t;

use crate::render::enlarge;

pub enum Line {
    Head(&'static str),
    Text(&'static str),
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Every line in the language of the player.
pub fn lines() -> Vec<Line> {
    let mut all = Vec::new();
    for (head, text) in [
        ("Game", "Made by the anyOS contributors. Free software with the MIT license."),
        ("Voices", "Made with artificial intelligence by ElevenLabs. None of them belongs to a real person."),
        ("Typeface", "Inter by The Inter Project Authors, with the SIL Open Font License."),
        ("Smooth edges", "SMAA by Jorge Jimenez, Jose I. Echevarria, Belen Masia, Fernando Navarro and Diego Gutierrez. FidelityFX Super Resolution by AMD. Both with the MIT license."),
    ] {
        all.push(Line::Head(t(head)));
        all.push(Line::Text(t(text)));
    }
    // What the graphics card brings along names itself, in its own words.
    if let Some(maker) = enlarge::maker() {
        all.push(Line::Head(t("Graphics")));
        all.extend(maker.about.iter().copied().map(Line::Text));
    }
    all
}
