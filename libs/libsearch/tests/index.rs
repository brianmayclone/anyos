use libsearch::{build::Builder, format::{Index, Sink, Source, State}, kind::{self, Content, Kind}, place, text};

#[derive(Clone, Default)]
struct Memory(Vec<u8>);
impl Source for Memory {
    fn len(&self) -> u32 { self.0.len() as u32 }
    fn read(&self, at: u32, buf: &mut [u8]) -> bool {
        let at = at as usize;
        self.0.get(at..at + buf.len()).map(|d| buf.copy_from_slice(d)).is_some()
    }
}
impl Sink for Memory {
    fn write(&mut self, data: &[u8]) -> bool { self.0.extend_from_slice(data); true }
}

/// Files with name, time and content. Unchanged ones are taken over.
fn round(old: Option<&Index<Memory>>, files: &[(&str, u32, &str)]) -> Index<Memory> {
    let mut b = Builder::default();
    for &(path, time, content) in files {
        let before = old.and_then(|o| (0..o.records.len()).find(|&i| o.path(i) == path && o.records[i].time == time));
        let (kind, _) = kind::of(path);
        let state = if before.is_some() { State::Read } else { State::Waiting };
        let n = b.add(path, content.len() as u64, time, kind as u8, state).unwrap();
        match before {
            Some(before) => b.keep(n, before as u32),
            None => b.add_words(n, text::distinct(content, 1000)),
        }
    }
    let mut out = Memory::default();
    assert!(b.finish(old, &mut out));
    let index = Index::open(out).expect("readable");
    assert!(index.is_whole(|| ()));
    index
}

fn paths(index: &Index<Memory>, query: &str) -> Vec<String> {
    index.search(query, 20).into_iter().map(|h| h.path).collect()
}

#[test]
fn names_before_content_and_new_before_old() {
    let i = round(None, &[
        ("/Users/a/Notizen.txt", 5, "Der Urlaub in Österreich war schön"),
        ("/Users/a/Urlaub.txt", 3, "nichts"),
        ("/Users/a/Mein Urlaub.png", 9, ""),
        ("/Users/a/Urlaubsplan.md", 4, "nichts"),
    ]);
    assert_eq!(paths(&i, "urlaub"), ["/Users/a/Urlaubsplan.md", "/Users/a/Urlaub.txt", "/Users/a/Mein Urlaub.png", "/Users/a/Notizen.txt"]);
    assert_eq!(paths(&i, "ÖSTER schön"), ["/Users/a/Notizen.txt"]);
    assert!(paths(&i, "österreich berg").is_empty());
    assert!(i.search("urlaub", 20)[3].by_content);
    assert_eq!(i.search("mein", 20)[0].kind, Kind::Image);
    assert!(paths(&i, " ").is_empty());
}

#[test]
fn the_folder_is_no_part_of_the_name() {
    let i = round(None, &[("/Users/anna/Brief.txt", 1, "x")]);
    assert!(paths(&i, "anna").is_empty());
}

#[test]
fn changed_and_deleted_files_leave_no_words() {
    let first = round(None, &[("/a.txt", 1, "alpha beta"), ("/b.txt", 1, "beta gamma"), ("/c.txt", 1, "gamma delta")]);
    let second = round(Some(&first), &[("/0.txt", 1, "beta neu"), ("/b.txt", 2, "epsilon"), ("/c.txt", 1, "gamma delta")]);
    assert_eq!(paths(&second, "beta"), ["/0.txt"]);
    assert!(paths(&second, "alpha").is_empty());
    assert_eq!(paths(&second, "gamma"), ["/c.txt"]);
    assert_eq!(paths(&second, "epsilon"), ["/b.txt"]);
}

#[test]
fn rounds_give_the_same_as_one_pass() {
    let content: Vec<(String, String)> = (0..600u32)
        .map(|i| (format!("/f{i:04}.txt"), (0..40).map(|k| format!("w{} ", i.wrapping_mul(2654435761).rotate_left(k) % 5000)).collect()))
        .collect();
    let all: Vec<(&str, u32, &str)> = content.iter().map(|(p, c)| (p.as_str(), 1, c.as_str())).collect();
    let whole = round(None, &all);
    let mut step = round(None, &all[..100]);
    for n in [250, 251, 600] {
        step = round(Some(&step), &all[..n]);
    }
    assert_eq!(whole.source.0, step.source.0);
    for q in ["w12", "w4999", "w1", "w30 w4"] {
        assert_eq!(paths(&whole, q), paths(&step, q));
    }
}

