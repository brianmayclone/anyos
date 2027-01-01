//! Language of the start screen. The installer leaves the choice of the user
//! in the boot sector of the start partition. Without it, as on installation
//! media, the language of the firmware counts. Any failure means English,
//! starting never depends on it.
use core::sync::atomic::{AtomicU8, Ordering};
use uefi::boot::{OpenProtocolAttributes, OpenProtocolParams};
use uefi::proto::loaded_image::LoadedImage;
use uefi::proto::media::block::BlockIO;
use uefi::runtime::{self, VariableVendor};
use uefi::{boot, cstr16};

const EN: u8 = 0;
const DE: u8 = 1;
const ES: u8 = 2;
const PL: u8 = 3;
static LANGUAGE: AtomicU8 = AtomicU8::new(EN);

pub fn init() {
    let mut buf = [0u8; 32];
    let code = chosen(&mut buf).unwrap_or_else(|| {
        runtime::get_variable(cstr16!("PlatformLang"), &VariableVendor::GLOBAL_VARIABLE, &mut buf)
            .map_or(EN, |(name, _)| language(name))
    });
    LANGUAGE.store(code, Ordering::Relaxed);
}

fn language(name: &[u8]) -> u8 {
    let end = name.iter().position(|b| !b.is_ascii_alphabetic()).unwrap_or(name.len());
    match &name[..end] {
        b"de" | b"gsw" => DE,
        b"es" => ES,
        b"pl" => PL,
        _ => EN,
    }
}

/// `None` if nobody chose a language. See `set_start_language` in libvolume.
fn chosen(buf: &mut [u8]) -> Option<u8> {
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
    Some(language(&buf[..code.len()]))
}

