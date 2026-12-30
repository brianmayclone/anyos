//! Synthetic bundles and optional real images from `DMG_SAMPLES=FOLDER`. They are not in the repository.
use libdmg::{Error, Kind, Result, Source, Volume};
use libmxecore::{apps, inspect, inspect_package, plan, signature::{self, Signature}, Entry};

fn editor_volume(files: &[(&str, &[u8])]) -> Volume {
    linked_volume(files, &[])
}

fn linked_volume(files: &[(&str, &[u8])], links: &[(&str, &str)]) -> Volume {
    use libdmg::folder::{self, Item};

    let mut data = Vec::new();
    let mut items = Vec::new();
    for &(path, bytes) in files {
        data.extend_from_slice(bytes);
        items.push(Item {
            path: path.into(), kind: Kind::File, size: bytes.len() as u64,
            executable: path.contains("/MacOS/"), target: String::new(),
        });
    }
    for &(path, target) in links {
        items.push(Item { path: path.into(), kind: Kind::Link, size: 0, executable: false, target: target.into() });
    }
    folder::open(&items, Box::new(data)).unwrap()
}

/// Older installations have an Info.conf without file types. Inspecting the
/// bundle can recover them from Info.plist without touching the installed files.
#[test]
fn documents_of_an_older_installation() {
    let old = b"name=Editor\nmxe_id=org.example.editor\nmxe_exec=Contents/MacOS/Editor\n";
    let plist = br#"<plist version="1.0"><dict>
        <key>CFBundleIdentifier</key><string>org.example.editor</string>
        <key>CFBundleDocumentTypes</key><array><dict>
          <key>CFBundleTypeRole</key><string>Editor</string>
          <key>CFBundleTypeExtensions</key><array><string>drp</string></array>
        </dict></array>
    </dict></plist>"#;
    // Only the Mach-O header is needed to identify the architecture.
    let header = [0xfeed_facf, libmacho::CPU_X86_64, 3, 2, 0, 0, 0, 0].map(u32::to_le_bytes).concat();
    let volume = editor_volume(&[
        ("Editor.app/Info.conf", old),
        ("Editor.app/Contents/Info.plist", plist),
        ("Editor.app/Contents/MacOS/Editor", &header),
    ]);
    let app = inspect(&volume, volume.find("Editor.app").unwrap()).unwrap();
    assert_eq!(app.id, "org.example.editor");
    assert_eq!(app.opens, ".drp");
    let conf = volume.find("Editor.app/Info.conf").unwrap();
    assert_eq!(volume.content(conf, 1024).unwrap(), old);
}

#[test]
fn script_with_bundled_interpreter() {
    let plist = br#"<plist version="1.0"><dict><key>CFBundleExecutable</key><string>Editor</string></dict></plist>"#;
    let header = [0xfeed_facf, libmacho::CPU_ARM64, 0, 2, 0, 0, 0, 0].map(u32::to_le_bytes).concat();
    let check = |path: &str| {
        let script = format!("#!{path} -q\n");
        let volume = editor_volume(&[
            ("Editor.app/Contents/Info.plist", plist),
            ("Editor.app/Contents/MacOS/Editor", script.as_bytes()),
            ("Editor.app/Contents/MacOS/Helper", &header),
            ("Editor.app/Contents/MacOS/Script", b"#!/Applications/Editor.app/Contents/MacOS/Helper\n"),
            ("Other.app/Contents/MacOS/Helper", &header),
        ]);
        inspect(&volume, volume.find("Editor.app").unwrap())
    };
    let app = check("/Applications/Editor.app/Contents/MacOS/Helper").unwrap();
    assert!(app.arm && !app.intel);
    assert_eq!(app.executable, "Contents/MacOS/Editor");
    for path in [
        "/Library/Frameworks/Helper.framework/Helper",
        "/Applications/Other.app/Contents/MacOS/Helper",
        "/Applications/Editor.app/Contents/MacOS/../MacOS/Helper",
        "/Applications/Editor.app/Contents/MacOS/Missing",
        "/Applications/Editor.app/Contents/MacOS/Script",
    ] {
        assert!(check(path).is_err(), "{path}");
    }
}

const PLIST: &str = "Applications/Editor.app/Contents/Info.plist";
const PROGRAM: &str = "Applications/Editor.app/Contents/MacOS/Editor";
const HELPER: &str = "/Library/Frameworks/Foo.framework/Versions/1/Helper";
const LOCAL: &str = "Contents/Frameworks/Foo.framework/Versions/1/Helper";

