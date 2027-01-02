//! anySky on Linux.
//!
//!   anysky-host                              play, games are kept in the folder `saves`
//!   anysky-host --play folder                play with the games of another folder
//!   anysky-host --shots folder [script]      no window: do what the script says
//!
//! A script has one step a line:
//!   size 1280 800      demo | sky | new [seed] | load file | save file
//!   visit Spring       look at another isle (after sky)
//!   isle Spring [seed] this isle before anybody has built there
//!   fly Spring         the same as a flight, `wait` shows it
//!   wait 2.5           seconds of the game, drawn at 30 pictures a second
//!   move x y           press left|right|middle     release left|right|middle
//!   click x y          drag x y x y                wheel 1
//!   key r              also tab, escape, space, delete
//!   look x y turn tilt far                         camera at once
//!   leak turn tilt far wait until a flange of a steam pipe leaks and look at it
//!   near Heart turn tilt far high   the same at the first building of this kind,
//!                      `Play` is the playground on wheels
//!   field x y          mouse over this field       at x y: click this field
//!   tool Boiler        take a tool               pull x y x y: use it from field to field
//!   known Auftrieb Wind   only these topics are researched, by how their names begin
//!   study name         sell Gear 10              pass seconds: let time pass without pictures
//!   noon               let time pass until it is bright and calm
//!   storm 3            let time pass until a storm of this strength
//!   show Tractor x y z turn roll    also LargeEngine, SmallEngine, Track, Ship: put it there
//!   service 0 1        a project of the town office (0 to 4) in its first or second place
//!   season 2           let time pass until the next autumn begins, 0 is spring
//!   title              the start screen, with some saved games
//!   open Settings      a window             act Continue: some of the buttons
//!   evening            town with a Makerspace; open Bench brings up its workbench
//!   life               the same town with fields and monuments
//!   farm               the same with fields that no road leads to
//!   hour 250           let time pass until this part of the day, 500 is nightfall
//!   cards              the same town with punched cards in its readers
//!   showcase           the game behind Alt and "anysky"; tells what is amiss in it
//!   type text          into a name plate
//!   record name 10     writes name.wav
//!   choose Tavern      the first building of this kind, as if by a click
//!   bare               without the plates in front
//!   simple             as on computers without a graphics card
//!   english            all texts in English
//!   icons              all icons as one picture
//!   map | tell         the island as text       grow: new land as far as there is room
//!   shot name          writes name.png             time

mod courier;
mod civic;
mod demo;
mod gl;
mod pen;
mod play;
mod showcase;
mod sound;

use std::path::Path;
use std::time::Instant;

use libanysky::rules::earth::Shaping;
use libanysky::rules::links::Span;
use libanysky::play::act::{Act, Leave, Tool, Window};
use libanysky::play::shelf::Shelf;
use libanysky::play::{Button, Input, Key, Pocket, Session};
use libanysky::rules::island::{Ground, Top};
use libanysky::rules::projects::Project;
use libanysky::rules::research::{topic, TOPICS};
use libanysky::rules::trade::{Deal, Order};
use libanysky::rules::{goals, Command, goods, kinds, save, World};

struct Stage {
    host: gl::Host,
    pen: pen::Fonts,
    session: Session,
    size: [f32; 2],
}

