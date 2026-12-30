//! Offline editorial copy for applications without an AppStream or F-Droid
//! entry. Native screenshots refer to a public revision of the anyOS project.
use super::Metadata;
use alloc::format;

const SHOTS: &str = "https://raw.githubusercontent.com/brianmayclone/anyos/591178f9e7aef4a51bfec05d5b71e26798c548ab/assets/screenshots";

pub(super) fn native(id: &str, lang: &str) -> Option<Metadata> {
    let (images, en, de): (&[&str], _, _) = match id {
        "surf" | "Surf" => (
            &["surf-start", "surf-suggestions"],
            "Start with a web address or a search. Open links in separate tabs and keep frequently visited pages in your bookmarks.\nUse the history to find a page again, or open a downloaded file from the downloads list.",
            "Gib eine Webadresse oder einen Suchbegriff ein. Öffne Links in eigenen Tabs und speichere häufig besuchte Seiten als Lesezeichen.\nIm Verlauf findest du Seiten wieder. Heruntergeladene Dateien öffnest du direkt aus der Downloadliste.",
        ),
        "anyOS Studio" => (
            &["studio", "studio-home"],
            "Open a project folder to browse and edit its source files. The start page shows which tools are available for each development environment.\nUse the integrated terminal to run commands without leaving the editor.",
            "Öffne einen Projektordner und bearbeite die Quelldateien. Die Startseite zeigt, welche Werkzeuge in jeder Entwicklungsumgebung verfügbar sind.\nIm integrierten Terminal führst du Befehle direkt im Editor aus.",
        ),
        "Finder" => (
            &["finder-desktop"],
            "Browse your home folder, applications and connected drives. Move or copy files between folders and open a document in its associated app.",
            "Durchsuche deinen persönlichen Ordner, Programme und angeschlossene Laufwerke. Verschiebe oder kopiere Dateien zwischen Ordnern und öffne Dokumente im zugehörigen Programm.",
        ),
        "Settings" => (
            &["settings", "settings-network", "dock-settings"],
            "Adjust the appearance of the desktop, the size of text and icons, and the behavior of the Dock. Manage network connections and choose the apps that open your files.",
            "Passe das Aussehen des Schreibtischs, die Größe von Schrift und Symbolen und das Verhalten des Docks an. Verwalte Netzwerkverbindungen und wähle, welche Programme deine Dateien öffnen.",
        ),
        "Activity Monitor" => (
            &["activity"],
            "Inspect running programs and compare their processor and memory use. Find out which processes are busy when your computer slows down.",
            "Vergleiche, wie viel Prozessorzeit und Speicher die laufenden Programme benötigen. So siehst du, welche Prozesse den Rechner gerade auslasten.",
        ),
        "Device Manager" => (
            &["device-manager"],
            "See which hardware anyOS has detected. Check the driver assigned to a device when a component does not work as expected.",
            "Sieh nach, welche Hardware anyOS erkannt hat und welcher Treiber für ein Gerät zuständig ist.",
        ),
        "Disk Utility" => (
            &["disk-utility"],
            "Inspect the drives connected to your computer and see how their space is divided into partitions.",
            "Sieh dir die angeschlossenen Laufwerke an und prüfe, wie ihr Speicherplatz auf Partitionen verteilt ist.",
        ),
        "App Store" => (
            &["store-discover"],
            "Discover apps by category or search by name. Compare available versions and check which features have been tested on anyOS.\nFind installed applications and their updates in one place.",
            "Entdecke Programme nach Kategorie oder suche gezielt nach einem Namen. Vergleiche die verfügbaren Fassungen und sieh nach, welche Funktionen unter anyOS getestet wurden.\nHier findest du auch installierte Programme und ihre Updates.",
        ),
        "Forger" => (
            &["forger", "forger-house", "forger-railway"],
            "Build scenes in three dimensions. Explore example projects to see how individual objects fit together in a larger environment.",
            "Gestalte dreidimensionale Szenen. Erkunde Beispielprojekte und sieh dir an, wie aus einzelnen Objekten eine ganze Umgebung entsteht.",
        ),
        "Calculator" => (
            &[],
            "Use the calculator for everyday arithmetic. Enter values with the keyboard or the buttons in the window.",
            "Rechne mit der Tastatur oder gib Werte über die Schaltflächen im Fenster ein.",
        ),
        "Minesweeper" => (
            &[],
            "Reveal safe squares and mark suspected mines with flags. The number in each open square tells you how many of its neighbors contain a mine.",
            "Decke sichere Felder auf und markiere vermutete Minen mit Fahnen. Die Zahl in einem offenen Feld verrät, wie viele Nachbarfelder eine Mine enthalten.",
        ),
        "Paint" => (
            &[],
            "Sketch with a brush, draw lines and shapes, and fill areas with color. Open an existing image to make changes or start with a blank canvas.",
            "Skizziere mit dem Pinsel, zeichne Linien und Formen und fülle Flächen mit Farbe. Bearbeite ein vorhandenes Bild oder beginne mit einer leeren Leinwand.",
        ),
        _ => return None,
    };
    Some(Metadata {
        publisher: "anyOS".into(),
        website: "https://get-anyos.com/".into(),
        license: "MIT".into(),
        screenshots: images
            .iter()
            .map(|name| format!("{SHOTS}/anyos-{name}.png"))
            .collect(),
        description: if lang == "de" { de } else { en }.into(),
        ..Metadata::default()
    })
}

