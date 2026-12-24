//! Music, pictures and films of the user for an app. The user is asked first,
//! for each kind and each time the app runs. The app then learns the names of
//! these files, no others, and can read them. It can never change them.
use crate::folders::{info, proper, row};
use anyos_std::i18n::t;
use anyos_std::{fs, process, String, Vec};
use libanyui_client as ui;

const MAX_FILES: usize = 5_000;
const MAX_FOLDERS: usize = 1_000;
/// One answer has to fit into one record.
const MAX_ANSWER: usize = 900_000;

/// Name of a kind in a request, its file types and the question.
const KINDS: [(&str, &[&str], &str); 3] = [
    ("audio", &["mp3", "m4a", "aac", "ogg", "oga", "opus", "flac", "wav", "amr", "mid", "mka"], "Show your music to {}?"),
    ("images", &["jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "heif", "avif"], "Show your pictures to {}?"),
    ("video", &["mp4", "m4v", "mkv", "webm", "3gp", "mov", "ts", "avi"], "Show your videos to {}?"),
];

#[derive(Clone, Copy, Default, PartialEq)]
enum Consent {
    #[default]
    Unknown,
    Asking,
    No,
    Yes,
}

#[derive(Default)]
pub struct Library {
    consent: [Consent; 3],
    /// Requests that wait for the word of the user, with their kind.
    waiting: Vec<(i32, usize)>,
}

fn home() -> Option<String> {
    let mut buffer = [0u8; 256];
    let len = process::gethomedir(process::getuid(), &mut buffer) as usize;
    let path = core::str::from_utf8(buffer.get(..len)?).ok()?.trim_end_matches('/');
    (path.len() > 1 && path.starts_with('/')).then(|| path.into())
}

fn is_of(kind: usize, name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, end)| KINDS[kind].1.iter().any(|known| end.eq_ignore_ascii_case(known)))
}

/// Hidden folders and the inside of programs hold nothing the user collects.
fn passable(name: &str) -> bool {
    proper(name) && !name.starts_with('.') && !name.ends_with(".app")
}

/// Every file of this kind as path below the home folder, size and time.
fn list(kind: usize) -> String {
    let Some(home) = home() else { return String::new() };
    let (mut out, mut files, mut visited) = (String::new(), 0, 0);
    let mut folders = anyos_std::vec![String::new()];
    while let Some(folder) = folders.pop() {
        visited += 1;
        let Ok(entries) = fs::read_dir(&anyos_std::format!("{home}/{folder}")) else { continue };
        for entry in entries {
            if !passable(&entry.name) {
                continue;
            }
            let path = anyos_std::format!("{folder}{}", entry.name);
            match info(&anyos_std::format!("{home}/{path}")) {
                Some((1, ..)) if visited + folders.len() < MAX_FOLDERS => folders.push(path + "/"),
                Some(found) if found.0 == 0 && is_of(kind, &path) => {
                    out.push_str(&row(&path, found));
                    files += 1;
                }
                _ => {}
            }
            if files >= MAX_FILES || out.len() > MAX_ANSWER {
                return out;
            }
        }
    }
    out
}

impl Library {
    /// A request for all files of a kind. The question to ask, if it is the first.
    pub fn want(&mut self, request: i32, kind: &str) -> Option<usize> {
        let kind = KINDS.iter().position(|k| k.0 == kind)?;
        if self.waiting.len() < 16 {
            self.waiting.push((request, kind));
        }
        let first = self.consent[kind] == Consent::Unknown;
        if first {
            self.consent[kind] = Consent::Asking;
        }
        first.then_some(kind)
    }

    pub fn answer(&mut self, kind: usize, yes: bool) {
        self.consent[kind] = if yes { Consent::Yes } else { Consent::No };
    }

    /// The next request that can be answered, with its files. None are refused ones.
    pub fn poll(&mut self) -> Option<(i32, Option<String>)> {
        let at = self.waiting.iter().position(|w| self.consent[w.1] != Consent::Asking)?;
        let (request, kind) = self.waiting.remove(at);
        Some((request, (self.consent[kind] == Consent::Yes).then(|| list(kind))))
    }

    /// Open a file for reading if the user has allowed its kind.
    pub fn open(&self, path: &str) -> Option<u32> {
        let allowed = (0..KINDS.len()).any(|kind| self.consent[kind] == Consent::Yes && is_of(kind, path));
        if !allowed {
            return None;
        }
        // No link may lead out of the home folder, not even on the way.
        let mut full = home()?;
        for name in path.split('/') {
            if !passable(name) || info(&full)?.0 != 1 {
                return None;
            }
            full = anyos_std::format!("{full}/{name}");
        }
        if info(&full)?.0 != 0 {
            return None;
        }
        let fd = fs::open(&full, 0);
        (fd != u32::MAX).then_some(fd)
    }
}

/// `answer` runs once, also if the user only closes the question.
pub fn question(kind: usize, name: &str, answer: impl FnMut(bool) + 'static) {
    ui::MessageBox::ask(
        &t(KINDS[kind].2).replace("{}", &name.chars().take(18).collect::<String>()),
        t("The app can open these files, but not change them."),
        t("Allow Once"),
        t("Don't Allow"),
        answer,
    );
}
