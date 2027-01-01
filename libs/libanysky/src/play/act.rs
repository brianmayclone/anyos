//! What buttons on the screen do.

use super::settings::Setting;
use crate::rules::cards::Card;
use crate::rules::island::{grid_name, HIGH, MEDIUM, PYLON, STATION};
use crate::rules::mood::Lack;
use crate::rules::research::Topic;
use crate::rules::sites::Site;
use crate::rules::{Command, Kind, World};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Build(Kind),
    Plan(u8, Kind),
    Road,
    SteamRoad,
    Mast(u8),
    Substation(u8),
    Belt,
    Splitter,
    Pipe,
    Cable,
    Platform,
    Clear,
    Rail,
    /// Set down what this crane ship brought.
    Unload(u16, Kind),
}

/// Something that is asked about before it is done.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sure {
    Delete(u32),
    /// Leave although the game could not be saved.
    Leave(Leave),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Leave {
    Title,
    Quit,
    Load(u32),
    New,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Window {
    Seasons,
    Crops(u16),
    Observatory(u16),
    Maintenance(u16),
    Drones(u16),
    Research,
    Trade,
    Report,
    Help,
    /// All buildings of the isle.
    Plants,
    /// How content the people are, their wishes and inventions.
    Homes,
    Bench,
    Plans,
    /// The isles, the ships between them and the way to the stars.
    Isles,
    Ships,
    Space,
    Lotse,
    Rules,
    /// Punched cards of one size, and the old ones that LOTSE left.
    Cards(u8),
    Memories,
    Log,
    Paper,
    Menu,
    New,
    Saves,
    Name,
    Settings,
    Sure(Sure),
}

impl Window {
    /// The time of the game stands still behind these.
    pub fn halts(self) -> bool {
        matches!(self, Window::Paper | Window::Menu | Window::New | Window::Saves | Window::Name | Window::Settings | Window::Sure(_))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Crop(u16,u8),
    DroneResearch(crate::rules::research::Topic),
    Repair(u16,u8),
    /// Only keeps the click from reaching the island.
    Nothing,
    Group(usize),
    /// Change the machine or one of its four parts.
    Part(usize, i8),
    Revise(u8),
    /// The punched card on the bench, one of the stack, and what is done with them.
    Draft(Card),
    PickCard(u8),
    Stamp,
    DropCard(u8),
    RaiseCard(u8),
    /// Look at an old stack, and swap one of its cards with the one before.
    Stack(usize),
    SwapOld(usize),
    Design,
    Pick(Tool),
    Open(Window),
    Close,
    Speed(u32),
    View,
    /// Anything the rules know.
    Do(Command),
    /// The chosen building.
    Switch,
    /// In the list of buildings: what is shown, how far down, and one of them.
    Filter(usize),
    Rows(i32),
    GoTo(u16),
    /// Mark the houses that go without this, or none.
    Seek(Option<Lack>),
    SwitchListed(bool),
    Upgrade,
    Remove,
    /// A train for the chosen station.
    Train(bool),
    SellTrain,
    /// Turn pages in the window.
    Page(i8),
    PaperCrank,
    PaperLens(u8),
    PaperTitle,
    PaperPress,
    PaperColumn(u8),
    PaperHouse(crate::rules::paper::Advert),
    PaperScene(Site, Kind),
    /// Look at a place on the map, at a ship or at a page of the log.
    Place(Site),
    Ship(u16),
    /// Give this ship a name.
    Christen(u16),
    Entry(usize),
    Visit(u8),
    // Start screen, saved games and settings.
    Continue,
    Begin,
    OtherSky,
    Row(u32),
    Load,
    Delete,
    Rename,
    Named,
    Keep,
    Copy,
    Export,
    Import,
    Leave(Leave),
    Sure(Sure),
    Set(Setting, i8),
}

pub struct Group {
    pub name: &'static str,
    pub icon: usize,
    pub tools: &'static [Tool],
}

use crate::rules::goods::COUNT as GOODS;
use crate::view::plates::TOOL_ICONS;
use Tool::*;

/// The group with the makerspace and its plans.
pub const WORKSHOP: usize = 2;

pub static GROUPS: [Group; 7] = [
    Group { name: "Wege", icon: TOOL_ICONS, tools: &[Road, SteamRoad, Belt, Splitter, Rail, Build(Kind::Station), Build(Kind::Depot), Build(Kind::Dock), Build(Kind::Drones), Build(Kind::Yard), Build(Kind::Paver), Build(Kind::BusYard), Platform, Clear] },
    Group { name: "Versorgung", icon: GOODS + Kind::Kitchen as usize, tools: &[Build(Kind::House), Build(Kind::Condenser), Build(Kind::Pump), Build(Kind::Tank), Build(Kind::Kitchen), Build(Kind::TractorYard), Build(Kind::Acre), Build(Kind::Bakery), Build(Kind::Weaver), Build(Kind::Greenhouse), Build(Kind::Pharmacy), Build(Kind::Lab), Build(Kind::Lifter)] },
    Group { name: "Feierabend", icon: GOODS + Kind::Tavern as usize, tools: &[Build(Kind::Tavern), Build(Kind::Bath), Build(Kind::Makerspace), Build(Kind::Cinema), Build(Kind::Observatory), Build(Kind::BrassLamp), Build(Kind::SteamFountain), Build(Kind::ClockColumn), Build(Kind::AviatorStatue), Build(Kind::AutomatonStatue)] },
    Group { name: "Metall", icon: GOODS + Kind::Foundry as usize, tools: &[Build(Kind::Catcher), Build(Kind::Sorter), Build(Kind::Foundry), Build(Kind::GearShop), Build(Kind::Smith), Build(Kind::RepairShop)] },
    Group { name: "Energie", icon: GOODS + Kind::Boiler as usize, tools: &[Build(Kind::Press), Build(Kind::Boiler), Build(Kind::ElectricBoiler), Pipe, Build(Kind::SteamTank), Build(Kind::Turbine), Build(Kind::Wind), Build(Kind::Solar), Build(Kind::WaterWheel), Build(Kind::Fusion), Build(Kind::Battery), Cable, Mast(0), Substation(MEDIUM), Mast(MEDIUM), Substation(HIGH), Mast(HIGH)] },
    Group { name: "Technik", icon: GOODS + Kind::CoreShop as usize, tools: &[Build(Kind::DustTrap), Build(Kind::GlassWorks), Build(Kind::TubeShop), Build(Kind::RadioShop), Build(Kind::CoreShop), Build(Kind::Computer), Build(Kind::SynthHall), Build(Kind::Salvage), Build(Kind::Puncher), Build(Kind::Reader), Build(Kind::SmallReader)] },
    Group { name: "Raumfahrt", icon: GOODS + Kind::Pad as usize, tools: &[Build(Kind::HullShop), Build(Kind::FuelShop), Build(Kind::SuitShop), Build(Kind::Pad), Build(Kind::Radiator), Build(Kind::CrystalOven)] },
];

impl Tool {
    /// Laid by pulling the mouse over the ground.
    pub fn pulls(self) -> bool {
        !matches!(self, Build(_) | Plan(..) | Splitter | Mast(_) | Substation(_) | Unload(..))
    }
    pub fn icon(self) -> usize {
        match self {
            Build(k) | Plan(_, k) | Unload(_, k) => GOODS + k as usize,
            SteamRoad => TOOL_ICONS + 8,
            Mast(HIGH) => TOOL_ICONS + 9,
            Mast(MEDIUM) => TOOL_ICONS + 11,
            Mast(_) => TOOL_ICONS + 10,
            Substation(HIGH) => TOOL_ICONS + 13,
            Substation(_) => TOOL_ICONS + 12,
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
            Build(k) | Plan(_, k) | Unload(_, k) => k.spec().name,
            SteamRoad => "Dampfstraße",
            Mast(v) => grid_name(PYLON | v),
            Substation(v) => grid_name(STATION | v),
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
            Build(k) | Plan(_, k) => k.spec().text,
            Unload(..) => "Das Kranschiff setzt es ab, wo du klickst. Es kostet nichts.",
            SteamRoad => "Straße mit unterirdischem Dampfrohr. Bei einem Rohrbruch wird das Feld gesperrt. Bis zu 3 Kronen je Feld.",
            Substation(HIGH) => "Verbindet benachbarte Mittel- und Hochspannungsmasten in beide Richtungen. 5 % Verlust. Für Orbitalisten. 50 Kronen.",
            Substation(_) => "Verbindet benachbarte Nieder- und Mittelspannung in beide Richtungen. 5 % Verlust. Ab Signaltechniker. 30 Kronen.",
            Mast(HIGH) => "Bis 15 Felder. 0,3 % Verlust je Feld. Für Orbitalisten. 8 Kronen.",
            Mast(MEDIUM) => "Bis 10 Felder. 1 % Verlust je Feld. Ab Signaltechniker. 6 Kronen.",
            Mast(_) => "Bis 5 Felder. Anschluss an Stromkabel und Maschinen. Ab Mechaniker. 4 Kronen.",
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
            Build(k) | Plan(_, k) => k.spec().needs,
            Belt | Splitter => Some(Topic::Belts),
            Cable => Some(Topic::Wind),
            Mast(HIGH) | Substation(HIGH) => Some(Topic::HighVoltage),
            Mast(MEDIUM) | Substation(_) => Some(Topic::MediumVoltage),
            Mast(_) => Some(Topic::LowVoltage),
            Rail => Some(Topic::Rails),
            _ => None,
        }
    }
    /// Why it is of no use for now: what must be found out first, or where it belongs.
    pub fn closed(self, world: &World) -> Option<Closed> {
        // Turbines need cables as much as wind wheels do.
        let known = self.topic().is_none_or(|t| world.knows(t)) || (self == Cable && world.knows(Topic::Turbines));
        if !known {
            return self.topic().map(Closed::Unknown);
        }
        if let Mast(v) | Substation(v) = self {
            return (!world.qualified(v)).then_some(Closed::Electricians(v));
        }
        let (Build(kind) | Plan(_, kind)) = self else { return None };
        match kind.spec().only {
            Some(site) if site != world.site => Some(Closed::Only(site)),
            _ if world.site == Site::Orbit && kind.earthly() => Some(Closed::NoAir),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Closed {
    Electricians(u8),
    Unknown(Topic),
    Only(Site),
    NoAir,
}
