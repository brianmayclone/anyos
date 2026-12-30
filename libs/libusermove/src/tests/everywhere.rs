//! All places of all accounts, as earlier versions left them.
use super::*;

fn start(disk: &Disk) -> Outcome {
    disk.leads.set(true);
    crate::run(disk, &Places { linux: "/lxe", windows: "/wxe", divided: "/System/divided" }, &people())
}

const APP: &str = "/lxe/home/axe-1000/org.app/media";
const RECORD: &str = "/Users/anna/.axe-store/apps/org.app.files";

fn old() -> Disk {
    let disk = Disk::new();
    for (path, owner) in [
        // The administrator, in the root and as user of macOS and Linux programs
        ("/Documents/plan.txt", 0), ("/Documents/of anna.txt", 1000), ("/Downloads/iso/a.iso", 0),
        ("/Users/root/Documents/plan.txt", 0), ("/Users/root/Documents/sub/theirs.txt", 1001), ("/Users/root/Movies/film.mov", 0),
        ("/Users/root/Library/set", 0), ("/lxe/home/lxe-0/Downloads/deb.deb", 59999), ("/lxe/home/lxe-0/Downloads/older.deb", 1000),
        ("/Users/root/Music/song.mp3", 59999), ("/.config/surf/set", 0), ("/.history", 0), ("/.config/theirs/x", 1001),
        ("/Users/root/.config/mac/set", 0), ("/.anyos-upgrade/pending", 0), ("/Stuff/a", 0), ("/Movies/clip.mov", 0),
        // Linux in another language
        ("/lxe/home/lxe-1001/Bilder/Urlaub.jpg", 1001), ("/lxe/home/lxe-1001/Pictures/Urlaub.jpg", 1001),
        ("/Users/anna/Movies/film.mov", 1000),
        // Android
        ("/lxe/home/axe-1000/org.app/media/0/Pictures/a.jpg", 1000), ("/lxe/home/axe-1000/org.app/media/0/Pictures/in/b.jpg", 1000),
        ("/lxe/home/axe-1000/org.app/media/0/DCIM/Camera/c.jpg", 1000), ("/lxe/home/axe-1000/org.app/media/0/Download/d.pdf", 1000),
        ("/lxe/home/axe-1000/org.app/media/downloads/d.pdf", 1000), ("/lxe/home/axe-1000/org.app/media/0/Android/data", 1000),
        ("/lxe/home/axe-1000/org.gone/media/0/Music/e.mp3", 1000),
        ("/wxe/Users/anna/Documents/late.txt", 1000),
    ] {
        disk.file(path, owner);
    }
    let text = |path: &str, text: &str, owner| disk.add(path, Node { text: text.into(), owner, ..Node::default() });
    text("/lxe/home/lxe-1001/.config/user-dirs.dirs", "XDG_PICTURES_DIR=\"$HOME/Bilder\"\n", 1001);
    text("/System/env", "PATH=/System/bin\nexport HOME=/\nexport A=/\n", 0);
    text("/Users/anna/.axe-store/apps/org.app.conf", "title=The App\n", 1000);
    let two = disk.id("/lxe/home/axe-1000/org.app/media/0/Pictures/a.jpg").unwrap();
    disk.nodes.borrow_mut()[two].second_name = true;
    disk
}

