//! anyOS Install-Preparation: adds drivers to the installer of anyOS and writes
//! it to a USB stick or into an ISO file. See docs/install-preparation.md.
#![cfg_attr(windows, windows_subsystem = "windows")]
extern crate alloc;
mod access;
mod cards;
mod drivers;
mod graphics;
mod job;
mod net;
mod pages;
mod paint;
mod release;
mod stick;
mod window;
fn cache() -> std::path::PathBuf {
    std::env::var_os("ANYOS_PREP_CACHE").map_or_else(|| dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("anyOS Install-Preparation"), Into::into)
}
/// Pictures of all pages, for the documentation and for tests
fn pictures(folder: &str, scale: f32, dark: bool) {
    use pages::Page::*;
    let shop = paint::Shop::new();
    let mut all = pages::Pages::new(cache(), std::sync::Arc::new(|| {}));
    all.wait();
    all.dark = dark;
    let list = [("1-welcome", Welcome, false), ("2-version", Version, false), ("2-older", Version, true), ("3-rights", Rights, false), ("4-drivers", Classes, false), ("5-models", Chips(libprep::chips::Class::Wifi), false), ("6-target", Target, true), ("7-erase", Erase, true), ("8-loading", Work, false), ("8-writing", Work, true), ("9-done-stick", Done, true), ("9-done-file", Done, false), ("9-failed-small", Failed, true), ("9-failed-space", Failed, false)];
    for (name, page, stick) in list {
        all.sample(page, stick);
        let mut c = paint::Canvas::new(&shop, pages::W, pages::H, scale);
        all.draw(&mut c);
        c.map.save_png(format!("{folder}/{name}.png")).unwrap();
    }
}
/// `vendor:device:vendor:board@revision`, all but the first two can be left out
fn card(text: &str) -> libprep::graphics::Card {
    let number = |n: &str| u16::from_str_radix(n, 16).expect("number");
    let (id, revision) = text.split_once('@').unwrap_or((text, "0"));
    let n: Vec<u16> = id.split(':').map(number).collect();
    libprep::graphics::Card { vendor: n[0], device: n[1], board: (n.len() == 4).then(|| [n[2], n[3]]), revision: number(revision) }
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let tongue = std::env::var("ANYOS_PREP_LANG").ok().or_else(sys_locale::get_locale).unwrap_or_default();
    pages::language(tongue.to_ascii_lowercase().starts_with("de"));
    match a.first().map(String::as_str) {
        // Look at every chip: is there a package, and how good is it?
        Some("probe") => {
            let cache = std::path::PathBuf::from(&a[1]);
            std::thread::scope(|s| {
                for n in 0..4 {
                    let (cache, a) = (&cache, &a);
                    s.spawn(move || {
                        let mine = libprep::chips::CHIPS.iter().filter(|c| a.get(2).is_none_or(|k| c.key.contains(k.as_str())));
                        for c in mine.enumerate().filter(|(i, _)| i % 4 == n).map(|(_, c)| c) {
                            let t = std::time::Instant::now();
                            match drivers::get(cache, c, &net::Stop::default(), &mut |_, _| {}) {
                                Ok(Some(p)) => println!("{:24} {:18} {} boards {:4} files {:3} {:4} MB {:3}s", c.key, p.version, p.date, p.boards, p.files.len(), p.files.values().map(Vec::len).sum::<usize>() >> 20, t.elapsed().as_secs()),
                                Ok(None) => println!("{:24} NONE {}s", c.key, t.elapsed().as_secs()),
                                Err(e) => println!("{:24} ERROR {e:?}", c.key),
                            }
                        }
                    });
                }
            });
        }
        // Driver of a graphics card: cache, `vendor:device` or with the board
        // `vendor:device:vendor:board`, a revision behind `@`, and an ISO file that gets the driver.
        // Without a file only what Microsoft offers.
        Some("graphics") => {
            let card = card(&a[2]);
            let stop = net::Stop::default();
            let all = libprep::graphics::offers(&stop, &card).expect("catalog");
            all.iter().for_each(|o| println!("{} | {} | {} | {} MB", o.title, o.version, o.date, o.bytes / 1_000_000));
            let Some(to) = a.get(3) else { return };
            let found = graphics::first(a[1].as_ref(), &card, &all, &stop, &mut |_, _| {}).expect("package");
            let Some(ready) = found else { return println!("NONE") };
            println!("{} {} {}: {} files", ready.package.name, ready.package.version, ready.package.date, ready.package.names.len());
            let mut f = std::fs::OpenOptions::new().read(true).write(true).open(to).unwrap();
            libprep::iso::add_each(&mut net::Image(&mut f), ready.paths().iter(), &mut |p| ready.load(p)).expect("image");
        }
        // Add a folder below a path of the image, for tests
        Some("add") => {
            let mut files = std::collections::BTreeMap::new();
            for e in std::fs::read_dir(&a[2]).unwrap().flatten() {
                files.insert(format!("{}/{}", a[3], e.file_name().to_str().unwrap()), std::fs::read(e.path()).unwrap());
            }
            let mut f = std::fs::OpenOptions::new().read(true).write(true).open(&a[1]).unwrap();
            libprep::iso::add(&mut net::Image(&mut f), &files).unwrap();
        }
        Some(stick::FLAG) => std::process::exit(stick::Order::parse(&a).map_or(2, |o| stick::helper(&o))),
        // Icon of the program for packages: folder of an icon set of macOS
        Some("icon") => {
            let shop = paint::Shop::new();
            for (n, scale) in [16, 32, 128, 256, 512].into_iter().flat_map(|n| [(n, 1), (n, 2)]) {
                let more = if scale == 2 { "@2x" } else { "" };
                let map = shop.picture(include_str!("../../../assets/icons/apps/installer.svg"), n * scale, n * scale);
                map.save_png(format!("{}/icon_{n}x{n}{more}.png", a[1])).unwrap();
            }
        }
        // The whole job without a window: file or `stick:` with the name of a
        // drive that is offered, then parts of chip names and graphics cards as
        // `card=` with the numbers of `graphics`. A tag among them chooses
        // another version than the newest Stable one
        Some("make") => {
            let (all, _) = release::list(&cache()).unwrap();
            let chips = libprep::chips::CHIPS.iter().filter(|c| a[2..].iter().any(|k| c.key.contains(k.as_str()))).collect();
            let target = match a[1].strip_prefix("stick:") {
                Some(id) => job::Target::Stick(stick::list().into_iter().find(|d| d.id == id).expect("drive")),
                None => job::Target::File(a[1].clone().into()),
            };
            let wanted = a[2..].iter().find_map(|t| all.iter().find(|r| r.tag == *t));
            let release = wanted.unwrap_or(&all[release::newest(&all)]).clone();
            println!("{} testing={}", release.tag, release.preview);
            let graphics = a[2..].iter().filter_map(|k| k.strip_prefix("card=")).map(|k| {
                let card = card(k);
                let offers = libprep::graphics::offers(&net::Stop::default(), &card).expect("catalog");
                graphics::Wanted { card, name: k.into(), offers }
            });
            let graphics = graphics.collect();
            let plan = job::Plan { cache: cache(), release, chips, graphics, target };
            // What was chosen, to compare systems
            let chosen = || {
                for c in &plan.chips {
                    let note = std::fs::read_to_string(plan.cache.join("drivers").join(c.key).join("package.json"));
                    println!("  {} {}", c.key, note.unwrap_or_default());
                }
            };
            let last = std::sync::Mutex::new((None, std::time::Instant::now()));
            job::run(&plan, &net::Stop::default(), &|e| match e {
                job::Event::At(stage, part) => {
                    let mut l = last.lock().unwrap();
                    if l.0 != Some(stage) {
                        println!("{:6.1}s {:3.0}% {stage:?}", l.1.elapsed().as_secs_f32(), part * 100.0);
                        l.0 = Some(stage);
                    }
                }
                job::Event::Done(n, missing) => {
                    chosen();
                    println!("{:6.1}s {n} packages, missing {missing:?}", last.lock().unwrap().1.elapsed().as_secs_f32());
                }
                job::Event::Failed(e) => {
                    println!("failed: {e:?}");
                    std::process::exit(1);
                }
            });
        }
        Some("cards") => cards::list().iter().for_each(|c| println!("{c:?}")),
        Some("drives") => stick::list().iter().for_each(|d| println!("{d:?}")),
        Some("pictures") => pictures(&a[1], a.get(2).map_or(1.0, |s| s.parse().unwrap()), a.get(3).is_some()),
        _ => {
            if let Err(e) = window::run(cache()) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
}
