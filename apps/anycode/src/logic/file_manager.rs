use crate::util::path;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Data model for an open file (no UI dependencies).
pub struct OpenFileData {
    pub path: String,
    /// What was on the disk when it was read or written, see `stamp`.
    pub stamp: Option<(u32, u32)>,
    pub modified: bool,
    pub is_untitled: bool,
    pub version: u32,
    /// Its tab stays at the front, whatever else is closed.
    pub pinned: bool,
}

/// Manages the list of open files and the active tab index.
pub struct FileManager {
    pub files: Vec<OpenFileData>,
    pub active: usize,
    untitled_counter: u32,
}

impl FileManager {
    pub fn new() -> Self {
        Self {
            files: Vec::new(),
            active: 0,
            untitled_counter: 0,
        }
    }

    /// Check if a file is already open. Returns its index if found.
    pub fn find_open(&self, file_path: &str) -> Option<usize> {
        self.files.iter().position(|f| f.path == file_path)
    }

    /// Add a new file to the open list. Returns the new index.
    pub fn add_file(&mut self, file_path: &str) -> usize {
        self.files.push(OpenFileData {
            path: String::from(file_path),
            stamp: stamp(file_path),
            modified: false,
            is_untitled: false,
            version: 1,
            pinned: false,
        });
        self.files.len() - 1
    }

    /// Add a new untitled file. Returns the (index, path).
    pub fn add_untitled(&mut self, temp_dir: &str) -> (usize, String) {
        self.untitled_counter += 1;
        let p = format!("{}/untitled-{}.txt", temp_dir, self.untitled_counter);
        let idx = self.files.len();
        self.files.push(OpenFileData {
            path: p.clone(),
            stamp: None,
            modified: false,
            is_untitled: true,
            version: 1,
            pinned: false,
        });
        (idx, p)
    }

    /// Adds a tab that shows no file. Returns its index.
    pub fn add_page(&mut self, name: &str) -> usize {
        self.files.push(OpenFileData {
            path: String::from(name),
            stamp: None,
            modified: false,
            is_untitled: true,
            version: 1,
            pinned: false,
        });
        self.files.len() - 1
    }

    /// Set the active tab index.
    pub fn set_active(&mut self, index: usize) {
        if index < self.files.len() {
            self.active = index;
        }
    }

    /// Remove a file at the given index. Returns the new active index.
    pub fn remove(&mut self, index: usize) -> usize {
        if index < self.files.len() {
            self.files.remove(index);
            if index < self.active {
                self.active -= 1;
            }
        }
        if self.files.is_empty() {
            self.active = 0;
        } else if self.active >= self.files.len() {
            self.active = self.files.len() - 1;
        }
        self.active
    }

    pub fn pinned(&self) -> usize {
        self.files.iter().filter(|f| f.pinned).count()
    }

    /// Pins a tab or takes the pin away. Pinned ones stand first. Returns the
    /// new place.
    pub fn toggle_pin(&mut self, index: usize) -> usize {
        let Some(file) = self.files.get_mut(index) else { return index };
        file.pinned = !file.pinned;
        let to = self.pinned() - usize::from(self.files[index].pinned);
        let file = self.files.remove(index);
        self.files.insert(to, file);
        self.active = match self.active {
            active if active == index => to,
            active if active < index && active >= to => active + 1,
            active if active > index && active <= to => active - 1,
            active => active,
        };
        to
    }

    /// Mark a file as modified.
    pub fn mark_modified(&mut self, index: usize) {
        if let Some(f) = self.files.get_mut(index) {
            f.modified = true;
            f.version = f.version.wrapping_add(1).max(1);
        }
    }

    /// Mark a file as saved (not modified).
    pub fn mark_saved(&mut self, index: usize) {
        if let Some(f) = self.files.get_mut(index) {
            f.modified = false;
            f.stamp = stamp(&f.path);
        }
    }

    /// Get the active file data, if any.
    pub fn active_file(&self) -> Option<&OpenFileData> {
        self.files.get(self.active)
    }

    /// Build the tab label string ("file1.c|file2.rs *|...").
    pub fn tab_labels(&self) -> String {
        let mut labels = String::new();
        for (i, f) in self.files.iter().enumerate() {
            if i > 0 {
                labels.push('|');
            }
            labels.push_str(path::basename(&f.path));
            if f.modified {
                labels.push_str(" *");
            }
        }
        labels
    }

    /// Get the count of open files.
    pub fn count(&self) -> usize {
        self.files.len()
    }

    /// Check if there are any modified files.
    pub fn has_modified(&self) -> bool {
        self.files.iter().any(|f| f.modified)
    }
}

/// Size and time of the last change, to notice that a file is another one.
pub fn stamp(file_path: &str) -> Option<(u32, u32)> {
    let mut stat = [0u32; 7];
    (anyos_std::fs::stat(file_path, &mut stat) == 0).then_some((stat[1], stat[6]))
}

/// Read a file's contents into a Vec<u8>.
pub fn read_file(file_path: &str) -> Option<Vec<u8>> {
    anyos_std::fs::read_to_vec(file_path).ok()
}

/// Write data to a file.
pub fn write_file(file_path: &str, data: &[u8]) -> bool {
    anyos_std::fs::write_bytes(file_path, data).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_tabs_stand_first() {
        let mut m = FileManager::new();
        for name in ["/a", "/b", "/c", "/d"] {
            m.add_page(name);
        }
        let names = |m: &FileManager| m.files.iter().map(|f| f.path.clone()).collect::<Vec<_>>().concat();
        m.set_active(1);
        assert_eq!(m.toggle_pin(2), 0);
        assert_eq!((names(&m).as_str(), m.active, m.pinned()), ("/c/a/b/d", 2, 1));
        assert_eq!(m.toggle_pin(2), 1);
        assert_eq!((names(&m).as_str(), m.active, m.pinned()), ("/c/b/a/d", 1, 2));
        assert_eq!(m.toggle_pin(0), 1);
        assert_eq!((names(&m).as_str(), m.active, m.pinned()), ("/b/c/a/d", 0, 1));
        assert_eq!(m.toggle_pin(0), 0);
        assert_eq!((names(&m).as_str(), m.active, m.pinned()), ("/b/c/a/d", 0, 0));
        assert_eq!(m.toggle_pin(9), 9);
    }
}