fn check(disk: &Disk, when: &str) {
    let gone = |line: &str| line.ends_with('/') && line.contains("/home/axe-") || line.contains(" AXE-FILES") || !line.starts_with('/');
    let files: BTreeSet<_> = disk.all().into_iter().filter(|line| !gone(line)).collect();
    let want: BTreeSet<String> = [
        "/Users/root/Documents/plan.txt: /Users/root/Documents/plan.txt 59999",
        "/Users/root/Documents/plan (System).txt: /Documents/plan.txt 59999",
        "/Users/anna/Documents/of anna.txt: /Documents/of anna.txt 1000",
        "/Users/root/Downloads/iso/a.iso: /Downloads/iso/a.iso 59999",
        "/Users/root/From other accounts/Mac/Documents/sub/theirs.txt: /Users/root/Documents/sub/theirs.txt 1001",
        "/Users/root/Library/set: /Users/root/Library/set 0",
        "/Users/root/Music/song.mp3: /Users/root/Music/song.mp3 59999", "/Users/root/.history: /.history 0",
        "/Users/root/.config/surf/set: /.config/surf/set 0", "/Users/root/.config/mac/set: /Users/root/.config/mac/set 0",
        "/Users/root/From other accounts/System/.config/theirs/x: /.config/theirs/x 1001",
        "/System/divided:  0", "/System/env: PATH=/System/bin\nexport A=/\n 0", "/Users/root/Videos/clip.mov: /Movies/clip.mov 59999",
        "/.anyos-upgrade/pending: /.anyos-upgrade/pending 0", "/Stuff/a: /Stuff/a 0",
        "/Users/root/Videos/film.mov: /Users/root/Movies/film.mov 59999",
        "/Users/root/Downloads/deb.deb: /lxe/home/lxe-0/Downloads/deb.deb 59999",
        "/Users/root/Downloads/older.deb: /lxe/home/lxe-0/Downloads/older.deb 59999", "/lxe/home/lxe-0/Downloads/",
        "/Users/bernd/Pictures/Urlaub.jpg: /lxe/home/lxe-1001/Pictures/Urlaub.jpg 1001",
        "/Users/bernd/Pictures/Urlaub (Linux).jpg: /lxe/home/lxe-1001/Bilder/Urlaub.jpg 1001",
        "/lxe/home/lxe-1001/Bilder -> Pictures", "/lxe/home/lxe-1001/Pictures/",
        "/lxe/home/lxe-1001/.config/user-dirs.dirs: XDG_PICTURES_DIR=\"$HOME/Pictures\"\n 1001",
        "/Users/anna/Videos/film.mov: /Users/anna/Movies/film.mov 1000",
        "/Users/anna/Pictures/The App/a.jpg: /lxe/home/axe-1000/org.app/media/0/Pictures/a.jpg 1000",
        "/Users/anna/Pictures/The App/in/b.jpg: /lxe/home/axe-1000/org.app/media/0/Pictures/in/b.jpg 1000",
        "/Users/anna/Pictures/DCIM/The App/Camera/c.jpg: /lxe/home/axe-1000/org.app/media/0/DCIM/Camera/c.jpg 1000",
        "/Users/anna/Downloads/The App/d.pdf: /lxe/home/axe-1000/org.app/media/0/Download/d.pdf 1000",
        "/Users/anna/Downloads/The App/d (Android).pdf: /lxe/home/axe-1000/org.app/media/downloads/d.pdf 1000",
        "/lxe/home/axe-1000/org.app/media/0/Android/data: /lxe/home/axe-1000/org.app/media/0/Android/data 1000",
        "/Users/anna/Music/org.gone/e.mp3: /lxe/home/axe-1000/org.gone/media/0/Music/e.mp3 1000",
        "/Users/anna/.axe-store/apps/org.app.conf: title=The App\n 1000",
        "/Users/anna/Documents/late.txt: /wxe/Users/anna/Documents/late.txt 1000", "/wxe/Users/anna/Documents/",
    ].map(ToString::to_string).into();
    let missing: Vec<_> = want.difference(&files).collect();
    let more: Vec<_> = files.difference(&want).collect();
    assert!(missing.is_empty() && more.is_empty(), "{when}\nmissing {missing:#?}\nmore {more:#?}");
    // Nothing personal is left in the root.
    let top = disk.list("/").unwrap().join(" ");
    assert_eq!(top, ".anyos-upgrade lxe Stuff System Users wxe", "{when}");
    // The app finds each file under the name it knows.
    let known = libaxe::files::read(&disk.read(RECORD).unwrap());
    let found: Vec<_> = known.iter().map(|(old, new)| {
        assert_eq!(disk.read(&format!("/Users/anna/{new}")).unwrap(), format!("{APP}/{old}"), "{when}");
        old.as_str()
    }).collect();
    assert_eq!(found, ["0/DCIM/Camera/c.jpg", "0/Download/d.pdf", "0/Pictures/a.jpg", "0/Pictures/in/b.jpg", "downloads/d.pdf"], "{when}");
}

#[test]
fn all_places_at_once() {
    let disk = old();
    let outcome = start(&disk);
    assert!(outcome.left.is_empty(), "{:?}", outcome.left);
    check(&disk, "at once");
    let id = disk.id("/Users/root").unwrap();
    assert_eq!(disk.nodes.borrow()[id].mode, PASS);
    let before = disk.all();
    assert_eq!((start(&disk).moved, disk.all()), (0, before));
}

