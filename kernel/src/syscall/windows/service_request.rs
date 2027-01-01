//! Which service of the machine an ordinary account may start, and what
//! starts then. The account names the service only. The program, its command
//! line and the rights come from the registry of the machine, which only
//! approved installations and root change.
//!
//! The service runs as the account of approved installations. So its program
//! has to lie where no ordinary account can replace it or put a library beside
//! it: in `Common Files` or in the system folder of Windows.
use super::{hives, security};
use crate::task::{loader, scheduler, users::windows_setup};
use alloc::{string::String, vec::Vec};

const DENIED: u32 = 5;
const BAD_DATA: u32 = 13;
const DISABLED: u32 = 1058;
const NO_SERVICE: u32 = 1060;
const SERVICES: &str = "800000026\\KSYSTEM\\KCURRENTCONTROLSET\\KSERVICES\\K";
const SYSTEM32: &str = "/System/var/wxe/drive_c/Windows/System32";
/// Always there as parts of WXE
const BUILT_IN: [&str; 3] = ["RPCSS", "DCOMLAUNCH", "RPCEPTMAPPER"];

pub(super) struct Found {
    path: String,
    args: String,
    /// Services that have to run already
    pub needs: Vec<String>,
}

/// A value with its type
type Value = (u32, Vec<u8>);

/// The name as `component()` in registry.c writes it. That one shortens long
/// names in another way, and those are not found here.
fn part(name: &str) -> String {
    let mut out = String::new();
    for unit in name.encode_utf16() {
        match u8::try_from(unit) {
            Ok(c) if c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-') => out.push(c as char),
            _ => out.push_str(&alloc::format!("~{unit:04X}")),
        }
    }
    out
}

fn text(value: &Value) -> Result<String, u32> {
    if !matches!(value.0, 1 | 2) || value.1.len() % 2 != 0 {
        return Err(BAD_DATA);
    }
    let units = value.1.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|unit| *unit != 0);
    core::char::decode_utf16(units).collect::<Result<String, _>>().map_err(|_| BAD_DATA)
}

fn number(value: &Value) -> Result<u32, u32> {
    match (value.0, <[u8; 4]>::try_from(value.1.as_slice())) {
        (4, Ok(bytes)) => Ok(u32::from_le_bytes(bytes)),
        _ => Err(BAD_DATA),
    }
}

/// The names in a REG_MULTI_SZ, in capitals
fn names(value: &Value) -> Result<Vec<String>, u32> {
    if value.0 != 7 || value.1.len() % 2 != 0 {
        return Err(BAD_DATA);
    }
    let units: Vec<u16> = value.1.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    units.split(|unit| *unit == 0).take_while(|name| !name.is_empty())
        .map(|name| String::from_utf16(name).map(|name| name.to_uppercase()).map_err(|_| BAD_DATA)).collect()
}

/// Program and arguments. Without quotes the program ends with the first
/// `.exe` that a space or the end follows.
fn split(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start();
    if let Some(rest) = line.strip_prefix('"') {
        let (program, args) = rest.split_once('"')?;
        return Some((program, args.trim_start()));
    }
    let lower = line.to_ascii_lowercase();
    let end = lower.match_indices(".exe").map(|(at, found)| at + found.len())
        .find(|end| matches!(lower.as_bytes().get(*end), None | Some(b' ' | b'\t')))?;
    Some((&line[..end], line[end..].trim_start()))
}

/// The real place of the program, if only the system and approved
/// installations change what is there
fn guarded(program: &str) -> Option<String> {
    let bytes = program.as_bytes();
    // Variables, other drives and relative names are nothing for this way.
    if bytes.len() < 4 || !bytes[0].eq_ignore_ascii_case(&b'C') || bytes[1..3] != *b":\\" || program.contains(['%', '\0']) {
        return None;
    }
    // The view of the caller does not count, only the files of the machine.
    let native = super::dos_path_as_written(program)?;
    let real = crate::task::app_id::real_path(&native);
    crate::fs::vfs::protected::windows_software(&real).then_some(real)
}

/// `value` gives the values of the service. The account needs the right to
/// start it in the list that the installation stored for the service.
fn check(value: impl Fn(&str) -> Result<Option<Value>, u32>, uid: u16, gid: u16) -> Result<Found, u32> {
    let kind = number(&value("Type")?.ok_or(NO_SERVICE)?)?;
    if value("DeleteFlag")?.is_some() {
        return Err(1072); // ERROR_SERVICE_MARKED_FOR_DELETE
    }
    let list = value("Security")?.filter(|list| list.0 == 3).ok_or(DENIED)?;
    if !security::may_start_service(&list.1, uid, gid) {
        return Err(DENIED);
    }
    match number(&value("Start")?.ok_or(BAD_DATA)?)? {
        2 | 3 if kind == 16 => {}
        4 => return Err(DISABLED),
        _ => return Err(50),
    }
    if let Some(account) = value("ObjectName")? {
        let account = text(&account)?;
        if !account.is_empty() && !account.eq_ignore_ascii_case("LocalSystem") {
            return Err(1057);
        }
    }
    let line = text(&value("ImagePath")?.ok_or(BAD_DATA)?)?;
    let (program, args) = split(&line).ok_or(BAD_DATA)?;
    let path = guarded(program).ok_or_else(|| {
        crate::serial_println!("wxe: a user does not start the service {}: others can change this file", program);
        DENIED
    })?;
    let mut needs = value("DependOnService")?.map_or(Ok(Vec::new()), |list| names(&list))?;
    needs.retain(|name| !BUILT_IN.contains(&name.as_str()));
    Ok(Found { path, args: args.into(), needs })
}

