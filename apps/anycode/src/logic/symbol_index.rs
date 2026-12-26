use alloc::string::String;
use alloc::vec::Vec;

use crate::logic::language;
use crate::logic::symbols::{self, SymbolKind};
use crate::util::path;

/// More than this is not worth the memory.
const MOST: usize = 8000;

#[derive(Clone)]
pub struct IndexedSymbol {
    pub name: String,
    pub kind: SymbolKind,
    pub file_path: String,
    pub line: u32,
    pub detail: String,
}

pub struct SymbolIndex {
    pub symbols: Vec<IndexedSymbol>,
    pub root: String,
    /// What is still to be read: folders with their depth, and files.
    waiting: Vec<(String, Option<u32>)>,
}

impl SymbolIndex {
    pub fn new() -> Self {
        Self {
            symbols: Vec::new(),
            root: String::new(),
            waiting: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.symbols.clear();
        self.root.clear();
        self.waiting.clear();
    }

    /// Begins to look through a folder. `go_on` does the work.
    pub fn begin(&mut self, root: &str) {
        self.clear();
        self.root = String::from(root);
        self.waiting.push((String::from(root), Some(0)));
    }

    /// Works for some milliseconds. False once everything is read.
    pub fn go_on(&mut self, time: u32) -> bool {
        let start = anyos_std::sys::uptime_ms();
        while let Some((path, folder)) = self.waiting.pop() {
            match folder {
                Some(depth) => self.scan_dir(&path, depth),
                None => self.scan_file(&path),
            }
            if self.symbols.len() > MOST {
                self.waiting.clear();
            }
            if anyos_std::sys::uptime_ms().wrapping_sub(start) >= time && !self.waiting.is_empty() {
                return true;
            }
        }
        self.symbols.sort_by(|a, b| {
            a.name
                .cmp(&b.name)
                .then(a.file_path.cmp(&b.file_path))
                .then(a.line.cmp(&b.line))
        });
        false
    }

    pub fn count(&self) -> usize {
        self.symbols.len()
    }

    pub fn find_by_name(&self, name: &str) -> Vec<&IndexedSymbol> {
        self.symbols
            .iter()
            .filter(|symbol| symbol.name == name)
            .collect()
    }

    fn scan_dir(&mut self, dir: &str, depth: u32) {
        if depth > 10 {
            return;
        }
        let Ok(entries) = anyos_std::fs::read_dir(dir) else { return };
        let first = self.waiting.len();
        for entry in entries {
            if entry.name == "." || entry.name == ".." {
                continue;
            }
            if entry.is_dir() {
                if !should_skip_dir(&entry.name) {
                    self.waiting.push((path::join(dir, &entry.name), Some(depth + 1)));
                }
            } else if should_index_file(&entry.name) {
                self.waiting.push((path::join(dir, &entry.name), None));
            }
        }
        // The last one is next.
        self.waiting[first..].reverse();
    }

    fn scan_file(&mut self, file_path: &str) {
        let text = match anyos_std::fs::read_to_string(file_path) {
            Ok(text) => text,
            Err(_) => return,
        };
        let filename = path::basename(file_path);
        let lang = language::language_for_filename(filename);
        let extracted = symbols::extract_symbols(&text, lang.id);
        for symbol in extracted {
            self.symbols.push(IndexedSymbol {
                name: symbol.name,
                kind: symbol.kind,
                file_path: String::from(file_path),
                line: symbol.line,
                detail: symbol.detail,
            });
        }
    }
}

fn should_index_file(name: &str) -> bool {
    matches!(
        path::extension(name),
        Some("rs" | "go" | "java" | "c" | "h" | "cpp" | "cc" | "hpp" | "py" | "js" | "ts" | "sh" | "mk")
    ) || name == "Makefile"
}

fn should_skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | ".svn"
            | ".hg"
            | ".vscode"
            | ".idea"
            | "target"
            | "build"
            | "node_modules"
            | "__pycache__"
            | ".venv"
            | "dist"
    )
}
