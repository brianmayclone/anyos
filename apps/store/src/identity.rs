//! Reviewed product identities for the Store. Only exact, source-specific
//! package identifiers may join editions. A title, search alias, or description
//! never grants a package another publisher's identity or test results.

#[derive(Copy, Clone, Debug, Ord, PartialOrd, Eq, PartialEq)]
pub enum Platform {
    Native,
    Linux,
    Windows,
    Mac,
    Android,
}

use self::Platform::*;

/// Product key and sidebar category. Linux uses package names, Mac uses bundle
/// IDs, Android uses application IDs, and Windows uses winget identifiers.
/// Keep different products (Firefox Klar, Fennec, LibreOffice Viewer, etc.)
/// separate even when the vendor or underlying code is shared.
fn product(platform: Platform, id: &str) -> Option<(&'static str, &'static str)> {
    Some(match (platform, id) {
        (Linux, "firefox-esr")
        | (Mac, "org.mozilla.firefox")
        | (Android, "org.mozilla.firefox")
        | (Windows, "Mozilla.Firefox") => ("firefox", "web"),
        (Linux, "thunderbird") | (Android, "net.thunderbird.android") => ("thunderbird", "office"),
        (Linux, "vlc") | (Mac, "org.videolan.vlc") | (Android, "org.videolan.vlc") => {
            ("vlc", "media")
        }
        (Linux, "audacity") | (Mac, "org.audacityteam.audacity4") => ("audacity", "audio"),
        (Linux, "darktable") | (Mac, "org.darktable") => ("darktable", "graphics"),
        (Linux, "sqlitebrowser") | (Mac, "net.sourceforge.sqlitebrowser") => {
            ("sqlitebrowser", "dev")
        }
        (Linux, "gimp") | (Mac, "org.gimp.gimp") => ("gimp", "graphics"),
        (Linux, "handbrake") | (Mac, "fr.handbrake.HandBrake") => ("handbrake", "media"),
        (Linux, "inkscape") | (Mac, "org.inkscape.Inkscape") => ("inkscape", "graphics"),
        (Linux, "keepassxc") | (Mac, "org.keepassxc.keepassxc") => ("keepassxc", "security"),
        (Linux, "libreoffice") | (Mac, "org.libreoffice.script") => ("libreoffice", "office"),
        (Linux, "musescore3") | (Mac, "org.musescore.MuseScore") => ("musescore", "audio"),
        (Linux, "obs-studio") | (Mac, "com.obsproject.obs-studio") => ("obs-studio", "media"),
        (Linux, "shotcut") | (Mac, "com.Meltytech.Shotcut") => ("shotcut", "media"),
        (Linux, "transmission-gtk" | "transmission-qt") | (Mac, "org.m0k.transmission") => {
            ("transmission", "network")
        }
        (Mac, "net.cozic.joplin-desktop") | (Android, "net.cozic.joplin") => ("joplin", "office"),
        (Mac, "com.logseq.logseq") | (Android, "com.logseq.app") => ("logseq", "office"),
        (Mac, "com.PBE.QOwnNotes") | (Android, "org.qownnotes.mobile") => ("qownnotes", "office"),
        (Linux, "bibledit") | (Android, "org.bibledit.android") => ("bibledit", "office"),
        (Linux, "dolphin-emu") | (Android, "org.dolphinemu.dolphinemu") => ("dolphin-emu", "games"),
        (Linux, "gcompris-qt") | (Android, "net.gcompris.full") => ("gcompris", "games"),
        (Linux, "godot3") | (Android, "org.godotengine.editor.v3") => ("godot3", "dev"),
        (Linux, "hyperrogue") | (Android, "com.roguetemple.hyperroid") => ("hyperrogue", "games"),
        (Linux, "itinerary") | (Android, "org.kde.itinerary") => ("itinerary", "office"),
        (Linux, "jami") | (Android, "cx.ring") => ("jami", "network"),
        (Linux, "kdeconnect") | (Android, "org.kde.kdeconnect_tp") => ("kdeconnect", "network"),
        (Linux, "kid3" | "kid3-qt") | (Android, "net.sourceforge.kid3") => ("kid3", "audio"),
        (Linux, "kiwix") | (Android, "org.kiwix.kiwixmobile.standalone") => ("kiwix", "education"),
        (Linux, "kodi") | (Android, "org.xbmc.kodi") => ("kodi", "media"),
        (Linux, "krita") | (Android, "org.krita") => ("krita", "graphics"),
        (Linux, "linphone-desktop") | (Android, "org.linphone") => ("linphone", "network"),
        (Linux, "minetest") | (Android, "net.minetest.minetest") => ("luanti", "games"),
        (Linux, "minuet") | (Android, "org.kde.minuet") => ("minuet", "education"),
        (Linux, "mupdf") | (Android, "com.artifex.mupdf.viewer.app") => ("mupdf", "office"),
        (Linux, "navit") | (Android, "org.navitproject.navit") => ("navit", "utils"),
        (Linux, "neochat") | (Android, "org.kde.neochat") => ("neochat", "network"),
        (Linux, "nextcloud-desktop") | (Android, "com.nextcloud.client") => ("nextcloud", "utils"),
        (Linux, "openttd") | (Android, "org.openttd.fdroid") => ("openttd", "games"),
        (Linux, "owncloud-client") | (Android, "com.owncloud.android") => ("owncloud", "utils"),
        (Linux, "retroarch") | (Android, "com.retroarch") => ("retroarch", "games"),
        (Linux, "seafile-gui") | (Android, "com.seafile.seadroid2") => ("seafile", "network"),
        (Linux, "supertuxkart") | (Android, "org.supertuxkart.stk") => ("supertuxkart", "games"),
        (Linux, "tuxguitar") | (Android, "org.herac.tuxguitar.android.application") => {
            ("tuxguitar", "audio")
        }
        (Linux, "tuxpaint") | (Android, "org.tuxpaint") => ("tuxpaint", "graphics"),
        (Linux, "yubioath-desktop") | (Android, "com.yubico.yubioath") => ("yubioath", "security"),
        _ => return None,
    })
}