fn package_plan(volume: &Volume) -> Result<Vec<Entry>> {
    let node = volume.find("Applications/Editor.app").unwrap();
    let app = inspect_package(volume, node)?;
    assert!(app.arm && !app.intel);
    plan(volume, &app)
}

#[test]
fn package_framework_for_script_or_load_command() {
    let script = format!("#!{HELPER} -q\n");
    let helper = [0xfeed_facf, libmacho::CPU_ARM64, 0, 2, 0, 0, 0, 0].map(u32::to_le_bytes).concat();
    // A Mach-O executable with one LC_LOAD_DYLIB and its padded install name.
    let len = (24 + HELPER.len() + 1).next_multiple_of(8) as u32;
    let mut binary = [0xfeed_facf, libmacho::CPU_ARM64, 0, 2, 1, len, 0, 0, 12, len, 24, 0, 0, 0]
        .map(u32::to_le_bytes).concat();
    binary.extend_from_slice(HELPER.as_bytes());
    binary.resize(32 + len as usize, 0);
    for program in [script.as_bytes(), binary.as_slice()] {
        let mut links = vec![("Library/Frameworks/Foo.framework/Versions/Current", "1")];
        if program.starts_with(b"#!") {
            links.push(("Applications/Editor.app/Contents/MacOS/Tool", HELPER));
        }
        let volume = linked_volume(&[
            (PLIST, b"<plist><dict></dict></plist>"), (PROGRAM, program), (&HELPER[1..], &helper),
            ("Library/Frameworks/Unused.framework/Tool", &helper),
        ], &links);
        let entries = package_plan(&volume).unwrap();
        let original = volume.find(&HELPER[1..]).unwrap();
        assert!(entries.iter().any(|e| matches!(e, Entry::File(n, path) if *n == original && path == LOCAL)));
        if program.starts_with(b"#!") {
            assert!(entries.iter().any(|e| matches!(e, Entry::Link(path, target)
                if path == "Contents/MacOS/Tool" && target == "../Frameworks/Foo.framework/Versions/1/Helper")));
        }
        assert!(entries.iter().any(|e| matches!(e, Entry::Link(path, target)
            if path == "Contents/Frameworks/Foo.framework/Versions/Current" && target == "1")));
        assert!(!entries.iter().any(|e| match e {
            Entry::File(_, path) | Entry::Folder(path) | Entry::Link(path, _) => path.contains("Unused.framework"),
        }));
    }
}

#[test]
fn package_framework_alias_stays_inside_its_version_tree() {
    let helper = [0xfeed_facf, libmacho::CPU_ARM64, 0, 2, 0, 0, 0, 0].map(u32::to_le_bytes).concat();
    let check = |current: &str| {
        let volume = linked_volume(&[
            (PLIST, b"<plist><dict></dict></plist>"),
            (PROGRAM, b"#!/Library/Frameworks/Foo.framework/Helper\n"),
            (&HELPER[1..], &helper),
            ("Library/Frameworks/Other.framework/Helper", &helper),
        ], &[
            ("Library/Frameworks/Foo.framework/Helper", "Versions/Current/Helper"),
            ("Library/Frameworks/Foo.framework/Versions/Current", current),
        ]);
        package_plan(&volume)
    };
    let entries = check("1").unwrap();
    assert!(entries.iter().any(|e| matches!(e, Entry::File(_, path) if path == LOCAL)));
    assert!(entries.iter().any(|e| matches!(e, Entry::Link(path, target)
        if path == "Contents/Frameworks/Foo.framework/Helper" && target == "Versions/Current/Helper")));
    assert!(check("Current").is_err());
    assert!(check("../../Other.framework").is_err());
}

