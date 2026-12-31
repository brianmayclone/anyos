//! One file with keys on an exFAT volume in memory
use super::disk::Disk;
use super::import::import;
use super::merge::{merge, steps};
use super::{grants, writer, Owner, MAKE, PUT, REMOVE};
use crate::fs::file::FileFlags;
use crate::fs::exfat::links_test::{self, Random};
use crate::fs::vfs::{self, extent_test::{on_test_disk, on_test_volume, remount, MOUNT}, FsError};
use crate::kunit::TestContext;
use crate::sync::spinlock::Spinlock;
use alloc::{format, string::String, vec, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};
use libregstore::Found;

/// Pages in memory. The library tests less memory than a file has.
const LIMIT: usize = 240;
const NOW: u64 = 0x1dc_0000_0000_0000;

fn put(disk: &Disk, path: &str, data: &[u8]) -> Result<(), u32> {
    disk.change(data.len(), || disk.commit(), |h| h.put(path.as_bytes(), [data, &[]], false, NOW))
}
fn make(disk: &Disk, path: &str) -> Result<(), u32> {
    disk.change(0, || disk.commit(), |h| h.make(path.as_bytes(), NOW))
}
fn get(disk: &Disk, path: &str) -> Result<Vec<u8>, u32> {
    let mut out = vec![0; 1 << 17];
    let n = disk.read(|h| h.read(path.as_bytes(), 0, &mut out))?;
    out.truncate(n);
    Ok(out)
}
fn file(path: &str, data: &[u8]) -> Result<(), u32> {
    let flags = FileFlags { write: true, create: true, truncate: true, ..FileFlags::READ_ONLY };
    let write = || {
        let fd = vfs::open_posix(path, flags, None)?;
        let done = vfs::write_at(fd, 0, data);
        vfs::close(fd)?;
        done.map(|_| ())
    };
    write().map_err(|_: FsError| 1)
}

/// Changes outlive the next opening, but only what a commit has written.
fn stays() -> Result<Vec<bool>, u32> {
    let path = format!("{MOUNT}/hive");
    let (disk, empty) = Disk::open(&path, LIMIT)?;
    disk.complete()?;
    make(&disk, "K8")?;
    let data: Vec<u8> = (0..60_000u32).map(|i| (i * 7 + (i >> 8)) as u8).collect();
    for i in 0..150u32 {
        make(&disk, &format!("K8\\Kkey{i:04}"))?;
        put(&disk, &format!("K8\\Kkey{i:04}\\Vdata"), &data[i as usize..i as usize + 3500])?;
    }
    put(&disk, "K8\\Vlong", &data)?;
    let limited = disk.pages() <= LIMIT;
    disk.commit()?;
    let quiet = !disk.waits();
    put(&disk, "K8\\Vlost", b"x")?;
    let waits = disk.waits();
    let seen = get(&disk, "K8\\Vlost")? == b"x";
    drop(disk);
    let (disk, again) = Disk::open(&path, LIMIT)?;
    let mut same = get(&disk, "K8\\Vlong")? == data;
    for i in 0..150 {
        same &= get(&disk, &format!("K8\\KKEY{i:04}\\Vdata"))? == data[i..i + 3500];
    }
    let lost = get(&disk, "K8\\Vlost") == Err(2);
    let errors = get(&disk, "K8\\Knone\\Vx") == Err(3) && make(&disk, "K8\\Kkey0001") == Err(183)
        && disk.change(0, || disk.commit(), |h| h.remove(b"K8\\Kkey0001", NOW)) == Err(145);
    drop(disk);
    // A damaged page is an error, and nothing else.
    let fd = vfs::open_posix(&path, FileFlags { write: true, ..FileFlags::READ_ONLY }, None).map_err(|_| 1u32)?;
    let size = vfs::fstat(fd).map_err(|_| 1u32)?.1;
    for at in (2 * 4096..size).step_by(4096) {
        vfs::write_at(fd, at + 100, &[0xa5; 16]).map_err(|_| 1u32)?;
    }
    vfs::close(fd).map_err(|_| 1u32)?;
    let damaged = match Disk::open(&path, LIMIT) {
        Ok((disk, _)) => get(&disk, "K8\\Vlong") == Err(1015),
        Err(e) => e == 1015,
    };
    Ok(vec![empty && !again, limited, quiet && waits && seen, same, lost, errors, damaged])
}

/// Takes all of the free space. Returns the file that has it.
fn fill() -> Result<String, u32> {
    let path = format!("{MOUNT}/rest");
    let flags = FileFlags { write: true, create: true, ..FileFlags::READ_ONLY };
    let fd = vfs::open_posix(&path, flags, None).map_err(|_| 1u32)?;
    let (mut size, mut step) = (0u64, 1u64 << 20);
    while step >= 512 {
        if vfs::ftruncate_to(fd, size + step).is_ok() { size += step } else { step /= 2 }
    }
    let _ = vfs::close(fd);
    Ok(path)
}