pub fn lookup(platform: Platform, id: &str) -> Option<&'static str> {
    product(platform, id).map(|p| p.0)
}

/// Extra observations from docs/app-compatibility.md. Use the source catalog
/// for everything else. 3 = task tested, 2 = limited, 1 = opened, 0 = failed.
/// Firefox ESR and Mac both accepted input and downloaded files. The Windows
/// setup completed but its first launch failed (XPCOM, #2889).
pub fn evidence(platform: Platform, id: &str) -> Option<u8> {
    Some(match (platform, id) {
        (Linux, "firefox-esr") | (Mac, "org.mozilla.firefox") => 3,
        (Windows, "Mozilla.Firefox") => 0,
        (Android, _) => return android(id).and_then(|p| p.1),
        _ => return None,
    })
}

pub fn category(platform: Platform, id: &str) -> Option<&'static str> {
    if platform == Android {
        if let Some((category, _)) = android(id) {
            return Some(category);
        }
    }
    product(platform, id).map(|p| p.1)
}

// The AXE feed has no category field. Keep extra categories separate from
// product identities. An app's ABI or presence in the feed proves no test.
fn android(id: &str) -> Option<(&'static str, Option<u8>)> {
    Some(match id {
        "org.mozilla.fennec_fdroid" => ("web", Some(3)),
        "org.mozilla.klar" => ("web", None),
        "com.duckduckgo.mobile.android" => ("web", Some(0)),
        "org.localsend.localsend_app" => ("network", Some(3)),
        "org.kde.kdeconnect_tp" | "cx.ring" => ("network", Some(1)),
        "com.nextcloud.client" | "com.aurora.store" => ("utils", Some(1)),
        "net.thunderbird.android" => ("office", Some(1)),
        "net.sourceforge.kid3" => ("audio", Some(1)),
        "com.artifex.mupdf.viewer.app"
        | "com.philkes.notallyx"
        | "org.fossify.calendar"
        | "org.documentfoundation.libreoffice"
        | "net.cozic.joplin"
        | "org.tasks"
        | "org.koreader.launcher.fdroid" => ("office", Some(3)),
        "org.fossify.notes"
        | "org.fossify.contacts"
        | "org.fossify.documents"
        | "com.artifex.mupdf.mini.app" => ("office", None),
        "org.billthefarmer.editor" => ("editor", Some(3)),
        "com.termux" => ("shell", Some(0)),
        "org.godotengine.editor.v3" | "de.markusfisch.android.shadereditor" => ("dev", Some(3)),
        "org.godotengine.editor.v4" | "com.blacksquircle.ui" | "com.rk.xededitor" => ("dev", None),
        "de.danoeh.antennapod" => ("audio", Some(3)),
        "org.fossify.musicplayer" | "org.fossify.voicerecorder" => ("audio", None),
        "org.videolan.vlc" | "org.schabi.newpipe" | "com.github.libretube" | "is.xyz.mpv" => {
            ("media", Some(3))
        }
        "org.fossify.camera" | "org.fossify.gallery" | "net.sourceforge.opencamera" => {
            ("graphics", Some(3))
        }
        "org.fossify.paint" | "com.burhanrashid52.photoediting" => ("graphics", None),
        "org.wikipedia" => ("education", Some(3)),
        "com.ichi2.anki" => ("education", Some(0)),
        "com.beemdevelopment.aegis"
        | "com.twofasapp"
        | "com.kunzisoft.keepass.libre"
        | "org.sufficientlysecure.keychain" => ("security", Some(3)),
        "com.amaze.filemanager"
        | "me.zhanghai.android.files"
        | "de.markusfisch.android.binaryeye"
        | "net.osmand.plus"
        | "org.breezyweather"
        | "app.organicmaps" => ("utils", Some(3)),
        "org.dolphinemu.dolphinemu" => ("games", Some(0)),
        "org.openttd.fdroid"
        | "net.minetest.minetest"
        | "org.supertuxkart.stk"
        | "com.retroarch"
        | "com.unciv.app"
        | "com.shatteredpixel.shatteredpixeldungeon"
        | "de.sesu8642.feudaltactics"
        | "org.ppsspp.ppsspp"
        | "org.lichess.mobileV2"
        | "com.samthegliderpilot.godroid"
        | "org.moire.opensudoku"
        | "io.anuke.mindustry"
        | "org.lettucepie.flickybee"
        | "app.crossword.yourealwaysbe.forkyz"
        | "org.andstatus.game2048"
        | "org.secuso.privacyfriendly2048" => ("games", Some(3)),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_source_ids_only() {
        for (platform, id) in [
            (Linux, "firefox-esr"),
            (Windows, "Mozilla.Firefox"),
            (Mac, "org.mozilla.firefox"),
            (Android, "org.mozilla.firefox"),
        ] {
            assert_eq!(lookup(platform, id), Some("firefox"));
        }
        assert_eq!(lookup(Native, "firefox-esr"), None);
        assert_eq!(lookup(Android, "org.mozilla.klar"), None);
        assert_eq!(lookup(Android, "org.mozilla.fennec_fdroid"), None);
        assert_eq!(lookup(Mac, "org.mozilla.Firefox"), None);
        assert_eq!(lookup(Android, "com.neumorphic.calculator"), None);
        assert_eq!(lookup(Linux, "dolphin"), None);
        assert_eq!(lookup(Linux, "dolphin-emu"), Some("dolphin-emu"));
    }

    #[test]
    fn evidence_is_never_inherited_from_another_edition() {
        assert_eq!(evidence(Linux, "firefox-esr"), Some(3));
        assert_eq!(evidence(Mac, "org.mozilla.firefox"), Some(3));
        assert_eq!(evidence(Windows, "Mozilla.Firefox"), Some(0));
        assert_eq!(evidence(Android, "org.mozilla.firefox"), None);
        assert_eq!(category(Android, "org.mozilla.klar"), Some("web"));
        assert_eq!(category(Android, "com.unciv.app"), Some("games"));
        assert_eq!(category(Mac, "org.videolan.vlc"), Some("media"));
        assert_eq!(category(Android, "org.example.unknown"), None);
    }
}
