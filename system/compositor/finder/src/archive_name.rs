//! Which files are archives and what the folder for their files is called.
use anyos_std::{format, String};

pub fn is_archive(name: &str) -> bool {
    folder_name(name).is_some()
}

/// The name of the archive without its ending.
pub fn folder_name(archive: &str) -> Option<&str> {
    let (name, ending) = archive.rsplit_once('.')?;
    (!name.trim_matches('.').is_empty() && ending.eq_ignore_ascii_case("zip")).then_some(name)
}

/// The free names for the new folder in the order in which they are tried.
/// A version such as `Tool 2.1` stays in one piece.
pub fn candidates(name: &str) -> impl Iterator<Item = String> + '_ {
    (1..=999).map(move |index| if index == 1 { String::from(name) } else { format!("{name} {index}") })
}