#[test]
fn damaged_files_never_stop_the_program() {
    let good = round(None, &[("/a.txt", 1, "alpha beta gamma"), ("/b.txt", 2, "beta delta")]).source.0;
    for cut in 0..good.len() {
        let _ = Index::open(Memory(good[..cut].to_vec())).map(|i| i.search("beta", 5));
    }
    for at in 0..good.len() {
        for bit in 0..8 {
            let mut bad = good.clone();
            bad[at] ^= 1 << bit;
            if let Some(i) = Index::open(Memory(bad)) {
                i.search("beta", 5);
                assert!(!i.is_whole(|| ()), "flipped bit at {at} not noticed");
                Builder::default().finish(Some(&i), &mut Memory::default());
            }
        }
    }
}

#[test]
fn nobody_finds_what_belongs_to_others_or_the_system() {
    let ok = |folder: &str, name: &str, dir| place::belongs("/", folder, name, dir);
    assert!(!ok("/", "Users", true));
    assert!(!ok("/", "System", true));
    assert!(!ok("/", "mnt", true));
    assert!(!ok("/", "passwords.txt", false));
    assert!(ok("/", "Documents", true));
    assert!(ok("/Documents", "Users", true));
    let user = |name: &str, dir| place::belongs("/Users/a", "/Users/a", name, dir);
    assert!(user("Projekte", true) && user("brief.txt", false));
    assert!(!user(".ssh", true) && !user(".env", false) && !user("node_modules", true));
    assert_eq!(place::folder("/"), "/.search");
    assert_eq!(place::folder("/Users/a"), "/Users/a/.search");
    assert_eq!(place::generation("index-12"), Some(12));
    assert_eq!(place::generation("index-12.new"), None);
}

#[test]
fn text_of_files() {
    assert_eq!(text::without_tags("<w:p><w:r><w:t>Hal</w:t></w:r><w:r><w:t>lo</w:t></w:r></w:p><w:p>M&#252;ller &amp; Co</w:p>", true).trim(), "Hallo  Müller & Co");
    assert_eq!(text::without_tags("a<br>b & c", false), "a b & c");
    assert_eq!(text::without_tags("offen <b", false), "offen ");
    assert!(text::decode(b"ab\0c").is_none());
    assert_eq!(text::decode(b"\xff\xfeH\0i\0").unwrap(), "Hi");
    assert_eq!(text::decode(b"gr\xfcn").unwrap(), "grün");
    assert_eq!(text::decode("ab ü".as_bytes().split_last().unwrap().1).unwrap(), "ab ");
    let mut b = Builder::default();
    b.add("/film.mp4", 6 << 30, 1, 5, State::Name);
    let mut out = Memory::default();
    assert!(b.finish(None::<&Index<Memory>>, &mut out));
    assert_eq!(Index::open(out).unwrap().search("film", 1)[0].size, 6 << 30);
    assert_eq!(text::distinct("Zwei zwei x eins, ZWEI!", 9), ["eins", "zwei"]);
    assert_eq!(kind::of("Brief.DOCX"), (Kind::Document, Content::Office));
    assert_eq!(kind::of("README"), (Kind::Document, Content::Text));
}

#[test]
fn office_files() {
    // One stored part, as an archive program would write it.
    let zip = |name: &str, data: &[u8]| {
        let mut z = b"PK\x03\x04".to_vec();
        z.extend([0; 14]);
        z.extend((data.len() as u32).to_le_bytes());
        z.extend((data.len() as u32).to_le_bytes());
        z.extend((name.len() as u16).to_le_bytes());
        z.extend([0; 2]);
        z.extend(name.as_bytes());
        z.extend(data);
        let directory = z.len() as u32;
        z.extend(b"PK\x01\x02");
        z.extend([0; 16]);
        z.extend((data.len() as u32).to_le_bytes());
        z.extend((data.len() as u32).to_le_bytes());
        z.extend((name.len() as u16).to_le_bytes());
        z.extend([0; 16]);
        z.extend(name.as_bytes());
        z.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0\0\0\0\0");
        z.extend(directory.to_le_bytes());
        z.extend([0; 2]);
        z
    };
    let good = zip("word/document.xml", b"<w:p>Rech</w:p>");
    let read = |d: &[u8]| libsearch::office::read(d, |_, _| None);
    assert_eq!(read(&good).unwrap().trim(), "Rech");
    assert_eq!(read(&zip("word/styles.xml", b"<a>nein</a>")).unwrap(), "");
    for cut in 0..good.len() { read(&good[..cut]); read(&good[cut..]); }
    for at in 0..good.len() { let mut bad = good.clone(); bad[at] ^= 0xff; read(&bad); }
}
