//! anySky on Linux.
//!
//!   anysky-host                              play, the island is kept in the file `island.anysky`
//!   anysky-host --play other.anysky          play another island
//!   anysky-host --shots folder [script]      no window: do what the script says
//!
//! A script has one step a line:
//!   size 1280 800      demo | sky | new [seed] | load file | save file
//!   visit Spring       look at another isle (after sky)
//!   wait 2.5           seconds of the game, drawn at 30 pictures a second
//!   move x y           press left|right|middle     release left|right|middle
//!   click x y          drag x y x y                wheel 1
//!   key r              also tab, escape, space, delete
//!   look x y turn tilt far                         camera at once
//!   field x y          mouse over this field       at x y: click this field
//!   tool Boiler        take a tool               pull x y x y: use it from field to field
//!   study name         sell Gear 10              pass seconds: let time pass without pictures
//!   noon               let time pass until it is bright and calm
//!   storm 3            let time pass until a storm of this strength
//!   show Tractor x y z turn roll    also LargeEngine, SmallEngine, Track, Ship: put it there
//!   bare               without the plates in front
//!   simple             as on computers without a graphics card
//!   icons              all icons as one picture
//!   map | tell         the island as text
//!   shot name          writes name.png             time

mod demo;
mod gl;
mod pen;

use std::path::Path;
use std::time::{Instant, SystemTime};

use libanysky::play::act::{Act, Tool};
use libanysky::play::{Button, Input, Key, Session};
use libanysky::rules::island::{Ground, Top};
use libanysky::rules::research::{topic, TOPICS};
use libanysky::rules::trade::{Deal, Order};
use libanysky::rules::{goals, goods, kinds, save, World};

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
            let at = s.session.cam.screen([x + 0.5, 0.0, y + 0.5]).expect("behind the camera");
            s.session.input(Input::Move(at[0], at[1]));
        };
        match what {
            "size" => {
                stage.size = [num(1), num(2)];
                stage.session.input(Input::Size(num(1), num(2)));
                stage.frame(0.0);
            }
            "demo" => stage.settle(demo::town()),
            "sky" => stage.settle(demo::sky()),
            "visit" => {
                let w = &mut stage.session.world;
                let site = libanysky::rules::sites::ALL.into_iter().find(|s| format!("{s:?}") == word(1)).expect("no such place");
                let k = w.isle_at(site).expect("nobody lives there");
                w.visit(k);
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
                    "Belt" => Tool::Belt,
                    "Splitter" => Tool::Splitter,
                    "Pipe" => Tool::Pipe,
                    "Cable" => Tool::Cable,
                    "Platform" => Tool::Platform,
                    "Clear" => Tool::Clear,
                    "Rail" => Tool::Rail,
                    name => Tool::Build(kinds::ALL.into_iter().find(|k| format!("{k:?}") == name).unwrap_or_else(|| panic!("line {}: no such tool: {name}", n + 1))),
                };
                stage.session.tool = None;
                stage.session.act(Act::Pick(tool));
            }
            "study" => stage.session.act(Act::Study(topic(TOPICS.iter().position(|t| t.name.starts_with(word(1))).expect("no such topic") as u8).unwrap())),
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
                    "People" => Craft::People(1),
                    "Finer" => Craft::People(2),
                    "Signallers" => Craft::People(3),
                    "Divers" => Craft::People(4),
                    "Rocket" => Craft::Rocket,
                    "Farship" => Craft::Farship,
                    _ => Craft::Ship(0),
                };
                stage.session.show(craft, [num(2), num(3), num(4)], num(5), num(6));
            }
            "bare" => stage.session.bare = true,
            "simple" => stage.session.set_simple(true),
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
                c.goal = ([num(1), 0.0, num(2)], num(3), num(4), num(5));
                (c.at, c.turn, c.tilt, c.far) = c.goal;
            }
            // Look at the first train: turn, tilt, distance.
            "train" => {
                let w = &stage.session.world;
                let p = libanysky::view::rail::parts(w.trains.iter().flatten().next().expect("no train"), w.now)[1].at;
                let c = &mut stage.session.cam;
                c.goal = ([p[0], 0.2, p[2]], num(1), num(2), num(3));
                (c.at, c.turn, c.tilt, c.far) = c.goal;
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
                for _ in 0..60 {
                    stage.frame(1.0 / 60.0);
                    std::hint::black_box(stage.host.picture());
                }
                println!("{:.2} ms a picture, read back included, on {}", begin.elapsed().as_secs_f64() * 1000.0 / 60.0, stage.host.about());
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

fn play(path: &str) {
    let now = || SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let old = std::fs::read(path).ok().map(|data| save::read(&data).unwrap_or_else(|| panic!("{path} is damaged and is left alone")));
    let away = std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map_or(0, |d| d.as_millis() as u64);
    let known = old.is_some();
    let (mut w, mut h) = (1280usize, 800usize);
    let mut stage = Stage::new(old.unwrap_or_else(|| World::new(now() as u32)), [w as f32, h as f32]);
    if known {
        stage.session.welcome_back(away);
    }
    let options = minifb::WindowOptions { resize: true, ..Default::default() };
    let mut window = minifb::Window::new("anySky", w, h, options).expect("no window");
    window.set_target_fps(60);
    let keep = |s: &mut Session| {
        let new = format!("{path}.new");
        if let Err(e) = std::fs::write(&new, save::write(&mut s.world)).and_then(|()| std::fs::rename(&new, path)) {
            eprintln!("{path}: {e}");
        }
    };
    let (mut last, mut saved) = (Instant::now(), Instant::now());
    let mut held = [false; 3];
    let mut keys: Vec<minifb::Key> = Vec::new();
    while window.is_open() {
        let s = &mut stage.session;
        if window.get_size() != (w, h) {
            (w, h) = window.get_size();
            (w, h) = (w.max(320), h.max(240));
            stage.size = [w as f32, h as f32];
            s.input(Input::Size(w as f32, h as f32));
        }
        if let Some((x, y)) = window.get_mouse_pos(minifb::MouseMode::Pass) {
            s.input(Input::Move(x, y));
        }
        for (i, (b, own)) in [(minifb::MouseButton::Left, Button::Left), (minifb::MouseButton::Right, Button::Right), (minifb::MouseButton::Middle, Button::Middle)].into_iter().enumerate() {
            let down = window.get_mouse_down(b);
            if down != held[i] {
                held[i] = down;
                s.input(if down { Input::Press(own) } else { Input::Release(own) });
            }
        }
        if let Some((_, y)) = window.get_scroll_wheel().filter(|w| w.1 != 0.0) {
            s.input(Input::Wheel(y));
        }
        let down = window.get_keys();
        for k in down.iter().filter(|k| !keys.contains(k)) {
            key(*k).into_iter().for_each(|k| s.input(Input::Key(k, true)));
        }
        for k in keys.iter().filter(|k| !down.contains(k)) {
            key(*k).into_iter().for_each(|k| s.input(Input::Key(k, false)));
        }
        keys = down;
        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        stage.frame(dt);
        let picture: Vec<u32> = stage.host.picture().chunks_exact(4).map(|p| u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2])).collect();
        window.update_with_buffer(&picture, w, h).unwrap();
        if saved.elapsed().as_secs() >= 60 {
            saved = Instant::now();
            keep(&mut stage.session);
        }
    }
    keep(&mut stage.session);
}

