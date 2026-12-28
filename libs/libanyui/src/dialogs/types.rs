//! The file types a program offers in a file dialog, of which the user
//! chooses one.

use alloc::string::String;
use alloc::vec::Vec;

pub(crate) struct FileType {
    pub label: String,
    /// Without the dot. Empty for "All files".
    pub extensions: Vec<String>,
}

/// Written as `label 0x1D extension,extension`, separated by 0x1E.
#[derive(Default)]
pub(crate) struct Types {
    pub list: Vec<FileType>,
    pub chosen: usize,
}

/// The name without `.extension`, if it ends with that and has more.
pub(crate) fn stem<'a>(name: &'a str, extension: &str) -> Option<&'a str> {
    let at = name.len().checked_sub(extension.len() + 1).filter(|at| *at > 0)?;
    let (stem, rest) = (name.get(..at)?, name.get(at..)?);
    (rest.starts_with('.') && rest[1..].eq_ignore_ascii_case(extension)).then_some(stem)
}

impl FileType {
    pub fn matches(&self, name: &str) -> bool {
        self.extensions.is_empty() || self.extensions.iter().any(|e| stem(name, e).is_some())
    }
}

impl Types {
    /// `chosen` counts from 1.
    pub fn parse(text: &str, chosen: &str) -> Self {
        let list: Vec<_> = text.split('\x1E').filter(|t| !t.is_empty()).map(|entry| {
            let (label, extensions) = entry.split_once('\x1D').unwrap_or((entry, ""));
            FileType {
                label: label.into(),
                extensions: extensions.split(',').filter(|e| !e.is_empty()).map(String::from).collect(),
            }
        }).collect();
        let wish = chosen.parse::<usize>().unwrap_or(1).wrapping_sub(1);
        let chosen = if wish < list.len() { wish } else { 0 };
        Self { list, chosen }
    }

    pub fn current(&self) -> Option<&FileType> {
        self.list.get(self.chosen)
    }

    /// The labels as a drop-down list takes them.
    pub fn labels(&self) -> String {
        let labels: Vec<_> = self.list.iter().map(|t| t.label.replace('|', "/")).collect();
        labels.join("|")
    }

    /// The name with the extension of the current type, if it has none.
    pub fn complete(&self, name: &str) -> String {
        let last = name.rsplit(['/', '\\']).next().unwrap_or("");
        match self.current().and_then(|t| t.extensions.first()) {
            Some(extension) if !last.is_empty() && !last.contains('.') => [name, ".", extension].concat(),
            _ => name.into(),
        }
    }

    /// After another choice: a name that ends like one of the types gets the
    /// extension of the current one. Other names stay as the user wrote them.
    pub fn renamed(&self, name: &str) -> Option<String> {
        let current = self.current()?;
        let extension = current.extensions.first()?;
        if current.matches(name) {
            return None;
        }
        let known = self.list.iter().flat_map(|t| &t.extensions).filter_map(|e| stem(name, e));
        // "a.tar.gz" ends with two of them. The longer one is meant.
        let stem = known.min_by_key(|s| s.len())?;
        Some([stem, ".", extension].concat())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(chosen: &str) -> Types {
        Types::parse("Word\x1Ddocx\x1EWord 97|2003\x1Ddoc,dot\x1EArchive\x1Dtar.gz,gz\x1EAll files\x1D", chosen)
    }

    #[test]
    fn reads_the_list() {
        let t = word("2");
        assert_eq!((t.list.len(), t.chosen), (4, 1));
        assert_eq!(t.labels(), "Word|Word 97/2003|Archive|All files");
        for bad in ["", "0", "5", "x", "-1"] {
            assert_eq!(word(bad).chosen, 0);
        }
        let none = Types::parse("", "1");
        assert!(none.current().is_none() && none.complete("a") == "a" && none.renamed("a.b").is_none());
    }

    #[test]
    fn shows_the_files_of_a_type() {
        let t = word("2");
        let doc = t.current().unwrap();
        assert!(doc.matches("a.DOC") && doc.matches("ä.dot") && !doc.matches("a.docx") && !doc.matches(".doc"));
        assert!(!doc.matches("äää") && word("4").current().unwrap().matches("anything"));
    }

    #[test]
    fn extensions_follow_the_type() {
        assert_eq!(word("2").complete("letter"), "letter.doc");
        assert_eq!(word("2").complete("C:\\a.b\\letter"), "C:\\a.b\\letter.doc");
        assert_eq!(word("2").complete("v1.2"), "v1.2");
        assert_eq!(word("4").complete("letter"), "letter");
        assert_eq!(word("2").renamed("letter.docx").as_deref(), Some("letter.doc"));
        assert_eq!(word("1").renamed("a.tar.gz").as_deref(), Some("a.docx"));
        assert_eq!(word("2").renamed("letter.DOT"), None);
        assert_eq!(word("1").renamed("v1.2"), None);
        assert_eq!(word("4").renamed("letter.docx"), None);
    }
}
