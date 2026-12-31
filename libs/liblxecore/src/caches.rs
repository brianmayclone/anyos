//! Files that Debian's packages build after they are unpacked, and how to tell
//! that this did not happen.

/// Tool, arguments, and the file it writes.
pub const TOOLS: [(&str, &str, &str); 4] = [
    (
        "/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders",
        "--update-cache",
        "/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders.cache",
    ),
    (
        "/usr/bin/glib-compile-schemas",
        "/usr/share/glib-2.0/schemas",
        "/usr/share/glib-2.0/schemas/gschemas.compiled",
    ),
    (
        "/usr/bin/update-mime-database",
        "/usr/share/mime",
        "/usr/share/mime/mime.cache",
    ),
    ("/usr/bin/fc-cache", "", FONTS),
];
const FONTS: &str = "/var/cache/fontconfig/CACHEDIR.TAG";

/// Whether programs may fail to start because a step is missing. `filled` says
/// whether a file exists and is not empty. Without the list of fonts programs
/// only start slower, so it does not count.
pub fn unfinished(filled: impl Fn(&str) -> bool) -> bool {
    (!filled("/etc/ld.so.cache") && (filled("/usr/sbin/ldconfig") || filled("/sbin/ldconfig")))
        || TOOLS.iter().any(|(tool, _, cache)| *cache != FONTS && !filled(cache) && filled(tool))
        || (!filled("/etc/libreoffice/registry/main.xcd") && filled("/usr/lib/libreoffice/share/.registry/main.xcd"))
}

/// The lock, if there is something to do. Asks again once it is held: whoever
/// had it before may have done the work, or failed at it.
pub fn if_still_needed<L>(needed: impl Fn() -> bool, lock: impl FnOnce() -> Option<L>) -> Option<L> {
    if !needed() {
        return None;
    }
    lock().filter(|_| needed())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[test]
    fn a_second_start_does_not_repeat_a_failed_attempt() {
        let (tried, attempts) = (Cell::new(false), Cell::new(0));
        let needed = || !tried.get();
        let attempt = || {
            tried.set(true);
            attempts.set(attempts.get() + 1);
        };
        // The second start has seen that there is work. Before it gets the
        // lock, the first one takes it, fails and lets go.
        let second = if_still_needed(needed, || {
            if if_still_needed(needed, || Some(())).is_some() {
                attempt();
            }
            Some(())
        });
        if second.is_some() {
            attempt();
        }
        assert_eq!(attempts.get(), 1);
    }

    #[test]
    fn a_busy_lock_means_no_attempt() {
        assert!(if_still_needed(|| true, || None::<()>).is_none());
        assert!(if_still_needed(|| true, || Some(())).is_some());
    }

    const LDCONFIG: &str = "/sbin/ldconfig";
    const LIBRARIES: &str = "/etc/ld.so.cache";

    fn with(files: &[&str]) -> bool {
        unfinished(|path| files.contains(&path))
    }

    #[test]
    fn nothing_to_do_without_the_tools() {
        assert!(!with(&[]));
        assert!(!with(&[LDCONFIG, LIBRARIES]));
    }

    #[test]
    fn every_missing_file_counts() {
        assert!(with(&[LDCONFIG]));
        for (tool, _, cache) in &TOOLS[..3] {
            assert!(with(&[LDCONFIG, LIBRARIES, tool]), "{tool}");
            assert!(!with(&[LDCONFIG, LIBRARIES, tool, cache]), "{tool}");
        }
        assert!(with(&["/usr/lib/libreoffice/share/.registry/main.xcd"]));
    }

    #[test]
    fn fonts_alone_do_not_count() {
        assert!(!with(&[LDCONFIG, LIBRARIES, TOOLS[3].0]));
    }
}