#[test]
fn a_power_failure_at_every_step() {
    for step in 1.. {
        let disk = old();
        disk.power.set(Some(step));
        start(&disk);
        let finished = !disk.dead();
        for second in [1, 2, 5] {
            disk.power.set(Some(second));
            start(&disk);
        }
        disk.power.set(None);
        let left = start(&disk).left;
        assert!(left.is_empty(), "step {step}: {left:?}");
        check(&disk, &format!("step {step}"));
        if finished {
            assert!(step > 80, "{step}");
            break;
        }
    }
}

const PROFILE: &str = "/wxe/Users/Default";

fn programs() -> Disk {
    let disk = Disk::new();
    disk.folder(&format!("{PROFILE}/Contacts"), 0);
    disk.folder(&format!("{PROFILE}/AppData/Local/Microsoft/Windows/Burn/Burn"), 0);
    for (path, owner) in [
        ("AppData/Roaming/Editor/set.ini", 1000), ("AppData/Roaming/Editor/template.ini", 900), ("AppData/Roaming/Editor/first/run", 0),
        ("AppData/Local/Programs/Tool/tool.exe", 900), ("AppData/Local/Programs/Tool/data/x", 1001),
        ("AppData/Local/Programs/Lone/lone.exe", 900), ("AppData/Roaming/Microsoft/Office/a", 1000), ("AppData/Roaming/Microsoft/Word/b", 1001),
        ("AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Tool.lnk", 900), ("AppData/Roaming/Microsoft/Windows/Start Menu/desktop.ini", 0),
        ("AppData/Local/Temp/t", 1000), ("Desktop/Game.LNK", 900), ("Desktop/Mine.lnk", 1001), (".vscode/set", 1000), ("Saved Games/Game/1.sav", 1000), ("Saved Games/Game/2.sav", 1001),
    ] {
        disk.file(&format!("{PROFILE}/{path}"), owner);
    }
    disk
}

/// Which account has the file, `-` if it is where it was.
fn places(disk: &Disk, people: &[Person]) -> BTreeMap<String, String> {
    let outcome = crate::run(disk, &Places { linux: "/lxe", windows: "/wxe", divided: "/System/divided" }, people);
    assert!(outcome.left.is_empty(), "{:?}", outcome.left);
    disk.all().into_iter().filter(|line| line.starts_with("/wxe") && !line.ends_with('/')).map(|line| {
        let (path, rest) = line.split_once(": ").unwrap();
        let (content, owner) = rest.rsplit_once(' ').unwrap();
        let (home, inside) = path["/wxe/Users/".len()..].split_once('/').unwrap();
        let shortcut = inside.strip_prefix("AppData/Roaming/Microsoft/Windows/Desktop/").map(|name| format!("Desktop/{name}"));
        assert_eq!(content, format!("{PROFILE}/{}", shortcut.as_deref().unwrap_or(inside)));
        (inside.rsplit('/').next().unwrap().into(), if home == "Default" { "-".into() } else { format!("{home} {owner}") })
    }).collect()
}

fn expected(list: &[(&str, &str)]) -> BTreeMap<String, String> {
    list.iter().map(|(file, who)| (file.to_string(), who.to_string())).collect()
}

#[test]
fn programs_go_to_the_account_that_uses_them() {
    let common = [("set.ini", "anna 1000"), ("run", "root 0"), ("a", "anna 1000"), ("t", "-"), ("desktop.ini", "-"), ("set", "anna 1000"), ("1.sav", "anna 1000")];
    let mut two = expected(&common);
    two.extend(expected(&[("template.ini", "root 0"), ("tool.exe", "bernd 1001"), ("x", "bernd 1001"), ("b", "bernd 1001"),
        ("lone.exe", "root 0"), ("Tool.lnk", "root 0"), ("2.sav", "bernd 1001"),
        ("Game.LNK", "root 0"), ("Mine.lnk", "bernd 1001")]));
    assert_eq!(places(&programs(), &people()), two);
    // The only account besides the administrator gets what setup programs made.
    let mut one = expected(&common);
    one.extend(expected(&[("template.ini", "anna 1000"), ("tool.exe", "anna 1000"), ("x", "anna 1000"), ("b", "anna 1000"),
        ("lone.exe", "anna 1000"), ("Tool.lnk", "anna 1000"), ("2.sav", "anna 1000"),
        ("Game.LNK", "anna 1000"), ("Mine.lnk", "anna 1000")]));
    assert_eq!(places(&programs(), &people()[..2]), one);
    // Nobody but the administrator: nothing is lost either.
    assert_eq!(places(&programs(), &people()[..1]).values().filter(|who| *who == "root 0").count(), 14);
}

