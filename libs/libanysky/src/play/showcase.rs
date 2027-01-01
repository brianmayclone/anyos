//! A game to try everything in. Whoever holds Alt on the start screen and
//! types the name of the game gets a new saved game where all isles are
//! settled and every building works.

use super::session::Session;
use crate::rules::save;
use crate::view::plates::INK;

const WORD: &str = "anysky";
/// Made with `anysky-host`, see the step `showcase`.
static ISLES: &[u8] = include_bytes!("showcase.save");

impl Session {
    /// One letter with Alt held.
    pub(super) fn spell(&mut self, c: char) {
        let at = |n: usize| WORD.as_bytes().get(n).map(|b| char::from(*b));
        if !self.title {
            self.spelled = 0;
        } else if at(self.spelled) == Some(c) {
            self.spelled += 1;
        } else if self.spelled == 0 || at(self.spelled - 1) != Some(c) {
            // A key that is held long comes again and does no harm.
            self.spelled = usize::from(at(0) == Some(c));
        }
        if self.spelled == WORD.len() {
            self.spelled = 0;
            self.begin_showcase();
        }
    }

    /// Always a game of its own, so that an earlier one stays as it was left.
    fn begin_showcase(&mut self) {
        let Some(world) = save::read(ISLES) else { return };
        let (name, seed) = (self.shelf.unused(WORD), world.seed);
        self.turn_to(world);
        self.sound.seed(seed);
        (self.name, self.title, self.game, self.group) = (name, false, None, Some(1));
        self.keep();
        let text = say!("Willkommen in {}", self.name);
        self.toast(text, INK);
    }
}
