#![no_std]
#![no_main]
use alloc::{format, string::{String, ToString}, vec::Vec};
use record::{load, remove, store, Failed};

mod record;
mod servers;
mod take_over;

anyos_std::entry!(main);
const ROOT: &str = "/System/keyring";
const MASTER: &str = "/System/keyring/master.key";

fn main() {
    let mut lifecycle = libsvc::ServiceLifecycle::connect("keyringd").ok();
    if let Some(l) = lifecycle.as_mut() {
        let _ = l.notify_starting();
    }
    let _ = anyos_std::fs::mkdir(ROOT);
    let _ = anyos_std::fs::chmod_unix(ROOT, 0o700);
    let pipe = anyos_std::ipc::pipe_create("keyringd");
    if pipe == 0 || pipe == u32::MAX { return; }
    if let Some(l) = lifecycle.as_mut() {
        let _ = l.notify_ready();
    }
    // Without its key the service answers every request with an error, and
    // tries again: the disk may work later.
    let mut key = None;
    let mut tried = None;
    let mut pending = String::new();
    let mut account_buf = alloc::vec![0; 65540];
    // Answers come fast while there is work. An idle service rests longer.
    let mut idle_since = anyos_std::sys::uptime_ms();
    loop {
        let now = anyos_std::sys::uptime_ms();
        if key.is_none() && tried.is_none_or(|last| now.wrapping_sub(last) >= 5000) {
            key = record::master_key(ROOT, MASTER);
            if key.is_some() || tried.is_none() {
                let health = if key.is_some() { "ready" } else { "locked" };
                anyos_std::println!("keyringd: {}", if key.is_some() { health } else { "the master key cannot be read" });
                if let Some(l) = lifecycle.as_mut() { let _ = l.set_health(health); }
            }
            tried = Some(now);
        }
        if libaccounts::serve(&mut account_buf, |uid, data| accounts(key.as_ref()?, uid, data)) {
            idle_since = anyos_std::sys::uptime_ms();
        }
        let mut buf = [0u8; 1024];
        let n = anyos_std::ipc::pipe_read(pipe, &mut buf);
        if n == 0 || n == u32::MAX {
            let quiet = anyos_std::sys::uptime_ms().wrapping_sub(idle_since);
            anyos_std::process::sleep(idle_delay(quiet));
            continue;
        }
        if let Ok(s) = core::str::from_utf8(&buf[..n as usize]) { pending.push_str(s); }
        while let Some(pos) = pending.find('\n') {
            let line = pending[..pos].to_string(); pending.drain(..=pos);
            handle(&line, key.as_ref());
        }
        if pending.len() > 40_000 { pending.clear(); }
        idle_since = anyos_std::sys::uptime_ms();
    }
}

fn handle(line: &str, master: Option<&[u8;32]>) {
    let mut fields=line.split('\t');
    let tid=match fields.next().and_then(|s|s.parse::<u32>().ok()){Some(v)=>v,None=>return};
    let reply=match fields.next(){Some(v)=>v,None=>return};
    if !valid_reply(tid, reply) { return; }
    let Some(Sender { uid, app, caps, image }) = identity(tid) else { send(reply,"ERR\tforbidden"); return };
    let verb=fields.next().unwrap_or("");
    let folder=|app:&str|format!("{}/{}/{}",ROOT,uid,app);
    if let (Some(master), Some(before)) = (master, former_name(&app)) {
        let mut disk = record::Move { key: master, old: &format!("{}\0{}\0",uid,before), new: &format!("{}\0{}\0",uid,app) };
        if !take_over::take_over(&mut disk, &folder(before), &folder(&app), || only_one(before)) {
            send(reply, Failed::Unreadable.answer());
            return;
        }
    }
    let Some(master) = master else { send(reply, Failed::Unreadable.answer()); return };
    if verb == "STATE" { send(reply, "OK"); return; }
    if let Some(answer) = servers::handle(verb, &mut fields, uid, image, master) {
        send(reply, &answer);
        return;
    }
    if verb == "PUT_FOR" {
        let target = fields.next().unwrap_or(""); let name = fields.next().unwrap_or("");
        if caps & (1 << 10) == 0 || !valid_name(target) || !valid_name(name) { send(reply,"ERR\tforbidden"); return; }
        // Delegated SYSTEM writes target the root service namespace, not the
        // interactive caller's UID namespace.
        let path=record_path(0,target,name); let aad=format!("{}\0{}\0{}",0,target,name);
        match fields.next().and_then(unhex) { Some(secret) if secret.len()<=16384 => if store(&path,master,aad.as_bytes(),&secret){send(reply,"OK")}else{send(reply,"ERR\tio")}, _=>send(reply,"ERR\tinvalid") }
        return;
    }
    let name=fields.next().unwrap_or("");
    if !valid_name(name) { send(reply,"ERR\tinvalid"); return; }
    if verb == "NAMES" {
        let names = record::names(&format!("{}/{}/{}", ROOT, uid, app), name);
        send(reply, names.as_deref().unwrap_or(Failed::Unreadable.answer()));
        return;
    }
    let (app, former) = owner(app, name);
    let path=if verb=="PUT" {record_path(uid,&app,name)} else {record_name(uid,&app,name)}; let aad=format!("{}\0{}\0{}",uid,app,name);
    match verb {
        "PUT" => match fields.next().and_then(unhex) { Some(secret) if secret.len()<=16384 => if store(&path,master,aad.as_bytes(),&secret){send(reply,"OK")}else{send(reply,"ERR\tio")}, _=>send(reply,"ERR\tinvalid") },
        "GET" => match load(&path,master,aad.as_bytes()).or_else(|failed| {
            let (Failed::Missing, Some(app)) = (failed, former) else { return Err(failed) };
            load(&record_name(uid, app, name), master, format!("{}\0{}\0{}", uid, app, name).as_bytes())
        }) { Ok(secret)=>send(reply,&format!("OK\t{}",hex(&secret))),Err(failed) => {
            if failed != Failed::Missing { anyos_std::println!("keyringd: {} cannot be read: {:?}", path, failed); }
            send(reply, failed.answer())
        } },
        "DEL" => { let done = remove(&path) & former.is_none_or(|app| remove(&record_name(uid,app,name))); send(reply, if done { "OK" } else { "ERR\tio" }) },
        _=>send(reply,"ERR\tinvalid"),
    }
}

