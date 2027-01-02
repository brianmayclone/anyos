//! What buttons on the screen do.

use super::settings::Setting;
use crate::rules::cards::Card;
use crate::rules::earth::Shaping;
use crate::rules::links::Span;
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
    /// Drawn from one field to another: ground, a bed for the stream, a link.
    Shape(Shaping),
    Canal,
    /// Look for water below the ground.
    Dowse,
    /// New land over the sky, and taking it away.
    Reclaim,
    Strip,
    Span(Span),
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
    Digger(u16),
    Council(u16),
    /// The departments of the town office, and its projects.
    Town(u16),
    Projects(u16),
    /// All public services side by side.
    Services(u16),
    Purse(u16),
    Annual(u16),
    /// The sick of the isle and who looks after them.
    Health,
    /// What happens at night: everything, or one depot or station of the watch.
    Security(Option<u16>),
    Research,
    Trade,
    Report,
    Help,
    /// All buildings of the isle.
    Plants,
    /// How content the people are, their wishes and inventions.
    Homes,
    Education,
    Classes,
    Apprentices(u16),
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
    ResearchAt(Topic),
    Repair(u16,u8),
    /// Only keeps the click from reaching the island.
    Nothing,
    /// Take hold of the plan of all research, to pull it.
    Slide,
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
    HideGreen,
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
    /// One kind of project of the town office, and another place for it.
    Project(u8),
    Aim(usize),
    /// Turn pages in the window.
    Page(i8),
    StockPage(usize),
    PaperCrank,
    PaperLens(u8),
    PaperTitle,
    PaperPress,
    BoxIssue(u16),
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

pub static GROUPS: [Group; 8] = [
    Group { name: "Wege", icon: TOOL_ICONS, tools: &[Road, SteamRoad, Belt, Splitter, Rail, Build(Kind::Station), Build(Kind::Depot), Build(Kind::Dock), Build(Kind::Drones), Build(Kind::Yard), Build(Kind::Paver), Build(Kind::BusYard), Platform, Clear] },
    Group { name: "Versorgung", icon: GOODS + Kind::Kitchen as usize, tools: &[Build(Kind::House), Build(Kind::WasteYard), Build(Kind::Council), Build(Kind::Practice), Build(Kind::Ambulance), Build(Kind::Hospital), Build(Kind::GuardPost), Build(Kind::Precinct), Build(Kind::Condenser), Build(Kind::Pump), Dowse, Build(Kind::BeamPump), Build(Kind::Tank), Build(Kind::Kitchen), Build(Kind::TractorYard), Build(Kind::Acre), Build(Kind::Bakery), Build(Kind::Weaver), Build(Kind::Greenhouse), Build(Kind::Pharmacy), Build(Kind::Lab), Build(Kind::Lifter)] },
    Group { name: "Feierabend", icon: GOODS + Kind::Tavern as usize, tools: &[Build(Kind::Playground), Build(Kind::Kindergarten), Build(Kind::School), Build(Kind::Tavern), Build(Kind::Bath), Build(Kind::Makerspace), Build(Kind::Cinema), Build(Kind::Observatory), Build(Kind::Printworks), Build(Kind::ReadingBox), Build(Kind::BrassLamp), Build(Kind::SteamFountain), Build(Kind::ClockColumn), Build(Kind::AviatorStatue), Build(Kind::AutomatonStatue)] },
    Group { name: "Metall", icon: GOODS + Kind::Foundry as usize, tools: &[Build(Kind::Catcher), Build(Kind::Sorter), Build(Kind::Foundry), Build(Kind::GearShop), Build(Kind::Smith), Build(Kind::RepairShop)] },
    Group { name: "Energie", icon: GOODS + Kind::Boiler as usize, tools: &[Build(Kind::Press), Build(Kind::Boiler), Build(Kind::ElectricBoiler), Pipe, Build(Kind::SteamTank), Build(Kind::Turbine), Build(Kind::Wind), Build(Kind::Solar), Build(Kind::WaterWheel), Build(Kind::WastePlant), Build(Kind::Fusion), Build(Kind::Battery), Cable, Mast(0), Substation(MEDIUM), Mast(MEDIUM), Substation(HIGH), Mast(HIGH)] },
    Group { name: "Technik", icon: GOODS + Kind::CoreShop as usize, tools: &[Build(Kind::DustTrap), Build(Kind::GlassWorks), Build(Kind::TubeShop), Build(Kind::RadioShop), Build(Kind::CoreShop), Build(Kind::Computer), Build(Kind::SynthHall), Build(Kind::Salvage), Build(Kind::Puncher), Build(Kind::Reader), Build(Kind::SmallReader)] },
    Group { name: "Raumfahrt", icon: GOODS + Kind::Pad as usize, tools: &[Build(Kind::HullShop), Build(Kind::FuelShop), Build(Kind::SuitShop), Build(Kind::Pad), Build(Kind::Radiator), Build(Kind::CrystalOven)] },
    Group { name: "Gelände", icon: TOOL_ICONS + 17, tools: &[Reclaim, Strip, Shape(Shaping::Level), Shape(Shaping::Ramp), Shape(Shaping::Raise), Shape(Shaping::Lower), Canal, Tool::Span(Span::Lift), Tool::Span(Span::Viaduct), Tool::Span(Span::Tunnel), Build(Kind::Grabber), Build(Kind::Crusher), Build(Kind::Composter), Build(Kind::Digger), Build(Kind::TipperShed), Build(Kind::Miller), Build(Kind::Dredger), Build(Kind::Weir), Build(Kind::Screw)] },
];

