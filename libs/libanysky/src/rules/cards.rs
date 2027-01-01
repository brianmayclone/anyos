//! Punched cards: rules that run on steam. The cards of an isle lie in two
//! stacks, large ones with one condition and small ones with two. A reader
//! pulls its stack through card by card. When the last one is through,
//! everything on them is done at once. LOTSE is not needed for any of it.

use alloc::vec::Vec;

use super::goods::Good;
use super::kinds::Kind;
use super::research::Topic;
use super::world::World;
use super::{Command, Refused};

/// The two stacks: 80 columns and 96 columns.
pub const LARGE: usize = 0;
pub const SMALL: usize = 1;
/// Cards in a stack, and milliseconds for one of them at full speed.
pub const MOST: [usize; 2] = [8, 10];
pub const PACE: [u32; 2] = [5000, 2500];
pub const READERS: [Kind; 2] = [Kind::Reader, Kind::SmallReader];
/// Milliseconds between two looks, the same as those of the weather.
const BEAT: u32 = 5000;
/// Storms are announced this long before they come.
const AHEAD: u64 = 90_000;
/// What `Building::paused` says about a machine that a card has stopped.
pub const STOPPED: u8 = 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    Good(Good),
    /// One that current feels rages or is on its way.
    Storm,
    Night,
    Warning,
}

/// "Brass below 50", "a storm is near" or, with `above` false, "no storm".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sign {
    pub what: What,
    pub above: bool,
    pub level: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Card {
    pub when: Sign,
    /// Only small cards have room for it.
    pub and: Option<Sign>,
    pub kind: Kind,
    pub on: bool,
}
/// A spare column distinguishes the observation shutter from the building's power.
/// Keeping the bit out of the threshold preserves old cards and punched stack sizes.
pub const SHUTTER: u16 = 1 << 15;

impl Card {
    pub fn shutter(&self) -> bool {
        self.kind == Kind::Observatory && self.when.level & SHUTTER != 0
    }
    pub fn target(mut self, kind: Kind, shutter: bool) -> Self {
        self.kind = kind;
        self.when.level &= !SHUTTER;
        if kind == Kind::Observatory && shutter { self.when.level |= SHUTTER; }
        self
    }
}