/// Passwords of wireless networks belong to the network menu, also when they
/// were typed in the guided start, which is part of Settings. The second value
/// is where Settings kept them before.
fn owner(app: String, name: &str) -> (String, Option<&'static str>) {
    const MENU: &str = "netmon";
    const SETTINGS: &str = "com_anyos_settings";
    if name.starts_with("wifi/") && (app == MENU || app == SETTINGS) {
        (MENU.to_string(), Some(SETTINGS))
    } else {
        (app, None)
    }
}

/// Where older versions kept the records of an app whose identifier the kernel
/// has to convert now, such as one with spaces in the name of its folder. They
/// wrote `_` for the same characters. Two marks stand for a program outside the
/// folders of the system: it could have used the name of any other. Nor is the
/// former name known if the start of the identifier is only a part of it.
fn former_name(app: &str) -> Option<&str> {
    let (start, digits) = app.split_once('~')?;
    (!digits.starts_with('~') && !start.is_empty() && start.len() < 30).then_some(start)
}

/// Whether exactly one installed app had this name for older versions. With a
/// second one, nobody can tell whose records they are.
/// `None` if the disk does not say.
fn only_one(former: &str) -> Option<bool> {
    let meant = |name: &str| safe(name) == former;
    if anyos_std::fs::lstat_result(&format!("/System/bin/{former}"), &mut [0; 7]).is_ok() { return Some(false); }
    let places = anyos_std::fs::read_dir("/Applications").ok()?;
    let mut apps = Vec::new();
    for entry in places {
        let path = format!("/Applications/{}", entry.name);
        if entry.name.ends_with(".app") {
            apps.push(path);
        } else if entry.is_dir() {
            // A folder with applications, such as Management
            let inside = anyos_std::fs::read_dir(&path).ok()?;
            apps.extend(inside.filter(|e| e.name.ends_with(".app")).map(|e| format!("{path}/{}", e.name)));
        }
    }
    let same = apps.iter().filter(|app| {
        let info = anyos_std::fs::read_to_string(&format!("{app}/Info.conf")).unwrap_or_default();
        let id = info.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == "id").map(|(_, v)| v.trim());
        let folder = app.rsplit('/').next().and_then(|name| name.strip_suffix(".app"));
        id.or(folder).is_some_and(meant)
    });
    Some(same.count() == 1)
}

/// Who sent a request. The kernel checked that the sender told its own number.
struct Sender {
    uid: u16,
    app: String,
    caps: u32,
    /// Number of a system program that the kernel recognized, else 0.
    image: u16,
}