/// On a full disk nothing is accepted that cannot be stored, and removing
/// makes room again.
fn full() -> Result<Vec<bool>, u32> {
    let path = format!("{MOUNT}/full");
    let (disk, _) = Disk::open(&path, LIMIT)?;
    disk.complete()?;
    make(&disk, "K8")?;
    // More than the file has at first
    let long = vec![9u8; 70_000];
    for i in 0..14 {
        put(&disk, &format!("K8\\Vlong{i}"), &long)?;
    }
    let grows = disk.commit().is_ok() && vfs::stat(&path).is_ok_and(|s| s.size > 1 << 20);
    fill()?;
    let data = [7u8; 3000];
    let mut count = 0;
    let end = loop {
        match put(&disk, &format!("K8\\V{count:05}"), &data) {
            Ok(()) if count < 9000 => count += 1,
            Ok(()) => break 0,
            Err(e) => break e,
        }
    };
    let accepted = disk.commit().is_ok();
    drop(disk);
    let (disk, _) = Disk::open(&path, LIMIT)?;
    let there = |disk: &Disk, n: u32| (0..n).all(|i| get(disk, &format!("K8\\V{i:05}")) == Ok(data.to_vec()));
    let kept = there(&disk, count) && get(&disk, &format!("K8\\V{count:05}")) == Err(2);
    let refused = put(&disk, "K8\\Vmore", &data) == Err(112);
    let mut removed = true;
    for i in count / 2..count {
        removed &= disk.change(0, || disk.commit(), |h| h.remove(format!("K8\\V{i:05}").as_bytes(), NOW)).is_ok();
    }
    removed &= disk.commit().is_ok();
    let again = put(&disk, "K8\\Vmore", &data).is_ok() && disk.commit().is_ok();
    drop(disk);
    let (disk, _) = Disk::open(&path, LIMIT)?;
    let left = there(&disk, count / 2) && get(&disk, "K8\\Vmore")? == data && get(&disk, &format!("K8\\V{:05}", count - 1)) == Err(2);
    Ok(vec![grows, end == 112 && count > 20, accepted, kept, refused, removed, again && left])
}

/// The folders of older versions. An interrupted takeover begins again.
fn takes_over() -> Result<Vec<bool>, u32> {
    let (old, path) = (format!("{MOUNT}/old"), format!("{MOUNT}/taken"));
    for dir in ["", "/800000026", "/800000026/KSoft", "/800000026/KSoft/KSub", "/80000001-000003E8", "/80000001-000003E8/KMine"] {
        vfs::mkdir(&format!("{old}{dir}")).map_err(|_| 1u32)?;
    }
    for (name, data) in [("800000026/KSoft/VName", &b"\x01\0\0\0a\0"[..]), ("800000026/KSoft/S", b"\0\0\0\0list"),
        ("800000026/KSoft/KSub/V", b"\x04\0\0\0abcd"), ("800000026/KSoft/other", b"?"), ("80000001-000003E8/KMine/V", b"\x04\0\0\0")] {
        file(&format!("{old}/{name}"), data)?;
    }
    let (disk, _) = Disk::open(&path, LIMIT)?;
    put(&disk, "Khalf", b"").err();
    make(&disk, "Khalf")?;
    disk.commit()?;
    drop(disk);
    let (disk, empty) = Disk::open(&path, LIMIT)?;
    let begins = empty && disk.read(|h| h.find(b"Khalf")) == Err(2);
    let count = import(&disk, &old, |hive| Owner::of(hive) == Some(Owner::Machine))?;
    disk.complete()?;
    drop(disk);
    let (disk, empty) = Disk::open(&path, LIMIT)?;
    let found = get(&disk, "K800000026\\Ksoft\\Vname")? == b"\x01\0\0\0a\0" && get(&disk, "K800000026\\KSOFT\\S")? == b"\0\0\0\0list"
        && get(&disk, "K800000026\\KSoft\\KSub\\V")? == b"\x04\0\0\0abcd" && matches!(disk.read(|h| h.find(b"K800000026")), Ok(Found::Key { .. }));
    let other = disk.read(|h| h.find(b"K80000001-000003E8")) == Err(2);
    let stay = vfs::read_file_to_vec(&format!("{old}/800000026/KSoft/VName")).is_ok();
    Ok(vec![begins, !empty && count == [2, 3, 1], found, other, stay])
}

const OLD: &str = "K800000023\\KSYSTEM";
const NEW: &str = "K800000026\\KSYSTEM";

