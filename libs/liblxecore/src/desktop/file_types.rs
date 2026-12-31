//! The endings of MIME types, from the list that Debian and the packages bring
//! in `/usr/share/mime/packages`. A desktop entry names only MIME types.
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};

/// Leaves room for the rest of `Info.conf`, which may have 32 KiB.
const LONGEST: usize = 12 * 1024;

/// Every type, also under its other names, with its endings.
#[derive(Default)]
pub(crate) struct Endings(BTreeMap<String, Vec<String>>);

/// The value of `name="..."` in a tag.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = tag.split_once(&*format!(" {name}=\""))?;
    rest.split_once('"').map(|(value, _)| value)
}

/// `odt` from `*.odt`. Other patterns, such as `makefile` or `*.tar.gz`,
/// cannot be told from the ending alone.
fn ending(pattern: &str) -> Option<String> {
    let ending = pattern.strip_prefix("*.")?.to_ascii_lowercase();
    (!ending.contains('.') && libopen::types::is_ending(&ending)).then_some(ending)
}

/// The tags of a text in XML without its comments.
fn tags(xml: &str) -> impl Iterator<Item = &str> {
    let parts = xml.split("<!--").enumerate();
    // Behind the start of a comment, only what follows its end counts.
    let shown = parts.filter_map(|(n, part)| if n == 0 { Some(part) } else { part.split_once("-->").map(|(_, rest)| rest) });
    shown.flat_map(|part| part.split('<').skip(1))
}

impl Endings {
    pub fn add(&mut self, xml: &str) {
        let (mut names, mut endings): (Vec<String>, Vec<String>) = Default::default();
        for tag in tags(xml) {
            if tag.starts_with("mime-type ") {
                names = attribute(tag, "type").into_iter().map(str::to_ascii_lowercase).collect();
                endings.clear();
            } else if tag.starts_with("alias ") {
                names.extend(attribute(tag, "type").map(str::to_ascii_lowercase));
            } else if tag.starts_with("glob ") {
                endings.extend(attribute(tag, "pattern").and_then(ending));
            } else if tag.starts_with("/mime-type>") {
                for name in names.drain(..) {
                    let known = self.0.entry(name).or_default();
                    for ending in &endings {
                        if !known.contains(ending) {
                            known.push(ending.clone());
                        }
                    }
                }
            }
        }
    }

    /// The entries for the line `opens=`, see `docs/file-types.md`.
    pub fn entries(&self, types: &[String]) -> Vec<String> {
        let (mut found, mut length) = (Vec::new(), 0);
        for kind in types {
            let endings = self.0.get(kind).map_or(&[][..], Vec::as_slice);
            let named = endings.iter().map(|ending| format!(".{ending}={kind}"));
            for entry in named.chain(endings.is_empty().then(|| kind.clone())) {
                length += entry.len() + 1;
                if length > LONGEST {
                    return found;
                }
                if !found.contains(&entry) {
                    found.push(entry);
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endings_of_types() {
        let mut list = Endings::default();
        list.add(
            "<mime-info>\n  <mime-type type=\"application/vnd.oasis.opendocument.text\">\n    <comment>ODT</comment>\n    \
             <glob pattern=\"*.odt\"/>\n    <glob weight=\"60\" pattern=\"*.ODT\"/>\n  </mime-type>\n  \
             <mime-type type=\"image/x-photo\">\n    <alias type=\"image/photo\"/>\n    <glob pattern=\"*.pho\"/>\n    \
             <glob pattern=\"*.tar.pho\"/><glob pattern=\"photo\"/>\n  </mime-type>\n  <mime-type type=\"a/none\"></mime-type>",
        );
        // Another package adds an ending.
        list.add("<mime-type type=\"image/x-photo\"><glob pattern=\"*.ph2\"/></mime-type>");
        let types = ["application/vnd.oasis.opendocument.text", "image/photo", "image/x-photo", "a/none", "a/unknown"];
        assert_eq!(
            list.entries(&types.map(String::from)),
            [".odt=application/vnd.oasis.opendocument.text", ".pho=image/photo", ".pho=image/x-photo", ".ph2=image/x-photo", "a/none", "a/unknown"]
        );
        let mut list = Endings::default();
        list.add(
            "<!-- <mime-type type=\"a/b\"><glob pattern=\"*.b\"/></mime-type> --><mime-type type=\"text/plain\"><!-- <glob\n \
             pattern=\"*.old\"/>\n<glob pattern=\"*.older\"/> --><glob pattern=\"*.txt\"/></mime-type><!-- <glob pattern=\"*.c\"/>",
        );
        assert_eq!(list.entries(&["text/plain", "a/b"].map(String::from)), [".txt=text/plain", "a/b"]);
        let many: Vec<String> = (0..2000).map(|n| format!("text/number-{n}")).collect();
        let found = list.entries(&many);
        assert!(found.len() < many.len() && found.join(" ").len() <= LONGEST);
    }
}
