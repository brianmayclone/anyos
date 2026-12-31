//! Files of the user that a Linux program opens, for example after a double
//! click in the Finder. The names travel to the program in one command line
//! that is divided at its spaces. So they are written like in an address, and
//! `lxe-user` gives the program the real name, see bin/lxe/linux/user.c.
use super::*;

const MARK: &str = "anyos-file:";
const FAILED: u32 = 1;

/// The name of the file for the program, or None if it cannot see the file.
fn seen_as(rootfs: &str, path: &str) -> Option<String> {
    if path.contains(char::is_control) || path.split('/').any(|part| part == "..") {
        return None;
    }
    if let Some(inside) = path.strip_prefix(rootfs).filter(|inside| inside.starts_with('/')) {
        return Some(inside.into());
    }
    path.starts_with("/Users/").then(|| path.into())
}

fn decoded(text: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let mut digit = || (bytes.next()? as char).to_digit(16);
        out.push((digit()? * 16 + digit()?) as u8);
    }
    String::from_utf8(out).ok()
}

fn encoded(path: &str) -> String {
    let mut out = String::from(MARK);
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/._-".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// What the starter of a bundle wrote for a file, see bin/lxelaunch.
pub(super) fn given(argument: &str) -> Option<String> {
    decoded(argument.strip_prefix(MARK)?).filter(|path| path.starts_with('/'))
}

/// The command of the entry with the file where it belongs.
fn command(app: &Entry, file: &str) -> Option<Vec<String>> {
    let (at, before) = app.document.as_ref()?;
    let mut argv = app.argv.clone();
    argv.insert((*at).min(argv.len()), format!("{before}{}", encoded(file)));
    Some(argv)
}

pub(super) fn open(config: &mut LxeConfig, app: &Entry, path: &str) -> u32 {
    let Some(file) = seen_as(&config.rootfs, path) else {
        println!("lxe: Linux programs cannot see this file");
        process::waitpid(process::spawn("/System/bin/lxeopen", "lxeopen --unseen"));
        return FAILED;
    };
    let Some(argv) = command(app, &file).filter(|_| !app.terminal) else {
        println!("lxe: this program does not open files");
        return FAILED;
    };
    // Browsers refuse to start a second time.
    if !app.schemes.is_empty() && addresses::hand_over(config, &app.argv[0], &argv) {
        return 0;
    }
    let mut command = alloc::vec!["--user"];
    command.extend(argv.iter().map(String::as_str));
    u32::from(!crate::cli::gui(config, &command))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for path in ["/Users/anna/Documents/Mein Brief für Oma 100%.odt", "/Users/a/\"x\" 'y' $z;.txt"] {
            let one = encoded(path);
            assert!(!one.contains(char::is_whitespace) && one.is_ascii());
            assert_eq!(given(&one).as_deref(), Some(path));
        }
        for bad in ["/Users/a/b", "anyos-file:b", "anyos-file:%2", "anyos-file:%zz/", "anyos-file:/%FF"] {
            assert_eq!(given(bad), None, "{bad}");
        }
    }

    #[test]
    fn places() {
        let root = "/System/var/lxe/rootfs";
        assert_eq!(seen_as(root, "/Users/a/Documents/b.odt").as_deref(), Some("/Users/a/Documents/b.odt"));
        assert_eq!(seen_as(root, "/System/var/lxe/rootfs/usr/share/a.txt").as_deref(), Some("/usr/share/a.txt"));
        for hidden in ["/System/var/lxe/rootfs-b/a", "/System/var/lxe/rootfs", "/media/usb/a", "/Users/a/../b", "/Users/a\nb"] {
            assert_eq!(seen_as(root, hidden), None, "{hidden}");
        }
    }
}