fn identity(tid: u32) -> Option<Sender> {
    let threads = anyos_std::sys::threads()?;
    let row = threads.chunks_exact(anyos_std::sys::THREAD_RECORD).find(|row| {
        row[..4] == tid.to_le_bytes() && row[5] <= 2
    })?;
    let mut id = [0u8; 72];
    id[..4].copy_from_slice(&tid.to_le_bytes());
    if anyos_std::sys::sysinfo(9, &mut id) == u32::MAX || id[64..66] != row[56..58] {
        return None;
    }
    let end = id[..64].iter().position(|b| *b == 0).unwrap_or(64);
    let app = core::str::from_utf8(&id[..end]).ok().filter(|app| !app.is_empty())?;
    Some(Sender {
        uid: u16::from_le_bytes([id[64], id[65]]),
        app: safe(app),
        caps: u32::from_le_bytes(id[68..72].try_into().ok()?),
        image: u16::from_le_bytes([id[66], id[67]]),
    })
}
fn record_path(uid:u16,app:&str,name:&str)->String{let u=format!("{}/{}",ROOT,uid);let _=anyos_std::fs::mkdir(&u);let _=anyos_std::fs::chmod_unix(&u, 0o700);let a=format!("{}/{}",u,app);let _=anyos_std::fs::mkdir(&a);let _=anyos_std::fs::chmod_unix(&a, 0o700);record_name(uid,app,name)}
/// Looking something up changes nothing on the disk.
fn record_name(uid:u16,app:&str,name:&str)->String{format!("{}/{}/{}/{}",ROOT,uid,app,hex(name.as_bytes()))}
fn safe(s:&str)->String{s.chars().map(|c|if c.is_ascii_alphanumeric()||c=='-'||c=='_'||c=='~' {c}else{'_'}).collect()}
fn valid_name(s:&str)->bool{!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-/".contains(&b))}
fn valid_reply(t:u32,s:&str)->bool{s.starts_with(&format!("keyring-{}-",t))&&s.len()<=64&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-')}
/// The kernel takes 64 KiB at once. A program asks one question after the other,
/// so its pipe is empty and takes the whole answer. One that does not read what
/// it asked for loses the rest: others wait for this service as well. Only the
/// longest list of certificates may not fit, and gets a moment.
fn send(name: &str, message: &str) {
    const PIPE: usize = 256 * 1024;
    const MOMENT_MS: u32 = 250;
    let pipe = anyos_std::ipc::pipe_open(name);
    if pipe == 0 || pipe == u32::MAX { return; }
    let line = format!("{}\n", message);
    let patience = if line.len() > PIPE { MOMENT_MS } else { 0 };
    let (mut left, begin) = (line.as_bytes(), anyos_std::sys::uptime_ms());
    while !left.is_empty() {
        match anyos_std::ipc::pipe_write(pipe, left) {
            u32::MAX => return,
            0 if anyos_std::sys::uptime_ms().wrapping_sub(begin) >= patience => return,
            0 => { anyos_std::process::sleep(2); }
            n => left = left.get(n as usize..).unwrap_or(&[]),
        }
    }
}
fn hex(d:&[u8])->String{const H:&[u8;16]=b"0123456789abcdef";let mut s=String::with_capacity(d.len()*2);for &b in d{s.push(H[(b>>4)as usize]as char);s.push(H[(b&15)as usize]as char)}s}
fn unhex(s:&str)->Option<Vec<u8>>{if s.len()%2!=0{return None}let mut o=Vec::with_capacity(s.len()/2);for p in s.as_bytes().chunks_exact(2){o.push(nyb(p[0])?<<4|nyb(p[1])?)}Some(o)}fn nyb(b:u8)->Option<u8>{match b{b'0'..=b'9'=>Some(b-b'0'),b'a'..=b'f'=>Some(b-b'a'+10),b'A'..=b'F'=>Some(b-b'A'+10),_=>None}}


// Separate from the application namespace and inaccessible over the pipe.
// Compare revisions before writing to avoid losing edits to token rotation.
fn accounts(key: &[u8; 32], uid: u16, data: &[u8]) -> Option<String> {
    let path = format!("{}/internet-{}.sealed", ROOT, uid);
    let aad = format!("internet-accounts-v1/{}", uid);
    let old = match load(&path, key, aad.as_bytes()) {
        Ok(old) => String::from_utf8(old).ok()?,
        // `store` keeps a damaged list under another name.
        Err(Failed::Missing | Failed::Damaged) => String::from("0\n"),
        Err(Failed::Unreadable) => return None,
    };
    if data == b"read" { return Some(old); }
    let (version, body) = core::str::from_utf8(data).ok()?.split_once('\n')?;
    if old.split_once('\n')?.0 != version || body.len() > 64000 { return None; }
    let next = version.parse::<u64>().ok()?.checked_add(1)?;
    let value = format!("{}\n{}", next, body);
    store(&path, key, aad.as_bytes(), value.as_bytes()).then(|| next.to_string())
}

fn idle_delay(quiet_ms: u32) -> u32 {
    match quiet_ms {
        0..=499 => 2,
        500..=1999 => 20,
        2000..=2249 => 40,
        2250..=2499 => 80,
        _ => 100,
    }
}
