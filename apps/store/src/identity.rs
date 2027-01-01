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
/// IDs, Android uses application IDs, and Windows uses WinGet or Microsoft product identifiers.
/// Keep different products (Firefox Klar, Fennec, LibreOffice Viewer, etc.)
/// separate even when the vendor or underlying code is shared.
fn product(platform: Platform, id: &str) -> Option<(&'static str, &'static str)> {
    Some(match (platform, id) {
        (Linux, "firefox-esr")
        | (Mac, "org.mozilla.firefox")
        | (Android, "org.mozilla.firefox")
        | (Windows, "Mozilla.Firefox" | "9NZVDKPMR9RD") => ("firefox", "web"),
        (Linux, "thunderbird") | (Android, "net.thunderbird.android") => ("thunderbird", "office"),
        (Linux, "putty") | (Windows, "PuTTY.PuTTY" | "XPFNZKSKLBP7RJ") => ("putty", "network"),
        (Linux, "code") | (Windows, "XP9KHM4BK9FZ7Q") => ("vscode", "dev"),
        (Windows, "VideoLAN.VLC")
        | (Linux, "vlc")
        | (Mac, "org.videolan.vlc")
        | (Android, "org.videolan.vlc") => ("vlc", "media"),
        (Windows, "XP8K0J757HHRDW") | (Linux, "audacity") | (Mac, "org.audacityteam.audacity4") => {
            ("audacity", "audio")
        }
        (Linux, "codeblocks") | (Windows, "XPDM24HMT29WSS") => ("codeblocks", "dev"),
        (Linux, "darktable") | (Mac, "org.darktable") => ("darktable", "graphics"),
        (Linux, "sqlitebrowser") | (Mac, "net.sourceforge.sqlitebrowser") => {
            ("sqlitebrowser", "dev")
        }
        (Windows, "9PNSJCLXDZ0V") | (Linux, "gimp") | (Mac, "org.gimp.gimp") => {
            ("gimp", "graphics")
        }
        (Linux, "handbrake") | (Mac, "fr.handbrake.HandBrake") => ("handbrake", "media"),
        (Windows, "9PD9BHGLFC7H" | "Inkscape.Inkscape")
        | (Linux, "inkscape")
        | (Mac, "org.inkscape.Inkscape") => ("inkscape", "graphics"),
        (Linux, "keepassxc") | (Mac, "org.keepassxc.keepassxc") => ("keepassxc", "security"),
        (Linux, "libreoffice") | (Mac, "org.libreoffice.script") => ("libreoffice", "office"),
        (Linux, "musescore3")
        | (Mac, "org.musescore.MuseScore")
        | (Windows, "XPDCPBGJZMQFVH") => ("musescore", "audio"),
        (Linux, "obs-studio")
        | (Mac, "com.obsproject.obs-studio")
        | (Windows, "XPFFH613W8V6LV") => ("obs-studio", "media"),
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
pub fn evidence(platform: Platform, id: &str, version: &str) -> Option<u8> {
    Some(match (platform, id, version) {
        // The curated Linux source has no upstream version field.
        (Linux, "firefox-esr", "LXE") | (Mac, "org.mozilla.firefox", "162.0.2") => 3,
        // The Debian launcher requires privileged pkexec, unavailable in LXE.
        (Linux, "gparted", "LXE") => 0,
        // The curated notes only establish that the account screen opened.
        (Linux, "thunderbird" | "teams-web" | "slack-desktop" | "chatgpt", "LXE") => 1,
        (Windows, "Mozilla.Firefox", "162.0.2") => 0,
        // Failed setup, receipt or launch checks, documented in app-store.md.
        (Windows, "XP8K0J757HHRDW", "3.7.9")
        | (Windows, "XP9JK4RMGJZDF9", "4.0.2.263060742")
        | (Windows, "XPDDTBJ80F8PC9", "2.3.4.0")
        | (Windows, "XP89DCGQ3K6VLD", "0.103.3622.0")
        | (Windows, "XPDDTSC128HMRW", "0.85.125")
        | (Windows, "XP8K4RGX25G3GM", "9.9.6")
        | (Windows, "XP8LFCZM790F6B", "1.84.0")
        | (Windows, "XP9KHM4BK9FZ7Q", "1.113.0") => 0,
        // Personal-account Store checks only reached the first window.
        (Windows, "XPFNZKSKLBP7RJ", "0.85.0.0")
        | (Windows, "XPFFH613W8V6LV", "33.0.1")
        | (Windows, "7zip.7zip", "26.06")
        | (Windows, "Notepad++.Notepad++", "8.9.9.1")
        | (Windows, "SumatraPDF.SumatraPDF", "3.6.1") => 1,
        (Android, _, _) => return android_evidence(id, version),
        _ => return None,
    })
}

// Reviewed Android rows in docs/app-compatibility.md. Pin even failed
// observations to the exact release. The Wikipedia article failure is
// documented in #2901 for the specific build below.
fn android_evidence(id: &str, version: &str) -> Option<u8> {
    Some(match (id, version) {
        ("org.wikipedia", "r/50625-r-2026-12-14")
        | ("net.cozic.joplin", "3.7.14")
        | ("de.danoeh.antennapod", "3.13.0")
        | ("app.fedilab.openmaps", "1.3.0")
        | ("com.duckduckgo.mobile.android", "5.306.0")
        | ("com.ichi2.anki", "2.25.3")
        | ("com.termux", "0.119.0-beta.3") => 0,
        ("com.aurora.store", "4.8.6")
        | ("com.nextcloud.client", "35.1.1")
        | ("cx.ring", "20261208-01")
        | ("net.sourceforge.kid3", "3.10.2")
        | ("net.thunderbird.android", "26.1")
        | ("org.dolphinemu.dolphinemu", "2603a")
        | ("org.kde.kdeconnect_tp", "1.37.6")
        | ("org.localsend.localsend_app", "1.19.1") => 1,
        ("org.fossify.gallery", "1.14.3") => 2,
        ("app.crossword.yourealwaysbe.forkyz", "88")
        | ("app.organicmaps", "2026.12.02-5-FDroid" | "2026.12.23-1-FDroid")
        | ("com.amaze.filemanager", "3.11.5")
        | ("com.artifex.mupdf.viewer.app", "1.28.5a")
        | ("com.beemdevelopment.aegis", "3.4.3")
        | ("com.github.libretube", "32.1")
        | ("com.kunzisoft.keepass.libre", "4.6.2")
        | ("com.philkes.notallyx", "7.11.4")
        | ("com.retroarch", "1.22.2")
        | ("com.samthegliderpilot.godroid", "1.6.1")
        | ("com.shatteredpixel.shatteredpixeldungeon", "4.0.3" | "4.0.4")
        | ("com.twofasapp", "6.1.0")
        | ("com.unciv.app", "5.0.6" | "5.0.7" | "5.0.9")
        | ("de.markusfisch.android.binaryeye", "1.77.1")
        | ("de.markusfisch.android.shadereditor", "2.37.0")
        | ("de.sesu8642.feudaltactics", "1.5.5")
        | ("io.anuke.mindustry", "8-fdroid-160.8")
        | ("is.xyz.mpv", "2026-09-17-release")
        | ("me.zhanghai.android.files", "1.7.5")
        | ("net.minetest.minetest", "5.18.1")
        | ("net.osmand.plus", "5.5.4")
        | ("net.sourceforge.opencamera", "1.57")
        | ("org.andstatus.game2048", "1.16.4")
        | ("org.billthefarmer.editor", "1.98")
        | ("org.breezyweather", "6.2.3_freenet")
        | ("org.documentfoundation.libreoffice", "26.2.7.3")
        | ("org.fossify.calendar", "1.12.2")
        | ("org.fossify.camera", "1.5.0")
        | ("org.fossify.musicplayer", "1.8.6")
        | ("org.godotengine.editor.v3", "3.6.3.stable")
        | ("org.godotengine.editor.v4", "4.7.2.stable")
        | ("org.koreader.launcher.fdroid", "v2026.07.1")
        | ("org.lettucepie.flickybee", "1.3")
        | ("org.lichess.mobileV2", "0.32.4")
        | ("org.moire.opensudoku", "5.0.6" | "5.1.5")
        | ("org.mozilla.fennec_fdroid", "162.0.0")
        | ("org.openttd.fdroid", "14.1.rev128")
        | ("org.ppsspp.ppsspp", "v2.0")
        | ("org.schabi.newpipe", "0.29.3")
        | ("org.secuso.privacyfriendly2048", "1.4.2")
        | ("org.sufficientlysecure.keychain", "6.0.4")
        | ("org.supertuxkart.stk", "1.4")
        | ("org.tasks", "15.14.2")
        | ("org.videolan.vlc", "3.7.2") => 3,
        _ => return None,
    })
}

pub fn category(platform: Platform, id: &str) -> Option<&'static str> {
    if platform == Android {
        if let Some(category) = android_category(id) {
            return Some(category);
        }
    }
    product(platform, id).map(|p| p.1)
}

// The AXE feed has no category field. Keep extra categories separate from
// product identities. An app's ABI or presence in the feed proves no test.
fn android_category(id: &str) -> Option<&'static str> {
    Some(match id {
        "org.mozilla.fennec_fdroid" => "web",
        "org.mozilla.klar" => "web",
        "com.duckduckgo.mobile.android" => "web",
        "org.localsend.localsend_app" => "network",
        "org.kde.kdeconnect_tp" | "cx.ring" => "network",
        "com.nextcloud.client" | "com.aurora.store" => "utils",
        "net.thunderbird.android" => "office",
        "net.sourceforge.kid3" => "audio",
        "com.artifex.mupdf.viewer.app"
        | "com.philkes.notallyx"
        | "org.fossify.calendar"
        | "org.documentfoundation.libreoffice"
        | "net.cozic.joplin"
        | "org.tasks"
        | "org.koreader.launcher.fdroid" => "office",
        "org.fossify.notes"
        | "org.fossify.contacts"
        | "org.fossify.documents"
        | "com.artifex.mupdf.mini.app" => "office",
        "org.billthefarmer.editor" => "editor",
        "com.termux" => "shell",
        "org.godotengine.editor.v3" | "de.markusfisch.android.shadereditor" => "dev",
        "org.godotengine.editor.v4" | "com.blacksquircle.ui" | "com.rk.xededitor" => "dev",
        "de.danoeh.antennapod" => "audio",
        "org.fossify.musicplayer" | "org.fossify.voicerecorder" => "audio",
        "org.videolan.vlc" | "org.schabi.newpipe" | "com.github.libretube" | "is.xyz.mpv" => {
            "media"
        }
        "org.fossify.camera" | "org.fossify.gallery" | "net.sourceforge.opencamera" => "graphics",
        "org.fossify.paint" | "com.burhanrashid52.photoediting" => "graphics",
        "org.wikipedia" => "education",
        "com.ichi2.anki" => "education",
        "com.beemdevelopment.aegis"
        | "com.twofasapp"
        | "com.kunzisoft.keepass.libre"
        | "org.sufficientlysecure.keychain" => "security",
        "com.amaze.filemanager"
        | "me.zhanghai.android.files"
        | "de.markusfisch.android.binaryeye"
        | "net.osmand.plus"
        | "org.breezyweather"
        | "app.organicmaps" => "utils",
        "org.dolphinemu.dolphinemu" => "games",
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
        | "org.secuso.privacyfriendly2048" => "games",
        _ => return None,
    })
}

/// Only compare fully numeric releases from the same source.
pub fn newer_release(old: &str, new: &str) -> bool {
    fn parts(version: &str) -> Option<[u32; 8]> {
        let mut out = [0; 8];
        for (i, s) in version.split('.').enumerate() {
            if !s.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            *out.get_mut(i)? = s.parse().ok()?;
        }
        Some(out)
    }
    matches!((parts(old),parts(new)),(Some(a),Some(b)) if a<b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_sources_share_only_reviewed_identities() {
        assert_eq!(
            lookup(Windows, "XPFNZKSKLBP7RJ"),
            lookup(Windows, "PuTTY.PuTTY")
        );
        assert_eq!(lookup(Windows, "XPDM24HMT29WSS"), Some("codeblocks"));
        assert_eq!(lookup(Linux, "codeblocks"), Some("codeblocks"));
        assert_eq!(lookup(Linux, "codeblocks-common"), None);
        assert_eq!(lookup(Windows, "codeblocks"), None);
        assert_eq!(lookup(Windows, "9NZVDKPMR9RD"), Some("firefox"));
        assert_eq!(lookup(Windows, "XPFFH613W8V6LV"), Some("obs-studio"));
        assert_eq!(category(Windows, "XPFFH613W8V6LV"), Some("media"));
        assert_eq!(lookup(Windows, "OBS Studio"), None);
        assert_eq!(lookup(Windows, "XPDCPBGJZMQFVH"), Some("musescore"));
        assert_eq!(category(Windows, "XPDCPBGJZMQFVH"), Some("audio"));
        assert_eq!(lookup(Windows, "MuseScore 4"), None);
        assert_eq!(lookup(Android, "XPDCPBGJZMQFVH"), None);
        assert_eq!(lookup(Windows, "XP8LFCZM790F6B"), None);
        assert_ne!(
            lookup(Windows, "XP8K0J757HHRDW"),
            lookup(Windows, "XP9JK4RMGJZDF9")
        );
        assert_eq!(lookup(Windows, "org.wxe.putty"), None);
        assert!(newer_release("1.2", "1.10"));
        assert!(!newer_release("1.2", "1.2.0"));
        assert!(!newer_release("", "1.2"));
        assert!(!newer_release("1.0-beta", "2.0"));
    }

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
        assert_eq!(evidence(Linux, "firefox-esr", "LXE"), Some(3));
        assert_eq!(evidence(Mac, "org.mozilla.firefox", "162.0.2"), Some(3));
        assert_eq!(evidence(Windows, "Mozilla.Firefox", "162.0.2"), Some(0));
        assert_eq!(evidence(Android, "org.mozilla.firefox", "162.0.2"), None);
        assert_eq!(category(Android, "org.mozilla.klar"), Some("web"));
        assert_eq!(category(Android, "com.unciv.app"), Some("games"));
        assert_eq!(category(Mac, "org.videolan.vlc"), Some("media"));
        assert_eq!(category(Android, "org.example.unknown"), None);
    }

    #[test]
    fn privileged_launcher_failure_is_specific_to_the_linux_package() {
        assert_eq!(evidence(Linux, "gparted", "LXE"), Some(0));
        assert_eq!(evidence(Linux, "gparted-common", "LXE"), None);
        assert_eq!(evidence(Native, "gparted", "LXE"), None);
        assert_eq!(evidence(Linux, "filezilla", "LXE"), None);
    }

    #[test]
    fn opening_account_setup_only_establishes_launch() {
        for id in ["thunderbird", "teams-web", "slack-desktop", "chatgpt"] {
            assert_eq!(evidence(Linux, id, "LXE"), Some(1));
            assert_eq!(evidence(Linux, id, "other"), None);
        }
        assert_eq!(evidence(Android, "net.thunderbird.android", "26.1"), Some(1));
    }

    #[test]
    fn windows_launches_are_specific_to_the_source_and_release() {
        assert_eq!(evidence(Windows, "XPFNZKSKLBP7RJ", "0.85.0.0"), Some(1));
        assert_eq!(evidence(Windows, "PuTTY.PuTTY", "0.85.0.0"), None);
        assert_eq!(evidence(Windows, "7zip.7zip", "26.07"), None);
        assert_eq!(evidence(Windows, "XP8K0J757HHRDW", "3.7.9"), Some(0));
        assert_eq!(evidence(Windows, "XP9KHM4BK9FZ7Q", "1.113.0"), Some(0));
        assert_eq!(evidence(Windows, "XP9KHM4BK9FZ7Q", "1.114.0"), None);
        assert_eq!(evidence(Windows, "XP8LFCZM790F6B", "1.84.0"), Some(0));
        assert_eq!(evidence(Windows, "XP8LFCZM790F6B", "1.113.0"), None);
        assert_eq!(evidence(Windows, "XP9KHM4BK9FZ7Q", "1.84.0"), None);
        assert_eq!(evidence(Windows, "XPFFH613W8V6LV", "33.0.1"), Some(1));
        assert_eq!(evidence(Windows, "XPFFH613W8V6LV", "33.0.3"), None);
        assert_eq!(evidence(Windows, "XPDDTBJ80F8PC9", "2.3.4.0"), Some(0));
        assert_eq!(evidence(Windows, "XPDDTBJ80F8PC9", "2.3.5.0"), None);
        assert_eq!(evidence(Windows, "XPDDTSC128HMRW", "0.85.125"), Some(0));
        assert_eq!(evidence(Windows, "XP8K4RGX25G3GM", "9.9.6"), Some(0));
        assert_eq!(evidence(Windows, "SumatraPDF.SumatraPDF", "3.6.1"), Some(1));
    }

    #[test]
    fn dolphin_launch_only_applies_to_the_tested_android_release() {
        let id = "org.dolphinemu.dolphinemu";
        assert_eq!(evidence(Android, id, "2603a"), Some(1));
        assert_eq!(evidence(Android, id, "2603"), None);
        assert_eq!(evidence(Android, id, "2603b"), None);
        assert_eq!(evidence(Linux, "dolphin-emu", "LXE"), None);
    }

    #[test]
    fn joplin_note_failure_is_scoped_to_the_android_release() {
        let id = "net.cozic.joplin";
        assert_eq!(evidence(Android, id, "3.7.14"), Some(0));
        assert_eq!(evidence(Android, id, "3.7.15"), None);
        assert_eq!(category(Android, id), Some("office"));
        assert_eq!(evidence(Mac, "net.cozic.joplin-desktop", "3.7.14"), None);
        assert_eq!(lookup(Mac, "net.cozic.joplin-desktop"), Some("joplin"));
    }

    #[test]
    fn antennapod_episode_failure_is_scoped_to_the_tested_release() {
        let id = "de.danoeh.antennapod";
        assert_eq!(evidence(Android, id, "3.13.0"), Some(0));
        assert_eq!(evidence(Android, id, "3.13.1"), None);
        assert_eq!(category(Android, id), Some("audio"));
    }

    #[test]
    fn android_observations_are_version_specific() {
        for (id, version, expected) in [
            ("org.localsend.localsend_app", "1.19.1", Some(1)),
            ("app.fedilab.openmaps", "1.3.0", Some(0)),
            ("org.godotengine.editor.v4", "4.7.2.stable", Some(3)),
            ("org.fossify.musicplayer", "1.8.6", Some(3)),
            ("org.wikipedia", "r/50625-r-2026-12-14", Some(0)),
            ("org.mozilla.fennec_fdroid", "162.0.1", None),
            ("app.organicmaps", "2026.12.02-5-FDroid", Some(3)),
            ("app.organicmaps", "2026.12.23-1-FDroid", Some(3)),
            ("app.organicmaps", "2026.12.23-2-FDroid", None),
            ("app.organicmaps", "2026.12.23-1", None),
            ("org.moire.opensudoku", "5.0.6", Some(3)),
            ("org.moire.opensudoku", "5.1.5", Some(3)),
            ("org.moire.opensudoku", "5.1.4", None),
            ("org.moire.opensudoku", "5.1.6", None),
            ("com.unciv.app", "5.0.8", None),
            ("com.unciv.app", "5.0.9", Some(3)),
        ] {
            assert_eq!(evidence(Android, id, version), expected);
            assert_eq!(evidence(Android, id, "unknown"), None);
            assert_eq!(evidence(Android, id, ""), None);
        }
    }
}
