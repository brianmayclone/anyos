use alloc::format;
use crate::{windows::Place, *};
use alloc::string::String;

fn anna() -> Account {
    Account::new(1000, "/Users/anna").unwrap()
}

fn some(text: &str) -> Option<String> {
    Some(text.into())
}

#[test]
fn accounts() {
    assert_eq!((anna().uid(), anna().owner(), anna().name()), (1000, 1000, "anna"));
    assert_eq!(Account::new(1000, "/Users/anna/"), Some(anna()));
    // The administrator lives in `/`, and Linux programs have another number.
    let root = Account::new(0, "/").unwrap();
    assert_eq!((root.home(), root.name(), root.owner()), ("/Users/root", "root", LINUX_ADMIN));
    assert_eq!(root.linux_home(), "/home/lxe-0");
    assert_eq!(Account::new(LINUX_ADMIN, ""), Some(root));
    for home in ["", "/", "/Users", "/Users/", "/Users/a/b", "/Users/..", "/Users/a\\b", "/home/a", "/Users/root", "/Users/SHARED"] {
        assert_eq!(Account::new(1001, home), None, "{home}");
    }
}

#[test]
fn every_folder_leads_there_and_back() {
    let a = anna();
    for name in FOLDERS {
        let real = format!("/Users/anna/{name}/Bücher 📚/a b.txt");
        assert_eq!(linux::real(&linux::shown(&real, &a).unwrap(), &a), some(&real));
        assert_eq!(windows::real(&windows::shown(&real, &a).unwrap(), &a), Some(Place::Real(real.clone())));
        if name != "Desktop" {
            assert_eq!(android::real(&android::shown(&real, &a).unwrap(), &a), some(&real));
        }
        assert!(linux::user_dirs().contains(&format!("_DIR=\"$HOME/{name}\"\n")));
    }
}

#[test]
fn linux_names() {
    let a = anna();
    assert_eq!(linux::real("/home/lxe-1000/Downloads", &a), some("/Users/anna/Downloads"));
    assert_eq!(linux::shown("/Users/anna/downloads/x", &a), some("/home/lxe-1000/Downloads/x"));
    for path in ["/home/lxe-1000", "/home/lxe-1000/downloads", "/home/lxe-1000/Downloads2", "/home/lxe-1000/.config/a",
        "/home/lxe-1001/Downloads", "/home/lxe-10000/Downloads", "/home/lxe-1000/Downloads/../.ssh", "home/lxe-1000/Downloads", ""] {
        assert_eq!(linux::real(path, &a), None, "{path}");
    }
    for path in ["/Users/anna", "/Users/anna/Projects/a", "/Users/anna2/Downloads", "/Users/bernd/Downloads", "/Users/anna/Music/../x"] {
        assert_eq!(linux::shown(path, &a), None, "{path}");
    }
    assert!(linux::fixed("/home/lxe-1000/Music", &a));
    assert!(!linux::fixed("/home/lxe-1000/Music/a", &a) && !linux::fixed("/home/lxe-1000/x", &a));
}

#[test]
fn windows_names() {
    let a = anna();
    for path in ["/Users/anna/Downloads/a.exe", "/users/ANNA/downloads/a.exe", "/Users/Default/Downloads/a.exe"] {
        assert_eq!(windows::real(path, &a), Some(Place::Real("/Users/anna/Downloads/a.exe".into())), "{path}");
    }
    // The settings stay on the drive, one folder for each account.
    assert_eq!(windows::real("/Users/Default/AppData/Local", &a), Some(Place::Drive("/Users/anna/AppData/Local".into())));
    assert_eq!(windows::real("/Users/Default", &a), Some(Place::Drive("/Users/anna".into())));
    for path in ["/Users", "/Users/Public/Documents", "/Users/bernd/Downloads", "/Users/Default User", "/Windows", "/Users/anna/Music/../../bernd"] {
        assert_eq!(windows::real(path, &a), None, "{path}");
    }
    assert_eq!(windows::shown("/Users/anna/Projects/a", &a), None);
    // Every other place has one name as well, and it leads back.
    for (real, name) in [("/Users/anna/Projects/a", "/anyOS/Users/anna/Projects/a"), ("/Users/anna", "/anyOS/Users/anna"),
        ("/Volumes/STICK/a.txt", "/anyOS/Volumes/STICK/a.txt"), ("/Users/bernd/Music", "/anyOS/Users/bernd/Music")] {
        assert_eq!(windows::named(real, Some(&a)), name);
        assert_eq!(windows::outside(name), Some(real));
    }
    assert_eq!(windows::named("/Users/anna/music/b", Some(&a)), "/Users/anna/Music/b");
    assert_eq!((windows::named("/", None).as_str(), windows::outside("/ANYOS")), ("/anyOS", Some("/")));
    for path in ["/anyOSx/a", "/anyOS/../Windows", "/Windows", ""] {
        assert_eq!(windows::outside(path), None, "{path}");
    }
}

#[test]
fn mac_names() {
    let a = anna();
    assert_eq!(mac::real("/Users/anna/Movies/a.mov", &a), some("/Users/anna/Videos/a.mov"));
    assert_eq!(mac::real("/Users/bernd/Movies/a.mov", &a), None);
    assert_eq!(mac::real("/Users/anna/Music", &a), None);
}

#[test]
fn android_names() {
    let a = anna();
    assert_eq!(android::real("/sdcard/Download/a.apk", &a), some("/Users/anna/Downloads/a.apk"));
    assert_eq!(android::real("/storage/emulated/0/DCIM/Camera/1.jpg", &a), some("/Users/anna/Pictures/DCIM/Camera/1.jpg"));
    assert_eq!(android::shown("/Users/anna/Pictures/DCIM/Camera/1.jpg", &a), some("/storage/emulated/0/DCIM/Camera/1.jpg"));
    assert_eq!(android::shown("/Users/anna/Videos/a.mp4", &a), some("/storage/emulated/0/Movies/a.mp4"));
    for path in ["/sdcard", "/sdcard/Android/data/x", "/sdcard/anyOS/a", "/data/data/x", "/sdcard/Download/../Android"] {
        assert_eq!(android::real(path, &a), None, "{path}");
    }
}

#[test]
fn old_places_of_the_administrator() {
    assert_eq!(former("/Downloads"), some("/Users/root/Downloads"));
    assert_eq!(former("/documents/a/b.txt"), some("/Users/root/Documents/a/b.txt"));
    for path in ["/", "/Applications", "/Users/root/Documents", "/Documents2", "/x/Documents", "/Music/../System", "Music", ""] {
        assert_eq!(former(path), None, "{path}");
    }
    assert_eq!(Account::home_of(0, "/"), ROOT_HOME);
    assert_eq!((Account::home_of(0, "/srv"), Account::home_of(1000, "/")), ("/srv", "/"));
}

#[test]
fn odd_text_is_no_folder() {
    // Lengths in the middle of a letter must not end the caller.
    for path in ["/Users/ann\u{e4}/Music", "/home/lxe-100\u{20ac}", "/sdcar\u{1f4da}/Download", "/"] {
        let _ = (linux::real(path, &anna()), linux::shown(path, &anna()), windows::real(path, &anna()), mac::real(path, &anna()), android::real(path, &anna()));
    }
}