fn key(k: minifb::Key) -> Option<Key> {
    use minifb::Key as K;
    Some(match k {
        K::Left => Key::Left, K::Right => Key::Right, K::Up => Key::Up, K::Down => Key::Down,
        K::Escape => Key::Escape, K::Tab => Key::Tab, K::Space => Key::Space, K::Delete => Key::Delete,
        K::W => Key::Char('w'), K::A => Key::Char('a'), K::S => Key::Char('s'), K::D => Key::Char('d'),
        K::Q => Key::Char('q'), K::E => Key::Char('e'), K::R => Key::Char('r'), K::X => Key::Char('x'),
        K::F => Key::Char('f'), K::H => Key::Char('h'), K::F1 => Key::Char('?'), K::F3 => Key::Rate,
        K::Key1 => Key::Char('1'), K::Key2 => Key::Char('2'), K::Key3 => Key::Char('3'), K::Key4 => Key::Char('4'), K::Key5 => Key::Char('5'),
        _ => return None,
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => play("island.anysky"),
        Some("--play") if args.len() == 2 => play(&args[1]),
        Some("--shots") if args.len() >= 2 => {
            let folder = Path::new(&args[1]);
            std::fs::create_dir_all(folder).unwrap();
            let text = args.get(2).map_or(String::from(TOUR), |p| std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}")));
            run_script(&mut Stage::new(World::new(1), [1280.0, 800.0]), folder, &text);
        }
        _ => {
            eprintln!("anysky-host [--play file | --shots folder [script]]");
            std::process::exit(2);
        }
    }
}
