//! WXE receives the executable and a fixed argument list, never a shell line.
use super::receipt::Receipt;
use crate::Installer;
use alloc::{format, string::String};

// The PE32 installer cannot load a PE32+ custom action. Use fixed
// WXE paths in both directions, including removal from an offline receipt.
fn engine(i: &Installer) -> Result<&'static str, &'static str> {
    match (i.kind.as_str(), i.arch.as_str()) {
        ("msi", "x64") => Ok(r"C:\Windows\System32\msiexec.exe"),
        ("msi", "x86") => Ok(r"C:\Windows\SysWOW64\msiexec.exe"),
        _ => Err("Invalid installer"),
    }
}
const UNSAFE: &str = "Unsupported Windows uninstaller";

fn safe(path: &str) -> bool {
    !path.is_empty()
        && path.len() < 960
        && !path.contains(" -- ")
        && !path.contains('"')
        && !path.chars().any(char::is_control)
}

pub(super) fn setup(i: &Installer, native: &str, windows: &str) -> Result<String, &'static str> {
    if !crate::valid_installer(i) || !safe(native) || !safe(windows) {
        return Err("Invalid installer");
    }
    let flags = match (i.kind.as_str(), i.silent.as_str()) {
        ("msi", "" | "/qn" | "/qn /norestart" | "/quiet" | "/quiet /norestart") => {
            return Ok(format!(
                "wxe run -- {} -- /i \"{windows}\" /qn /norestart",
                engine(i)?
            ))
        }
        ("nullsoft", "" | "/S") | ("exe", "/S") => "/S",
        ("inno", "" | "/VERYSILENT") | ("exe", "/VERYSILENT") => "/VERYSILENT /NORESTART",
        ("inno" | "exe", "/SILENT") => "/SILENT /NORESTART",
        ("inno" | "exe", "/VERYSILENT /SP-") => "/VERYSILENT /SP- /NORESTART",
        ("exe", "/quiet" | "/quiet /norestart") => "/quiet /norestart",
        ("exe", "") => return Ok(format!("wxe run -- {native}")),
        _ => return Err("Unsupported installer options"),
    };
    Ok(format!("wxe run -- {native} -- {flags}"))
}

pub(super) fn remove_msi(i: &Installer, code: &str) -> Result<String, &'static str> {
    // Produced exclusively by msi::code from the matching WXE package.
    Ok(format!(
        "wxe run -- {} -- /x {code} /qn /norestart",
        engine(i)?
    ))
}

pub(super) fn remove_exe(r: &Receipt) -> Result<String, &'static str> {
    // Icon-based identification never authorizes an executable.
    if !r.registration.target.is_empty() {
        return Err(UNSAFE);
    }
    let i = r.product.installer.as_ref().ok_or(UNSAFE)?;
    let (dir, _) = r.menu.target.rsplit_once('\\').ok_or(UNSAFE)?;
    if !safe(dir)
        || !dir.starts_with(r"C:\")
        || dir[3..]
            .split('\\')
            .any(|p| p.is_empty() || p.ends_with(['.', ' ']) || p.contains(['/', ':']))
    {
        return Err(UNSAFE);
    }
    // Require a direct sibling. Compare the entire registry value, including
    // switches, then construct the command ourselves.
    let reg = &r.registration;
    for (name, flags) in [
        ("uninstall.exe", "/S"),
        ("unins000.exe", "/VERYSILENT /NORESTART"),
    ] {
        if (i.kind == "inno" && name == "uninstall.exe")
            || (i.kind == "nullsoft" && name != "uninstall.exe")
        {
            continue;
        }
        let path = format!("{dir}\\{name}");
        let forms = [path.clone(), format!("\"{path}\"")];
        if (!reg.uninstall.is_empty() || !reg.quiet.is_empty())
            && (reg.uninstall.is_empty()
                || forms.iter().any(|v| reg.uninstall.eq_ignore_ascii_case(v)))
            && (reg.quiet.is_empty()
                || forms
                    .iter()
                    .any(|v| reg.quiet.eq_ignore_ascii_case(&format!("{v} {flags}"))))
        {
            return Ok(format!("wxe run -- {path} -- {flags}"));
        }
    }
    Err(UNSAFE)
}

pub(super) fn execute(line: &str, run: impl FnOnce(&str) -> u32) -> Result<(), &'static str> {
    match run(line) {
        0 | 3010 => Ok(()),
        1223 | 1602 => Err("Installation cancelled"),
        740 | 1925 => Err("Administrator approval required"),
        1641 => Err("Restart required"),
        1638 => Err("Another version is installed"),
        u32::MAX => Err("Cannot start or wait for WXE"),
        _ => Err("Windows installer failed"),
    }
}

#[cfg(not(feature = "host"))]
pub(super) fn run(line: &str) -> u32 {
    use anyos_std::process;
    if line.len() >= process::ARGS_MAX {
        return u32::MAX;
    }
    match process::spawn("/System/bin/wxe", line) {
        0 | u32::MAX => u32::MAX,
        tid => process::waitpid(tid),
    }
}

#[cfg(feature = "host")]
pub(super) fn run(_: &str) -> u32 {
    u32::MAX
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_attempt() {
        assert_eq!(execute("line", |_| 3010), Ok(()));
        for (code, error) in [
            (1223, "Installation cancelled"),
            (1602, "Installation cancelled"),
            (740, "Administrator approval required"),
            (1925, "Administrator approval required"),
            (1603, "Windows installer failed"),
        ] {
            let mut n = 0;
            assert_eq!(
                execute("line", |_| {
                    n += 1;
                    code
                }),
                Err(error)
            );
            assert_eq!(n, 1);
        }
    }

    #[test]
    fn typed_options() {
        let mut i = Installer {
            kind: "msi".into(),
            url: "https://example.org/a.msi".into(),
            sha256: "a".repeat(64),
            arch: "x64".into(),
            scope: "machine".into(),
            ..Default::default()
        };
        let code = "{12345678-1234-1234-1234-123456789ABC}";
        for (arch, dir) in [("x64", "System32"), ("x86", "SysWOW64")] {
            i.arch = arch.into();
            for flags in ["", "/qn", "/quiet /norestart"] {
                i.silent = flags.into();
                assert_eq!(
                    setup(&i, "/a b.msi", r"C:\a b.msi").unwrap(),
                    format!(
                        r#"wxe run -- C:\Windows\{dir}\msiexec.exe -- /i "C:\a b.msi" /qn /norestart"#
                    )
                );
            }
            assert_eq!(
                remove_msi(&i, code).unwrap(),
                format!(r"wxe run -- C:\Windows\{dir}\msiexec.exe -- /x {code} /qn /norestart")
            );
        }
        i.arch = "other".into();
        assert!(setup(&i, "/a.msi", "x").is_err());
        assert!(remove_msi(&i, code).is_err());
        i.arch = "x64".into();
        for flags in ["/S", "/qn /accept", "/quiet & bad"] {
            i.silent = flags.into();
            assert!(setup(&i, "/a.msi", "x").is_err());
        }
        i.url = "https://example.org/a.exe".into();
        i.silent.clear();
        for (kind, flags) in [("nullsoft", "/S"), ("inno", "/VERYSILENT /NORESTART")] {
            i.kind = kind.into();
            assert_eq!(
                setup(&i, "/a.exe", "x").unwrap(),
                format!("wxe run -- /a.exe -- {flags}")
            );
            assert!(setup(&i, "/a -- b.exe", "x").is_err());
        }
    }
}

#[cfg(test)]
#[path = "commands/tests.rs"]
mod removal_tests;
