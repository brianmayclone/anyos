//! What is known about the graphics package that is stored for a card, for
//! programs that show it.
use super::windows::{choice, folder};
use alloc::string::String;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub name: String,
    pub provider: String,
    pub version: String,
    pub date: String,
}
/// Read the notes that `display::notes` wrote.
fn read(text: &str) -> Option<About> {
    text.lines().find(|l| *l == "class=display")?;
    let mut all = About::default();
    for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
        let field = match key {
            "name" => &mut all.name,
            "provider" => &mut all.provider,
            "version" => &mut all.version,
            "date" => &mut all.date,
            _ => continue,
        };
        *field = value.into();
    }
    Some(all)
}
pub fn about(id: [u16; 2]) -> Option<About> {
    read(core::str::from_utf8(&choice(&folder(id))).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_graphics_packages_are_described() {
        let all = read("device=1002:744C\nclass=display\nname=Card = 1\nprovider=Maker\nversion=1.2\ndate=\n").unwrap();
        assert_eq!((all.name.as_str(), all.provider.as_str(), all.version.as_str()), ("Card = 1", "Maker", "1.2"));
        assert!(all.date.is_empty());
        assert_eq!(read("name=Network\nversion=1\n"), None);
    }
}
