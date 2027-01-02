//! What a command that runs as root is for, in the words of the user. The
//! command decides how it reads its words, quotes for example. So a word that
//! is not exactly known gets a neutral text, never the more harmless one.
use super::wording::program;
use alloc::string::String;
use anyos_std::i18n::either as tr;

pub(crate) struct Purpose {
    /// `{}` stands for `name`.
    pub text: &'static str,
    pub name: String,
    pub verb: &'static str,
    /// What is lost. This is always visible, not only among the details.
    pub loss: Option<&'static str>,
    /// What it does is only in its arguments, as with a shell.
    pub starts_others: bool,
}

/// What a program with this name can destroy, and the word for its button. The
/// clear sentences below need the exact path. A warning does not: rather one
/// too many than one that another spelling avoids.
fn loss(name: &str, action: &str, second: &str) -> Option<(&'static str, &'static str)> {
    let (allow, erase, format) = (tr("Authorize", "Erlauben"), tr("Delete", "Löschen"), tr("Erase", "Formatieren"));
    let all = tr("Data on a disk is erased for good.", "Daten auf einem Laufwerk werden endgültig gelöscht.");
    let install = tr("Install", "Installieren");
    match (name, action) {
        ("fdisk", "initialize" | "delete") => Some((all, erase)),
        ("fdisk", "format") | ("mkfs.exfat", _) => Some((all, format)),
        ("fdisk", "create" | "resize") => None,
        ("fdisk", _) => Some((tr("Data on a disk can be lost.", "Daten auf einem Laufwerk können verloren gehen."), allow)),
        ("rm" | "sdel", _) => Some((tr("Files are deleted for good.", "Dateien werden endgültig gelöscht."), erase)),
        // The updater refuses a package that is not what this word says.
        ("sysupdate", "driver-add") if !matches!(second, "signed" | "anyos") => Some((
            tr("It has no valid signature and gets full access.", "Er hat keine gültige Signatur und erhält vollen Zugriff."), install)),
        ("dd", _) => Some((tr("Data can be overwritten.", "Daten können überschrieben werden."), allow)),
        _ => None,
    }
}

/// What a change of a disk means
fn disk(action: &str) -> &'static str {
    match action {
        "initialize" => tr("Set up a disk from scratch?", "Ein Laufwerk ganz neu einrichten?"),
        "format" => tr("Format a volume?", "Einen Datenträger formatieren?"),
        "delete" => tr("Delete a partition?", "Eine Partition löschen?"),
        "create" => tr("Create a partition?", "Eine Partition anlegen?"),
        "resize" => tr("Change the size of a partition?", "Die Größe einer Partition ändern?"),
        _ => tr("Change a disk?", "Ein Laufwerk ändern?"),
    }
}

