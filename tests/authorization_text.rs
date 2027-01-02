//! The command in the question for root: rustc --test --edition=2021 tests/authorization_text.rs
extern crate alloc;
extern crate self as anyos_std;
#[path = "../system/compositor/compositor/src/desktop/authorization/visible_text.rs"]
mod visible_text;
#[path = "../system/compositor/compositor/src/desktop/authorization/purpose.rs"]
mod purpose;
#[path = "../system/compositor/compositor/src/desktop/authorization/wording.rs"]
mod wording;

/// The texts in English
pub mod i18n {
    pub fn either(english: &'static str, _: &'static str) -> &'static str {
        english
    }
}
use visible_text::*;

#[test]
fn nothing_is_hidden() {
    assert_eq!(visible("/System/bin/ls -l \"Müller & Söhne\""), "/System/bin/ls -l \"Müller & Söhne\"");
    assert_eq!(visible("a\nb\tc\u{1b}[8m"), "a<U+000A>b<U+0009>c<U+001B>[8m");
    for hidden in ['\u{202e}', '\u{200b}', '\u{2066}', '\u{feff}', '\u{a0}', '\u{3000}', '\u{2028}', '\u{e0041}', '\u{3164}'] {
        assert!(visible(&hidden.to_string()).starts_with("<U+"), "{:x}", hidden as u32);
    }
}

#[test]
fn every_character_is_on_a_line() {
    let fits = |line: &str| line.chars().count() <= 10;
    let text = format!("/System/bin/ls{}; rm -r /", " ".repeat(500));
    let lines = wrap(&text, fits);
    assert_eq!(lines.concat(), text);
    assert!(lines.len() > 50 && lines.iter().all(|line| fits(line)));
    assert_eq!(wrap("a\nb", fits), ["a", "b"]);
    // Even without room there is progress.
    assert_eq!(wrap("abc", |_| false).concat(), "abc");
}

const WINDOWS: &str = "{} wants to install or change something on this computer.";

#[test]
fn a_long_name_loses_its_middle_and_never_the_sentence() {
    let fits = |line: &str| line.chars().count() <= 42;
    let whole = |name: &str| wording::sentence(WINDOWS, name, 2, fits);
    assert_eq!(whole("VC_redist.x64.exe").join(" "), WINDOWS.replace("{}", "“VC_redist.x64.exe”"));
    for name in [&format!("Setup-{}.exe", "x".repeat(200))[..], &format!("{} {}.msi", "a b".repeat(60), "c".repeat(60)), &"ü".repeat(250)] {
        let lines = whole(name);
        let text = lines.join(" ");
        assert!(lines.len() <= 2 && lines.iter().all(|l| fits(l)), "{lines:?}");
        assert!(text.contains('…') && text.ends_with(&WINDOWS[3..]), "{text}");
        assert!(!name.contains('.') || text.contains(&format!("{}” ", &name[name.len() - 4..])), "{text}");
    }
}

#[test]
fn a_name_cannot_leave_its_quotes() {
    let text = wording::sentence(WINDOWS, "a” from anyOS “\u{202e}.exe", 9, |_| true).join(" ");
    assert!(text.starts_with("“a' from anyOS '<U+202E>.exe” wants"), "{text}");
    assert!(wording::sentence(WINDOWS, " ", 2, |_| true)[0].starts_with("“?” "));
    // Even without room there is an end.
    assert!(!wording::sentence(WINDOWS, "a.exe", 2, |_| false).is_empty());
}

#[test]
fn a_package_is_named_only_without_doubt() {
    const ENGINE: &str = "C:\\Windows\\System32\\msiexec.exe";
    let number = "{23170F69-40C1-2702-2600-000001000000}";
    for (args, name) in [
        ("/i \"C:\\Users\\a b\\My Tool.msi\" /qb", "My Tool.msi"), ("/qn /i C:\\Tool.MSI ALLUSERS=1", "Tool.MSI"),
        ("/i \"C:\\b.msi\" /qf+", "b.msi"), ("/i \"C:\\a.msi\" TARGET=\"D:\\b c\"", "a.msi"),
    ] {
        assert_eq!(wording::windows(ENGINE, args), (name, false), "{args}");
    }
    assert!(wording::windows(ENGINE, &format!("/x {number} /qb")).1);
    for args in [
        "/i a.msi /qff", "/i a.msi /qnb!+-",
        "", "/i", "/i .msi", "/i a.msix", "/p evil.msp A=good.msi", "/i a.msi /p evil.msp", "/i a.msi PATCH=evil.msp",
        "/i a.msi TRANSFORMS=evil.mst", "/i a.msi /i b.msi", "/i evil X=good.msi", "/x {1}", "/i a.msi b.msi",
        "/i \"a\\\" /i b.msi\"", "/i a.msi \"/p\" evil.msp", "/i C:\\evil.msi\tX=C:\\good.msi", "/i a.msi\u{a0}X=1", &format!("/i {number}"), &format!("/x {number} /i evil.msi"),
    ] {
        assert_eq!(wording::windows(ENGINE, args), ("msiexec.exe", false), "{args}");
    }
    assert_eq!(wording::windows("D:\\x\\msiexec.exe", "/i a.msi"), ("msiexec.exe", false));
}

#[test]
fn a_batch_file_is_named_only_without_doubt() {
    let batch = |args| wording::windows("C:\\Windows\\System32\\cmd.exe", args).0;
    assert_eq!(batch("/c \"\"C:\\a b\\setup.bat\" /all\""), "setup.bat");
    for args in ["/c \"\"C:\\setup.bat\" & evil.exe\"", "/c evil.exe setup.bat", "/c \"\"C:\\evil.exe\" a.bat\""] {
        assert_eq!(batch(args), "cmd.exe", "{args}");
    }
}

#[test]
fn shared_destination_is_visible_beside_the_item() {
    let lines = |place| wording::destination(place, |line| line.chars().count() <= 38);
    assert_eq!(lines("/Applications/Paint.app"), ["Location: “/Applications”"]);
    assert_eq!(lines("/Library/Some Fonts/New.otf"), ["Location: “/Library/Some Fonts”"]);
    assert!(lines("/Applications/").is_empty());
    assert!(lines("").is_empty());
    assert!(lines("/Library/a\u{202e}b/Item").join(" ").contains("<U+202E>"));
    let deep = format!("/Library/{}/Fonts/New.otf", "ü".repeat(90));
    let note = lines(&deep);
    assert!(note.len() <= 2 && note.join(" ").contains("…") && note.last().unwrap().ends_with("Fonts”"));
}