#[test]
fn programs_survive_a_power_failure_at_every_step() {
    let want = places(&programs(), &people());
    for step in 1.. {
        let disk = programs();
        disk.power.set(Some(step));
        crate::run(&disk, &Places { linux: "/lxe", windows: "/wxe", divided: "/System/divided" }, &people());
        let finished = !disk.dead();
        disk.power.set(None);
        assert_eq!(places(&disk, &people()), want, "step {step}");
        if finished {
            break;
        }
    }
}

#[test]
fn what_services_write_later_stays_with_them() {
    let disk = programs();
    disk.file("/wxe/Users/Default/Documents/old report.txt", 900);
    places(&disk, &people());
    // Services go on using the former profile, as the user of setup programs.
    let later = ["AppData/Roaming/Editor/service.ini", "AppData/Local/Service/state", "Documents/report.txt", "Desktop/Service.lnk"];
    for path in later {
        disk.file(&format!("{PROFILE}/{path}"), 900);
    }
    // An account has used an older version in between.
    disk.file(&format!("{PROFILE}/AppData/Local/Later/set"), 1000);
    let outcome = crate::run(&disk, &Places { linux: "/lxe", windows: "/wxe", divided: "/System/divided" }, &people());
    assert_eq!((outcome.moved, outcome.left.len()), (1, 0));
    assert!(later.iter().all(|path| disk.id(&format!("{PROFILE}/{path}")).is_some()));
    assert!(disk.id("/wxe/Users/anna/AppData/Local/Later/set").is_some());
}

#[test]
fn a_new_installation_begins_with_divided_profiles() {
    let disk = Disk::new();
    let start = |disk: &Disk| crate::run(disk, &Places { linux: "/lxe", windows: "/wxe", divided: "/System/divided" }, &people());
    disk.folder("/System", 0);
    start(&disk);
    disk.file(&format!("{PROFILE}/AppData/Local/Service/state"), 900);
    assert_eq!(start(&disk).moved, 0);
}

#[test]
fn settings_of_the_administrator_are_closed() {
    let disk = Disk::new();
    let mode = |path: &str| disk.nodes.borrow()[disk.id(path).unwrap()].mode;
    for path in ["/Users/root/.history", "/Users/root/.config/set", "/Users/root/terminal/session", "/Users/root/public", "/.moved"] {
        disk.file(path, 0);
    }
    disk.folder("/System/shared", 0);
    assert!(disk.link("/System/shared", "/Users/root/.link", 0));
    for path in ["/Users/root/.history", "/Users/root/.config", "/Users/root/terminal", "/.moved", "/System/shared"] {
        assert!(disk.set_mode(path, 0xFFF));
    }
    // Somebody chose these rights.
    assert!(disk.set_mode("/Users/root/public", 0xF11));
    places(&disk, &people());
    for path in ["/Users/root/.history", "/Users/root/.config", "/Users/root/terminal", "/Users/root/.moved"] {
        assert_eq!(mode(path), crate::MINE, "{path}");
    }
    // A link says nothing about what it leads to.
    assert_eq!((mode("/Users/root/public"), mode("/System/shared")), (0xF11, 0xFFF));
}

#[test]
fn settings_behind_a_link_are_left_alone() {
    let disk = Disk::new();
    let settings = "XDG_PICTURES_DIR=\"$HOME/Bilder\"\n";
    disk.add("/System/theirs/user-dirs.dirs", Node { text: settings.into(), ..Node::default() });
    disk.file("/lxe/home/lxe-1001/Bilder/a.jpg", 1001);
    assert!(disk.link("/System/theirs", "/lxe/home/lxe-1001/.config", 1001));
    let outcome = start(&disk);
    assert!(outcome.left.is_empty(), "{:?}", outcome.left);
    let id = disk.id("/System/theirs/user-dirs.dirs").unwrap();
    assert_eq!(disk.nodes.borrow()[id].text, settings);
    assert!(disk.id("/lxe/home/lxe-1001/Bilder/a.jpg").is_some());
}