impl Stage {
    fn new(world: World, size: [f32; 2]) -> Stage {
        let (mut host, mut pen) = (gl::Host::new(), pen::Fonts::new());
        let session = Session::new(world, &mut host, &mut pen, size);
        Stage { host, pen, session, size }
    }
    fn settle(&mut self, world: World) {
        self.session = Session::new(world, &mut self.host, &mut self.pen, self.size);
    }
    fn frame(&mut self, dt: f32) {
        self.session.frame(&mut self.host, &mut self.pen, dt);
    }
    fn shot(&self, path: &Path) {
        let file = std::fs::File::create(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut out = png::Encoder::new(std::io::BufWriter::new(file), self.size[0] as u32, self.size[1] as u32);
        out.set_color(png::ColorType::Rgba);
        out.write_header().unwrap().write_image_data(&self.host.picture()).unwrap();
    }
}

fn button(name: &str) -> Button {
    match name {
        "right" => Button::Right,
        "middle" => Button::Middle,
        _ => Button::Left,
    }
}

/// The island as letters: rock and deck, roads, first letters of buildings.
fn map(w: &World) {
    for y in 12..52 {
        let line: String = (12..52).map(|x| {
            let f = w.field(x, y);
            match (f.building.checked_sub(1).and_then(|n| w.building(n)), f.top, f.ground) {
                (Some(b), ..) => format!("{:?}", b.kind).chars().next().unwrap(),
                (_, _, Ground::Sky) => ' ',
                (_, Top::Free, _) => '.',
                _ => '=',
            }
        }).collect();
        println!("{y} {line}");
    }
}

fn tell(w: &World) {
    let goal = goals::next(w).map_or(String::from("all goals reached"), |(n, g)| format!("goal {}: {}", n + 1, g.title));
    println!("{} s, {} crowns, people {} / {} jobs, weight {:?}, {goal}", w.now / 1000, w.crowns, (1..=4).map(|l| w.people(l)).sum::<u32>(), (0..4).map(|c| w.jobs(c)).sum::<u32>(), w.weight());
    println!("   stock: {}", goods::ALL.iter().filter(|g| w.stock[**g as usize] > 0).map(|g| format!("{} {}", g.name(), w.stock[*g as usize])).collect::<Vec<_>>().join(", "));
    for (n, b) in w.all() {
        if let Some((text, good)) = goals::trouble(w, n) {
            println!("   {} at {},{}: {text} {}", b.kind.spec().name, b.x, b.y, good.map_or("", |g| g.name()));
        }
    }
}

fn run_script(stage: &mut Stage, folder: &Path, text: &str) {
    for (n, line) in text.lines().enumerate() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some(&what) = words.first().filter(|w| !w.starts_with('#')) else { continue };
        let num = |i: usize| -> f32 { words.get(i).and_then(|w| w.parse().ok()).unwrap_or_else(|| panic!("line {}: number missing: {line}", n + 1)) };
        let word = |i: usize| -> &str { words.get(i).copied().unwrap_or_else(|| panic!("line {}: word missing: {line}", n + 1)) };
        let over = |s: &mut Stage, x: f32, y: f32| {
            let at = s.session.cam.screen([x + 0.5, s.session.world.height_at(x + 0.5, y + 0.5), y + 0.5]).expect("behind the camera");
            s.session.input(Input::Move(at[0], at[1]));
        };
        match what {
            "size" => {
                stage.size = [num(1), num(2)];
                stage.session.input(Input::Size(num(1), num(2)));
                stage.frame(0.0);
            }
            "demo" => stage.settle(demo::town()),
            "slope" => stage.settle(demo::slope()),
            "works" => stage.settle(demo::works()),
            "sky" => stage.settle(demo::sky()),
            "evening" => stage.settle(demo::evening()),
            "life" => stage.settle(demo::life()),
            "civic" => stage.settle(civic::town()),
            "car" => stage.session.car = libanysky::play::cars::Car::all(&stage.session.world).get(num(1) as usize).copied(),
            // Look at one of the cars on the road: number, turn, tilt, distance.
            "carview" => {
                let w = &stage.session.world;
                let at = libanysky::play::cars::Car::all(w).get(num(1) as usize).and_then(|c| c.at(w)).expect("no such car");
                let c = &mut stage.session.cam;
                c.goal = (at, num(2), num(3), num(4));
                (c.at, c.turn, c.tilt, c.far) = c.goal;
            }
            // Look at a thief, or at the shed with the loot: turn, tilt, distance.
            "thiefview" => {
                let w = &stage.session.world;
                let field = w.security.crime.as_ref().map(|c| c.ride.field_at(w.now)).or(w.security.hide.map(|h| h.field)).expect("no thief");
                let [x, y] = libanysky::rules::island::place(usize::from(field));
                let c = &mut stage.session.cam;
                c.goal = ([x as f32 + 0.5, 0.0, y as f32 + 0.5], num(1), num(2), num(3));
                (c.at, c.turn, c.tilt, c.far) = c.goal;
            }
            "thief" => {
                let w = &mut stage.session.world;
                // 0 alone, 1 with a gang, 2 with a gang and nobody at the watch.
                if num(1) > 1.0 { w.buildings.iter_mut().flatten().filter(|b| matches!(b.kind, libanysky::rules::Kind::GuardPost | libanysky::rules::Kind::Precinct)).for_each(|b| b.on = false); }
                civic::tempt(w, num(1) > 0.0);
            }
            "sick" => civic::sicken(&mut stage.session.world, num(1) as usize),
            "farm" => stage.settle(demo::farm()),
            // Until this part of the day in thousandths, night begins at 500.
            "hour" => {
                let w = &mut stage.session.world;
                while w.storm > 0 || (w.now % libanysky::rules::weather::DAY) * 1000 / libanysky::rules::weather::DAY != num(1) as u64 {
                    w.stock = [500; goods::COUNT];
                    w.advance(200);
                }
            }
            "cards" => stage.settle(demo::cards()),
            // Afterwards `save showcase.save`, it belongs in libanysky/src/play.
            "showcase" => {
                let mut world = showcase::world();
                showcase::about(&mut world);
                stage.settle(world);
            }
            // Until lamps are lit.
            "dusk" => {
                let w = &mut stage.session.world;
                while w.storm > 0 || libanysky::view::light::Light::now(w, false).night < 0.55 {
                    w.advance(1000);
                }
            }
            // Makers have an idea ripe.
            "ripe" => {
                let w = &mut stage.session.world;
                while w.choices().is_empty() {
                    w.sparks += 1000;
                }
            }
            // A feast at the first house.
            "feast" => {
                let w = &mut stage.session.world;
                let homes: Vec<u16> = w.all().filter(|(_, b)| b.kind == kinds::Kind::House).map(|(n, _)| n).collect();
                w.feast = Some(libanysky::rules::pleas::Feast { house: homes[0], until: w.now + 600_000 });
            }
            // Every house that can become better begins to, the first one is chosen.
            "rebuild" => {
                let w = &mut stage.session.world;
                let homes: Vec<u16> = w.all().filter(|(n, _)| w.can_upgrade(*n).is_ok()).map(|(n, _)| n).collect();
                stage.session.chosen = homes.first().copied();
                homes.into_iter().for_each(|building| { let _ = w.run(Command::Upgrade { building }); });
            }
            "visit" => {
                let w = &mut stage.session.world;
                let site = libanysky::rules::sites::ALL.into_iter().find(|s| format!("{s:?}") == word(1)).expect("no such place");
                let k = w.isle_at(site).expect("nobody lives there");
                w.visit(k);
            }
            // An isle as the settlers find it.
            "isle" => {
                let site = libanysky::rules::sites::ALL.into_iter().find(|s| format!("{s:?}") == word(1)).expect("no such place");
                stage.settle(World::wild(site, words.get(2).and_then(|w| w.parse().ok()).unwrap_or(1)));
            }
            "fly" => {
                let site = libanysky::rules::sites::ALL.into_iter().find(|s| format!("{s:?}") == word(1)).expect("no such place");
                let k = stage.session.world.isle_at(site).expect("nobody lives there");
                stage.session.act(Act::Visit(k));
            }
            "new" => stage.settle(World::new(words.get(1).and_then(|w| w.parse().ok()).unwrap_or(1))),
            "load" => stage.settle(save::read(&std::fs::read(word(1)).unwrap()).expect("damaged save")),
            "save" => std::fs::write(folder.join(word(1)), save::write(&mut stage.session.world)).unwrap(),
            "wait" => (0..(num(1) * 30.0).ceil() as usize).for_each(|_| stage.frame(1.0 / 30.0)),
            "move" => stage.session.input(Input::Move(num(1), num(2))),
            "field" => over(stage, num(1), num(2)),
            "at" => {
                over(stage, num(1), num(2));
                stage.frame(0.0);
                stage.session.input(Input::Press(Button::Left));
                stage.session.input(Input::Release(Button::Left));
            }
            "pull" => {
                over(stage, num(1), num(2));
                stage.frame(0.0);
                stage.session.input(Input::Press(Button::Left));
                over(stage, num(3), num(4));
                stage.session.input(Input::Release(Button::Left));
            }
            "tool" => {
                let tool = match word(1) {
                    "Road" => Tool::Road,
                    "SteamRoad" => Tool::SteamRoad,
                    "Pylon" | "HighPylon" => Tool::Mast(libanysky::rules::island::HIGH),
                    "LowPylon" => Tool::Mast(0),
                    "MediumPylon" => Tool::Mast(libanysky::rules::island::MEDIUM),
                    "MediumStation" => Tool::Substation(libanysky::rules::island::MEDIUM),
                    "HighStation" => Tool::Substation(libanysky::rules::island::HIGH),
                    "Belt" => Tool::Belt,
                    "Splitter" => Tool::Splitter,
                    "Pipe" => Tool::Pipe,
                    "Cable" => Tool::Cable,
                    "Platform" => Tool::Platform,
                    "Clear" => Tool::Clear,
                    "Rail" => Tool::Rail,
                    "Level" => Tool::Shape(Shaping::Level),
                    "Ramp" => Tool::Shape(Shaping::Ramp),
                    "Raise" => Tool::Shape(Shaping::Raise),
                    "Lower" => Tool::Shape(Shaping::Lower),
                    "Canal" => Tool::Canal,
                    "Dowse" => Tool::Dowse,
                    "Reclaim" => Tool::Reclaim,
                    "Strip" => Tool::Strip,
                    "Lift" => Tool::Span(Span::Lift),
                    "Viaduct" => Tool::Span(Span::Viaduct),
                    "Tunnel" => Tool::Span(Span::Tunnel),
                    name => Tool::Build(kinds::ALL.into_iter().find(|k| format!("{k:?}") == name).unwrap_or_else(|| panic!("line {}: no such tool: {name}", n + 1))),
                };
                stage.session.tool = None;
                stage.session.act(Act::Pick(tool));
            }
            // The button stays down, so that the preview can be seen.
            "drag" => {
                over(stage, num(1), num(2));
                stage.frame(0.0);
                stage.session.input(Input::Press(Button::Left));
                over(stage, num(3), num(4));
                stage.frame(0.0);
            }
            "study" => stage.session.act(Act::Do(Command::Study(topic(TOPICS.iter().position(|t| t.name.starts_with(word(1))).expect("no such topic") as u8).unwrap()))),
            "known" => {
                stage.session.world.known = words[1..].iter().map(|n| 1u64 << TOPICS.iter().position(|t| t.name.starts_with(n)).expect("no such topic")).sum();
            }
            "sell" => {
                let good = *goods::ALL.iter().find(|g| format!("{g:?}") == word(1)).expect("no such good");
                stage.session.world.orders[good as usize] = Order { deal: Deal::Sell, level: num(2) as u16 };
            }
            "noon" => {
                let w = &mut stage.session.world;
                while w.storm > 0 || w.now % libanysky::rules::weather::DAY < 60_000 || w.now % libanysky::rules::weather::DAY > 200_000 {
                    w.advance(1000);
                }
            }
            "storm" => {
                while stage.session.world.storm < num(1) as u8 {
                    stage.session.world.advance(1000);
                }
            }
            "show" => {
                use libanysky::view::scene::Craft;
                let craft = match word(1) {
                    "Tractor" => Craft::Tractor,
                    "LargeEngine" => Craft::LargeEngine,
                    "SmallEngine" => Craft::SmallEngine,
                    "Track" => Craft::Track,
                    "Deeds" => Craft::Deeds,
                    "People" => Craft::People(1),
                    "Finer" => Craft::People(2),
                    "Signallers" => Craft::People(3),
                    "Divers" => Craft::People(4),
                    "Rocket" => Craft::Rocket,
                    "Farship" => Craft::Farship,
                    "Omnibus" => Craft::Omnibus,
                    // Its look follows: colour, crest * 16, gear * 256.
                    "Airship" => Craft::Ship(num(7) as u32),
                    _ => Craft::Ship(0),
                };
                stage.session.show(craft, [num(2), num(3), num(4)], num(5), num(6));
            }
            "service" => {
                let w = &mut stage.session.world;
                let first = |kind: kinds::Kind| w.all().find(|(_, b)| b.kind == kind).map_or(0, |(n, _)| n);
                let at = match num(1) as u8 { 1 => first(kinds::Kind::School), 2 => w.lanes(1).first().copied().expect("no families at a road"), _ => first(kinds::Kind::Depot) };
                w.projects.active[num(2) as usize] = Project::from(num(1) as u8, at);
            }
            "season" => {
                let w = &mut stage.session.world;
                let (now, want) = (w.season_index() % 4, num(1) as u64);
                let seasons = (want + 3 - now) % 4 + 1;
                w.advance(seasons * 600_000 - w.season_elapsed());
                w.notes.clear();
            }
            "title" => {
                let mut pocket = Pocket { time: 1_800_000_000, ..Pocket::default() };
                pocket.files.insert("settings.txt".into(), b"moved=1\n".to_vec());
                let mut shelf = Shelf::new(Box::new(pocket));
                for (name, mut world) in [("Morgenwerk", World::new(3)), ("Kesselheim", demo::town()), ("Wolkenschmiede", demo::sky())] {
                    world.advance(400_000);
                    shelf.save(None, name, &mut world);
                }
                stage.session = Session::open(shelf.into_folder(), &mut stage.host, &mut stage.pen, stage.size);
            }
            "open" => stage.session.act(Act::Open(match word(1) {
                "Seasons" => Window::Seasons,
                "Health" => Window::Health,
                "Security" => Window::Security(stage.session.chosen),
                "Education" => Window::Education,
                "Classes" => Window::Classes,
                "Drones" => Window::Drones(stage.session.chosen.expect("choose a drone tower first")),
                "Council" => Window::Council(stage.session.chosen.expect("choose a town office first")),
                "Town" => Window::Town(stage.session.chosen.expect("choose a town office first")),
                "Services" => Window::Services(stage.session.chosen.expect("choose a town office first")),
                "Projects" => Window::Projects(stage.session.chosen.expect("choose a town office first")),
                "Purse" => Window::Purse(stage.session.chosen.expect("choose a town office first")),
                "Annual" => Window::Annual(stage.session.chosen.expect("choose a town office first")),
                "Digger" => Window::Digger(stage.session.chosen.expect("choose an excavator yard first")),
                "Maintenance" => Window::Maintenance(stage.session.chosen.unwrap_or(u16::MAX)),
                "Paper" => Window::Paper,
                "Crops" => Window::Crops(stage.session.chosen.expect("choose a farm first")),
                "Observatory" => Window::Observatory(stage.session.chosen.expect("choose an observatory first")),
                "Research" => Window::Research, "Trade" => Window::Trade, "Help" => Window::Help, "Homes" => Window::Homes, "Plants" => Window::Plants, "Isles" => Window::Isles, "Ships" => Window::Ships,
                "Space" => Window::Space, "Lotse" => Window::Lotse, "Rules" => Window::Rules, "Log" => Window::Log, "Menu" => Window::Menu,
                "New" => Window::New, "Saves" => Window::Saves, "Settings" => Window::Settings, "Bench" => Window::Bench, "Cards" => Window::Cards(0), "SmallCards" => Window::Cards(1), "Memories" => Window::Memories,
                name => panic!("line {}: no such window: {name}", n + 1),
            })),
            "act" => stage.session.act(match word(1) {
                "Continue" => Act::Continue, "Begin" => Act::Begin, "Rename" => Act::Rename, "Named" => Act::Named, "Delete" => Act::Delete, "Close" => Act::Close,
                "Title" => Act::Leave(Leave::Title), "Page" => Act::Page(1), "Load" => Act::Load,
                "Place" => Act::Place(libanysky::rules::sites::ALL[num(2) as usize]),
                "Ship" => Act::Ship(num(2) as u16),
                name => panic!("line {}: no such button: {name}", n + 1),
            }),
            "type" => line.trim_start()[5..].chars().for_each(|c| stage.session.input(Input::Text(c))),
            // What is to be heard for some seconds, as a file.
            "record" => {
                let seconds = num(2);
                let mut sound = Vec::new();
                for _ in 0..(seconds * 30.0) as usize {
                    stage.session.hear(1.0 / 30.0);
                    let mut part = [0i16; 3200];
                    stage.session.sound.fill(&mut part);
                    sound.extend_from_slice(&part);
                }
                std::fs::write(folder.join(format!("{}.wav", word(1))), sound::wav(&sound)).unwrap();
                println!("{}: {}", word(1), sound::about(&sound));
            }
            "choose" => {
                let found = stage.session.world.all().find(|(_, b)| format!("{:?}", b.kind) == word(1)).map(|(n, _)| n);
                stage.session.chosen = Some(found.expect("no such building"));
            }
            "bare" => stage.session.bare = true,
            "simple" => stage.session.weak = true,
            "english" => stage.session.tongue = libanysky::words::Tongue::English,
            "found" => {
                let w = &mut stage.session.world;
                let site = libanysky::rules::sites::ALL.into_iter().find(|s| format!("{s:?}") == word(1)).expect("no such place");
                w.crowns = 1_000_000;
                w.soundings = 99;
                w.run(Command::Found(site)).unwrap();
            }
            // Hang the first building of this kind below the crane ship.
            "hoist" => {
                let w = &mut stage.session.world;
                let ship = w.crane_here(false).expect("no crane ship");
                let building = w.all().find(|(_, b)| format!("{:?}", b.kind) == word(1)).expect("no such building").0;
                w.run(Command::Hoist { ship, building }).unwrap();
            }
            // New land over all of the sky, to see how long a large isle takes to draw.
            "grow" => {
                let w = &mut stage.session.world;
                for i in 0..w.fields.len() {
                    let (x, y) = (i % 64, i / 64);
                    if (4..60).contains(&x) && (4..60).contains(&y) && w.fields[i].ground == Ground::Sky {
                        (w.fields[i].ground, w.fields[i].made) = (Ground::Rock, true);
                    }
                }
                w.changed += 1;
            }
            "map" => map(&stage.session.world),
            "tell" => tell(&stage.session.world),
            "press" => stage.session.input(Input::Press(button(word(1)))),
            "release" => stage.session.input(Input::Release(button(word(1)))),
            "click" => {
                stage.session.input(Input::Move(num(1), num(2)));
                stage.session.input(Input::Press(Button::Left));
                stage.session.input(Input::Release(Button::Left));
            }
            "wheel" => stage.session.input(Input::Wheel(num(1))),
            "key" => {
                let key = match word(1) {
                    "tab" => Key::Tab,
                    "escape" => Key::Escape,
                    "space" => Key::Space,
                    "delete" => Key::Delete,
                    other => Key::Char(other.chars().next().unwrap()),
                };
                stage.session.input(Input::Key(key, true));
                stage.session.input(Input::Key(key, false));
            }
            "look" => {
                let c = &mut stage.session.cam;
                c.goal = ([num(1), stage.session.world.height_at(num(1), num(2)), num(2)], num(3), num(4), num(5));
                (c.at, c.turn, c.tilt, c.far) = c.goal;
            }
            // Wait until a flange leaks and look at it: turn, tilt, distance.
            "leak" => loop {
                let t = (stage.session.world.now % 3_600_000) as f32 / 1000.0;
                let leak = libanysky::view::leaks::leaks(&stage.session.world, t).into_iter().find(|l| (1.2..1.5).contains(&l.since) && l.lasts > 2.5);
                if let Some(l) = leak {
                    let c = &mut stage.session.cam;
                    c.goal = (l.at, num(1), num(2), num(3));
                    (c.at, c.turn, c.tilt, c.far) = c.goal;
                    break;
                }
                stage.session.world.advance(200);
            },
            // Look at the first building of a kind: turn, tilt, distance, height.
            "near" => {
                let w = &stage.session.world;
                let lane = w.projects.active.iter().flatten().find_map(|p| if let Project::Play(i) = p { Some(libanysky::rules::island::place(usize::from(*i))) } else { None }).filter(|_| word(1) == "Play");
                let p = lane.map(|[x, y]| [x as f32 + 0.5, 0.0, y as f32 + 0.5]).or_else(|| w.all().find(|(_, b)| format!("{:?}", b.kind) == word(1)).map(|(_, b)| [b.x as f32 + b.size()[0] as f32 / 2.0, 0.0, b.y as f32 + b.size()[1] as f32 / 2.0])).expect("no such building");
                let c = &mut stage.session.cam;
                c.goal = ([p[0], stage.session.world.height_at(p[0], p[2]) + num(5), p[2]], num(2), num(3), num(4));
                (c.at, c.turn, c.tilt, c.far) = c.goal;
            }
            // Look at the first train: turn, tilt, distance.
            "train" => {
                let w = &stage.session.world;
                let p = libanysky::view::rail::parts(w, w.trains.iter().flatten().next().expect("no train"), w.now)[1].at;
                let c = &mut stage.session.cam;
                c.goal = ([p[0], p[1] + 0.2, p[2]], num(1), num(2), num(3));
                (c.at, c.turn, c.tilt, c.far) = c.goal;
            }
            // Look at somebody who does this: turn from the front, tilt, distance, the how manieth. On the roads they Walk, Meet or Gaze.
            // `HandWalk`, `HandWait`, `HandRide` and `HandOff`: on the way to a field or back. `Tractor`: one that ploughs.
            "find" => {
                use libanysky::view::{life, street::Busy};
                let s = &mut stage.session;
                let homes = s.world.all().flat_map(|(n, b)| life::at(&s.world, &s.painter.street.hands, n, b)).filter(|p| format!("{:?}", p.pose.deed).starts_with(word(1))).map(|p| (p.at, p.turn));
                let roads = s.painter.street.movers.iter().filter(|m| m.out && match m.busy { Some(Busy::Talk { .. }) => word(1) == "Meet", Some(Busy::Look) => word(1) == "Gaze", None => word(1) == "Walk" && m.load.is_none() && m.speed < 0.5 && m.speed > 0.1 }).map(|m| (m.at, m.turn));
                let hands = s.painter.street.hands.iter().filter(|h| format!("{:?}", h.state).starts_with(word(1).trim_start_matches("Hand")) && word(1).starts_with("Hand")).filter_map(|h| {
                    let street = &s.painter.street;
                    street.movers.iter().find(|m| m.who == h.who() || street.riders(m).any(|r| r.look == h.look)).map(|m| (m.at, m.turn))
                });
                let all: Vec<_> = homes.chain(roads).chain(hands).chain(s.painter.street.tractors.iter().filter(|_| word(1) == "Tractor").map(|t| (t.at, t.turn))).collect();
                println!("{}: {} people", word(1), all.len());
                if let Some((at, turn)) = all.get(words.get(5).map_or(0, |_| num(5) as usize)) {
                    let c = &mut s.cam;
                    c.goal = ([at[0], 0.2, at[2]], num(2) + turn + std::f32::consts::FRAC_PI_2, num(3), num(4));
                    (c.at, c.turn, c.tilt, c.far) = c.goal;
                }
            }
            "pass" => {
                stage.session.world.advance((num(1) * 1000.0) as u64);
            }
            "away" => stage.session.welcome_back((num(1) * 1000.0) as u64),
            "shot" => {
                stage.frame(0.0);
                stage.shot(&folder.join(format!("{}.png", word(1))));
                println!("{}: {} draws, {} triangles", word(1), stage.host.draws, stage.host.triangles);
            }
            "icons" => {
                let pixels = libanysky::view::plates::icons();
                let [w, h] = libanysky::view::plates::ICON_PAGE.map(|n| n as u32);
                let mut out = png::Encoder::new(std::fs::File::create(folder.join("icons.png")).unwrap(), w, h);
                out.set_color(png::ColorType::Rgba);
                out.write_header().unwrap().write_image_data(&pixels).unwrap();
            }
            "dress" => {
                let side = libanysky::view::dress::PAGE as u32;
                let mut out = png::Encoder::new(std::fs::File::create(folder.join("dress.png")).unwrap(), side, side);
                out.set_color(png::ColorType::Rgba);
                out.write_header().unwrap().write_image_data(&libanysky::view::dress::page(num(1))).unwrap();
            }
            "time" => {
                let begin = Instant::now();
                // More pictures on request: earthworks change the ground only now and then.
                let count = if words.len() > 1 { num(1) as usize } else { 60 };
                let mut worst = 0.0f64;
                for _ in 0..count {
                    let one = Instant::now();
                    stage.frame(1.0 / 60.0);
                    std::hint::black_box(stage.host.picture());
                    worst = worst.max(one.elapsed().as_secs_f64() * 1000.0);
                }
                println!("{:.2} ms a picture, read back included, the slowest {worst:.2}, on {}", begin.elapsed().as_secs_f64() * 1000.0 / count as f64, stage.host.about());
            }
            _ => panic!("line {}: unknown step: {line}", n + 1),
        }
        for (text, _, left) in stage.session.toasts.iter_mut() {
            if *left == 5.0 {
                println!("line {}: {text}", n + 1);
                *left -= 0.01;
            }
        }
    }
}

const TOUR: &str = "size 1280 800
demo
look 32 32 0.7 0.72 48
wait 2
shot town
look 30 30 0.5 0.5 20
wait 0.5
shot near
key tab
wait 1.5
shot signal
time
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => play::play(Path::new("saves"), Path::new("island.anysky")),
        Some("--play") if args.len() == 2 => play::play(Path::new(&args[1]), &Path::new(&args[1]).join("island.anysky")),
        Some("--shots") if args.len() >= 2 => {
            let folder = Path::new(&args[1]);
            std::fs::create_dir_all(folder).unwrap();
            let text = args.get(2).map_or(String::from(TOUR), |p| std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}")));
            run_script(&mut Stage::new(World::new(1), [1280.0, 800.0]), folder, &text);
        }
        _ => {
            eprintln!("anysky-host [--play folder | --shots folder [script]]");
            std::process::exit(2);
        }
    }
}
