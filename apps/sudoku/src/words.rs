//! Says in one or two sentences why a step is right.

use anyos_std::{format, i18n::{t, tf}, String, Vec};

use crate::game::digits;
use crate::logic::{Step, Way};

fn listed(marks: u16) -> String {
    let all: Vec<String> = digits(marks).map(|d| format!("{d}")).collect();
    all.join(", ")
}

/// The kind of a unit: 0 row, 1 column, 2 block.
fn kind(unit: Option<usize>) -> usize {
    unit.map_or(2, |n| n / 9)
}

pub fn title(step: &Step) -> &'static str {
    match step.way {
        Way::LastCell => t("Last free cell"),
        Way::OnlyPlaceInBlock | Way::OnlyPlaceInLine => t("Only one place"),
        Way::OnlyDigit => t("Only one digit"),
        Way::Pointing => t("All in one line"),
        Way::Pair | Way::HiddenPair => t("A pair"),
        Way::Triple | Way::HiddenTriple => t("Three of a kind"),
        Way::XWing => t("X-Wing"),
        Way::XyWing => t("XY-Wing"),
        Way::Swordfish => t("Swordfish"),
    }
}

pub fn reason(step: &Step) -> String {
    let shown = listed(step.digits);
    let text = match (step.way, kind(step.unit)) {
        (Way::LastCell, 0) => t("Only this cell of the row is free. The {} is missing."),
        (Way::LastCell, 1) => t("Only this cell of the column is free. The {} is missing."),
        (Way::LastCell, _) => t("Only this cell of the block is free. The {} is missing."),
        (Way::OnlyPlaceInBlock | Way::OnlyPlaceInLine, 0) => t("In this row the {} fits only here."),
        (Way::OnlyPlaceInBlock | Way::OnlyPlaceInLine, 1) => t("In this column the {} fits only here."),
        (Way::OnlyPlaceInBlock | Way::OnlyPlaceInLine, _) => t("In this block the {} fits only here."),
        (Way::OnlyDigit, _) => t("Row, column and block already have all other digits. Only the {} is left."),
        (Way::Pointing, 2) => t("In this block the {} can only be in one line. So it cannot be in the rest of that line."),
        (Way::Pointing, _) => t("In this line the {} can only be in one block. So it cannot be in the rest of that block."),
        (Way::Pair, _) => t("These two cells can only hold {}. So no other cell of the group can have them."),
        (Way::HiddenPair, _) => t("The digits {} fit only into these two cells. So nothing else can be there."),
        (Way::Triple, _) => t("These three cells can only hold {}. So no other cell of the group can have them."),
        (Way::HiddenTriple, _) => t("The digits {} fit only into these three cells. So nothing else can be there."),
        (Way::XWing, _) => t("In two lines the {} has only the same two places. So it cannot be anywhere else in the lines across."),
        (Way::Swordfish, _) => t("In three lines the {} has only the same three places. So it cannot be anywhere else in the lines across."),
        (Way::XyWing, _) => t("Whatever the first cell holds, one of the other two is {}. Cells that see both cannot have it."),
    };
    tf(text, &[&shown])
}
