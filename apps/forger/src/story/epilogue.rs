//! What is told at the end: how the land goes on, by the answers somebody
//! has given and by whom they can count on. Rules only.

use alloc::vec::Vec;

use super::choices::{End, COAL, CORE, DAM, OWNER, TRUTH};
use super::{Story, Who, Who::*};

/// From this trust on somebody is a friend.
const FRIEND: i8 = 3;

pub fn title(end: End) -> &'static str {
    match end {
        End::OpenLand => "The open land",
        End::Company => "The company",
        End::Tower => "The tower by the lake",
        End::Divided => "The divided land",
    }
}

fn land(end: End) -> [&'static str; 2] {
    match end {
        End::OpenLand => ["North and south celebrate in the same station tonight. Nobody asks for a ticket.", "In every village somebody looks after a piece of the line, and nobody has told them to."],
        End::Company => ["The trains run on time, and the light has a price. Most people can pay it.", "Kasper writes the bills himself, with a very fine pen."],
        End::Tower => ["The cities shine, and everybody knows whose light it is.", "In the evening the tower stands by the lake, bright on every floor. Hardly anybody comes to visit."],
        End::Divided => ["The south shines. Behind the last mountain it stays dark, for the truth came too late.", "But the rails lie there, and rails lead both ways. It is not too late to go and talk."],
    }
}

fn person(s: &Story, who: Who) -> &'static str {
    let friend = s.trust(who) >= FRIEND;
    match (who, friend) {
        (Mara, _) if s.way(TRUTH) == Some(0) => "Mara has given up her office. She keeps the garden behind the station and sleeps well again.",
        (Mara, true) => "Mara still marks the river every morning. She has kept a chair free for you at the council.",
        (Mara, false) => "Mara greets you, briefly. She has kept the village alive, and she knows what it has cost.",
        (Jorin, true) => "Jorin drives the first train every morning. He has painted your name below the window of the cab.",
        (Jorin, false) => "Jorin drives again. He whistles at every crossing, and he does not talk about the winter.",
        (Kasper, true) => "Kasper has bought a hat for the occasion. He says it was never about the money.",
        (Kasper, false) => "Kasper sells lamps now. He claims he always believed in it.",
        (Runa, true) => "Runa teaches at the desk where it all began. On the wall hangs your first sketch of the ring.",
        (Runa, false) => "Runa writes everything down, the mistakes too. Hers and yours.",
        (Levin, true) => "Levin has thrown the saw into the lake. He says it was blunt anyway.",
        (Levin, false) => "Levin has gone back to the north. On clear nights a small fire can be seen up there.",
    }
}

fn deeds(s: &Story) -> Vec<&'static str> {
    let mut out = Vec::new();
    let mut tell = |choice: u8, words: &[&'static str]| {
        out.extend(s.way(choice).and_then(|w| words.get(w as usize)).filter(|w| !w.is_empty()).copied());
    };
    tell(COAL, &["Nobody froze in the first winter.", "One house has stood empty since the first winter. Somebody sweeps its step."]);
    tell(OWNER, &["", "", "The railway belongs to you. You still know every sleeper."]);
    tell(CORE, &["The reactor runs quietly beside its big sister.", "Birds breed on the stone coffin. They were the first to come back.", "The glowing stone lies where it always lay."]);
    tell(DAM, &["Down at the river new houses stand, on higher ground than the old ones.", "The people of the lower houses have planted the dam with grass."]);
    out
}

/// All lines in the order they are told.
pub fn lines(s: &Story, end: End) -> Vec<&'static str> {
    let mut out = land(end).to_vec();
    out.extend(deeds(s));
    out.extend(Who::ALL.map(|w| person(s, w)));
    out.push("The land stays open to you.");
    out
}
