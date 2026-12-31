//! Storing a driver package. Whoever offers it may still change its files, so
//! the INF and its signature list are read once, and of every other file the
//! bytes that are stored are the ones that were checked.
use alloc::{string::String, vec::Vec};

/// A file of the package under the name it gets
pub type File = (String, Vec<u8>);

/// Files of anyOS in the folder of a package. The kernel follows them, so they
/// never come from the package.
const OWN: [&str; 2] = ["driver.conf", "install.conf"];

#[derive(Debug, PartialEq)]
pub enum Fault<E> {
    Missing(String),
    Changed,
    Write(E),
}

/// Store `known`, the files that were read before, and then each of `names`
/// if `good` accepts what `read` got.
pub fn store<'a, E>(
    known: &[(&str, &[u8])],
    names: impl Iterator<Item = &'a String>,
    read: impl Fn(&str) -> Option<File>,
    good: impl Fn(&str, &[u8]) -> bool,
    put: impl Fn(&str, &[u8]) -> Result<(), E>,
) -> Result<(), Fault<E>> {
    for (name, data) in known {
        put(name, data).map_err(Fault::Write)?;
    }
    for name in names {
        let (stored, data) = read(name).ok_or_else(|| Fault::Missing(name.clone()))?;
        // The package must not replace what was checked by a second file.
        if known.iter().any(|(k, _)| k.eq_ignore_ascii_case(&stored)) {
            continue;
        }
        if OWN.iter().any(|own| own.eq_ignore_ascii_case(&stored)) || !good(name, &data) {
            return Err(Fault::Changed);
        }
        put(&stored, &data).map_err(Fault::Write)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{collections::BTreeMap, string::ToString, vec};
    use core::cell::RefCell;

    type Folder = RefCell<BTreeMap<String, Vec<u8>>>;
    fn write(to: &Folder, name: &str, data: &[u8]) -> Result<(), ()> {
        to.borrow_mut().insert(name.into(), data.to_vec());
        Ok(())
    }

    /// The owner of the folder exchanges files after the check.
    #[test]
    fn stores_only_what_was_checked() {
        let source = Folder::default();
        for (name, data) in [("a.inf", "inf"), ("a.cat", "list"), ("a.sys", "driver")] {
            write(&source, name, data.as_bytes()).unwrap();
        }
        let get = |name: &str| source.borrow().get(name).cloned();
        let (inf, list) = (get("a.inf").unwrap(), get("a.cat").unwrap());
        let known: [(&str, &[u8]); 2] = [("a.inf", &inf), ("a.cat", &list)];
        write(&source, "a.inf", b"other inf").unwrap();
        write(&source, "a.cat", b"other list").unwrap();
        let names = vec!["a.sys".to_string(), "A.INF".to_string()];
        let read = |name: &str| Some((name.to_string(), get(&name.to_ascii_lowercase())?));
        let good = |_: &str, data: &[u8]| data == b"driver";

        let stored = Folder::default();
        assert_eq!(store(&known, names.iter(), read, good, |n, d| write(&stored, n, d)), Ok(()));
        let files = stored.borrow().clone();
        assert_eq!(files.len(), 3);
        assert_eq!((&files["a.inf"][..], &files["a.cat"][..]), (&b"inf"[..], &b"list"[..]));

        write(&source, "a.sys", b"other driver").unwrap();
        let stored = Folder::default();
        assert_eq!(store(&known, names.iter(), read, good, |n, d| write(&stored, n, d)), Err(Fault::Changed));
        assert!(!stored.borrow().contains_key("a.sys"));
    }

    #[test]
    fn refuses_the_files_of_anyos() {
        let stored = Folder::default();
        let names = vec!["Driver.conf".to_string()];
        let read = |name: &str| Some((name.to_string(), vec![1]));
        assert_eq!(store(&[], names.iter(), read, |_, _| true, |n, d| write(&stored, n, d)), Err(Fault::Changed));
        assert!(stored.borrow().is_empty());
    }

    /// The file changes between two reads: the checked bytes are written.
    #[test]
    fn reads_each_file_once() {
        let reads = RefCell::new(0);
        let read = |name: &str| {
            *reads.borrow_mut() += 1;
            Some((name.to_string(), vec![*reads.borrow() as u8]))
        };
        let stored = Folder::default();
        let names = vec!["a.sys".to_string()];
        assert_eq!(store(&[], names.iter(), read, |_, d| d == [1], |n, d| write(&stored, n, d)), Ok(()));
        assert_eq!((stored.borrow()["a.sys"].clone(), *reads.borrow()), (vec![1], 1));
    }
}
