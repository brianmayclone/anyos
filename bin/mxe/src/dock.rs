//! The Dock knows the windows of a macOS program only as those of `mxe`. It is
//! told which application they belong to, however that was started.
use anyos_std::{format, fs, process, String, Vec};
use libanyui_client as ui;
use libdmg::plist::{self, Value};

#[path = "../../../system/compositor/shared/src/dock_icon.rs"]
mod dock_icon;
#[path = "../../../system/compositor/shared/src/program_start.rs"]
mod program_start;

const MAX_INFO: usize = 4 << 20;
const MAX_ICNS: usize = 8 << 20;

/// What the Dock reads. It has to stay while the program runs.
pub struct Shown {
    _program: Option<program_start::Published>,
    _icon: Option<dock_icon::Published>,
}

fn read(path: &str, limit: usize) -> Option<Vec<u8>> {
    let mut stat = [0u32; 7];
    (fs::stat(path, &mut stat) == 0 && stat[1] as usize <= limit).then(|| fs::read_to_vec(path).ok())?
}

/// The picture of an application that MXE has not installed, so that it has
/// no `Icon.ico` yet.
fn picture(bundle: &str) -> Option<ui::Icon> {
    let info = plist::parse(&read(&format!("{}/Contents/Info.plist", bundle), MAX_INFO)?).ok()?;
    let name = info.get("CFBundleIconFile").and_then(Value::text).filter(|n| !n.is_empty())?;
    let exact = format!("{}/Contents/Resources/{}", bundle, name);
    let data = read(&exact, MAX_ICNS).or_else(|| read(&format!("{}.icns", exact), MAX_ICNS))?;
    ui::Icon::from_ico_bytes(&libmxecore::icon::from_icns(&data)?, 128)
}

/// `None` for a program outside of a bundle.
pub fn announce(program: &str) -> Option<Shown> {
    let bundle = &program[..program.find(".app/Contents/")? + 4];
    if !bundle.starts_with('/') {
        return None;
    }
    let started = program_start::publish(process::getpid(), bundle, "");
    let own = fs::stat(&format!("{}/Icon.ico", bundle), &mut [0u32; 7]) == 0;
    let icon = if own { None } else { picture(bundle) }.and_then(|i| {
        let bytes: Vec<u8> = i.pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        dock_icon::publish(i.width, i.height, &bytes)
    });
    Some(Shown { _program: started, _icon: icon })
}
