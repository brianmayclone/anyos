//! Shows text that an app brings itself: descriptions, notes, licenses. The
//! service that draws it is started when the app first has such a text, belongs
//! to this app alone and cannot reach anything, see system/webview.
use anyos_std::{format, fs, process, sys, String};

const PROGRAM: &str = "/System/bin/webview";
/// The app asks again while nobody answers. A service that ends each time
/// helps nobody.
const MOST_STARTS: u32 = 200;

pub(super) struct Texts {
    name: Option<String>,
    child: u32,
    starts: u32,
}

impl Texts {
    /// Without the service, the app says that it cannot show the text.
    pub(super) fn new(args: &mut String) -> Self {
        let mut nonce = [0; 16];
        let there = process::getuid() != 0 && fs::stat(PROGRAM, &mut [0; 7]) == 0 && sys::random_strong(&mut nonce);
        let name = there.then(|| format!("axe-text-{:032x}", u128::from_le_bytes(nonce)));
        if let Some(name) = &name {
            args.push_str(&format!(" +WEB_TEXT={name}"));
        }
        Self { name, child: 0, starts: 0 }
    }

    /// The app waits for the service, which ends with the last view, so also
    /// with the app.
    pub(super) fn want(&mut self) {
        if self.starts >= MOST_STARTS || self.runs() {
            return;
        }
        let Some(name) = &self.name else { return };
        self.starts += 1;
        self.child = process::spawn(PROGRAM, &format!("webview @{name} --text"));
    }

    fn runs(&mut self) -> bool {
        if !matches!(self.child, 0 | u32::MAX) && process::try_waitpid(self.child) == process::STILL_RUNNING {
            return true;
        }
        self.child = 0;
        false
    }
}