/// Only the full path counts: a program elsewhere may have any name.
pub(crate) fn purpose(line: &str) -> Purpose {
    let (path, rest) = program(line);
    let mut words = rest.split_ascii_whitespace();
    let (first, second) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let (install, allow) = (tr("Install", "Installieren"), tr("Authorize", "Erlauben"));
    let (mut name, mut verb) = ("", allow);
    let spelled = super::wording::file_name(path.trim_matches(['"', '\''])).to_ascii_lowercase();
    let loss = loss(&spelled, first, second);
    let text = match (path, first) {
        ("/System/bin/sysupdate", "install") => {
            (name, verb) = (second, install);
            tr("Install version {} of anyOS on this computer?", "anyOS-Version {} auf diesem Computer installieren?")
        }
        ("/System/bin/sysupdate", "install-all") => {
            verb = install;
            tr("Install updates on this computer?", "Updates auf diesem Computer installieren?")
        }
        // It only fetches the package. Device Manager does so without rights.
        ("/System/bin/sysupdate", "windows-driver") => {
            verb = tr("Search", "Suchen");
            tr("Search for a driver at Microsoft and download it?", "Einen Treiber bei Microsoft suchen und herunterladen?")
        }
        ("/System/bin/sysupdate", "windows-install" | "driver-install" | "driver-add") => {
            verb = install;
            tr("Install a driver on this computer?", "Einen Treiber auf diesem Computer installieren?")
        }
        ("/System/bin/sysupdate", "driver-remove") => {
            verb = tr("Remove", "Entfernen");
            tr("Remove a driver from this computer?", "Einen Treiber von diesem Computer entfernen?")
        }
        ("/System/bin/driverctl", _) => tr("Change the drivers of this computer?", "Die Treiber dieses Computers ändern?"),
        ("/System/bin/settingsctl", "printer") => tr("Change the default printer?", "Den Standarddrucker ändern?"),
        ("/System/bin/settingsctl", "computer-name") => tr("Change the name of this computer?", "Den Namen dieses Computers ändern?"),
        ("/System/bin/settingsctl", "file-versions") => match second {
            "on" => tr("Keep earlier versions of files?", "Frühere Versionen von Dateien behalten?"),
            _ => tr("Stop keeping earlier versions of files?", "Keine früheren Versionen von Dateien mehr behalten?"),
        },
        ("/System/bin/settingsctl", "remote-desktop") => match second {
            "on" => tr("Allow remote access to this computer?", "Den Fernzugriff auf diesen Computer einschalten?"),
            "off" => tr("Turn off remote access to this computer?", "Den Fernzugriff auf diesen Computer ausschalten?"),
            _ => tr("Change remote access to this computer?", "Den Fernzugriff auf diesen Computer ändern?"),
        },
        ("/System/bin/settingsctl", "network") => tr("Change the network settings?", "Die Netzwerkeinstellungen ändern?"),
        // The service manager runs it as root, whatever else is changed with it.
        ("/System/bin/settingsctl", "service") => {
            tr("Set which program runs as a system service with full access?", "Festlegen, welches Programm als Systemdienst mit vollem Zugriff läuft?")
        }
        ("/System/bin/settingsctl", "website") => tr("Change a website of this computer?", "Eine Website dieses Computers ändern?"),
        ("/System/bin/settingsctl", "web-server") => match second {
            "on" => tr("Start the web server?", "Den Webserver starten?"),
            "off" => tr("Stop the web server?", "Den Webserver beenden?"),
            _ => tr("Change the web server?", "Den Webserver ändern?"),
        },
        ("/System/bin/svc", "start") => tr("Start a system service?", "Einen Systemdienst starten?"),
        ("/System/bin/svc", "stop") => tr("Stop a system service?", "Einen Systemdienst beenden?"),
        ("/System/bin/svc", "restart") => tr("Restart a system service?", "Einen Systemdienst neu starten?"),
        ("/System/bin/svc", "remove") => tr("Remove a system service?", "Einen Systemdienst entfernen?"),
        ("/System/bin/svc", _) => tr("Change a system service?", "Einen Systemdienst ändern?"),
        ("/System/sbin/fdisk", action) => disk(action),
        ("/System/sbin/adduser", _) => tr("Add a user account?", "Ein neues Benutzerkonto anlegen?"),
        ("/System/sbin/deluser", _) => tr("Remove a user account?", "Ein Benutzerkonto löschen?"),
        ("/System/bin/passwd", _) => tr("Change a password?", "Ein Passwort ändern?"),
        ("/Applications/Settings.app/Settings", "--directory") => tr("Manage directory accounts?", "Domänenkonten verwalten?"),
        _ => {
            name = super::wording::file_name(path);
            tr("{} wants to run with administrator rights.", "{} möchte mit Administratorrechten laufen.")
        }
    };
    if let Some((_, word)) = loss {
        verb = word;
    }
    let starts_others = matches!(spelled.as_str(), "sh" | "bash" | "env" | "xargs" | "nice" | "find" | "awk" | "node" | "npm"
        | "jscript" | "sudo" | "su" | "lxe" | "wxe" | "mxe" | "axe");
    Purpose { text, name: name.into(), verb, loss: loss.map(|(text, _)| text), starts_others }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(line: &str) -> &'static str {
        purpose(line).text
    }

    #[test]
    fn only_known_words_get_a_clear_text() {
        let remote = |state: &str| text(&["/System/bin/settingsctl remote-desktop ", state, " 3389 h264"].concat());
        assert_eq!(remote("on"), "Allow remote access to this computer?");
        assert_eq!(remote("off"), "Turn off remote access to this computer?");
        // settingsctl reads all of these as "on".
        for state in ["'on'", "\"on\"", "o\\n", "o''n"] {
            assert_eq!(remote(state), "Change remote access to this computer?");
        }
        assert_eq!(text("/System/bin/settingsctl web-server 'on'"), "Change the web server?");
        assert_eq!(text("/System/bin/svc 'stop' logd"), "Change a system service?");
        assert_eq!(text("/System/bin/settingsctl service web exec=/tmp/x"), "Set which program runs as a system service with full access?");
        assert_eq!(text("/System/bin/settingsctl 'remote-desktop' on"), text("/tmp/anything"));
        assert_eq!(text("/tmp/settingsctl remote-desktop off"), text("/tmp/anything"));
    }

    #[test]
    fn looking_for_a_driver_is_not_installing_it() {
        let verb = |action: &str| purpose(&["/System/bin/sysupdate ", action, " 01:00.0"].concat()).verb;
        assert_eq!((verb("windows-driver"), verb("windows-install")), ("Search", "Install"));
        assert_eq!(verb("'windows-driver'"), "Authorize");
    }

    #[test]
    fn an_unknown_command_shows_its_name() {
        assert_eq!(purpose("/System/bin/foo --all").name, "foo");
        assert_eq!(purpose("\"/Applications/A B.app/A B\" x").name, "A B");
    }

    #[test]
    fn what_erases_says_so_without_the_details() {
        for action in ["initialize gpt", "format hd0p1 exfat", "delete hd0p1", "'format' hd0p1", "", "unknown"] {
            assert!(purpose(&["/System/sbin/fdisk ", action].concat()).loss.is_some(), "{action}");
        }
        assert!(purpose("\"/System/sbin/fdisk\" format hd0p1").loss.is_some());
        assert!(purpose("/System/bin/rm -r /Users").loss.is_some());
        assert!(purpose("/System/sbin/fdisk create hd0").loss.is_none());
        assert!(purpose("/System/bin/ls").loss.is_none());
        for line in ["fdisk format hd0p1", "/system/sbin/fdisk format hd0p1", "/System/sbin/../sbin/fdisk delete hd0p1",
            "//System/sbin/fdisk format a", "'/System/sbin/fdisk' format a", "rm -r /Users", "/System/bin/RM -r a"] {
            assert!(purpose(line).loss.is_some(), "{line}");
        }
        assert_eq!(purpose("/System/sbin/fdisk format hd0p1").verb, "Erase");
    }

    #[test]
    fn a_driver_without_a_signature_carries_a_warning() {
        let add = |kind: &str| purpose(&["/System/bin/sysupdate driver-add ", kind, " 00:19.0 8086:100e 00 /Users/a/my driver"].concat());
        for kind in ["signed", "anyos"] {
            assert!(add(kind).loss.is_none() && add(kind).text == "Install a driver on this computer?", "{kind}");
        }
        for kind in ["unsigned", "'signed'", "Signed", "other"] {
            assert!(add(kind).loss.is_some() && add(kind).verb == "Install", "{kind}");
        }
        assert_eq!(text("/System/bin/sysupdate driver-remove 00:19.0 8086:100e"), "Remove a driver from this computer?");
    }

    #[test]
    fn a_shell_points_to_its_details() {
        assert!(purpose("/System/bin/sh -c 'rm -r /Users'").starts_others);
        assert!(!purpose("/System/bin/ls").starts_others);
    }
}