/// Two registries with something that only one has, and with something in both
fn two_systems(disk: &Disk, long: &[u8]) -> Result<(), u32> {
    for key in ["K800000023", OLD, "K800000023\\KSOFTWARE", "K800000026", NEW] {
        make(disk, key)?;
    }
    for (root, key) in [(OLD, "\\KBoth"), (OLD, "\\KOnly"), (OLD, "\\KOnly\\KBelow"), (OLD, "\\KOpen"), (OLD, "\\KOpen\\KIn"),
        (NEW, "\\Kboth"), (NEW, "\\KOpen")] {
        make(disk, &format!("{root}{key}"))?;
    }
    for (key, data) in [("KBoth\\Vsame", &b"32"[..]), ("KBoth\\Vmore", b"32"), ("KOnly\\S", b"list"), ("KOnly\\KBelow\\V", long),
        ("KOpen\\S", b"wide"), ("KOpen\\VEvil", b"32")] {
        put(disk, &format!("{OLD}\\{key}"), data)?;
    }
    put(disk, &format!("{NEW}\\KBoth\\Vsame"), b"64")
}
fn one_system(disk: &Disk, long: &[u8]) -> bool {
    let new = |name: &str| get(disk, &format!("{NEW}\\{name}"));
    let is = |name: &str, data: &[u8]| new(name).as_deref() == Ok(data);
    is("KBoth\\Vsame", b"64") && is("KBoth\\Vmore", b"32") && is("KOnly\\S", b"list") && is("KOnly\\KBelow\\V", long)
        && new("KOpen\\S") == Err(2) && new("KOpen\\VEvil") == Err(2)
        && disk.read(|h| h.find(format!("{NEW}\\KOpen\\KIn").as_bytes())).is_err()
}

/// Stopped before each of its changes, with everything before it stored, the
/// next start gets the same result. No key is there without its access list.
fn joins_again() -> Result<Vec<bool>, u32> {
    let long = vec![7u8; 9000];
    let (mut same, mut listed, mut stops) = (true, true, 0);
    loop {
        let path = format!("{MOUNT}/stop{stops}");
        let (disk, _) = Disk::open(&path, LIMIT)?;
        two_systems(&disk, &long)?;
        disk.complete()?;
        let mut left = stops;
        let result = steps(&disk, &mut || if left == 0 { Err(1) } else { left -= 1; Ok(()) });
        disk.commit()?;
        drop(disk);
        let (disk, _) = Disk::open(&path, LIMIT)?;
        let there = disk.read(|h| h.find(format!("{NEW}\\KOnly").as_bytes())).is_ok();
        listed &= !there || get(&disk, &format!("{NEW}\\KOnly\\S")).as_deref() == Ok(b"list");
        merge(&disk)?;
        same &= one_system(&disk, &long);
        drop(disk);
        vfs::delete(&path).map_err(|_| 1u32)?;
        match result {
            Ok(_) => break,
            Err(1) if stops < 100 => stops += 1,
            Err(e) => return Err(e),
        }
    }
    Ok(vec![stops > 5, same, listed])
}

/// A service that somebody else could have changed is not taken over.
fn joins_services() -> Result<Vec<bool>, u32> {
    let (disk, _) = Disk::open(&format!("{MOUNT}/services"), LIMIT)?;
    for key in ["K800000023", OLD, "K800000026", NEW] {
        make(&disk, key)?;
    }
    for key in ["", "\\KServices", "\\Kservices\\KPlain", "\\KServices\\KPlain\\KOpen", "\\KServices\\KListed", "\\KServices\\KListed\\KBelow", "\\KControl"] {
        make(&disk, &format!("{OLD}\\KCurrentControlSet{key}"))?;
    }
    for value in ["KServices\\KPlain\\VImagePath", "KServices\\KPlain\\KOpen\\S", "KServices\\KListed\\S", "KServices\\KListed\\VImagePath", "KControl\\S"] {
        put(&disk, &format!("{OLD}\\KCurrentControlSet\\{value}"), b"data")?;
    }
    merge(&disk)?;
    let there = |disk: &Disk, name: &str| disk.read(|h| h.find(format!("{NEW}\\KCurrentControlSet\\{name}").as_bytes())).is_ok();
    let plain = there(&disk, "KServices\\KPlain\\VImagePath") && there(&disk, "KControl\\S");
    let own = !there(&disk, "KServices\\KListed") && !there(&disk, "KServices\\KPlain\\KOpen");
    // The list of a key further up counts for all services.
    drop(disk);
    vfs::delete(&format!("{MOUNT}/services")).map_err(|_| 1u32)?;
    let (disk, _) = Disk::open(&format!("{MOUNT}/above"), LIMIT)?;
    for key in ["K800000023", OLD, "K800000023\\KSYSTEM\\KCurrentControlSet", "K800000023\\KSYSTEM\\KCurrentControlSet\\KServices",
        "K800000023\\KSYSTEM\\KCurrentControlSet\\KServices\\KPlain"] {
        make(&disk, key)?;
    }
    put(&disk, &format!("{OLD}\\KCurrentControlSet\\S"), b"data")?;
    merge(&disk)?;
    let above = there(&disk, "KServices") && !there(&disk, "KServices\\KPlain");
    Ok(vec![plain, own, above])
}