pub fn t(english: &'static str) -> &'static str {
    match LANGUAGE.load(Ordering::Relaxed) {
        ES => return spanish(english),
        PL => return polish(english),
        DE => {}
        _ => return english,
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
        "anyOS (Without the manufacturer's graphics driver)" => "anyOS (ohne Grafiktreiber des Herstellers)",
        "anyOS (Without added drivers)" => "anyOS (ohne zusätzliche Treiber)",
        _ => english,
    }
}

fn spanish(english: &'static str) -> &'static str {
    match english {
        "Press Esc for start options" => "Pulse Esc para ver las opciones de arranque",
        "This is taking longer than usual" => "El inicio está tardando más de lo habitual",
        "Start options" => "Opciones de arranque",
        "Up and Down to choose, Enter to start, Esc for the normal start" => "Arriba y abajo para elegir, Intro para arrancar, Esc para el inicio normal",
        "anyOS could not start" => "No se pudo iniciar anyOS",
        "Turn the computer off and on again" => "Apague el equipo y vuelva a encenderlo",
        "anyOS was not found on this drive" => "No se encontró anyOS en esta unidad",
        "The startup drive cannot be read" => "No se puede leer la unidad de arranque",
        "Check the drive, then press Enter to try again or Esc to restart" => "Revise la unidad. Pulse Intro para reintentar o Esc para reiniciar",
        "anyOS (Verbose)" => "anyOS (mensajes detallados)",
        "anyOS (Textmode)" => "anyOS (modo texto)",
        "anyOS (Verbose + 1920x1080)" => "anyOS (mensajes detallados, 1920x1080)",
        "anyOS (Scheduler stress test)" => "anyOS (prueba de carga del planificador)",
        "anyOS (Intel VT-d for E1000)" => "anyOS (Intel VT-d para E1000)",
        "anyOS (Check GPU firmware in RAM)" => "anyOS (comprobar firmware de la GPU en RAM)",
        "anyOS (AMD GPU initialization test)" => "anyOS (prueba de inicio de la GPU AMD)",
        "anyOS (NVIDIA GPU initialization test)" => "anyOS (prueba de inicio de la GPU NVIDIA)",
        "anyOS (Verbose, skip PS/2)" => "anyOS (mensajes detallados, sin PS/2)",
        "anyOS (Verbose, skip I2C touchpad)" => "anyOS (mensajes detallados, sin panel táctil I2C)",
        "anyOS (Intel Wi-Fi passive scan test)" => "anyOS (prueba de búsqueda pasiva de Wi-Fi Intel)",
        "anyOS (Intel Wi-Fi client test)" => "anyOS (prueba del cliente Wi-Fi Intel)",
        "anyOS (Verbose, PS/2 notebook keyboard)" => "anyOS (mensajes detallados, teclado PS/2 portátil)",
        "anyOS (Intel 2D acceleration test)" => "anyOS (prueba de aceleración 2D de Intel)",
        "anyOS (Intel 3D driver test)" => "anyOS (prueba del controlador 3D de Intel)",
        "anyOS (Intel hardware pointer test)" => "anyOS (prueba del cursor por hardware de Intel)",
        "anyOS (AMD 3D driver test)" => "anyOS (prueba del controlador 3D de AMD)",
        "anyOS (No graphics acceleration)" => "anyOS (sin aceleración gráfica)",
        "anyOS (Without the manufacturer's graphics driver)" => "anyOS (sin el controlador gráfico del fabricante)",
        "anyOS (Without added drivers)" => "anyOS (sin controladores adicionales)",
        _ => english,
    }
}

fn polish(english: &'static str) -> &'static str {
    match english {
        "Press Esc for start options" => "Naciśnij Esc, aby wyświetlić opcje rozruchu",
        "This is taking longer than usual" => "Uruchamianie trwa dłużej niż zwykle",
        "Start options" => "Opcje rozruchu",
        "Up and Down to choose, Enter to start, Esc for the normal start" => "Wybór strzałkami, Enter uruchamia system, Esc przywraca zwykły rozruch",
        "anyOS could not start" => "Nie udało się uruchomić anyOS",
        "Turn the computer off and on again" => "Wyłącz i ponownie włącz komputer",
        "anyOS was not found on this drive" => "Nie znaleziono anyOS na tym dysku",
        "The startup drive cannot be read" => "Nie można odczytać dysku rozruchowego",
        "Check the drive, then press Enter to try again or Esc to restart" => "Sprawdź dysk. Enter ponawia próbę, Esc uruchamia komputer ponownie",
        "anyOS (Verbose)" => "anyOS (komunikaty szczegółowe)",
        "anyOS (Textmode)" => "anyOS (tryb tekstowy)",
        "anyOS (Verbose + 1920x1080)" => "anyOS (komunikaty szczegółowe, 1920x1080)",
        "anyOS (Scheduler stress test)" => "anyOS (test obciążenia planisty)",
        "anyOS (Intel VT-d for E1000)" => "anyOS (Intel VT-d dla E1000)",
        "anyOS (Check GPU firmware in RAM)" => "anyOS (sprawdzanie oprogramowania GPU w RAM)",
        "anyOS (AMD GPU initialization test)" => "anyOS (test uruchamiania GPU AMD)",
        "anyOS (NVIDIA GPU initialization test)" => "anyOS (test uruchamiania GPU NVIDIA)",
        "anyOS (Verbose, skip PS/2)" => "anyOS (komunikaty szczegółowe, bez PS/2)",
        "anyOS (Verbose, skip I2C touchpad)" => "anyOS (komunikaty szczegółowe, bez gładzika I2C)",
        "anyOS (Intel Wi-Fi passive scan test)" => "anyOS (test pasywnego skanowania Wi-Fi Intel)",
        "anyOS (Intel Wi-Fi client test)" => "anyOS (test klienta Wi-Fi Intel)",
        "anyOS (Verbose, PS/2 notebook keyboard)" => "anyOS (komunikaty szczegółowe, klawiatura PS/2 laptopa)",
        "anyOS (Intel 2D acceleration test)" => "anyOS (test akceleracji 2D Intel)",
        "anyOS (Intel 3D driver test)" => "anyOS (test sterownika 3D Intel)",
        "anyOS (Intel hardware pointer test)" => "anyOS (test kursora sprzętowego Intel)",
        "anyOS (AMD 3D driver test)" => "anyOS (test sterownika 3D AMD)",
        "anyOS (No graphics acceleration)" => "anyOS (bez akceleracji graficznej)",
        "anyOS (Without the manufacturer's graphics driver)" => "anyOS (bez sterownika graficznego producenta)",
        "anyOS (Without added drivers)" => "anyOS (bez dodatkowych sterowników)",
        _ => english,
    }
}
