//! What a command that runs as root is for, in the words of the user. The
//! command decides how it reads its words, quotes for example. So a word that
//! is not exactly known gets a neutral text, never the more harmless one.
use super::visible_text::visible;
use alloc::string::String;
use anyos_std::i18n::either as tr;

/// What a change of a disk means
fn disk(action: &str) -> String {
    String::from(match action {
        "initialize" | "format" | "delete" => tr("Erase data for good.", "Daten endgültig löschen."),
        "create" => tr("Create a partition.", "Eine Partition anlegen."),
        "resize" => tr("Change the size of a partition.", "Eine Partition vergrößern oder verkleinern."),
        _ => tr("Change a disk.", "Einen Datenträger ändern."),
    })
}

/// Program, purpose and button for commands of the system. Only the full path
/// counts: a program elsewhere may have any name.
pub(crate) fn purpose(line: &str) -> (&'static str, String, &'static str) {
    let mut words = line.split_ascii_whitespace();
    let (path, first, second) = (words.next().unwrap_or(""), words.next().unwrap_or(""), words.next().unwrap_or(""));
    let update = tr("System Update", "Systemupdate");
    let (install, allow) = (tr("Install", "Installieren"), tr("Authorize", "Erlauben"));
    let accounts = |text: &str| (tr("User Accounts", "Benutzerkonten"), String::from(text), allow);
    match (path, first) {
        ("/System/bin/sysupdate", "install") => {
            (update, tr("Install anyOS {}.", "anyOS {} installieren.").replace("{}", &visible(second)), install)
        }
        ("/System/bin/sysupdate", "install-all") => {
            (update, tr("Install all of these updates.", "Alle diese Updates installieren.").into(), install)
        }
        ("/System/bin/sysupdate", "windows-install" | "windows-driver" | "driver-install") => {
            (update, tr("Install a driver.", "Einen Treiber einrichten.").into(), install)
        }
        ("/System/bin/driverctl", _) => {
            (tr("Own Drivers", "Eigene Treiber"), tr("Change drivers.", "Treiber des Computers ändern.").into(), allow)
        }
        ("/System/bin/settingsctl", "printer") => {
            (tr("Printers", "Drucker"), tr("Change the default printer.", "Den Standarddrucker ändern.").into(), allow)
        }
        ("/System/bin/settingsctl", "remote-desktop") => {
            let text = match second {
                "on" => tr("Turn remote access on.", "Den Fernzugriff einschalten."),
                "off" => tr("Turn remote access off.", "Den Fernzugriff ausschalten."),
                _ => tr("Change remote access.", "Den Fernzugriff ändern."),
            };
            (tr("Remote Desktop", "Remotedesktop"), text.into(), allow)
        }
        ("/System/bin/settingsctl", "network") => {
            (tr("Network", "Netzwerk"), tr("Change the network settings.", "Die Netzwerkeinstellungen ändern.").into(), allow)
        }
        ("/System/sbin/fdisk", action) => (tr("Disk Utility", "Festplattendienstprogramm"), disk(action), allow),
        ("/System/sbin/adduser", _) => accounts(tr("Add a user account.", "Ein Benutzerkonto anlegen.")),
        ("/System/sbin/deluser", _) => accounts(tr("Remove a user account.", "Ein Benutzerkonto löschen.")),
        ("/System/bin/passwd", _) => accounts(tr("Change a password.", "Ein Passwort ändern.")),
        ("/Applications/Settings.app/Settings", "--directory") => {
            accounts(tr("Manage directory accounts.", "Domänenkonten verwalten."))
        }
        _ => (
            tr("Administrator Rights", "Administratorrechte"),
            tr("Run with full access to this computer.", "Mit vollem Zugriff ausführen.").into(),
            allow,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(line: &str) -> String {
        purpose(line).1
    }

    #[test]
    fn only_known_words_get_a_clear_text() {
        let remote = |state: &str| text(&["/System/bin/settingsctl remote-desktop ", state, " 3389 h264"].concat());
        assert_eq!(remote("on"), "Turn remote access on.");
        assert_eq!(remote("off"), "Turn remote access off.");
        // settingsctl reads all of these as "on".
        for state in ["'on'", "\"on\"", "o\\n", "o''n"] {
            assert_eq!(remote(state), "Change remote access.");
        }
        assert_eq!(text("/System/bin/settingsctl 'remote-desktop' on"), text("/tmp/anything"));
        assert_eq!(text("/tmp/settingsctl remote-desktop off"), text("/tmp/anything"));
    }
}