/// The list opens a key of the machine to its users, and nothing else.
fn lists_open() -> Result<Vec<bool>, u32> {
    const SOFTWARE: &str = "K800000023\\KSOFTWARE";
    let (disk, _) = Disk::open(&format!("{MOUNT}/lists"), LIMIT)?;
    let list = |entries: &[(u8, u8, u32, &[u8])]| {
        let mut all = vec![];
        for &(kind, flags, mask, sid) in entries {
            all.extend_from_slice(&[kind, flags, 8 + sid.len() as u8, 0]);
            all.extend_from_slice(&mask.to_le_bytes());
            all.extend_from_slice(sid);
        }
        let mut out = vec![0, 0, 0, 0, 2, 0, 8 + all.len() as u8, 0, entries.len() as u8, 0, 0, 0];
        out.extend_from_slice(&all);
        out
    };
    let users: &[u8] = &[1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 33, 2, 0, 0];
    let admins: &[u8] = &[1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 32, 2, 0, 0];
    const ALL: u32 = 0x1000_0000;
    for key in ["K800000023", SOFTWARE, "K800000023\\KSYSTEM", "K800000003"] {
        make(&disk, key)?;
    }
    for key in ["Plain", "Open", "Open\\KBelow", "Open\\KClosed", "Here", "Here\\KBelow", "Admins", "Deny", "Values", "Damaged"] {
        make(&disk, &format!("{SOFTWARE}\\K{key}"))?;
    }
    let set = |key: &str, data: &[u8]| put(&disk, &format!("{SOFTWARE}\\K{key}\\S"), data);
    // The entry that the service of Steam sets for its key
    set("Open", &list(&[(0, 3, ALL, users), (0, 3, ALL, admins)]))?;
    set("Open\\KClosed", &list(&[(0, 3, ALL, admins), (0, 3, 0x20019, users)]))?;
    set("Here", &list(&[(0, 0, ALL, users)]))?;
    set("Admins", &list(&[(0, 3, ALL, admins)]))?;
    set("Deny", &list(&[(0, 3, ALL, users), (1, 3, 2, users)]))?;
    set("Values", &list(&[(0, 3, 2, users)]))?;
    let whole = list(&[(0, 3, ALL, users)]);
    set("Damaged", &whole[..whole.len() - 3])?;
    for key in ["K800000023\\KSYSTEM", "K800000003"] {
        put(&disk, &format!("{key}\\S"), &whole)?;
    }
    let ask = |op: u32, name: &str| grants::allow(&disk, op, &format!("{SOFTWARE}\\K{name}"), 8);
    let open = [(PUT, "Open\\VX"), (REMOVE, "Open\\VX"), (MAKE, "Open\\KNew"), (PUT, "Open\\KBelow\\VX"), (REMOVE, "Open\\KBelow"),
        (PUT, "Here\\VX"), (PUT, "Values\\VX")].iter().all(|&(op, name)| ask(op, name).is_ok());
    let closed = [(PUT, "Plain\\VX"), (MAKE, "Plain\\KNew"), (REMOVE, "Plain"), (PUT, "Open\\KClosed\\VX"), (REMOVE, "Open\\KClosed"),
        (PUT, "Here\\KBelow\\VX"), (PUT, "Admins\\VX"), (PUT, "Deny\\VX"), (MAKE, "Values\\KNew"), (REMOVE, "Values"), (PUT, "Damaged\\VX"),
        (MAKE, "New")].iter().all(|&(op, name)| ask(op, name) == Err(5));
    let own = [PUT, REMOVE].iter().all(|&op| ask(op, "Open\\S") == Err(5) && ask(op, "Open\\KBelow\\S") == Err(5));
    let there = ask(MAKE, "Plain") == Err(183) && grants::allow(&disk, MAKE, "K800000023", 0) == Err(183);
    let others = ["K800000023\\KSYSTEM\\VX", "K800000023\\Ksystem\\VX", "K800000003\\VX"].iter().all(|name| grants::allow(&disk, PUT, name, 8) == Err(5));
    // Not even a list on SOFTWARE itself or in these parts opens them.
    put(&disk, &format!("{SOFTWARE}\\S"), &whole)?;
    let mut parts = ask(PUT, "Plain\\VX") == Err(5) && grants::allow(&disk, PUT, &format!("{SOFTWARE}\\VX"), 8) == Err(5);
    make(&disk, &format!("{SOFTWARE}\\KWOW6432NODE"))?;
    for part in ["CLASSES", "clients", "MICROSOFT", "POLICIES", "REGISTEREDAPPLICATIONS"] {
        for key in [String::from(part), format!("WOW6432NODE\\K{part}")] {
            make(&disk, &format!("{SOFTWARE}\\K{key}"))?;
            make(&disk, &format!("{SOFTWARE}\\K{key}\\KBELOW"))?;
            set(&key, &whole)?;
            set(&format!("{key}\\KBELOW"), &whole)?;
            parts &= ask(PUT, &format!("{key}\\VX")) == Err(5) && ask(PUT, &format!("{key}\\KBELOW\\VX")) == Err(5);
        }
    }
    let sized = |size: usize| grants::allow(&disk, PUT, &format!("{SOFTWARE}\\KOpen\\VX"), size);
    let mut limits = sized(grants::VALUE).is_ok() && sized(grants::VALUE + 1) == Err(1450);
    for i in 0..grants::ENTRIES {
        put(&disk, &format!("{SOFTWARE}\\KHere\\V{i}"), &[0; 8])?;
    }
    limits &= ask(PUT, "Here\\VX") == Err(1450) && ask(PUT, "Here\\V0").is_ok() && ask(REMOVE, "Here\\V0").is_ok() && ask(MAKE, "Here\\KNew").is_ok();
    let asks = Owner::Machine.lists_serve(1000, false)
        && [(Owner::Machine, 999, false), (Owner::Machine, 1000, true), (Owner::User(1000), 1000, false)]
            .iter().all(|&(owner, uid, sandboxed)| !owner.lists_serve(uid, sandboxed));
    Ok(vec![open, closed, own, there, others, parts, limits, asks])
}

