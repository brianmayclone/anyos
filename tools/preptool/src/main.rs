extern crate alloc;
mod chips;
mod drivers;
mod iso;
mod net;
mod stick;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        // Look at every chip: is there a package, and how good is it?
        Some("probe") => {
            let cache = std::path::PathBuf::from(&a[1]);
            std::thread::scope(|s| {
                for n in 0..4 {
                    let (cache, a) = (&cache, &a);
                    s.spawn(move || {
                        let mine = chips::CHIPS.iter().filter(|c| a.get(2).is_none_or(|k| c.key.contains(k.as_str())));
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
        // Add a folder below a path of the image, for tests
        Some("add") => {
            let mut files = std::collections::BTreeMap::new();
            for e in std::fs::read_dir(&a[2]).unwrap().flatten() {
                files.insert(format!("{}/{}", a[3], e.file_name().to_str().unwrap()), std::fs::read(e.path()).unwrap());
            }
            let mut f = std::fs::OpenOptions::new().read(true).write(true).open(&a[1]).unwrap();
            iso::add(&mut f, &files).unwrap();
        }
        Some(stick::FLAG) => std::process::exit(stick::Order::parse(&a).map_or(2, |o| stick::helper(&o))),
        Some("drives") => stick::list().iter().for_each(|d| println!("{d:?}")),
        _ => {}
    }
}
