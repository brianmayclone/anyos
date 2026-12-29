//! All places of all accounts, as earlier versions left them.
use super::*;

fn start(disk: &Disk) -> Outcome {
    disk.leads.set(true);
    crate::run(disk, &Places { linux: "/lxe", windows: "/wxe" }, &people())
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
        ("/Users/root/.config/mac/set", 0), ("/.anyos-upgrade/pending", 0), ("/Stuff/a", 0),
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
    assert_eq!(top, ".anyos-upgrade lxe Stuff Users wxe", "{when}");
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