/// Without room the registry stays usable, and the step succeeds later.
fn joins_full() -> Result<Vec<bool>, u32> {
    let path = format!("{MOUNT}/tight");
    let (disk, _) = Disk::open(&path, LIMIT)?;
    let long = vec![7u8; 9000];
    two_systems(&disk, &long)?;
    let large = vec![9u8; 70_000];
    for i in 0..10 {
        put(&disk, &format!("{OLD}\\KOnly\\Vlarge{i}"), &large)?;
    }
    disk.complete()?;
    let rest = fill()?;
    let refused = merge(&disk) == Err(112);
    let _ = disk.commit();
    drop(disk);
    let (disk, _) = Disk::open(&path, LIMIT)?;
    let usable = get(&disk, &format!("{NEW}\\KBoth\\Vsame"))? == b"64" && get(&disk, &format!("{OLD}\\KOnly\\Vlarge9"))? == large
        && !disk.merged();
    vfs::delete(&rest).map_err(|_| 1u32)?;
    merge(&disk)?;
    disk.set_merged()?;
    let done = one_system(&disk, &long) && (0..10).all(|i| get(&disk, &format!("{NEW}\\KOnly\\Vlarge{i}")).as_ref() == Ok(&large));
    Ok(vec![refused, usable, done])
}

/// `HKLM\SYSTEM` of 32-bit programs joins that of the others.
fn joins() -> Result<Vec<bool>, u32> {
    let path = format!("{MOUNT}/joined");
    let (disk, _) = Disk::open(&path, LIMIT)?;
    let nothing = merge(&disk)? == [0, 0];
    let long = vec![7u8; 9000];
    two_systems(&disk, &long)?;
    for n in 0..200 {
        make(&disk, &format!("{OLD}\\KMany{n:03}"))?;
    }
    let count = merge(&disk)?;
    let new = |name: &str| get(&disk, &format!("{NEW}\\{name}"));
    let kept = new("KBoth\\Vsame")? == b"64" && new("KBoth\\Vmore")? == b"32";
    let copied = new("KOnly\\S")? == b"list" && new("KOnly\\KBelow\\V")? == long
        && disk.read(|h| h.find(format!("{NEW}\\KMany199").as_bytes())).is_ok();
    let closed = new("KOpen\\S") == Err(2) && new("KOpen\\VEvil") == Err(2) && new("KOpen\\KIn\\V").is_err()
        && disk.read(|h| h.find(format!("{NEW}\\KOpen\\KIn").as_bytes())).is_err();
    let stays = get(&disk, &format!("{OLD}\\KBoth\\Vsame"))? == b"32";
    let again = merge(&disk)? == [0, 0] && !disk.merged();
    disk.complete()?;
    disk.set_merged()?;
    drop(disk);
    let marked = Disk::open(&path, LIMIT)?.0.merged();
    Ok(vec![nothing, count == [202, 2], kept, copied, closed, stays, again && marked])
}

