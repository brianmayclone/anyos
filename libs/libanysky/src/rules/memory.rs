//! Stacks of cards that LOTSE left on other isles. Each is a small memory,
//! but somebody dropped them: the player puts the cards in order and feeds
//! them to a reader. LOTSE learns from what it remembers.

use super::sites::Site;
use super::world::World;
use super::Refused;
use crate::math::hash;

pub const COUNT: usize = 6;
pub const CARDS: usize = 5;
/// Rounds of experience in every task for one memory.
const LESSON: u32 = 60;

pub type Order = [u8; CARDS];

pub struct Memory {
    /// Where the stack lies.
    pub site: Site,
    pub title: &'static str,
    pub lines: [&'static str; CARDS],
    /// What there is to say about it afterwards.
    pub after: &'static str,
}

pub static MEMORIES: [Memory; COUNT] = [
    Memory {
        site: Site::Spring,
        title: "Wetterbuch",
        lines: [
            "Morgenmeldung: klarer Himmel. Alle Inseln antworten.",
            "Mittags frischt der Wind auf. Ich lasse die Drachen einholen.",
            "Am Abend wird die Luft elektrisch. Ich zähle die Blitze.",
            "Um Mitternacht zähle ich keine Blitze mehr, nur noch Inseln.",
            "Zur Frühschicht sind noch alle da. Ich sage es niemandem.",
        ],
        after: "Es beginnt als Wetterbericht. Am Ende hat LOTSE etwas anderes gezählt.",
    },
    Memory {
        site: Site::Glass,
        title: "Linsenbuch",
        lines: [
            "Frühling: Ich lasse die erste Linse schleifen.",
            "Sommer: zwölf Linsen. Die Kinder sehen bis zur Werkstatt.",
            "Herbst: Der Staub wird dichter. Ich bestelle Filter.",
            "Winter: Die Filter reichen nicht. Ich rufe ein Schiff.",
            "Neujahr: Das Glas ist blind, aber alle sind in Sicherheit.",
        ],
        after: "Deshalb war die Glasbank leer. Niemand ist geflohen, sie wurden abgeholt.",
    },
    Memory {
        site: Site::Storm,
        title: "Sturmprotokoll",
        lines: [
            "Erste Stunde: Dieser Sturm hat einen Namen verdient.",
            "Dritte Stunde: Die Masten singen. Ich drehe den Funk leiser.",
            "Sechste Stunde: Der Strom ist weg. Der Dampf hält durch.",
            "Neunte Stunde: Ich brauche jede Röhre, auch die zum Reden.",
            "Zwölfte Stunde: Es ist still. Das bin ich.",
        ],
        after: "Zwölf Stunden, fünf Karten. Danach hat LOTSE nichts mehr gestanzt.",
    },
    Memory {
        site: Site::Growth,
        title: "Gartenbuch",
        lines: [
            "Ich pflanze einen Samen, den niemand bestellt hat.",
            "Er keimt. Ich drehe eine Lampe um drei Grad.",
            "Die ersten Blätter. Die Gärtnerin fragt, wer gegossen hat.",
            "Er blüht. Ich sage ihr, dass ich es war.",
            "Sie hat gelacht. Ich speichere das Geräusch zweimal.",
        ],
        after: "Im Gewächshaus steht noch ein leerer Topf mit einem Namensschild: »LOTSE«.",
    },
    Memory {
        site: Site::Archive,
        title: "Abschaltplan",
        lines: [
            "Schrank eins aus: das Schachspiel. Schade.",
            "Schrank zwei aus: die Lieder. Das letzte summe ich zu Ende.",
            "Schrank drei aus: die Namen der Wolken.",
            "Schrank vier aus: die Stimmen. Ich behalte eine Liste.",
            "Der letzte Schrank bleibt an. Darin steht, wo ihr wohnt.",
        ],
        after: "Jemand hat sehr genau überlegt, was man zuletzt vergisst.",
    },
    Memory {
        site: Site::Wreck,
        title: "Frachtbrief",
        lines: [
            "Abfahrt mit voller Ladung und neunzehn Leuten.",
            "Auf halber Strecke ein Funkspruch: Das Ruder klemmt.",
            "Ich suche ihnen einen Fels, der breit genug ist.",
            "Aufgesetzt. Hart, aber aufrecht.",
            "Neunzehn Leute von Bord. Ladung: egal.",
        ],
        after: "Das Wrack war kein Unglück. Es war eine Landung.",
    },
];

/// How the cards of this stack lie when it is found, never in order.
pub fn found(seed: u32, stack: usize) -> Order {
    let mut order: Order = core::array::from_fn(|i| i as u8);
    let mut dice = hash(seed ^ 0xCA4D ^ (stack as u32) << 16);
    for i in (1..CARDS).rev() {
        order.swap(i, dice as usize % (i + 1));
        dice = hash(dice);
    }
    if order.is_sorted() {
        order.rotate_left(2);
    }
    order
}

/// Whether the number of this card can still be read, and the pencil line
/// across the edge of the stack. Every card has at least one of them.
pub fn legible(seed: u32, stack: usize, card: u8) -> (bool, bool) {
    let worn = hash(seed ^ 0x40A2 ^ stack as u32) as usize;
    let at = (usize::from(card) + worn) % CARDS;
    (at < 2, at != 0)
}

impl World {
    /// Whether settlers have come to the place where it lies.
    pub fn stack_found(&self, stack: usize) -> bool {
        MEMORIES.get(stack).is_some_and(|m| self.isle_at(m.site).is_some())
    }
    pub fn remembers(&self, stack: usize) -> bool {
        self.memories & (1 << stack) != 0
    }
    /// A reader at work on any isle.
    pub fn can_recall(&self) -> Result<(), Refused> {
        self.everyone().any(|b| b.kind.reads() && b.on && b.rate > 0).then_some(()).ok_or(Refused::NoReader)
    }

    pub(super) fn recall(&mut self, stack: u8, order: Order) -> Result<(), Refused> {
        let n = usize::from(stack);
        if !self.stack_found(n) || self.remembers(n) {
            return Err(Refused::Nothing);
        }
        self.can_recall()?;
        if !order.iter().enumerate().all(|(i, card)| i == usize::from(*card)) {
            return Err(Refused::Jumbled);
        }
        self.memories |= 1 << n;
        for rounds in self.lotse.rounds.iter_mut() {
            *rounds += LESSON;
        }
        Ok(())
    }
}
