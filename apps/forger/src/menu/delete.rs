//! The question before a world or a story is deleted.

use anyos_std::i18n::t;

use super::*;

const LOST: &str = "Everything in it will be lost: what you have built, what you own and how far you have come. This cannot be undone.";

pub(super) fn draw(world: &WorldSummary, v: &mut View) -> Option<Action> {
    let story = crate::land::campaign(world.land);
    let (x, mut y, w, foot) = page(v, t(if story { "Delete this story?" } else { "Delete this world?" }), 270);
    let name = wrap(&world.name, 16, w);
    if let Some(first) = name.first() {
        v.p.text(x, y, 16, TEXT, first);
    }
    y += 32;
    for line in wrap(t(LOST), 14, w - 12) {
        v.p.text(x, y, 14, QUIET, &line);
        y += 21;
    }
    // To stay is chosen at first, and it is where the bins of the list are,
    // so neither a second click nor a quick enter deletes anything.
    let stay = v.button(x + w - 160, foot, 160, t("Cancel"), true);
    if v.button(x, foot, 160, t("Delete"), false) {
        return Some(Action::Delete(world.id.clone()));
    }
    stay.then_some(Action::Back)
}