/// No way leads to the files but that of the kernel. Their own rights are open
/// here, so nothing else keeps anybody out.
fn stays_closed() -> Result<Vec<bool>, u32> {
    let e = |what: &'static str| move |e: FsError| {
        crate::serial_println!("    {}: {:?}", what, e);
        1u32
    };
    let wxe = format!("{MOUNT}/System/var/wxe");
    let folder = format!("{wxe}/registry");
    writer::as_writer(|| {
        for path in [format!("{MOUNT}/System"), format!("{MOUNT}/System/var"), wxe.clone(), folder.clone()] {
            vfs::mkdir(&path).map_err(e("folder"))?;
            vfs::set_mode(&path, 0xFFF).map_err(e("mode"))?;
        }
        file(&format!("{folder}/machine"), b"secret")?;
        vfs::set_mode(&format!("{folder}/machine"), 0xFFF).map_err(e("mode"))
    })?;
    vfs::mkdir(&format!("{MOUNT}/a")).map_err(e("folder"))?;
    file(&format!("{MOUNT}/a/other"), b"x")?;
    for (name, target) in [("file", "/System/var/wxe/registry/machine"), ("dir", "/System/var/wxe/registry"), ("above", "/System/var/wxe"),
        ("var", "/System/var"), ("near", "../System/var/wxe/registry"), ("case", "/system/VAR//wxe/./REGISTRY"), ("twice", "above/registry")] {
        vfs::create_symlink(&format!("{MOUNT}/a/{name}"), target).map_err(e("link"))?;
    }
    let mut results = vec![];
    let refused = |what: &str, ok: bool| {
        if !ok { crate::serial_println!("    possible: {}", what); }
        ok
    };
    let (read, write) = (FileFlags::READ_ONLY, FileFlags { write: true, ..FileFlags::READ_ONLY });
    let opens = |path: &str, flags: FileFlags| vfs::open_posix(path, flags, None).map(|fd| { let _ = vfs::close(fd); }).is_ok();
    let (mut looks, mut changes) = (true, true);
    let links = ["a/dir", "a/above/registry", "a/var/wxe/registry", "a/near", "a/case", "a/twice"];
    for way in ["System/var/wxe/registry", "system/var/WXE/Registry"].iter().chain(&links) {
        let (dir, path) = (format!("{MOUNT}/{way}"), format!("{MOUNT}/{way}/machine"));
        for (what, ok) in [
            ("open", !opens(&path, read)), ("stat", vfs::stat(&path).is_err()), ("list", vfs::read_dir(&dir).is_err()),
            ("read", vfs::read_file_to_vec(&path).is_err()), ("rights", vfs::get_permissions(&path).is_err()),
        ] {
            looks &= refused(&format!("{what} {path}"), ok);
        }
        let (new, to) = (format!("{dir}/new"), format!("{MOUNT}/a/moved"));
        for (what, ok) in [
            ("open to write", !opens(&path, write)), ("new file", !opens(&new, FileFlags { create: true, ..write })),
            ("new folder", vfs::mkdir(&new).is_err()), ("truncate", vfs::truncate(&path).is_err()),
            ("rename", vfs::rename(&path, &to).is_err()), ("replace", vfs::rename(&format!("{MOUNT}/a/other"), &path).is_err()),
            ("set rights of", vfs::set_mode(&path, 0xFFF).is_err()), ("link in", vfs::create_symlink(&new, "x").is_err()),
            ("hard link to", vfs::links::create(&path, &to).is_err()), ("delete", vfs::delete(&path).is_err()),
        ] {
            changes &= refused(&format!("{what} {path}"), ok);
        }
    }
    let link = format!("{MOUNT}/a/file");
    looks &= refused("open the link", !opens(&link, read));
    // Neither a second name nor a change of the link itself gets there.
    let hard = format!("{MOUNT}/a/hard");
    changes &= refused("use a second name", vfs::links::create(&link, &hard).is_err() || !opens(&hard, read));
    let _ = opens(&link, write);
    let _ = vfs::truncate(&link);
    results.push(looks);
    results.push(changes);
    results.push(vfs::rename(&format!("{MOUNT}/a/var/wxe"), &format!("{MOUNT}/a/moved")).is_err());
    let after = writer::as_writer(|| vfs::read_file_to_vec(&format!("{folder}/machine")).is_ok_and(|b| b == b"secret")
        && vfs::read_dir(&folder).is_ok_and(|all| all.iter().filter(|x| x.name != "." && x.name != "..").count() == 1));
    results.push(after);
    // Files beside the folder stay in use.
    results.push(vfs::read_dir(&wxe).is_ok_and(|all| all.iter().any(|x| x.name == "registry")));
    Ok(results)
}

