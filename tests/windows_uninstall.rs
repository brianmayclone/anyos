//! Which uninstaller belongs to a Windows program, from what installers write.
extern crate alloc;
#[path = "../libs/libwxecore/src/uninstall/matching.rs"]
mod matching;
use matching::*;
use std::collections::BTreeMap;

const USER: &str = "80000001-000003E8";
const LIST: &str = "KSOFTWARE/KMICROSOFT/KWINDOWS/KCURRENTVERSION/KUNINSTALL";

#[derive(Default)]
struct Store(BTreeMap<String, String>, Vec<&'static str>);

impl Store {
    fn add(mut self, hive: &str, key: &str, values: &[(&str, &str)]) -> Self {
        for (name, value) in values {
            self.0.insert(format!("{hive}/{LIST}/K{key}/V{name}"), (*value).into());
        }
        self
    }
    fn missing(mut self, file: &'static str) -> Self {
        self.1.push(file);
        self
    }
    fn find(&self, target: &str) -> Option<(String, String, String)> {
        let there = |file: &str| !self.1.iter().any(|gone| gone.eq_ignore_ascii_case(file));
        match find(self, USER, target, &there) {
            Answer::Found(found) => Some((found.name, found.program, found.arguments)),
            _ => None,
        }
    }
    /// The whole way with a package that claims the program or does not
    fn choose(&self, target: &str, package: Answer) -> Option<String> {
        let there = |file: &str| !self.1.iter().any(|gone| gone.eq_ignore_ascii_case(file));
        choose(self, USER, target, "Shortcut", &there, || package).map(|found| found.program)
    }
}

impl Registry for Store {
    fn keys(&self, path: &str) -> Vec<String> {
        let mut out: Vec<String> = self.0.keys().filter_map(|key| key.strip_prefix(path)?.strip_prefix('/')?.split_once('/').map(|p| p.0.into())).collect();
        out.dedup();
        out
    }
    fn text(&self, path: &str) -> Option<String> {
        self.0.get(path).filter(|text| !text.starts_with('#')).cloned()
    }
    fn number(&self, path: &str) -> Option<u32> {
        self.0.get(path)?.strip_prefix('#')?.parse().ok()
    }
}

const WIDE: &str = "800000026";
const NARROW: &str = "800000023";
const ZIP: [(&str, &str); 4] = [
    ("DISPLAYNAME", "7-Zip 25.01 (x64)"),
    ("DISPLAYICON", r"C:\Program Files\7-Zip\7zFM.exe"),
    ("INSTALLLOCATION", r"C:\Program Files\7-Zip\"),
    ("UNINSTALLSTRING", "\"C:\\Program Files\\7-Zip\\Uninstall.exe\""),
];

fn some(name: &str, program: &str, arguments: &str) -> Option<(String, String, String)> {
    Some((name.into(), program.into(), arguments.into()))
}

#[test]
fn the_folder_or_the_icon_connects_program_and_entry() {
    let store = Store::default().add(WIDE, "7-ZIP", &ZIP);
    let zip = some("7-Zip 25.01 (x64)", r"C:\Program Files\7-Zip\Uninstall.exe", "");
    assert_eq!(store.find(r"C:\Program Files\7-Zip\7zFM.exe"), zip);
    assert_eq!(store.find(r"c:\program files\7-zip\7zG.exe"), zip);
    assert_eq!(store.find(r"C:\Program Files\7-Zip2\7zFM.exe"), None);
    assert_eq!(store.find(r"C:\Program Files\Other\7zFM.exe"), None);
}

#[test]
fn an_entry_of_the_account_with_arguments_and_without_quotes() {
    let store = Store::default().add(USER, "SUMATRAPDF", &[
        ("DISPLAYNAME", "SumatraPDF"),
        ("INSTALLLOCATION", r"C:\Users\eva\AppData\Local\SumatraPDF"),
        ("UNINSTALLSTRING", r#""C:\Users\eva\AppData\Local\SumatraPDF\SumatraPDF.exe" -uninstall"#),
    ]).add(WIDE, "TOOL", &[
        ("DISPLAYNAME", "Tool"),
        ("UNINSTALLSTRING", r"C:\Program Files\The Tool.exe\unins000.exe /LOG"),
    ]).missing(r"C:\Program Files\The Tool.exe");
    assert_eq!(store.find(r"C:\Users\eva\AppData\Local\SumatraPDF\SumatraPDF.exe"),
        some("SumatraPDF", r"C:\Users\eva\AppData\Local\SumatraPDF\SumatraPDF.exe", "-uninstall"));
    assert_eq!(store.find(r"C:\Program Files\The Tool.exe\bin\tool.exe"),
        some("Tool", r"C:\Program Files\The Tool.exe\unins000.exe", "/LOG"));
}

#[test]
fn a_shared_folder_is_no_proof() {
    for place in [r"C:\", r"C:\Program Files", r"C:\Program Files (x86)\", r"C:\Program Files\Common Files\Vendor",
        r"C:\Users\eva\AppData\Local\Programs", r"C:\Users\eva\Documents", r"C:\Windows\System32", r"C:\ProgramData\Microsoft", r"C:\Program Files\X\..\Y"] {
        let store = Store::default().add(WIDE, "X", &[
            ("DISPLAYNAME", "X"), ("INSTALLLOCATION", place), ("UNINSTALLSTRING", r"C:\Program Files\X\u.exe"),
        ]);
        let target = format!(r"{}\Mine\mine.exe", place.trim_end_matches('\\'));
        assert_eq!(store.find(&target), None, "{place}");
    }
}

#[test]
fn games_of_steam_do_not_stand_for_steam() {
    let store = Store::default().add(NARROW, "STEAM", &[
        ("DISPLAYNAME", "Steam"),
        ("UNINSTALLSTRING", r"C:\Program Files (x86)\Steam\uninstall.exe"),
    ]).add(WIDE, "STEAM~0020APP~0020620", &[
        ("DISPLAYNAME", "A game"),
        ("INSTALLLOCATION", r"C:\Program Files (x86)\Steam\steamapps\common\Game"),
        ("UNINSTALLSTRING", r#""C:\Program Files (x86)\Steam\steam.exe" steam://uninstall/620"#),
    ]);
    assert_eq!(store.find(r"C:\Program Files (x86)\Steam\steam.exe").unwrap().0, "Steam");
    // The deeper folder counts, although the game lies in that of Steam.
    assert_eq!(store.find(r"C:\Program Files (x86)\Steam\steamapps\common\Game\game.exe"),
        some("A game", r"C:\Program Files (x86)\Steam\steam.exe", "steam://uninstall/620"));
}

#[test]
fn two_answers_are_none_but_both_views_are_one() {
    let store = Store::default().add(WIDE, "7-ZIP", &ZIP).add(NARROW, "7-ZIP", &ZIP);
    assert!(store.find(r"C:\Program Files\7-Zip\7zG.exe").is_some());
    let store = store.add(WIDE, "PLUGIN", &[
        ("DISPLAYNAME", "Plugin"), ("INSTALLLOCATION", r"C:\Program Files\7-Zip"), ("UNINSTALLSTRING", r"C:\Program Files\7-Zip\other.exe"),
    ]);
    assert_eq!(store.find(r"C:\Program Files\7-Zip\7zG.exe"), None);
    assert!(store.find(r"C:\Program Files\7-Zip\7zFM.exe").is_some(), "the icon names the program itself");
}

#[test]
fn hidden_missing_and_foreign_uninstallers_do_not_count() {
    let target = r"C:\Program Files\7-Zip\7zFM.exe";
    for (name, value) in [("SYSTEMCOMPONENT", "#1"), ("NOREMOVE", "#1"), ("PARENTKEYNAME", "Suite"), ("DISPLAYNAME", " "),
        ("UNINSTALLSTRING", r"C:\Windows\System32\cmd.exe /c del"), ("UNINSTALLSTRING", r"rundll32.exe x.dll,Remove"),
        ("UNINSTALLSTRING", r"D:\u.exe"), ("UNINSTALLSTRING", r"C:\Program Files\7-Zip\remove.bat"), ("UNINSTALLSTRING", "\"C:\\Program Files")] {
        assert_eq!(Store::default().add(WIDE, "7-ZIP", &ZIP).add(WIDE, "7-ZIP", &[(name, value)]).find(target), None, "{name} {value}");
    }
    assert_eq!(Store::default().add(WIDE, "7-ZIP", &ZIP).missing(r"C:\Program Files\7-Zip\Uninstall.exe").find(target), None);
    assert!(Store::default().add(WIDE, "7-ZIP", &ZIP).add(WIDE, "7-ZIP", &[("NOREMOVE", "#0")]).find(target).is_some());
}

#[test]
fn windows_installer_gets_only_the_code_of_the_product() {
    let entry = |line: &str| Store::default().add(WIDE, "A", &[("DISPLAYNAME", "A"), ("INSTALLLOCATION", r"C:\Program Files\A"), ("UNINSTALLSTRING", line)]).find(r"C:\Program Files\A\a.exe");
    let code = "{23170F69-40C1-2702-2501-000001000000}";
    let expected = some("A", r"C:\Windows\System32\msiexec.exe", "/x {23170F69-40C1-2702-2501-000001000000}");
    assert_eq!(entry(&format!("MsiExec.exe /I{code} TRANSFORMS=evil.mst")), expected);
    assert_eq!(entry(&format!(r"C:\Windows\System32\msiexec.exe /X {code}")), expected);
    assert_eq!(entry("MsiExec.exe /X{1234}"), None);
    assert_eq!(entry("MsiExec.exe /X{"), None);
}

const HOST: &str = r"C:\Program Files\Host\";

fn neighbor(name: &'static str, program: &'static str) -> [(&'static str, &'static str); 3] {
    [("DISPLAYNAME", name), ("INSTALLLOCATION", HOST), ("UNINSTALLSTRING", program)]
}

#[test]
fn without_an_entry_the_uninstaller_of_the_own_folder_counts() {
    let store = Store::default();
    let beside = |target| store.choose(target, Answer::Nobody);
    assert_eq!(beside(r"C:\Program Files (x86)\Notepad++\notepad++.exe").as_deref(), Some(r"C:\Program Files (x86)\Notepad++\uninstall.exe"));
    for target in [r"C:\Program Files\a.exe", r"C:\a.exe", r"C:\Windows\notepad.exe", r"C:\Users\eva\Downloads\a.exe"] {
        assert_eq!(beside(target), None, "{target}");
    }
    let package = Answer::Found(Uninstaller { name: "P".into(), program: "msiexec".into(), arguments: String::new() });
    assert_eq!(store.choose(r"C:\Program Files\A\a.exe", package).as_deref(), Some("msiexec"));
    assert_eq!(store.choose(r"C:\Program Files\A\a.exe", Answer::Unclear), None);
}

#[test]
fn an_unclear_entry_never_leads_to_the_uninstaller_of_a_neighbor() {
    let plugin = r"C:\Program Files\Host\plugin.exe";
    let package = || Answer::Found(Uninstaller { name: "P".into(), program: "msiexec".into(), arguments: String::new() });
    let host = neighbor("Host", r"C:\Program Files\Host\uninstall.exe");
    let other = neighbor("Plugin", r"C:\Program Files\Host\plugin-remove.exe");
    let two = Store::default().add(WIDE, "HOST", &host).add(WIDE, "PLUGIN", &other);
    let fixed = Store::default().add(WIDE, "HOST", &host).add(WIDE, "HOST", &[("NOREMOVE", "#1")]);
    let hidden = Store::default().add(WIDE, "HOST", &host).add(WIDE, "HOST", &[("SYSTEMCOMPONENT", "#1")]);
    let part = Store::default().add(WIDE, "HOST", &host).add(WIDE, "HOST", &[("PARENTKEYNAME", "Suite")]);
    let gone = Store::default().add(WIDE, "PLUGIN", &other).missing(r"C:\Program Files\Host\plugin-remove.exe");
    let elsewhere = Store::default().add(WIDE, "HOST", &host).add(WIDE, "HOST", &[("INSTALLLOCATION", r"D:\Games")]);
    for (name, store) in [("two", two), ("fixed", fixed), ("hidden", hidden), ("part", part), ("gone", gone)] {
        assert_eq!(store.choose(plugin, Answer::Nobody), None, "{name}");
        assert_eq!(store.choose(plugin, package()), None, "{name}");
    }
    // Its uninstaller lies beside the program, and no other place is known.
    assert_eq!(elsewhere.choose(plugin, Answer::Nobody).as_deref(), Some(r"C:\Program Files\Host\uninstall.exe"));
    // One that must stay counts against its neighbor too.
    let fixed_plugin = Store::default().add(WIDE, "HOST", &host).add(WIDE, "PLUGIN", &other).add(WIDE, "PLUGIN", &[("NOREMOVE", "#1"), ("DISPLAYICON", plugin)]);
    assert_eq!(fixed_plugin.choose(plugin, Answer::Nobody), None);
}
