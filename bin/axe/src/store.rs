//! Install only signed APKs bound to a signed catalog or a pinned release. A catalog
//! row is display data and is never an authority for a download or launch.
extern crate alloc;
#[path = "store_cache.rs"]
mod cache;
#[path = "store_desktop.rs"]
pub(crate) mod desktop;
#[path = "store_import.rs"]
mod import;
#[path = "store_row.rs"]
mod row;
#[path = "store_stamp.rs"]
mod stamp;
use crate::repo::{self, original, Entry, Package, Snapshot, TWO_FAS};
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use libaxe::{Source, SOURCES};
use anyos_std::{fs, println, sys};
use core::{
    fmt::Write,
    sync::atomic::{AtomicU32, Ordering},
};
use libtls::crypto::sha256::sha256;
const AEGIS: &str = "com.beemdevelopment.aegis";
/// Parts of games that the first versions unpacked next to the packages.
const OLD_LIBRARIES: [&str; 5] =
    ["AXEStore3.so", "AXEStore4.so", "AXEStore4-freetype.so", "AXEStore5.so", "AXEStore5-freetype.so"];
type Result<T> = core::result::Result<T, &'static str>;

fn now() -> Result<u64> {
    let mut time = [0; 8];
    sys::time(&mut time);
    let year = u16::from_le_bytes([time[0], time[1]]) as u64;
    let month = time[2] as u64;
    let day = time[3] as u64;
    if !(2024..=2099).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err("Set the system clock");
    }
    let mut days = (year - 1970) * 365 + (year - 1969) / 4;
    for m in 1..month {
        days += match m {
            2 if year % 4 == 0 => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
    }
    Ok(
        ((days + day - 1) * 86400 + time[4] as u64 * 3600 + time[5] as u64 * 60 + time[6] as u64)
            * 1000,
    )
}
fn info(path: &str) -> Option<[u32; 7]> {
    let mut data = [0; 7];
    (fs::lstat(path, &mut data) == 0).then_some(data)
}
fn directory(path: &str) -> Result<()> {
    if info(path).is_none() {
        fs::mkdir(path);
    }
    if !info(path).is_some_and(|s| s[0] == 1 && s[2] & 1 == 0) {
        return Err("Store directory unavailable");
    }
    Ok(())
}
pub(crate) fn read(path: &str, limit: usize) -> Result<Vec<u8>> {
    use anyos_std::fs::Read;
    let s = info(path).ok_or("File missing")?;
    if s[0] != 0 || s[2] & 1 != 0 || s[1] as usize > limit {
        return Err("Invalid file");
    }
    let mut file = fs::File::open(path).map_err(|_| "Read failed")?;
    let mut data = Vec::new();
    data.try_reserve_exact(s[1] as usize)
        .map_err(|_| "Insufficient memory")?;
    data.resize(s[1] as usize, 0);
    let mut cursor = 0;
    while cursor < data.len() {
        let n = file.read(&mut data[cursor..]).map_err(|_| "Read failed")?;
        if n == 0 {
            return Err("Truncated file");
        }
        cursor += n;
    }
    Ok(data)
}
struct Temp(String);
impl Drop for Temp {
    fn drop(&mut self) {
        fs::unlink(&self.0);
    }
}
impl Temp {
    fn new(path: &str) -> Result<Self> {
        let name = format!("{path}.part");
        if let Some(s) = info(&name) {
            if s[0] != 0 || s[2] & 1 != 0 || fs::unlink(&name) != 0 {
                return Err("Unsafe staging path");
            }
        }
        Ok(Self(name))
    }
    fn publish(self, path: &str) -> Result<()> {
        if fs::rename(&self.0, path) != 0 {
            return Err("Could not publish verified file");
        }
        Ok(())
    }
}
fn publish(path: &str, bytes: &[u8]) -> Result<()> {
    let stage = Temp::new(path)?;
    fs::write_bytes(&stage.0, bytes).map_err(|_| "Staging write failed")?;
    if read(&stage.0, bytes.len())? != bytes {
        return Err("Staging check failed");
    }
    stage.publish(path)
}
static PROGRESS: AtomicU32 = AtomicU32::new(0);
extern "C" fn downloaded(bytes: u32, _total: u32, expected: u64) {
    if expected == 0 {
        return;
    }
    let n = 10 + ((bytes as u64 * 70 / expected.max(1)).min(70) as u32);
    if PROGRESS.swap(n, Ordering::Relaxed) != n {
        println!("AXE-PROGRESS {} Receiving package data", n);
    }
}
fn fetch(url: &str, target: &str, size: usize) -> Result<Temp> {
    let stage = Temp::new(target)?;
    if !libhttp_client::init() {
        return Err("HTTP library unavailable");
    }
    if !libhttp_client::download_progress(
        url,
        &stage.0,
        downloaded,
        if target.ends_with("entry.jar") {
            0
        } else {
            size as u64
        },
    ) {
        return Err("Android HTTPS download failed");
    }
    Ok(stage)
}
/// F-Droid keeps the file names of the first AXE versions.
fn stored(dir: &str, source: &Source, name: &str) -> String {
    if source.key == SOURCES[0].key {
        format!("{dir}/{name}")
    } else {
        format!("{dir}/{}-{name}", source.key)
    }
}
/// Files of one source: `entry.jar` is the newest signature. `index-v2.json`
/// belongs to it, or to the older `base.jar` together with `changes-TIME.json`.
struct Files<'a> {
    dir: &'a str,
    source: &'static Source,
}
impl Files<'_> {
    fn at(&self, name: &str) -> String {
        stored(self.dir, self.source, name)
    }
    fn changes(&self, entry: &Entry) -> String {
        self.at(&format!("changes-{}.json", entry.timestamp))
    }
    fn base(&self) -> Option<Entry> {
        let jar = |name| read(&self.at(name), 65536).ok().and_then(|jar| repo::base(jar, self.source));
        jar("base.jar").or_else(|| jar("entry.jar"))
    }
    /// What is stored for `entry`, checked.
    fn load(&self, entry: &Entry) -> Option<Snapshot> {
        let index = read(&self.at("index-v2.json"), repo::INDEX_LIMIT).ok()?;
        if index.len() == entry.index.size {
            if let Some(whole) = Snapshot::whole(entry, index) {
                return Some(whole);
            }
            return None;
        }
        let base = self.base()?;
        let size = entry.since(base.timestamp)?.size;
        Snapshot::changed(entry, &base, index, read(&self.changes(entry), size).ok()?)
    }
    /// Changes of other catalogs than `entry` have no use any more.
    fn tidy(&self, entry: &Entry) {
        let keep = self.changes(entry);
        let start = self.at("changes-");
        for item in fs::read_dir(self.dir).into_iter().flatten() {
            let path = format!("{}/{}", self.dir, item.name);
            if path.starts_with(&start) && path != keep && !item.is_dir() && !item.is_symlink {
                fs::unlink(&path);
            }
        }
    }
}
fn stored_catalog(dir: &str, source: &'static Source) -> Result<Snapshot> {
    let files = Files { dir, source };
    let now = now()?;
    let entry = read(&files.at("entry.jar"), 65536).ok().and_then(|jar| repo::entry(jar, now, source));
    let entry = entry.ok_or("Refresh the app catalog first")?;
    files.load(&entry).ok_or("The catalog does not match its signature")
}
/// Bring the catalog of one source up to date. Only the short moments that
/// replace files hold the lock of all transactions, so an app can be
/// installed during a long download. `trusted`: the stored files belong to the
/// stored signature, so an unchanged signature answers everything.
fn refresh(dir: &str, source: &'static Source, trusted: bool) -> Result<()> {
    let files = Files { dir, source };
    let entry_path = files.at("entry.jar");
    let index_path = files.at("index-v2.json");
    println!("AXE-PROGRESS 1 Checking the signature of {}", source.name);
    let stage = fetch(&format!("{}/entry.jar", source.base), &entry_path, 65536)?;
    let signed = repo::entry(read(&stage.0, 65536)?, now()?, source).ok_or("Invalid or expired catalog signature")?;
    let known = read(&entry_path, 65536).ok().and_then(|jar| repo::base(jar, source));
    if known.is_some_and(|e| e.timestamp > signed.timestamp) {
        return Err("The catalog is older than the stored one");
    }
    if trusted && read(&stage.0, 65536)? == read(&entry_path, 65536)? {
        return Ok(());
    }
    // The list is large, so one reading has to answer both questions: is it
    // the current one, and if not, can the changes be applied to it?
    let index = read(&index_path, repo::INDEX_LIMIT).ok();
    let is_stored = |file: &repo::Signed| index.as_ref().is_some_and(|index| file.matches(index));
    let current = is_stored(&signed.index);
    let base = if current { None } else { files.base().filter(|base| is_stored(&base.index)) };
    drop(index);
    let changes_stored = base.as_ref().and_then(|base| signed.since(base.timestamp)).is_some_and(|changes| {
        read(&files.changes(&signed), changes.size).is_ok_and(|bytes| changes.matches(&bytes))
    });
    if current || changes_stored {
        let _guard = lock()?;
        stage.publish(&entry_path)?;
        return Ok(());
    }
    if let Some((base, changes)) = base.and_then(|base| Some((base.timestamp, signed.since(base.timestamp)?))) {
        let url = format!("{}{}", source.base, repo::changes_name(base));
        let target = files.changes(&signed);
        if let Ok(download) = fetch(&url, &target, changes.size) {
            if read(&download.0, changes.size).is_ok_and(|bytes| changes.matches(&bytes)) {
                let _guard = lock()?;
                if info(&files.at("base.jar")).is_none() {
                    publish(&files.at("base.jar"), &read(&entry_path, 65536)?)?;
                }
                download.publish(&target)?;
                stage.publish(&entry_path)?;
                files.tidy(&signed);
                println!("AXE_CATALOG_CHANGES {} {}", source.key, changes.size);
                return Ok(());
            }
        }
    }
    let download = fetch(&format!("{}/index-v2.json", source.base), &index_path, signed.index.size)?;
    if !signed.index.matches(&read(&download.0, signed.index.size)?) {
        return Err("The catalog does not match its signature");
    }
    let _guard = lock()?;
    download.publish(&index_path)?;
    stage.publish(&entry_path)?;
    fs::unlink(&files.at("base.jar"));
    files.tidy(&signed);
    println!("AXE_CATALOG_WHOLE {} {}", source.key, signed.index.size);
    Ok(())
}
/// The lock of everything that changes the store of a user. It belongs to the
/// kernel and ends with the process.
fn lock() -> Result<fs::File> {
    let start = sys::uptime_ms();
    loop {
        if let Ok(file) = fs::File::open_with("/System/bin/axe", fs::O_EXLOCK) {
            return Ok(file);
        }
        // Somebody else only replaces files or reads the catalog.
        if sys::uptime_ms().wrapping_sub(start) > 20_000 {
            return Err("Another Android app is being installed");
        }
        anyos_std::process::sleep(100);
    }
}
/// Where a download waits, and where the first versions kept installed packages.
fn path(dir: &str, id: &str) -> String {
    if id == AEGIS {
        format!("{dir}/AXEStore.apk")
    } else if id == TWO_FAS {
        format!("{dir}/AXEStore2.apk")
    } else {
        format!("{dir}/{}.apk", repo::hex(&sha256(id.as_bytes())))
    }
}
fn render(dir: &str, Catalog { packages, moved, complete }: &Catalog) -> Result<()> {
    println!("AXE-PROGRESS 92 Updating Android catalog");
    let mut tsv = String::new();
    let mut icons = String::new();
    let mut updates = 0;
    let apps = crate::apps::installed();
    for p in packages {
        if let Some(icon) = &p.icon {
            icons.push_str(icon);
        }
        let name = if p.title.trim().is_empty() || p.title.len() > 256 {
            &p.id
        } else {
            &p.title
        };
        // What an earlier version installed moves over when it is opened.
        let present = apps.contains_key(&p.id) || info(&path(dir, &p.id)).is_some();
        // The same publisher offers a newer version.
        let update = apps.get(&p.id).is_some_and(|app| p.code > app.code && p.signer == app.signer);
        updates += usize::from(update);
        let _ = writeln!(
            tsv,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            p.id,
            name,
            p.version,
            p.summary,
            if update { 2 } else { present as u8 },
            crate::apps::available() as u8,
            p.source
        );
    }
    if tsv.len() > 8 * 1024 * 1024 {
        return Err("Android catalog exceeds Store capacity");
    }
    publish(&format!("{dir}/icons.tsv"), icons.as_bytes())?;
    publish(&format!("{dir}/catalog.tsv"), tsv.as_bytes())?;
    if *complete {
        stamp::set(dir, &stamp::Listed { updates, moved: moved.clone() });
    } else {
        stamp::clear(dir);
    }
    println!("AXE-PROGRESS 100 Android catalog ready");
    println!(
        "AXE catalog: {} authenticated packages, 1 pinned upstream release",
        packages.len() - 1
    );
    Ok(())
}
/// `file` is a document to open an app with.
pub fn run(action: &str, id: &str, file: Option<&str>) -> core::result::Result<(), String> {
    if !id.is_empty() && !repo::valid_id(id) {
        return Err("Invalid Android package ID".into());
    }
    let dir = libaxe::store_dir().ok_or("Account home unavailable")?;
    if action == "open" {
        migrate(&dir, id)?;
        if id == TWO_FAS {
            import::offer(&dir)?;
        }
        return crate::apps::open(id, file);
    }
    if file.is_some() {
        return Err("This app cannot open files.".into());
    }
    transaction(action, id)
}
/// Prepare the Store request without starting a session or offering data import.
pub fn shortcut(id: &str) -> core::result::Result<Option<String>, String> {
    if !repo::valid_id(id) {
        return Err("Invalid Android package ID".into());
    }
    let dir = libaxe::store_dir().ok_or("Account home unavailable")?;
    migrate(&dir, id)?;
    let app = crate::apps::find(id).ok_or("This app is not installed.")?;
    Ok(desktop::shortcut(&dir, &app))
}