/// `name` in capitals
pub(super) fn find(name: &str) -> Result<Found, u32> {
    let (uid, gid, _) = scheduler::current_thread_credentials();
    let key = alloc::format!("{SERVICES}{}", part(name));
    check(|value| hives::machine_value(&alloc::format!("{key}\\V{value}")), uid, gid)
}

impl Found {
    /// Nothing of the caller gets to the service: no variables, handles,
    /// streams, folder or job. Returns the process, 0 if it does not start.
    pub(super) fn launch(&self) -> u32 {
        if !windows_setup::available() {
            return 0;
        }
        let account = (windows_setup::UID, windows_setup::GID);
        let Some(environment) = super::elevate::environment() else { return 0 };
        loader::windows::approval::start_service(&self.path, &self.args, SYSTEM32, environment, account).unwrap_or_else(|why| {
            crate::serial_println!("wxe: the service {} does not start: {}", self.path, why);
            0
        })
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    let wide = |text: &str| text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    // Users may do `mask`, in the form that WXE stores.
    let granted = |mask: u32, deny: u8, sid: &[u8]| {
        let ace = 8 + sid.len() as u8;
        let mut out = alloc::vec![1u8, 0, 4, 0x80];
        out.extend([0; 12]);
        out.extend(20u32.to_le_bytes());
        out.extend([2, 0, 8 + ace, 0, 1, 0, 0, 0, deny, 0, ace, 0]);
        out.extend(mask.to_le_bytes());
        out.extend(sid);
        out
    };
    let users = [1u8, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 33, 2, 0, 0];
    let list = |mask: u32, deny: u8| granted(mask, deny, &users);
    let good = "\"C:\\Program Files\\Common Files\\Steam\\SteamService.exe\" /RunAsService";
    let run = |line: &str, start: u32, security: Option<Vec<u8>>, account: &str| {
        check(|name| Ok(match name {
            "Type" => Some((4, 16u32.to_le_bytes().to_vec())),
            "Start" => Some((4, start.to_le_bytes().to_vec())),
            "Security" => security.clone().map(|list| (3, list)),
            "ObjectName" => Some((1, wide(account))),
            "ImagePath" => Some((2, wide(line))),
            "DependOnService" => Some((7, [wide("RpcSs"), wide("Other"), wide("")].concat())),
            _ => None,
        }), 1000, 1000)
    };
    let allowed = || Some(list(0x10, 0));
    let found = run(good, 3, allowed(), "LocalSystem");
    ctx.expect_true(found.as_ref().is_ok_and(|f| {
        f.path.ends_with("/Program Files/Common Files/Steam/SteamService.exe") && f.args == "/RunAsService" && f.needs == ["OTHER"]
    }), "a service that its list lets users start");
    for (line, start, security, account, error, why) in [
        (good, 3, None, "LocalSystem", DENIED, "no list"),
        (good, 3, Some(list(0x2008d, 0)), "LocalSystem", DENIED, "a list for reading"),
        (good, 3, Some(list(0x10, 1)), "LocalSystem", DENIED, "a list that denies it"),
        (good, 3, Some(alloc::vec![1; 30]), "LocalSystem", DENIED, "a broken list"),
        (good, 4, allowed(), "LocalSystem", DISABLED, "a disabled service"),
        (good, 0, allowed(), "LocalSystem", 50, "a driver"),
        (good, 3, allowed(), "Somebody", 1057, "another account"),
        ("C:\\Program Files\\Steam\\s.exe", 3, allowed(), "", DENIED, "a folder that is not protected"),
        ("C:\\Program Files\\Common Files\\..\\Steam\\s.exe", 3, allowed(), "", DENIED, "a way out of the folder"),
        ("C:\\Users\\eva\\s.exe", 3, allowed(), "", DENIED, "a folder of a user"),
        ("%ProgramFiles%\\s.exe", 3, allowed(), "", DENIED, "a variable"),
        ("\\\\?\\C:\\Windows\\System32\\s.exe", 3, allowed(), "", DENIED, "another kind of path"),
        ("s.exe", 3, allowed(), "", DENIED, "a relative path"),
        ("", 3, allowed(), "", BAD_DATA, "no program"),
    ] {
        ctx.expect_true(run(line, start, security, account).err() == Some(error), why);
    }
    for (sid, may, why) in [
        (&[1u8, 1, 0, 0, 0, 0, 0, 5, 4, 0, 0, 0][..], true, "whoever uses the desktop"),
        (&[1, 1, 0, 0, 0, 0, 0, 5, 11, 0, 0, 0], true, "whoever has signed in"),
        (&[1, 1, 0, 0, 0, 0, 0, 5, 6, 0, 0, 0], false, "services only"),
        (&[1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0], false, "the system only"),
        (&[1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 32, 2, 0, 0], false, "administrators only"),
    ] {
        ctx.expect_true(run(good, 3, Some(granted(0x10, 0, sid)), "").is_ok() == may, why);
    }
    for (kind, fine) in [(0x10, true), (0x20, true), (0x30, true), (0x110, true), (0xd0, true), (0, false), (1, false), (0x100, false), (0x1010, false)] {
        ctx.expect_true(super::services::service_type(kind) == fine, "the type that a service reports");
    }
    ctx.expect_true(split("C:\\A b\\c.exe -x \"y\"") == Some(("C:\\A b\\c.exe", "-x \"y\"")), "a program without quotes");
    ctx.expect_true(part("STEAM CLIENT-1") == "STEAM~0020CLIENT-1", "names as the registry stores them");
}
