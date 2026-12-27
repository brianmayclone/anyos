//! What Windows installers write about file types, as anyOS reads it.
extern crate alloc;
#[path = "../libs/libwxecore/src/file_types.rs"]
mod file_types;
use file_types::*;
use std::collections::BTreeMap;

/// Paths as in the store: hive, `K` and key, at last `V` and value
struct Store(BTreeMap<String, String>);

impl Registry for Store {
    fn keys(&self, path: &str) -> Vec<String> {
        let mut out: Vec<String> = self.0.keys().filter_map(|key| key.strip_prefix(path)?.strip_prefix('/')?.split_once('/').map(|p| p.0.into())).collect();
        out.dedup();
        out
    }
    fn values(&self, path: &str) -> Vec<String> {
        self.0.keys().filter_map(|key| key.strip_prefix(path)?.strip_prefix('/').filter(|rest| !rest.contains('/')).map(String::from)).collect()
    }
    fn text(&self, path: &str) -> Option<String> {
        self.0.get(path).cloned()
    }
}

const USER: &str = "80000001-000003E8";
const SEVEN: &str = r"C:\Program Files\7-Zip\7zFM.exe";
const PAINT: &str = r"C:\Windows\System32\mspaint.exe";
const NOTES: &str = r"C:\Program Files\Größe\Notes.exe";

fn store() -> Store {
    let m = "800000026/KSOFTWARE";
    let entries = [
        // 7-Zip: the ending names a class
        (format!("{m}/KCLASSES/K~002E7Z/V"), "7-Zip.7z"),
        (format!("{m}/KCLASSES/K7-ZIP~002E7Z/KSHELL/V"), ""),
        (format!("{m}/KCLASSES/K7-ZIP~002E7Z/KSHELL/KOPEN/KCOMMAND/V"), "\"C:\\Program Files\\7-Zip\\7zFM.exe\" \"%1\""),
        // Paint: one more program for an ending of somebody else
        (format!("{m}/KCLASSES/K~002EBMP/V"), "Other.Picture"),
        (format!("{m}/KCLASSES/K~002EBMP/VCONTENT~0020TYPE"), "image/bmp"),
        (format!("{m}/KCLASSES/K~002EBMP/KOPENWITHPROGIDS/VPAINT~002EPICTURE"), ""),
        (format!("{m}/KCLASSES/KPAINT~002EPICTURE/KSHELL/KOPEN/KCOMMAND/V"), "%SystemRoot%\\System32\\mspaint.exe \"%1\" /x %*"),
        // An installer without quotes, and a verb of its own
        (format!("{m}/KREGISTEREDAPPLICATIONS/VNOTES"), "Software\\My Notes\\Capabilities"),
        (format!("{m}/KMY~0020NOTES/KCAPABILITIES/KFILEASSOCIATIONS/V~002ENOTE"), "Notes.1"),
        (format!("{m}/KMY~0020NOTES/KCAPABILITIES/KFILEASSOCIATIONS/V~002EEXE"), "Notes.1"),
        (format!("{m}/KCLASSES/KNOTES~002E1/KSHELL/V"), "edit"),
        (format!("{m}/KCLASSES/KNOTES~002E1/KSHELL/KEDIT/KCOMMAND/V"), "C:\\Program Files\\Größe\\Notes.exe /dde"),
        // Only for this user
        (format!("{USER}/KSOFTWARE/KCLASSES/KAPPLICATIONS/K7ZFM~002EEXE/KSUPPORTEDTYPES/V~002EISO"), ""),
        (format!("{USER}/KSOFTWARE/KCLASSES/KAPPLICATIONS/K7ZFM~002EEXE/KSHELL/KOPEN/KCOMMAND/V"), "\"C:\\Program Files\\7-Zip\\7zFM.exe\" \"%1\""),
        // Broken entries
        (format!("{m}/KCLASSES/K~002E/V"), "Notes.1"),
        (format!("{m}/KCLASSES/K~002EA~0020B/V"), "Notes.1"),
        (format!("{m}/KCLASSES/K~002EGONE/V"), "Nobody"),
        (format!("{m}/KCLASSES/K~00/V"), "Notes.1"),
    ];
    Store(entries.into_iter().map(|(path, text)| (path, text.into())).collect())
}

#[test]
fn installed_programs() {
    let types = all(&store(), USER);
    assert_eq!(opens(&types, SEVEN), ".7z .iso");
    assert_eq!(opens(&types, PAINT), ".bmp=image/bmp");
    assert_eq!(opens(&types, NOTES), ".note");
    assert_eq!(opens(&types, r"C:\other.exe"), "");
    assert_eq!(types.len(), 4);
}

#[test]
fn a_removed_program_opens_nothing() {
    let mut store = store();
    store.0.retain(|path, _| !path.contains("7-ZIP") && !path.contains("7ZFM"));
    assert_eq!(opens(&all(&store, USER), SEVEN), "");
}

#[test]
fn a_file_for_the_program() {
    let types = all(&store(), USER);
    let file = "/Users/Jörg/Downloads/Größe & Maß (1).7z";
    assert_eq!(arguments(&types, SEVEN, file), format!("\"{file}\""));
    assert_eq!(arguments(&types, PAINT, r"C:\a b.BMP"), r#""C:\a b.BMP" /x"#);
    assert_eq!(arguments(&types, NOTES, r"C:\a.note"), r#"/dde "C:\a.note""#);
    // "Open With" also offers it for other files.
    assert_eq!(arguments(&types, NOTES, r"C:\a.txt"), r#""C:\a.txt""#);
    assert_eq!(arguments(&types, NOTES, "/no ending"), "\"/no ending\"");
}
