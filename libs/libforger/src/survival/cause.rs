//! What somebody can die of.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum Cause {
    #[default]
    Unknown,
    Fall,
    Drowned,
    Cold,
    /// Below the world.
    Void,
    Lava,
    Fire,
    Blast,
    Rays,
    /// A flask of the laboratory that boils over.
    Flask,
    Train,
    /// The roof of a cave.
    Roof,
    /// Snow that slides off a roof.
    Snow,
    /// A tree, masonry, a lump of a volcano.
    Debris,
    Husk,
    Wolf,
    Spider,
    Boar,
    /// Bad air in a cave.
    Air,
    Bees,
    Snake,
    Scorpion,
}

impl Cause {
    pub const ALL: [Self; 22] = [
        Self::Unknown,
        Self::Fall,
        Self::Drowned,
        Self::Cold,
        Self::Void,
        Self::Lava,
        Self::Fire,
        Self::Blast,
        Self::Rays,
        Self::Flask,
        Self::Train,
        Self::Roof,
        Self::Snow,
        Self::Debris,
        Self::Husk,
        Self::Wolf,
        Self::Spider,
        Self::Boar,
        Self::Air,
        Self::Bees,
        Self::Snake,
        Self::Scorpion,
    ];

    pub fn from_u8(n: u8) -> Option<Self> {
        Self::ALL.get(n as usize).copied()
    }

    /// Stands alone, and behind "{} has died:".
    pub fn words(self) -> &'static str {
        match self {
            Self::Unknown => "Nobody knows of what",
            Self::Fall => "Fell from a great height",
            Self::Drowned => "Drowned",
            Self::Cold => "Frozen in icy water",
            Self::Void => "Fell out of the world",
            Self::Lava => "Burnt in lava",
            Self::Fire => "Burnt in a fire",
            Self::Blast => "Killed by an explosion",
            Self::Rays => "Killed by radiation",
            Self::Flask => "Scalded by a flask that boiled over",
            Self::Train => "Run over on the rails",
            Self::Roof => "Buried under a cave roof",
            Self::Snow => "Struck by snow from a roof",
            Self::Debris => "Struck by something that fell down",
            Self::Husk => "Slain by a husk",
            Self::Wolf => "Bitten by a wolf",
            Self::Spider => "Bitten by a spider",
            Self::Boar => "Gored by a boar",
            Self::Air => "Suffocated in bad air",
            Self::Snake => "Bitten by a snake",
            Self::Scorpion => "Stung by a scorpion",
            Self::Bees => "Stung by bees",
        }
    }
}
