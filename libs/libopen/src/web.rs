//! The browser that opens web addresses, see `docs/file-types.md`.
use crate::{address, registry, start::STOPPED, Opened};
use alloc::{format, string::String, vec::Vec};
use anyos_std::process;

const SURF: &str = "/Applications/Surf.app";
const WEB: &str = "x-scheme-handler/https";

pub struct Browser {
    /// Full path of the bundle
    pub app: String,
    pub name: String,
}

/// The installed browsers, Surf first.
pub fn browsers() -> Vec<Browser> {
    let mut found: Vec<Browser> = registry::programs_for("", WEB)
        .into_iter()
        .filter(|program| program.fits && program.app != SURF)
        .map(|program| Browser { app: program.app, name: program.name })
        .collect();
    found.insert(0, Browser { app: SURF.into(), name: "Surf".into() });
    found
}

/// The browser for links from programs. Surf, if the user chose no other.
pub fn default_browser() -> String {
    registry::chosen(WEB).filter(|app| browsers().iter().any(|browser| browser.app == *app)).unwrap_or_else(|| SURF.into())
}

pub fn set_default_browser(app: &str) -> bool {
    registry::choose(WEB, (app != SURF).then_some(app))
}

/// Opens an address from a program: web pages in the browser of the user,
/// others in the program that has announced itself for them.
pub fn open(url: &str) -> Opened {
    let Some(scheme) = address::scheme(url.trim()) else { return Opened::Failed(STOPPED) };
    if matches!(&*scheme, "http" | "https") {
        return open_in(&default_browser(), url);
    }
    match registry::programs_for("", &address::kind(&scheme)).into_iter().find(|program| program.fits) {
        Some(program) => open_in(&program.app, url),
        None => Opened::Failed("No installed program opens this address."),
    }
}

/// Opens an address in this program.
pub fn open_in(app: &str, url: &str) -> Opened {
    match address::clean(url) {
        Some(url) => crate::start::started(process::launch_app(app, &format!("\"{app}\" {url}"))),
        None => Opened::Failed(STOPPED),
    }
}