#[test]
fn package_framework_must_be_present_separate_and_self_contained() {
    let script = format!("#!{HELPER}\n");
    let helper = [0xfeed_facf, libmacho::CPU_ARM64, 0, 2, 0, 0, 0, 0].map(u32::to_le_bytes).concat();
    let mut files = vec![(PLIST, b"<plist><dict></dict></plist>".as_slice()), (PROGRAM, script.as_bytes())];
    assert!(package_plan(&editor_volume(&files)).is_err());
    files.push((&HELPER[1..], &helper));
    let volume = editor_volume(&files);
    assert!(inspect(&volume, volume.find("Applications/Editor.app").unwrap()).is_err());
    assert!(package_plan(&volume).is_ok());
    let link = ("Library/Frameworks/Foo.framework/Tool", "/usr/bin/other");
    assert!(package_plan(&linked_volume(&files, &[link])).is_err());
    files.push(("Applications/Editor.app/Contents/Frameworks/Foo.framework/Versions/1/Helper", b"existing"));
    assert!(package_plan(&editor_volume(&files)).is_err());
}

struct File(std::fs::File);
impl Source for File {
    fn len(&self) -> u64 {
        self.0.metadata().map_or(0, |m| m.len())
    }
    fn read_at(&self, at: u64, buf: &mut [u8]) -> Result<()> {
        std::os::unix::fs::FileExt::read_exact_at(&self.0, buf, at).map_err(|_| Error::Io)
    }
}

#[test]
fn samples() {
    let Some(folder) = std::env::var_os("DMG_SAMPLES") else { return };
    for file in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()) {
        let open = || File(std::fs::File::open(&file).unwrap());
        let volume = match file.extension().and_then(|e| e.to_str()) {
            Some("dmg") => libdmg::open(Box::new(open())).unwrap(),
            Some("zip" | "tbz") => libdmg::archive::open(&open(), Vec::new(), &mut |_| Ok(())).unwrap(),
            _ => continue,
        };
        for node in apps(&volume) {
            let app = inspect(&volume, node).unwrap();
            let plan = plan(&volume, &app);
            let links = plan.as_ref().map(|p| p.iter().filter(|e| matches!(e, Entry::Link(..))).count());
            println!("{} | {} | {} | {} | intel {} arm {} | {} files, {} bytes, links {:?}, icon {:?}", app.name, app.id,
                app.version, app.executable, app.intel, app.arm, app.files, app.size, links, app.icon.as_ref().map(|i| (i[6], i.len())));
            let time = std::time::Instant::now();
            let found = signature::check(&volume, node, &|n, at, buf| volume.read(n, at, buf)).unwrap();
            println!("  {found:?} in {:?}", time.elapsed());
            assert!(matches!(found, Signature::Developer { .. } | Signature::Anonymous));
            assert_eq!(plan.unwrap().len(), app.files);
            assert!(app.icon.is_some());
        }
    }
}

/// Packages from `PKG_SAMPLES=FOLDER`.
#[test]
fn packages() {
    let Some(folder) = std::env::var_os("PKG_SAMPLES") else { return };
    for file in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()) {
        if file.extension().is_none_or(|e| e != "pkg") {
            continue;
        }
        let archive = libdmg::xar::Archive::open(Box::new(File(std::fs::File::open(&file).unwrap()))).unwrap();
        let signer = signature::package(&archive);
        let package = libdmg::pkg::open(&archive, Vec::new(), &mut |_| Ok(())).unwrap();
        let (found, others) = libmxecore::apps_in_package(&package.volume);
        println!("{} | {signer:?} | scripts {} | {} apps, {others} other files", file.display(), package.scripts, found.len());
        let shared = libmxecore::shared::files(&package.volume).unwrap();
        println!("  {} shared entries, {} for everybody", shared.len(), shared.iter().filter(|s| s.open).count());
        // Each folder comes before what is in it.
        let mut folders = std::collections::HashSet::new();
        for s in &shared {
            assert!(s.path.rsplit_once('/').is_none_or(|(above, _)| folders.contains(above)), "{}", s.path);
            if s.folder {
                folders.insert(s.path.as_str());
            }
        }
        assert!(matches!(signer, Signature::Developer { .. }));
        for node in found {
            let app = inspect_package(&package.volume, node).unwrap();
            let own = signature::check(&package.volume, node, &|n, at, buf| package.volume.read(n, at, buf)).unwrap();
            println!("  {} {} | intel {} arm {} | {} files | {own:?}", app.name, app.version, app.intel, app.arm, app.files);
            assert_eq!(plan(&package.volume, &app).unwrap().len(), app.files);
        }
    }
}

