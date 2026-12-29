//! What buttons on the screen do.

use crate::rules::goods::Good;
use crate::rules::research::Topic;
use crate::rules::Kind;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Build(Kind),
    Road,
    Belt,
    Splitter,
    Pipe,
    Cable,
    Platform,
    Clear,
    Rail,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Window {
    Research,
    Trade,
    Report,
    Help,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    /// Only keeps the click from reaching the island.
    Nothing,
    Group(usize),
    Pick(Tool),
    Open(Window),
    Close,
    Speed(u32),
    View,
    Study(Topic),
    Deal(Good),
    Level(Good, i16),
    Switch,
    Upgrade,
    Remove,
    /// A train for the chosen station.
    Train(bool),
    SellTrain,
}

pub struct Group {
    pub name: &'static str,
    pub icon: usize,
    pub tools: &'static [Tool],
}

use crate::rules::goods::COUNT as GOODS;
use crate::view::plates::TOOL_ICONS;
use Tool::*;

pub static GROUPS: [Group; 5] = [
    Group { name: "Wege", icon: TOOL_ICONS, tools: &[Road, Belt, Splitter, Rail, Build(Kind::Station), Build(Kind::Depot), Build(Kind::Dock), Platform, Clear] },
    Group { name: "Versorgung", icon: GOODS + Kind::House as usize, tools: &[Build(Kind::House), Build(Kind::Condenser), Build(Kind::Tank), Build(Kind::Kitchen), Build(Kind::Weaver), Build(Kind::Lab), Build(Kind::Lifter)] },
    Group { name: "Metall", icon: GOODS + Kind::Foundry as usize, tools: &[Build(Kind::Catcher), Build(Kind::Sorter), Build(Kind::Foundry), Build(Kind::GearShop), Build(Kind::Smith)] },
    Group { name: "Energie", icon: GOODS + Kind::Boiler as usize, tools: &[Build(Kind::Press), Build(Kind::Boiler), Pipe, Build(Kind::Turbine), Build(Kind::Wind), Build(Kind::Solar), Cable] },
    Group { name: "Technik", icon: GOODS + Kind::CoreShop as usize, tools: &[Build(Kind::DustTrap), Build(Kind::GlassWorks), Build(Kind::TubeShop), Build(Kind::CoreShop)] },
];

impl Tool {
    /// Laid by pulling the mouse over the ground.
    pub fn pulls(self) -> bool {
        !matches!(self, Build(_) | Splitter)
    }
    pub fn icon(self) -> usize {
        match self {
            Build(k) => GOODS + k as usize,
            Road => TOOL_ICONS,
            Belt => TOOL_ICONS + 1,
            Splitter => TOOL_ICONS + 2,
            Pipe => TOOL_ICONS + 3,
            Cable => TOOL_ICONS + 4,
            Platform => TOOL_ICONS + 5,
            Clear => TOOL_ICONS + 6,
            Rail => TOOL_ICONS + 7,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Build(k) => k.spec().name,
            Road => "Straße",
            Belt => "Förderband",
            Splitter => "Verteiler",
            Pipe => "Dampfrohr",
            Cable => "Stromkabel",
            Platform => "Plattform",
            Clear => "Abreißen",
            Rail => "Gleis",
        }
    }
    pub fn text(self) -> &'static str {
        match self {
            Build(k) => k.spec().text,
            Road => "Karren und Bewohner brauchen Straßen. 1 Krone je Feld.",
            Belt => "60 Waren pro Minute. In Laufrichtung ziehen. 2 Kronen je Feld.",
            Splitter => "Gibt reihum nach links, geradeaus und rechts. 10 Kronen.",
            Pipe => "Verbindet Kessel und Maschinen, auch über Straßen hinweg. 2 Kronen je Feld.",
            Cable => "Verbindet Stromquellen und Verbraucher. 2 Kronen je Feld.",
            Platform => "Vergrößert die Insel um 4 × 4 Felder. 20 Kronen und 4 Stahl.",
            Clear => "Nimmt zuerst Leitungen, dann den Rest. Alles wird erstattet.",
            Rail => "Hier fahren Züge, auch quer über Straßen. Ein Zug je Gleis. 3 Kronen und 1 Stahl je Feld.",
        }
    }
    pub fn topic(self) -> Option<Topic> {
        match self {
            Build(k) => k.spec().needs,
            Belt | Splitter => Some(Topic::Belts),
            Cable => Some(Topic::Wind),
            Rail => Some(Topic::Rails),
            _ => None,
        }
    }
}
