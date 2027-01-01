//! What the factory makes and moves.

pub const COUNT: usize = 34;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[repr(u8)]
pub enum Good {
    Water, Algae, Food, Briquette, Scrap, Steel, Alloy, Brass, Gear, Tool, Cloth, Quartz, Glass, Tube, Core,
    Grain, Bread, Radio, Herb, Medicine, Suit, Hull, Fuel, Iridium, Crystal, Potato, Bean, Flax, Spray,
    /// Earth and rock from the excavators. Nobody buys it.
    Spoil,
    /// What new land is made of.
    Stone, Soil,
    /// What people throw away, sorted. Nobody buys that either.
    Organic, Residue,
}

pub const ALL: [Good; COUNT] = [
    Good::Water, Good::Algae, Good::Food, Good::Briquette, Good::Scrap, Good::Steel, Good::Alloy, Good::Brass,
    Good::Gear, Good::Tool, Good::Cloth, Good::Quartz, Good::Glass, Good::Tube, Good::Core,
    Good::Grain, Good::Bread, Good::Radio, Good::Herb, Good::Medicine, Good::Suit, Good::Hull, Good::Fuel, Good::Iridium, Good::Crystal,
    Good::Potato, Good::Bean, Good::Flax, Good::Spray, Good::Spoil, Good::Stone, Good::Soil,
    Good::Organic, Good::Residue,
];

/// Name and price in crowns when a trader takes one. Traders ask twice as much.
const TABLE: [(&str, i64); COUNT] = [
    ("Wasser", 1), ("Algen", 2), ("Nahrung", 5), ("Briketts", 5), ("Schrott", 1), ("Stahl", 4), ("Buntmetall", 4),
    ("Messing", 8), ("Getriebe", 18), ("Werkzeug", 16), ("Kleidung", 10), ("Quarz", 2), ("Glas", 9), ("Röhren", 26),
    ("Rechenkerne", 90), ("Getreide", 3), ("Brot", 7), ("Radios", 48), ("Kräuter", 5), ("Medizin", 34), ("Druckanzüge", 72),
    ("Rumpfteile", 40), ("Treibstoff", 14), ("Iridium", 150), ("Kristalle", 320),
    ("Kartoffeln", 3), ("Bohnen", 4), ("Flachs", 4), ("Pflanzenschutz", 22), ("Abraum", 0),
    ("Stein", 0), ("Erde", 0), ("Bioabfall", 0), ("Restmüll", 0),
];

impl Good {
    pub fn from(n: u8) -> Option<Good> {
        ALL.get(n as usize).copied()
    }
    pub fn name(self) -> &'static str {
        TABLE[self as usize].0
    }
    /// Whether anybody buys or sells it.
    pub fn traded(self) -> bool {
        self.price() > 0
    }
    pub fn price(self) -> i64 {
        TABLE[self as usize].1
    }
}