/// One damaged head does not matter. A file with two is left as it is.
fn heads() -> Result<Vec<bool>, u32> {
    let path = format!("{MOUNT}/heads");
    let (disk, _) = Disk::open(&path, LIMIT)?;
    disk.complete()?;
    make(&disk, "K8")?;
    for i in 0..5u32 {
        put(&disk, "K8\\V", &i.to_le_bytes())?;
        disk.commit()?;
    }
    drop(disk);
    let read = |at: u64| -> Result<Vec<u8>, u32> {
        let fd = vfs::open_posix(&path, FileFlags::READ_ONLY, None).map_err(|_| 1u32)?;
        let mut page = vec![0; 4096];
        let n = vfs::read_at(fd, at, &mut page).map_err(|_| 1u32);
        let _ = vfs::close(fd);
        n.map(|_| page)
    };
    let write = |at: u64, data: &[u8]| -> Result<(), u32> {
        let fd = vfs::open_posix(&path, FileFlags { write: true, ..FileFlags::READ_ONLY }, None).map_err(|_| 1u32)?;
        let n = vfs::write_at(fd, at, data).map_err(|_| 1u32);
        let _ = vfs::close(fd);
        n.map(|_| ())
    };
    let good = [read(0)?, read(4096)?];
    let mut values = vec![];
    for i in 0..2u64 {
        write(i * 4096, &[0xa5; 512])?;
        let (disk, empty) = Disk::open(&path, LIMIT)?;
        if empty { return Err(2) }
        values.push(get(&disk, "K8\\V")?[0]);
        drop(disk);
        write(i * 4096, &good[i as usize])?;
    }
    values.sort_unstable();
    let mut kept = true;
    for bytes in [[0u8; 4096], [0xa5; 4096]] {
        write(0, &bytes)?;
        write(4096, &bytes)?;
        kept &= matches!(Disk::open(&path, LIMIT), Err(1015)) && read(4096)? == bytes;
    }
    // Nothing in this one can be read, not even that it was in use.
    let lost = format!("{MOUNT}/lost");
    let fd = vfs::open_posix(&lost, FileFlags { create: true, write: true, ..FileFlags::READ_ONLY }, None).map_err(|_| 1u32)?;
    let n = vfs::write_at(fd, 0, &vec![0xa5; 1 << 16]).map_err(|_| 1u32);
    let _ = vfs::close(fd);
    n?;
    kept &= matches!(Disk::open(&lost, LIMIT), Err(1015)) && vfs::read_file_to_vec(&lost).is_ok_and(|all| all == [0xa5; 1 << 16]);
    write(0, &good[0])?;
    write(4096, &good[1])?;
    let (disk, empty) = Disk::open(&path, LIMIT)?;
    let back = !empty && get(&disk, "K8\\V")?[0] == 4;
    let one = disk.quiet();
    let locks = one.is_some() && disk.quiet().is_none();
    drop(one);
    Ok(vec![values == [3, 4], kept, back, locks && disk.quiet().is_some()])
}

/// Fails after `left` writes. Everything goes on, but `image` stays as the
/// disk was, and `stored` is the last step that was reported as stored then.
struct Power { left: usize, random: Random, step: u32, stored: u32, image: Vec<u8> }
static POWER: Spinlock<Power> = Spinlock::new(Power { left: 0, random: Random(1), step: 0, stored: 0, image: Vec::new() });

/// How often it did
static FAILURES: AtomicU32 = AtomicU32::new(0);

fn write_until_failure(disk: u8, lba: u32, count: u32, data: &[u8]) -> bool {
    let done = links_test::write(disk, lba, count, data);
    let mut guard = POWER.lock();
    let power = &mut *guard;
    if power.left > 0 {
        power.left -= 1;
        if power.left == 0 {
            power.image = links_test::after_power_failure(&mut power.random);
            power.stored = power.step;
        }
    }
    done
}

/// The power fails at any write. All steps that were reported as stored are
/// there, no step is there in part, and none is missing before another one.
fn power_fails(seed: u64) -> Result<bool, u32> {
    const STEPS: u32 = 24;
    let path = format!("{MOUNT}/power");
    let data = |step: u32, n: usize| -> Vec<u8> { (0..n).map(|i| (i as u32 * 13 + step * 7 + (i as u32 >> 8)) as u8).collect() };
    let (disk, _) = Disk::open(&path, LIMIT)?;
    make(&disk, "K8")?;
    put(&disk, "K8\\Vstep", &0u32.to_le_bytes())?;
    disk.complete()?;
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    {
        let mut power = POWER.lock();
        *power = Power { left: 1 + random.below(140), random: Random(random.0), step: 0, stored: 0, image: Vec::new() };
    }
    for step in 1..=STEPS {
        put(&disk, &format!("K8\\V{step:05}"), &data(step, 200 + step as usize * 900))?;
        put(&disk, "K8\\Vlong", &data(step, 30_000))?;
        put(&disk, "K8\\Vstep", &step.to_le_bytes())?;
        if random.below(3) > 0 {
            disk.commit()?;
            POWER.lock().step = step;
        }
    }
    drop(disk);
    let (image, stored) = {
        let mut power = POWER.lock();
        power.left = 0;
        (core::mem::take(&mut power.image), power.stored)
    };
    if image.is_empty() {
        return Ok(true); // There were fewer writes.
    }
    FAILURES.fetch_add(1, Ordering::Relaxed);
    remount(image).map_err(|_| 1u32)?;
    let (disk, empty) = Disk::open(&path, LIMIT)?;
    let step = get(&disk, "K8\\Vstep")?;
    let step = u32::from_le_bytes([step[0], step[1], step[2], step[3]]);
    let mut good = !empty && step >= stored && (step == 0 || get(&disk, "K8\\Vlong")? == data(step, 30_000));
    for i in 1..=STEPS {
        let found = get(&disk, &format!("K8\\V{i:05}"));
        good &= if i <= step { found? == data(i, 200 + i as usize * 900) } else { found == Err(2) };
    }
    // It can be changed as before.
    good &= put(&disk, "K8\\Vafter", b"1").is_ok() && disk.commit().is_ok();
    if !good {
        crate::serial_println!("    power failure {}: step {}, stored {}", seed, step, stored);
    }
    Ok(good)
}