fn migrate(dir: &str, id: &str) -> core::result::Result<(), String> {
    if !crate::apps::available() {
        return Err(crate::apps::NO_RUNTIME.into());
    }
    let old = path(dir, id);
    if crate::apps::find(id).is_none() && info(&old).is_some() {
        // Installed by an earlier AXE version.
        let checked = crate::apps::Checked::from_bytes(read(&old, repo::APK_LIMIT)?)?;
        if checked.manifest.package != id {
            return Err("Invalid Android package ID".into());
        }
        crate::apps::install(checked)?;
        fs::unlink(&old);
        for name in OLD_LIBRARIES {
            fs::unlink(&format!("{dir}/{name}"));
        }
    }
    Ok(())
}
struct Catalog {
    packages: Vec<Package>,
    /// See `stamp::Listed`.
    moved: Vec<String>,
    /// Every source was there and right.
    complete: bool,
}
/// The packages of all sources, each app once. One source that is missing
/// does not hide the others.
fn catalog(dir: &str) -> Result<Catalog> {
    let apps = crate::apps::installed();
    let mut packages: Vec<Package> = Vec::new();
    let mut known: BTreeMap<String, usize> = BTreeMap::new();
    let mut moved = Vec::new();
    let mut problem = None;
    for source in &SOURCES {
        let snapshot = match stored_catalog(dir, source) {
            Ok(snapshot) => snapshot,
            Err(message) => {
                problem = problem.or(Some(message));
                continue;
            }
        };
        let mut add = |p: Package| match known.get(&p.id) {
            // Reserve the identity even if a source carries a different 2FAS build.
            _ if p.id == TWO_FAS => (),
            Some(&at) => {
                // Only the publisher of the installed app can update it.
                let signer = apps.get(&p.id).map(|app| &app.signer);
                if signer == Some(&p.signer) && signer != Some(&packages[at].signer) {
                    moved.push(p.id.clone());
                    packages[at] = p;
                }
            }
            None => {
                known.insert(p.id.clone(), packages.len());
                packages.push(p);
            }
        };
        if repo::catalog(&snapshot, source, &mut add).is_none() {
            problem = problem.or(Some("Invalid app catalog"));
        }
    }
    if problem.is_some() {
        // The next refresh looks at the files themselves.
        stamp::clear(dir);
    }
    if packages.is_empty() {
        return Err(problem.unwrap_or("Invalid app catalog"));
    }
    packages.push(original());
    Ok(Catalog { packages, moved, complete: problem.is_none() })
}
/// A source that cannot be reached keeps its last verified catalog.
/// Returns how many could not be brought up to date.
fn refresh_all(dir: &str) -> Result<usize> {
    // One refresh at a time. The next one finds its work done.
    let path = format!("{dir}/refresh.lock");
    if info(&path).is_none() {
        fs::write_bytes(&path, b"").map_err(|_| "Store directory unavailable")?;
    }
    let _guard = loop {
        match fs::File::open_with(&path, fs::O_EXLOCK) {
            Ok(file) => break file,
            Err(_) => anyos_std::process::sleep(200),
        }
    };
    let trusted = stamp::current(dir).is_some();
    let mut missed = 0;
    for source in &SOURCES {
        match refresh(dir, source, trusted) {
            Ok(()) => (),
            Err(message) => {
                println!("axe: {}: {}", source.name, message);
                missed += 1;
            }
        }
    }
    Ok(missed)
}
/// Bring installed apps to the version of the catalog. Only the publisher of
/// an app can update it, and an app that runs is left for the next time.
fn update_apps(dir: &str, packages: &[Package]) {
    for (id, app) in crate::apps::installed() {
        let Some(p) = packages.iter().find(|p| p.id == id && p.code > app.code && p.signer == app.signer) else {
            continue;
        };
        if crate::running::Running::closed(&id).is_none() {
            continue;
        }
        match update_app(dir, packages, p) {
            Ok(true) => println!("AXE_UPDATED {} {}", id, p.version),
            Ok(false) => println!("AXE_UPDATE_LATER {}", id),
            Err(message) => println!("axe: {}: {}", id, message),
        }
    }
}
/// The signatures of all sources: the same ones mean the same catalog.
fn signatures(dir: &str) -> Vec<Option<Vec<u8>>> {
    SOURCES.iter().map(|source| read(&Files { dir, source }.at("entry.jar"), 65536).ok()).collect()
}
/// False if the app was opened meanwhile.
fn update_app(dir: &str, packages: &[Package], p: &Package) -> core::result::Result<bool, String> {
    let bytes = match cache::lookup(dir, p) {
        Some(bytes) => bytes,
        None => {
            // Not the file of an installation that the user starts meanwhile.
            let download = fetch(&p.url(), &format!("{}.update", path(dir, &p.id)), p.size)?;
            repo::verify_apk(read(&download.0, p.size)?, p)?
        }
    };
    let _guard = lock()?;
    cache::remember(dir, Some(packages), p, &bytes);
    let prepared = crate::apps::prepare(crate::apps::Checked::from_bytes(bytes)?)?;
    crate::apps::try_finish(prepared)
}
/// Install a package of the signed catalog for the general runtime.
fn install(dir: &str, packages: Option<&[Package]>, p: &Package) -> core::result::Result<(), String> {
    if let Some(app) = crate::apps::find(&p.id).filter(|app| app.digest == p.digest) {
        return desktop::reinstall(dir, &app);
    }
    let verified = match cache::lookup(dir, p) {
        Some(bytes) => bytes,
        None => {
            let download = fetch(&p.url(), &path(dir, &p.id), p.size)?;
            println!("AXE-PROGRESS 82 Checking the publisher");
            let verified = repo::verify_apk(read(&download.0, p.size)?, p)?;
            drop(download);
            cache::remember(dir, packages, p, &verified);
            verified
        }
    };
    println!("AXE-PROGRESS 87 Installing");
    crate::apps::install(crate::apps::Checked::from_bytes(verified)?)?;
    Ok(())
}
fn transaction_list(dir: &str) -> Result<()> {
    render(dir, &catalog(dir)?)
}
fn transaction(action: &str, id: &str) -> core::result::Result<(), String> {
    if !id.is_empty() && !repo::valid_id(id) {
        return Err("Invalid Android package ID".into());
    }
    let dir = libaxe::store_dir().ok_or("Account home unavailable")?;
    if anyos_std::process::getuid() == 0 {
        // The store of the administrator lies in it.
        directory("/System/axe")?;
    }
    directory(&dir)?;
    let mut missed = 0;
    let mut loaded = None;
    // The list of the App Store may come from the system, so the first
    // installation can be what needs the catalog.
    if matches!(action, "catalog" | "refresh" | "update") || (action == "install" && stamp::current(&dir).is_none() && !SOURCES.iter().any(|s| stored_catalog(&dir, s).is_ok())) {
        missed = refresh_all(&dir)?;
        if action == "update" && stamp::current(&dir).is_none_or(|listed| listed.updates > 0) {
            let signed = signatures(&dir);
            let catalog = catalog(&dir)?;
            update_apps(&dir, &catalog.packages);
            loaded = Some((signed, catalog));
        }
    }
    let _guard = lock()?;
    if action == "remove" && crate::apps::find(id).is_some() {
        let listed = stamp::current(&dir);
        crate::apps::remove(id)?;
        if id == TWO_FAS {
            import::forget(&dir);
        }
        if listed.and_then(|listed| row::change(&dir, id, false, listed)).is_none() {
            // The list of the App Store may not exist yet.
            let _ = transaction_list(&dir);
        }
        return Ok(());
    }
    if action == "install" && crate::apps::available() {
        if let Some((listed, p)) = row::package(&dir, id) {
            install(&dir, None, &p)?;
            if row::change(&dir, id, true, listed).is_none() {
                transaction_list(&dir)?;
            }
            return Ok(());
        }
    }
    // The background service tries again soon. A source that is
    // just publishing has a signature for another list for some minutes.
    let outcome = if action != "catalog" && missed > 0 { Err("Some app catalogs are not up to date.".into()) } else { Ok(()) };
    if id.is_empty() && loaded.is_none() && stamp::current(&dir).is_some() {
        println!("AXE_CATALOG_SAME");
        println!("AXE-PROGRESS 100 Android catalog ready");
        return outcome;
    }
    // Another process may have renewed the catalog during the updates.
    let catalog = match loaded {
        Some((signed, catalog)) if signed == signatures(&dir) => catalog,
        _ => catalog(&dir)?,
    };
    let packages = &catalog.packages;
    println!("AXE-PROGRESS {} Verifying Android catalog", if id.is_empty() { 82 } else { 5 });
    if id.is_empty() {
        cache::prune(&dir, Some(packages), None);
        render(&dir, &catalog)?;
        return outcome;
    }
    let Some(p) = packages.iter().find(|p| p.id == id) else {
        return Err("Package absent from signed index".into());
    };
    let file = path(&dir, id);
    match action {
        "install" if !crate::apps::available() => return Err(crate::apps::NO_RUNTIME.into()),
        "install" => install(&dir, Some(packages), p)?,
        "remove" => {
            if id == TWO_FAS && !import::forget(&dir) {
                return Err("Removal failed".into());
            }
            if info(&file).is_some() && fs::unlink(&file) != 0 {
                return Err("Removal failed".into());
            }
            desktop::drop_entry(&dir, id);
        }
        _ => return Err("Unknown Android operation".into()),
    }
    Ok(render(&dir, &catalog)?)
}
