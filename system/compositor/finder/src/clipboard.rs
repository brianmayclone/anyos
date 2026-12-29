//! Clipboard file lists are copy requests. Only this window can initiate a move.
use anyos_std::{String, Vec};
use libdesktop::uri_list;

const LIMIT: usize = 65536;

pub fn encode(paths: &[String]) -> Option<Vec<u8>> {
    let mut raw = Vec::new();
    for path in paths {
        if path.len() > 255 || path.contains('\0') || raw.len() + path.len() >= LIMIT {
            return None;
        }
        raw.extend_from_slice(path.as_bytes());
        raw.push(0);
    }
    let mut list = Vec::new();
    list.resize(LIMIT, 0);
    let len = uri_list::encode(&raw, &mut list)?;
    list.truncate(len);
    Some(list)
}

fn decode(list: &[u8]) -> Option<Vec<String>> {
    if list.len() > LIMIT {
        return None;
    }
    let mut raw = Vec::new();
    raw.resize(list.len(), 0);
    let len = uri_list::decode(list, &mut raw)?;
    let paths = core::str::from_utf8(&raw[..len]).ok()?;
    paths.split_terminator('\0').map(|path| {
        (path.len() <= 255).then(|| String::from(path))
    }).collect()
}

#[derive(Default)]
pub struct Files {
    // An empty selection after a completed move still supersedes the older
    // desktop clipboard until another program replaces it.
    cut: Option<(u32, Vec<String>)>,
}

impl Files {
    // Forget the move, but never expose the list it superseded on a timeout.
    pub fn cancel(&mut self) {
        if let Some((_, paths)) = &mut self.cut {
            paths.clear();
        }
    }

    pub fn unchanged(&mut self, before: Option<u32>, after: Option<u32>) -> bool {
        if before == after {
            return true;
        }
        self.cancel();
        false
    }

    pub fn cut(&mut self, sequence: Option<u32>, paths: Vec<String>) -> bool {
        let Some(n) = sequence.filter(|&n| n != 0) else {
            self.cancel();
            return false;
        };
        self.cut = Some((n, paths));
        true
    }

    pub fn renamed(&mut self, old: &str, new: &str) {
        if let Some((_, paths)) = &mut self.cut {
            for path in paths {
                if path == old {
                    *path = String::from(new);
                }
            }
        }
    }

    pub fn moved(&mut self, sources: &[String]) {
        if let Some((_, paths)) = &mut self.cut {
            if paths == sources {
                paths.clear();
            }
        }
    }

    pub fn sources(&mut self, sequence: Option<u32>, read: impl FnOnce() -> Option<Vec<u8>>)
        -> Option<(Vec<String>, bool)>
    {
        if let Some((n, paths)) = &self.cut {
            let Some(current) = sequence.filter(|&v| v != 0) else {
                self.cancel();
                return None;
            };
            if *n == current {
                return (!paths.is_empty()).then(|| (paths.clone(), true));
            }
            self.cut = None;
        }
        Some((decode(&read()?)?, false))
    }
}