/// Every change of a signed bundle must be noticed. Needs a small signed image
/// as `DMG_SIGNED=FILE`.
#[test]
fn changes_are_noticed() {
    let Some(file) = std::env::var_os("DMG_SIGNED") else { return };
    let open = || libdmg::open(Box::new(File(std::fs::File::open(&file).unwrap()))).unwrap();
    let mut volume = open();
    let app = apps(&volume)[0];
    let judge = |v: &Volume, flip: Option<(usize, u64)>| {
        signature::check(v, app, &|n, at, buf| {
            v.read(n, at, buf)?;
            if let Some((node, place)) = flip.filter(|f| f.0 == n && f.1 >= at && f.1 < at + buf.len() as u64) {
                let _ = node;
                buf[(place - at) as usize] ^= 1;
            }
            Ok(())
        }).unwrap()
    };
    assert!(matches!(judge(&volume, None), Signature::Developer { .. }));

    let mut inside = vec![app];
    let mut at = 0;
    while at < inside.len() {
        inside.extend(volume.nodes[inside[at]].children.clone());
        at += 1;
    }
    let free = |v: &Volume, n: usize| matches!(v.nodes[n].name.as_str(), "PkgInfo" | ".DS_Store" | "locversion.plist");
    let files: Vec<usize> = inside.iter().copied()
        .filter(|&n| volume.nodes[n].kind == Kind::File && volume.nodes[n].size > 0 && !free(&volume, n)).collect();
    let mut programs = 0;
    for &n in &files {
        let size = volume.nodes[n].size;
        let mut head = vec![0; size.min(4096) as usize];
        volume.read(n, 0, &mut head).unwrap();
        // Of a program only the code is covered, not the gaps around it.
        let places = match libmacho::slices_in(&head, size) {
            Ok(slices) => slices.iter().flat_map(|s| [s.offset + 100, s.offset + s.size / 2]).collect(),
            Err(_) => vec![size / 2],
        };
        programs += (places.len() > 1) as u32;
        // Of the many translations every seventh is enough.
        if places.len() > 1 || n % 7 == 0 || size > 100_000 {
            for place in places {
                let found = judge(&volume, Some((n, place)));
                assert!(!matches!(found, Signature::Developer { .. }), "{} at {place}: {found:?}", volume.nodes[n].name);
            }
        }
    }
    assert!(programs > 1);

    // The structure: a renamed, a removed and a foreign file.
    let parent = |v: &Volume, n: usize| inside.iter().copied().find(|&p| v.nodes[p].children.contains(&n)).unwrap();
    let resources = volume.child(volume.child(app, "Contents").unwrap(), "Resources").unwrap();
    let file = volume.nodes[resources].children.iter().copied().find(|&n| volume.nodes[n].kind == Kind::File).unwrap();
    let name = std::mem::replace(&mut volume.nodes[file].name, "other".into());
    assert!(matches!(judge(&volume, None), Signature::Damaged(_)));
    volume.nodes[file].name = name;
    let children = volume.nodes[resources].children.clone();
    volume.nodes[resources].children.retain(|&n| n != file);
    assert!(matches!(judge(&volume, None), Signature::Damaged(_)));
    volume.nodes[resources].children = children;
    for (folder, why) in [
        (app, "a file outside the signed part"),
        (volume.child(app, "Contents").unwrap(), "a file was added after signing"),
        (parent(&volume, file), "a file was added after signing"),
    ] {
        // Another file of the image, under a name that is not left out.
        let mut changed = open();
        let extra = changed.nodes.iter().enumerate().position(|(n, e)| !inside.contains(&n) && e.kind != Kind::Folder)
            .expect("the image has another file");
        changed.nodes[extra].name = "new".into();
        changed.nodes[folder].children.push(extra);
        assert_eq!(judge(&changed, None), Signature::Damaged(why));
    }
    // A notary's ticket is added after signing, but only in one place.
    for (folder, fits) in [(volume.child(app, "Contents").unwrap(), true), (parent(&volume, file), false)] {
        let mut changed = open();
        changed.nodes[folder].children.retain(|&n| volume.nodes[n].name != "CodeResources");
        changed.nodes.push(open().nodes.swap_remove(file));
        let ticket = changed.nodes.len() - 1;
        changed.nodes[ticket].name = "CodeResources".into();
        changed.nodes[folder].children.push(ticket);
        assert_eq!(matches!(judge(&changed, None), Signature::Developer { .. }), fits);
    }
    assert!(matches!(judge(&volume, None), Signature::Developer { .. }));
}