impl Tool {
    /// Laid by pulling the mouse over the ground.
    pub fn pulls(self) -> bool {
        !matches!(self, Build(_) | Plan(..) | Splitter | Mast(_) | Substation(_) | Unload(..)) && !self.draws()
    }
    /// Drawn from the field where the button goes down to where it comes up.
    pub fn draws(self) -> bool {
        matches!(self, Shape(_) | Canal | Dowse | Build(Kind::BeamPump) | Reclaim | Strip | Tool::Span(_))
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
            Shape(how) => TOOL_ICONS + 14 + how as usize,
            Canal => TOOL_ICONS + 18,
            Dowse => TOOL_ICONS + 24,
            Reclaim => TOOL_ICONS + 22,
            Strip => TOOL_ICONS + 23,
            Tool::Span(span) => TOOL_ICONS + 19 + span as usize,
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
            Shape(Shaping::Level) => "Ebnen",
            Shape(Shaping::Ramp) => "Rampe",
            Shape(Shaping::Raise) => "Anheben",
            Shape(Shaping::Lower) => "Absenken",
            Canal => "Bachbett",
            Dowse => "Wasser suchen",
            Reclaim => "Land anschütten",
            Strip => "Land abtragen",
            Tool::Span(Span::Lift) => "Schrägaufzug",
            Tool::Span(Span::Viaduct) => "Viadukt",
            Tool::Span(Span::Tunnel) => "Tunnel",
        }
    }
    pub fn text(self) -> &'static str {
        match self {
            Build(Kind::BeamPump) => "Von einer gefundenen Ader bis zum Rand oder zu anderem Wasser ziehen: Dort gräbt der Kanalbagger das Bett. Ein Klick baut nur die Pumpe.",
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
            Shape(Shaping::Level) => "Fläche aufziehen: Alles wird so hoch wie das erste Feld. Der Dampfbagger braucht dafür Zeit, aber keine Kronen.",
            Shape(Shaping::Ramp) => "Vom ersten zum letzten Feld ziehen: Dazwischen entsteht eine gerade Rampe für Straßen und Gleise.",
            Shape(Shaping::Raise) => "Fläche aufziehen: Sie wird um eine Stufe höher. Dafür braucht es Abraum.",
            Shape(Shaping::Lower) => "Fläche aufziehen: Sie wird um eine Stufe tiefer. Der Abraum kommt ins Lager.",
            Reclaim => "Vom Ufer aus eine Fläche aufziehen. Mausrad oder + und - ändern die Höhe. Für höhere Ufer den Baggerhof ausbauen.",
            Strip => "Fläche aufziehen: Freies, angeschüttetes Land am Rand verschwindet wieder. Stein und Erde kommen ins Lager.",
            Dowse => "Ein Rutengänger sucht in 8 × 8 Feldern nach einer Wasserader. 50 Kronen, eine Minute. Zuckt die Rute, liegt eine in der Nähe.",
            Canal => "Vom Wasser bis zum Rand oder zu anderem Wasser ziehen. Der Kanalbagger gräbt immer bergab. Mit Abreißen wird ein Bett wieder zugeschüttet.",
            Tool::Span(Span::Lift) => "Zieht Karren über jeden Hang und jede Felswand. Bis zu 12 Felder in gerader Linie.",
            Tool::Span(Span::Viaduct) => "Eine Straße über Täler, Bäche, Himmel und andere Wege. Bis zu 16 Felder in gerader Linie.",
            Tool::Span(Span::Tunnel) => "Eine Straße unter dem Berg hindurch, bis zu 20 Felder. Die Felsfräse bohrt sie, oben bleibt der Boden frei.",
            Rail => "Hier fahren Züge, auch quer über Straßen. Ein Zug je Gleis. 3 Kronen und 1 Stahl je Feld.",
        }
    }
    pub fn topic(self) -> Option<Topic> {
        match self {
            Build(k) | Plan(_, k) => k.spec().needs,
            SteamRoad => Some(Topic::SteamRoad),
            Belt | Splitter => Some(Topic::Belts),
            Cable => Some(Topic::Wind),
            Mast(HIGH) | Substation(HIGH) => Some(Topic::HighVoltage),
            Mast(MEDIUM) | Substation(_) => Some(Topic::MediumVoltage),
            Mast(_) => Some(Topic::LowVoltage),
            Rail => Some(Topic::Rails),
            Shape(_) => Some(Topic::Earth),
            Canal => Some(Topic::Hydraulics),
            Dowse => Some(Topic::Dowsing),
            Reclaim | Strip => Some(Topic::Reclaim),
            Tool::Span(span) => Some(span.topic()),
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
