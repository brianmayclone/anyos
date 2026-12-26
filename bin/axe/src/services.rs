//! The free services that stand in for those of Google run once for all apps.
//! The launcher of an app asks for them when the app does. A keeper starts
//! them, see keeper.rs. It is nobody's child, so that they outlive the app.
use anyos_std::net::LxeStream;
use anyos_std::{fs, process, String};

pub const NAME: &str = "com.google.android.gms";

/// Packages that all apps find without installing them.
pub fn provides(package: &str) -> bool {
    package == NAME || package == "com.android.vending"
}

/// A launcher asks for something: to start the services, or for a window where
/// they show something, such as the choice of an account. That window is a
/// program of its own, so the app that needed it does not see what is typed.
/// `visible`: the app has a window itself. Others may not open one.
pub fn answer(launcher: &LxeStream, visible: bool) {
    let mut what = [0];
    for _ in 0..100 {
        match launcher.read(&mut what) {
            1 if what[0] == b'W' => return if visible { apart("axe services") },
            1 => return apart("axe keep"),
            -11 => process::sleep(2),
            _ => return,
        }
    }
}

/// Start this program once more, so that it outlives this process.
fn apart(args: &str) {
    let tid = process::spawn("/System/bin/axe", args);
    if tid != 0 && tid != u32::MAX {
        process::detach(tid);
    }
}

/// The window. It ends when the services have nothing more to show.
pub fn show() -> Result<(), String> {
    crate::session::run(NAME, "microG", "-", None, None)
}

/// The switch in Settings.
pub fn set_messages(on: bool) -> Result<(), String> {
    // The folder belongs to the services. Without it nobody has used them.
    if libaxe::messages().is_none() {
        return Err("No app has asked for messages yet.".into());
    }
    fs::write_bytes(&libaxe::messages_file(), if on { b"1" } else { b"0" })
        .map_err(|_| String::from("The answer could not be saved."))?;
    if on {
        apart("axe keep");
    }
    Ok(())
}
