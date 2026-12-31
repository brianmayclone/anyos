//! What all accounts share of the environment of Windows programs. As in Windows,
//! everybody may add folders to drive C:, but not change those of the system.

/// Folders that stay where they are. Accounts may still add something to them.
const FIXED: [&[&str]; 8] = [
    &["ProgramData"],
    &["ProgramData", "Microsoft"],
    &["ProgramData", "Microsoft", "Windows"],
    &["ProgramData", "Microsoft", "Windows", "Start Menu"],
    &["ProgramData", "Microsoft", "Windows", "Start Menu", "Programs"],
    &["Users"],
    &["Users", "Public"],
    &["Windows", "Temp"],
];

/// With all that is in them: what is here would start for every account, or is
/// the profile of the services and the model for others.
const CLOSED: [&[&str]; 2] = [
    &["ProgramData", "Microsoft", "Windows", "Start Menu", "Programs", "Startup"],
    PROFILE,
];
const PROFILE: &[&str] = &["Users", "Default"];

fn is(part: Option<&str>, name: &str) -> bool {
    part.is_some_and(|p| p.eq_ignore_ascii_case(name))
}

/// The names below `folder`
fn below<'a, I: Iterator<Item = &'a str>>(mut names: I, folder: &[&str]) -> Option<I> {
    folder.iter().all(|name| is(names.next(), name)).then_some(names)
}

/// Whether this is something in the profile of the services. Their account has
/// no approval while they run.
pub(super) fn service_profile(path: &str) -> bool {
    let path = super::super::path::normalize_path(path);
    let names = path.split('/').filter(|p| !p.is_empty());
    below(names, &["System", "var", "wxe", "drive_c"]).and_then(|names| below(names, PROFILE)).is_some_and(|mut rest| rest.next().is_some())
}

/// Whether only root and approved installations change this. `parts` are the
/// names below `/System/var/wxe`.
pub(super) fn shared<'a>(mut parts: impl Iterator<Item = &'a str> + Clone) -> bool {
    // The environment itself, its lists, and packages between check and use
    if !is(parts.next(), "drive_c") {
        return true;
    }
    if FIXED.iter().any(|folder| below(parts.clone(), folder).is_some_and(|mut rest| rest.next().is_none()))
        || CLOSED.iter().any(|folder| below(parts.clone(), folder).is_some())
    {
        return true;
    }
    let (top, next) = (parts.next(), parts.next());
    if top.is_none() {
        return true;
    }
    // System tasks can run shared Windows components at boot.
    if is(top, "Program Files") || is(top, "Program Files (x86)") {
        return next.is_none() || is(next, "Common Files");
    }
    is(top, "Windows") && !is(next, "Temp")
}

#[cfg(test)]
mod tests {
    use super::shared;
    #[test]
    fn folders_of_drive_c() {
        let shared = |path: &str| shared(path.split('/').filter(|p| !p.is_empty()));
        for p in [
            "", "db", "cache/a", "other", "drive_c", "DRIVE_C/windows", "drive_c/Windows/explorer.exe", "drive_c/Windows/Fonts",
            "drive_c/Windows/Fonts/a.ttf", "drive_c/windows/INSTALLER/a", "drive_c/Windows/System32/a.dll", "drive_c/Windows/new", "drive_c/Windows/Temp",
            "drive_c/Windows/Temporary/a", "drive_c/Program Files", "drive_c/Program Files (x86)/common files/a", "drive_c/ProgramData",
            "drive_c/programdata/microsoft/windows/start menu/programs", "drive_c/Users", "drive_c/Users/Default", "drive_c/users/PUBLIC", "drive_c/Users/default/AppData/a",
            "drive_c/ProgramData/Microsoft/Windows/Start Menu/Programs/StartUp/a.lnk",
        ] {
            assert!(shared(p), "{p}");
        }
        for p in [
            "drive_c/Tools", "drive_c/Tools/a", "drive_c/a.txt", "drive_c/Windows Tools/a", "drive_c/Windows/Temp/a", "drive_c/Windows/TEMP/a/b",
            "drive_c/Program Files/Game", "drive_c/Program Files/Game/save", "drive_c/ProgramData/Maker", "drive_c/ProgramData/Microsoft/a",
            "drive_c/ProgramData/Microsoft/Windows/Start Menu/Programs/a.lnk", "drive_c/Users/anna", "drive_c/Users/Public/Documents", "drive_c/Users/Default User/a",
        ] {
            assert!(!shared(p), "{p}");
        }
    }
}
