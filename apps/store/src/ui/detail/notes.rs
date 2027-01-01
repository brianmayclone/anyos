//! Test observations from docs/app-compatibility.md and installation advice.
//! Match the selected edition only. An absent observation never implies that
//! another package sharing the product name passed the same test.
use super::*;

pub(super) fn notes(pkg: &apkg::PackageInfo, version: &str) -> String {
    let (platform, id) = pkg.source_id();
    let mut result = String::new();
    let mut add = |key: &str| {
        if !key.is_empty() {
            if !result.is_empty() {
                result.push(' ');
            }
            result.push_str(t(key));
        }
    };
    match platform {
        Platform::Linux => {
            add(match id {
                "gparted" => "GParted needs privileges that anyOS does not provide to this Linux app. It cannot open the partition editor.",
                "filezilla" if version == "3.63.0-1+deb12u3" => "After an incomplete installation, FileZilla closed while loading an icon.",
                "firefox-esr" => "Tests covered typing on a page, downloading files and reopening Firefox. Firefox reported reduced protection. Avoid sensitive accounts.",
                "gimp" if version == "2.10.34-1+deb12u10" => "Drawing and saving an XCF file worked even with missing toolbar icons after an incomplete installation. Export remains untested.",
                "mousepad" if version == "0.5.10-2" => "Mousepad saved and reopened a text file. After an incomplete installation, the editor closed before saving.",
                "qalculate-gtk" if version == "4.5.1-1" => "Wait for the window to finish loading before typing. After an incomplete installation, the calculator closed during startup.",
                _ if matches!((id, version),
                    ("geany", "1.38-1+b1") | ("inkscape", "1.2.2-2+b1")) =>
                    "After an incomplete installation, the app closed while loading an icon. It opened after package setup finished successfully.",
                "thunderbird" => "Account setup opened. Sending and receiving mail remain untested.",
                "libreoffice" => "Writer saved and reopened a document. Calc saved and reopened formulas in ODS and XLSX files.",
                "vlc" => "Local H.264 video played in a window and in full screen.",
                "audacity" => "A plug-in helper can close unexpectedly on exit.",
                "teams-web" => "Installs Firefox ESR and a Teams web shortcut. Firefox reported reduced protection. Avoid sensitive accounts.",
                "chatgpt" | "claude-desktop" | "code" | "slack-desktop" => "The Store verifies the official package before installation.",
                "claude-code" => "Opens in Terminal. Requires an Anthropic account.",
                "geekbench" => "The download comes from Primate Labs. Run Geekbench in Terminal. Benchmarks may upload system details.",
                "google-chrome-stable" => "Select your original Linux x64 package. Use Chrome for local files in an isolated environment.",
                "minecraft-launcher" => "Choose the official Minecraft.deb package. Playing requires an account and a game license.",
                "mosaic" => "Select the Linux x86-64 executable built from the anyOS Mosaic example.",
                "vulkan-tools" => "Run vkcube in the Linux shell to open the demo.",
                "feh" | "xloadimage" => "Open images with this viewer from the Linux shell.",
                "default-jre" | "nodejs" | "gh" | "rustc" | "cargo" => "Use this command-line tool in the Linux shell.",
                _ if pkg.linux.as_ref().is_some_and(|entry| entry.coverage == Coverage::Experimental) =>
                    "This Debian package has not been tested on anyOS. It may fail to install or run.",
                _ => "",
            });
        }
        Platform::Mac if pkg.mac.as_ref().is_some_and(|app| app.offered.is_some()) => {
            add(match (id, pkg.version.as_str()) {
                ("org.mozilla.firefox", "162.0.2") => "Tests covered text input, downloads, sound and keeping site data after a restart. Some Asian characters appeared as boxes. Video and extensions remain untested.",
                ("org.gimp.gimp", "3.2.8") => "Tests covered painting with a brush, saving as XCF and exporting as PNG. The first launch took about two minutes.",
                ("org.m0k.transmission", "4.1.5") => "A torrent downloaded a file from a web server. Transfers between peers remain untested.",
                ("org.videolan.vlc", "3.0.24") => "H.264 and MPEG-4 videos played with AAC sound.",
                ("org.inkscape.Inkscape", "1.4.4") => "Tests covered drawing and saving a rectangle. Enlarge the first window to see the workspace.",
                _ => "",
            });
            add("anyOS downloads this app from its maker and checks it before installation. The first start takes longer.");
        }
        Platform::Android => {
            if pkg.android.as_ref().is_some_and(|app| !app.runnable) {
                add("Not supported yet");
            } else {
                add(match (id, pkg.version.as_str()) {
                    ("org.supertuxkart.stk", "1.4") => "The tutorial race ran with music.",
                    ("org.godotengine.editor.v4", "4.7.2.stable") => "A new project opened in the 3D editor with Vulkan.",
                    ("org.fossify.musicplayer", "1.8.6") => "An M4A file played from the music library. Opening it directly did not start playback.",
                    ("org.localsend.localsend_app", "1.19.1") => "LocalSend accepted files shared from Finder. Sending them to another device remains untested.",
                    ("net.cozic.joplin", "3.7.14") => "The welcome screen opened. Creating a note closed the app before any text could be entered.",
                    ("de.danoeh.antennapod", "3.13.0") => "Search and the episode list worked. Opening episode details closed the app.",
                    ("app.fedilab.openmaps", "1.3.0") => "In the offline test, the map menu opened. A WebView error appeared in place of the map.",
                    ("net.thunderbird.android", "26.1") => "Account setup opened. Sending and receiving mail remain untested.",
                    ("com.unciv.app", "5.0.9") => "The game advanced to the next turn and resumed from a saved game after a restart.",
                    _ if pkg.level() == Some(0) => "Test failed",
                    _ => "",
                });
            }
            add("Removing this app also deletes its local app data.");
        }
        Platform::Windows if pkg.level() == Some(1) => {
            add("The app opened a window. We did not test its features.");
        }
        Platform::Windows if id == "Mozilla.Firefox" && pkg.version == "162.0.2" => {
            add("The installer finished, but Firefox failed to start.");
        }
        _ => {}
    }
    if pkg.present && pkg.bundle.is_none() && matches!(platform, Platform::Linux | Platform::Native)
    {
        add("No desktop launcher is available.");
    }
    result
}