pub(crate) fn test(ctx: &mut TestContext) {
    let mut survived = true;
    for seed in 1..=60 {
        survived &= match on_test_disk(links_test::read, write_until_failure, || power_fails(seed)) {
            Some(Ok(good)) => good,
            other => {
                crate::serial_println!("    power failure {}: {:?}", seed, other);
                false
            }
        };
    }
    let failures = FAILURES.swap(0, Ordering::Relaxed);
    ctx.expect_true(failures > 40, "the power fails while something is written");
    ctx.expect_true(survived, "a power failure loses nothing that was reported as stored");
    let owner = |hive: &str| Owner::of(hive);
    ctx.expect_true(owner("800000026") == Some(Owner::Machine) && owner("80000003") == Some(Owner::Machine)
        && owner("80000001-000003E8") == Some(Owner::User(1000)), "the first part of a path names the owner");
    ctx.expect_true(["", "8000000", "80000001-3E8", "80000001-00010000", "80000001-000003E8x", "A1234", "../x"].iter().all(|h| owner(h).is_none()),
        "other names belong to nobody");
    let hidden = |p: &str| super::hidden(p);
    ctx.expect_true(hidden("/System/var/wxe/registry/machine") && hidden("/system/VAR/wxe/Registry/x") && hidden("/System/var/wxe/registry")
        && !hidden("/System/var/wxe") && !hidden("/System/var/wxe/registry2/x") && !hidden("/System/var/wxe/drive_c/x"), "programs do not see the files");
    let fixed = |p: &str| super::fixed(p);
    ctx.expect_true(fixed("/System/var/wxe/") && fixed("/system") && !fixed("/")
        && !fixed("/System/var/wx") && !fixed("/System/var/wxe/drive_c"), "their folder keeps its place");
    // A new system has none of them, and WXE makes its own ones first.
    let new = |p: &str| crate::fs::vfs::protected::new_folder(p).is_ok();
    ctx.expect_true(new("/System/var") && new("/System/var/wxe") && !new("/System/var/wxe/registry") && !new("/system/var/WXE/Registry/x"),
        "programs make the folders around it, but not the folder itself");
    let mut run = |what: &str, names: &[&str], f: fn() -> Result<Vec<bool>, u32>| match on_test_volume(f) {
        Some(Ok(checks)) => {
            for (ok, name) in checks.into_iter().zip(names) {
                ctx.expect_true(ok, name);
            }
        }
        Some(Err(e)) => {
            crate::serial_println!("    {}: error {}", what, e);
            ctx.expect_true(false, "changes of the test");
        }
        None => ctx.expect_true(false, "volume for the test"),
    };
    run("stays", &["a new file is empty, an old one is not", "memory stays below the limit", "changes are visible at once and wait",
        "everything written is there after opening", "what was not written is not", "errors are those of Windows", "damage is reported"], stays);
    run("full disk", &["the file grows", "a full disk refuses changes", "everything accepted can be written", "and is there after opening",
        "reading goes on, changes stay refused", "removing works", "and makes room"], full);
    run("ways to the files", &["nobody reads them, by whatever way", "nor changes them", "nor moves a folder above", "they are as before",
        "what lies beside them can be used"], stays_closed);
    run("heads", &["the former state counts when the last head is damaged", "a file with two damaged heads is not written over",
        "and is there when they are back", "a change keeps others from ending threads"], heads);
    run("takes over", &["an interrupted takeover begins again", "it counts what it takes", "keys, values and lists are there",
        "not those of others", "the old files stay"], takes_over);
    run("joins", &["nothing to join is no error", "it counts what it copies", "values of the other key stay", "keys, values and lists are there",
        "an open key gives nothing to one that is there", "the old keys stay", "it happens once"], joins);
    run("joins again", &["it was stopped at each change", "the next start gets the same result", "a key is never there without its list"], joins_again);
    run("joins services", &["services with ordinary rights come along", "one with its own rights does not", "nor below a key with its own"], joins_services);
    run("lists of keys", &["a list for users opens its key and those below", "every other key stays closed to them", "nobody but administrators changes a list",
        "a key that is there is reported as such", "no list opens SYSTEM or another part",
        "nor what decides about other programs", "size and number are limited", "they serve neither system accounts nor a sandbox"], lists_open);
    run("joins on a full disk", &["a full disk refuses it", "both registries stay as they were", "with room it succeeds"], joins_full);
}
