//! The page of the campaign: go on with a story, or begin a new one.

use anyos_std::i18n::t;

use super::*;

const ABOUT: &str = "Somebody has taken up the rails. Join the villages again, give them light, and decide what kind of land it will be. What you decide stays decided.";

pub(super) fn draw(m: &mut Menu, v: &mut View, s: &GameState) -> Option<Action> {
    let mut out = None;
    let (x, mut y, w, foot) = page(v, t("The last rail"), 460);
    for line in wrap(t(ABOUT), 14, w - 12) {
        v.p.text(x, y, 14, TEXT, &line);
        y += 21;
    }
    v.p.text(x, y + 6, 12, QUIET, t("All eight chapters can be played, with four different ends."));
    y += 36;
    let replay_y = y;
    y += 42;
    let told: Vec<_> = s.world_summaries.iter().filter(|w| crate::land::campaign(w.land)).collect();
    let room = ((foot - 12 - y) / LINE).max(1) as usize;
    let at = scrolled(m, v, 0, told.len(), room);
    for (i, world) in told.iter().skip(at).take(room).enumerate() {
        let pick = v.item_with_bin(x, y + i as i32 * LINE, w - 10, block::RAIL, &world.name, t("Go on with this story"));
        out = chosen(pick, world).or(out);
    }
    bar(v, x + w - 4, y, at, room, told.len());
    if v.button(x + w - 200, foot, 200, t("Begin a new story"), true) {
        out = Some(Action::Story);
    }
    // Enter still opens the first save, or starts the first story.
    if v.button(x, replay_y, w, t("Replay introduction"), false) {
        out = Some(Action::Replay);
    }
    if v.button(x, foot, 120, t("Back"), false) {
        out = Some(Action::Back);
    }
    out
}