impl Default for Card {
    fn default() -> Self {
        Card { when: Sign { what: What::Good(Good::Brass), above: false, level: 50 }, and: None, kind: Kind::GearShop, on: false }
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Deck {
    pub cards: Vec<Card>,
    /// Milliseconds since the first card went in.
    pub spent: u32,
}
impl Deck {
    /// Milliseconds for all cards at full speed.
    pub fn round(&self, deck: usize) -> u32 {
        self.cards.len() as u32 * PACE[deck]
    }
}

impl Kind {
    pub fn reads(self) -> bool {
        READERS.contains(&self)
    }
    /// Whether a card may switch it. Never what the readers live on: one
    /// that stopped itself would not come back.
    pub fn carded(self) -> bool {
        self.switched() && !self.reads() && !matches!(self, Kind::Puncher | Kind::Boiler | Kind::ElectricBoiler)
    }
}

impl World {
    /// How fast this stack is read, in thousandths. Several readers share it.
    pub fn reading(&self, deck: usize) -> u32 {
        self.all().filter(|(_, b)| b.on && b.kind == READERS[deck]).map(|(_, b)| u32::from(b.rate)).sum()
    }
    /// Whether a stack that is being read says something about this kind.
    fn told_by(&self, deck: usize, kind: Kind) -> bool {
        self.decks[deck].cards.iter().any(|c| c.kind == kind && !c.shutter()) && self.reading(deck) > 0
    }
    /// Cards come before LOTSE and the rules it keeps, or both would switch
    /// the same machine to and fro.
    pub fn carded(&self, kind: Kind) -> bool {
        self.told_by(LARGE, kind) || self.told_by(SMALL, kind)
    }

    pub fn holds(&self, sign: Sign) -> bool {
        let is = match sign.what {
            What::Good(good) => {
                let (n, level) = (self.stock[good as usize], i32::from(sign.level & !SHUTTER));
                return if sign.above { n > level } else { n < level };
            }
            What::Storm => self.next_storm().is_some_and(|(begin, _, strength)| begin <= self.now + AHEAD && strength >= 2),
            What::Warning => self.island_warning(),
            What::Night => self.sun() == 0,
        };
        is == sign.above
    }

    /// What a stack asks for now: every kind on it, and whether it runs. The
    /// last card that applies decides. If none does, it is the opposite of
    /// the first one.
    pub fn verdict(&self, deck: usize) -> Vec<(Kind, bool)> {
        let mut out: Vec<(Kind, bool)> = Vec::new();
        for c in &self.decks[deck].cards {
            if c.shutter() { continue; }
            let holds = self.holds(c.when) && c.and.is_none_or(|s| self.holds(s));
            match out.iter_mut().find(|t| t.0 == c.kind) {
                Some(t) if holds => t.1 = c.on,
                Some(_) => {}
                None => out.push((c.kind, c.on == holds)),
            }
        }
        out
    }

    /// Five seconds have passed for the readers.
    pub(super) fn read_decks(&mut self) {
        for deck in [LARGE, SMALL] {
            let round = self.decks[deck].round(deck);
            if round == 0 {
                self.decks[deck].spent = 0;
                continue;
            }
            let spent = self.decks[deck].spent + BEAT * self.reading(deck) / 1000;
            self.decks[deck].spent = spent % round;
            if spent >= round {
                self.obey_deck(deck);
            }
        }
    }

    pub(super) fn shutter_reader(&self, deck: usize) -> bool {
        self.decks[deck].cards.iter().any(Card::shutter) && self.reading(deck) > 0
    }

    fn obey_deck(&mut self, deck: usize) {
        if deck == SMALL || !self.shutter_reader(SMALL) {
            let mut release = None;
            for c in self.decks[deck].cards.iter().filter(|c| c.shutter()) {
                let matches = self.holds(c.when) && c.and.is_none_or(|s| self.holds(s));
                if matches || release.is_none() { release = Some(c.on == matches); }
            }
            if let Some(on) = release { self.release_telescopes(on); }
        }
        for (kind, on) in self.verdict(deck) {
            // The finer cards know better.
            if deck == LARGE && self.told_by(SMALL, kind) {
                continue;
            }
            let list: Vec<u16> = self.all().filter(|(_, b)| b.kind == kind && b.on != on).map(|(n, _)| n).collect();
            for building in list {
                let _ = self.run(Command::Switch { building });
                if let Some(b) = self.building_mut(building) {
                    b.paused = if on { 0 } else { STOPPED };
                }
            }
        }
    }

    /// Whether there is a card in any stack of any isle.
    pub fn punched(&self) -> bool {
        self.decks.iter().chain(self.isles.iter().flat_map(|i| &i.decks)).any(|d| !d.cards.is_empty())
    }

    /// Whether cards of this size can be punched here now.
    pub fn can_punch(&self, deck: usize) -> Result<(), Refused> {
        if !self.knows(if deck == SMALL { Topic::SmallCards } else { Topic::Cards }) {
            return Err(Refused::Unknown);
        }
        self.all().any(|(_, b)| b.kind == Kind::Puncher && b.on && b.rate > 0).then_some(()).ok_or(Refused::NoPuncher)
    }

    /// Put a card behind the last one, or in the place of another.
    pub(super) fn punch(&mut self, deck: u8, n: u8, card: Card) -> Result<(), Refused> {
        let (deck, n) = (usize::from(deck), usize::from(n));
        if deck > SMALL || !card.kind.carded() || (deck == LARGE && card.and.is_some()) {
            return Err(Refused::Nothing);
        }
        self.can_punch(deck)?;
        let flat = |s: Sign| Sign { level: if matches!(s.what, What::Good(_)) { (s.level & !SHUTTER).min(2000) } else { 0 }, ..s };
        let card = Card { when: flat(card.when), and: card.and.map(flat), ..card }.target(card.kind, card.shutter());
        let cards = &mut self.decks[deck].cards;
        if let Some(old) = cards.get_mut(n) {
            *old = card;
        } else if cards.len() < MOST[deck] {
            cards.push(card);
        } else {
            return Err(Refused::DeckFull);
        }
        Ok(())
    }
    /// Taking cards out and changing their order needs no machine.
    pub(super) fn drop_card(&mut self, deck: u8, n: u8) -> Result<(), Refused> {
        let cards = &mut self.decks.get_mut(usize::from(deck)).ok_or(Refused::Nothing)?.cards;
        if usize::from(n) >= cards.len() {
            return Err(Refused::Nothing);
        }
        cards.remove(usize::from(n));
        Ok(())
    }
    /// Swap a card with the one before it.
    pub(super) fn raise_card(&mut self, deck: u8, n: u8) -> Result<(), Refused> {
        let cards = &mut self.decks.get_mut(usize::from(deck)).ok_or(Refused::Nothing)?.cards;
        let n = usize::from(n);
        if n == 0 || n >= cards.len() {
            return Err(Refused::Nothing);
        }
        cards.swap(n, n - 1);
        Ok(())
    }
}