pub(super) fn mac(id: &str, lang: &str) -> Option<Metadata> {
    let (publisher, website, en, de) = match id {
        "org.mozilla.firefox" => (
            "Mozilla", "https://www.mozilla.org/firefox/",
            "Organize pages in tabs, search your browsing history from the address bar and save bookmarks in folders.\nThe built-in PDF viewer lets you search a document, jump to a page and zoom in on small text.",
            "Ordne Webseiten in Tabs, durchsuche den Verlauf über die Adresszeile und speichere Lesezeichen in Ordnern.\nIm integrierten PDF-Betrachter kannst du ein Dokument durchsuchen, zu einer Seite springen und kleine Schrift vergrößern.",
        ),
        "org.m0k.transmission" => (
            "Transmission Project", "https://transmissionbt.com/",
            "Download and share files over BitTorrent. Open a torrent file, choose which files to keep and set a destination folder.\nTrack each transfer separately and limit upload and download speeds.",
            "Lade Dateien über BitTorrent herunter und teile sie mit anderen. Öffne eine Torrent-Datei, wähle die gewünschten Dateien aus und lege einen Zielordner fest.\nVerfolge jede Übertragung einzeln und begrenze die Geschwindigkeit beim Senden und Empfangen.",
        ),
        "org.gimp.gimp" => (
            "The GIMP team", "https://www.gimp.org/",
            "Retouch photos and combine images on separate layers. Save the project as XCF to keep layers and masks editable, then export a copy for sharing.",
            "Retuschiere Fotos und kombiniere Bilder auf einzelnen Ebenen. Speichere das Projekt als XCF, um Ebenen und Masken weiterzubearbeiten, und exportiere eine Kopie zum Teilen.",
        ),
        "org.videolan.vlc" => (
            "VideoLAN", "https://www.videolan.org/vlc/",
            "Play local audio and video files or open a network stream. Choose audio tracks and subtitles and arrange several files in a playlist.",
            "Spiele Audio- und Videodateien ab oder öffne einen Netzwerkstream. Wähle Tonspuren und Untertitel und stelle mehrere Dateien zu einer Wiedergabeliste zusammen.",
        ),
        "org.libreoffice.script" => (
            "The Document Foundation", "https://www.libreoffice.org/",
            "Write documents, work with spreadsheets and prepare presentations. Writer supports styles for headings, paragraphs and pages, and can export a finished document as a PDF.",
            "Schreibe Dokumente, arbeite mit Tabellen und erstelle Präsentationen. In Writer gestaltest du Überschriften, Absätze und Seiten mit Vorlagen und exportierst das fertige Dokument als PDF.",
        ),
        "org.keepassxc.keepassxc" => (
            "KeePassXC Team", "https://keepassxc.org/",
            "Store account names and passwords in an encrypted database file. Organize entries into groups and generate a different password for each account.",
            "Bewahre Benutzernamen und Passwörter in einer verschlüsselten Datenbankdatei auf. Ordne Einträge in Gruppen und erzeuge für jedes Konto ein eigenes Passwort.",
        ),
        "org.audacityteam.audacity4" => (
            "Audacity Team", "https://www.audacityteam.org/",
            "Edit sound on multiple tracks, trim a recording and adjust its volume. Save the project for later changes or export an audio file.",
            "Bearbeite Ton auf mehreren Spuren, kürze eine Aufnahme und passe die Lautstärke an. Speichere das Projekt für spätere Änderungen oder exportiere eine Audiodatei.",
        ),
        _ => return None,
    };
    Some(Metadata {
        publisher: publisher.into(),
        website: website.into(),
        description: if lang == "de" { de } else { en }.into(),
        ..Metadata::default()
    })
}

#[cfg(test)]
mod tests {
    use super::super::lookup;
    use crate::identity::Platform;

    #[test]
    fn native_and_mac_use_separate_id_spaces() {
        let surf = lookup(Platform::Native, "surf", "de-DE");
        assert!(surf.description.starts_with("Gib"));
        assert_eq!(surf.screenshots.len(), 2);
        assert!(surf.screenshots[0].ends_with("/anyos-surf-start.png"));
        assert_eq!(
            lookup(Platform::Mac, "org.mozilla.firefox", "fr").publisher,
            "Mozilla"
        );
        assert!(lookup(Platform::Native, "org.mozilla.firefox", "en")
            .website
            .is_empty());
    }
}
