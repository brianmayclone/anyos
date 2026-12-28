//! Language of the start screen. The installer leaves the choice of the user
//! in the boot sector of the start partition. Without it, as on installation
//! media, the language of the firmware counts. Any failure means English,
//! starting never depends on it.
use core::sync::atomic::{AtomicBool, Ordering};
use uefi::boot::{OpenProtocolAttributes, OpenProtocolParams};
use uefi::proto::loaded_image::LoadedImage;
use uefi::proto::media::block::BlockIO;
use uefi::runtime::{self, VariableVendor};
use uefi::{boot, cstr16};

static GERMAN: AtomicBool = AtomicBool::new(false);

pub fn init() {
    let mut buf = [0u8; 32];
    let german = match chosen(&mut buf) {
        Some(german) => german,
        None => runtime::get_variable(cstr16!("PlatformLang"), &VariableVendor::GLOBAL_VARIABLE, &mut buf)
            .is_ok_and(|(name, _)| is_german(name)),
    };
    GERMAN.store(german, Ordering::Relaxed);
}

/// "de", "de-DE" or Swiss German
fn is_german(name: &[u8]) -> bool {
    let end = name.iter().position(|b| !b.is_ascii_alphabetic()).unwrap_or(name.len());
    matches!(&name[..end], b"de" | b"gsw")
}

/// `None` if nobody chose a language. See `set_start_language` in libvolume.
fn chosen(buf: &mut [u8]) -> Option<bool> {
    const MARK: &[u8] = b"anyOS language=";
    #[repr(align(4096))]
    struct Sector([u8; 512]);

    let open = |handle| OpenProtocolParams { handle, agent: boot::image_handle(), controller: None };
    // SAFETY: Only looks at both, the drivers of the firmware stay connected.
    let device = unsafe {
        boot::open_protocol::<LoadedImage>(open(boot::image_handle()), OpenProtocolAttributes::GetProtocol)
    }.ok()?.device()?;
    let disk = unsafe { boot::open_protocol::<BlockIO>(open(device), OpenProtocolAttributes::GetProtocol) }.ok()?;
    let media = disk.media();
    if media.block_size() != 512 || media.io_align() > 4096 {
        return None;
    }
    let mut sector = Sector([0; 512]);
    disk.read_blocks(media.media_id(), 0, &mut sector.0).ok()?;
    if sector.0[3..11] != *b"ANYOS   " {
        return None;
    }
    let code = sector.0[448..471].strip_prefix(MARK)?;
    buf[..code.len()].copy_from_slice(code);
    Some(is_german(&buf[..code.len()]))
}

pub fn t(english: &'static str) -> &'static str {
    if !GERMAN.load(Ordering::Relaxed) {
        return english;
    }
    match english {
        "Press Esc for start options" => "Esc drücken für Startoptionen",
        "This is taking longer than usual" => "Das dauert länger als gewöhnlich",
        "Start options" => "Startoptionen",
        "Up and Down to choose, Enter to start, Esc for the normal start" => {
            "Auf und Ab zum Auswählen, Eingabe zum Starten, Esc für den normalen Start"
        }
        "Up and Down to choose, Enter to start, Esc for more options" => {
            "Auf und Ab zum Auswählen, Eingabe zum Starten, Esc für weitere Optionen"
        }
        "Welcome to anyOS" => "Willkommen bei anyOS",
        "Install anyOS" => "anyOS installieren",
        "Try anyOS without installing" => "anyOS ohne Installation ausprobieren",
        "anyOS with saved data" => "anyOS mit gespeicherten Daten",
        "The installation starts in " => "Die Installation startet in ",
        " seconds" => " Sekunden",
        "anyOS could not start" => "anyOS konnte nicht starten",
        "Turn the computer off and on again" => "Schalte den Computer aus und wieder ein",
        "anyOS was not found on this drive" => "anyOS wurde auf diesem Laufwerk nicht gefunden",
        "The startup drive cannot be read" => "Das Startlaufwerk lässt sich nicht lesen",
        "Check the drive, then press Enter to try again or Esc to restart" => {
            "Prüfe das Laufwerk. Eingabe versucht es erneut, Esc startet den Computer neu"
        }
        "anyOS (Verbose)" => "anyOS (ausführliche Meldungen)",
        "anyOS (Textmode)" => "anyOS (Textmodus)",
        "anyOS (Verbose + 1920x1080)" => "anyOS (ausführliche Meldungen, 1920x1080)",
        "anyOS (Scheduler stress test)" => "anyOS (Belastungstest des Schedulers)",
        "anyOS (Intel VT-d for E1000)" => "anyOS (Intel VT-d für E1000)",
        "anyOS (Check GPU firmware in RAM)" => "anyOS (Grafik-Firmware im Speicher prüfen)",
        "anyOS (AMD GPU initialization test)" => "anyOS (Starttest für AMD-Grafik)",
        "anyOS (NVIDIA GPU initialization test)" => "anyOS (Starttest für NVIDIA-Grafik)",
        "anyOS (Verbose, skip PS/2)" => "anyOS (ausführliche Meldungen, ohne PS/2)",
        "anyOS (Verbose, skip I2C touchpad)" => "anyOS (ausführliche Meldungen, ohne I2C-Touchpad)",
        "anyOS (Intel Wi-Fi passive scan test)" => "anyOS (Intel-WLAN: Suche testen)",
        "anyOS (Intel Wi-Fi client test)" => "anyOS (Intel-WLAN: Verbindung testen)",
        "anyOS (Verbose, PS/2 notebook keyboard)" => "anyOS (ausführliche Meldungen, PS/2-Notebooktastatur)",
        "anyOS (Intel 2D acceleration test)" => "anyOS (Intel-Grafik: 2D-Beschleunigung testen)",
        "anyOS (Intel 3D driver test)" => "anyOS (Intel-Grafik: 3D-Treiber testen)",
        "anyOS (Intel hardware pointer test)" => "anyOS (Intel-Grafik: Mauszeiger testen)",
        "anyOS (AMD 3D driver test)" => "anyOS (AMD-Grafik: 3D-Treiber testen)",
        "anyOS (No graphics acceleration)" => "anyOS (ohne Grafikbeschleunigung)",
        "anyOS (Without added drivers)" => "anyOS (ohne zusätzliche Treiber)",
        _ => english,
    }
}