/// Nested code without a developer, for two architectures: the seal lists the
/// hashes of both. Needs an image with such an application as `DMG_LISTED=FILE`.
#[test]
fn both_architectures_of_unsigned_libraries_are_known() {
    let Some(file) = std::env::var_os("DMG_LISTED") else { return };
    let volume = libdmg::open(Box::new(File(std::fs::File::open(&file).unwrap()))).unwrap();
    let app = apps(&volume)[0];
    let judge = |flip: Option<(usize, u64)>| signature::check(&volume, app, &|n, at, buf| {
        volume.read(n, at, buf)?;
        if let Some((_, place)) = flip.filter(|f| f.0 == n && f.1 >= at && f.1 < at + buf.len() as u64) {
            buf[(place - at) as usize] ^= 1;
        }
        Ok(())
    }).unwrap();
    assert_eq!(judge(None), Signature::Anonymous);
    let (mut inside, mut at, mut checked) = (vec![app], 0, 0);
    while at < inside.len() {
        inside.extend(volume.nodes[inside[at]].children.clone());
        at += 1;
    }
    for n in inside.into_iter().filter(|&n| volume.nodes[n].kind == Kind::File && volume.nodes[n].size > 0) {
        let mut head = vec![0; volume.nodes[n].size.min(4096) as usize];
        volume.read(n, 0, &mut head).unwrap();
        let Ok(slices) = libmacho::slices_in(&head, volume.nodes[n].size) else { continue };
        if slices.len() == 2 && checked < 12 {
            for s in &slices {
                let found = judge(Some((n, s.offset + s.size / 2)));
                assert!(matches!(found, Signature::Damaged(_)), "{}: {found:?}", volume.nodes[n].name);
                checked += 1;
            }
        }
    }
    assert!(checked >= 4);
}

/// The same for signed files that are no programs. Their signature is in
/// attributes. Needs an image with such files as `DMG_BESIDE=FILE`.
#[test]
fn changes_beside_a_file_are_noticed() {
    let Some(file) = std::env::var_os("DMG_BESIDE") else { return };
    let open = || libdmg::open(Box::new(File(std::fs::File::open(&file).unwrap()))).unwrap();
    let mut volume = open();
    let app = apps(&volume)[0];
    let judge = |v: &Volume, flip: Option<(usize, u64)>| {
        signature::check(v, app, &|n, at, buf| {
            v.read(n, at, buf)?;
            if let Some((_, place)) = flip.filter(|f| f.0 == n && f.1 >= at && f.1 < at + buf.len() as u64) {
                buf[(place - at) as usize] ^= 1;
            }
            Ok(())
        }).unwrap()
    };
    let node = (0..volume.nodes.len()).find(|&n| !volume.nodes[n].signature.is_empty()).unwrap();
    let size = volume.nodes[node].size;
    for place in [0, size / 2, size - 1] {
        assert!(matches!(judge(&volume, Some((node, place))), Signature::Damaged(_)), "content at {place}");
    }
    for part in 0..volume.nodes[node].signature.len() {
        let len = volume.nodes[node].signature[part].1.len();
        for at in [len / 2, len - 1] {
            volume.nodes[node].signature[part].1[at] ^= 1;
            let found = judge(&volume, None);
            assert!(matches!(found, Signature::Damaged(_)), "{} at {at}", volume.nodes[node].signature[part].0);
            volume.nodes[node].signature[part].1[at] ^= 1;
        }
    }
    let parts = std::mem::take(&mut volume.nodes[node].signature);
    assert!(matches!(judge(&volume, None), Signature::Unknown(_)), "without attributes");
    volume.nodes[node].signature = parts;
    volume.nodes[node].size -= 1;
    assert!(matches!(judge(&volume, None), Signature::Damaged(_)), "shorter");
}

#[test]
fn bundle_arguments() {
    let program = "/Applications/My Editor.app/Contents/MacOS/Editor";
    let helper = "/Applications/My Editor.app/Contents/MacOS/Helper";
    let files = ["/Documents/Bär Text", "/Documents/Two"];
    let head = format!("#!{helper} -q\n");
    assert_eq!(libmxecore::arguments(head.as_bytes(), program, &files).unwrap(),
        [helper, "-q", program, files[0], files[1]]);
    assert_eq!(libmxecore::arguments(b"binary", program, &files).unwrap(), [program, files[0], files[1]]);
}
