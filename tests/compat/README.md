# Kompatibilitätstests im x86-64-Gast

`run.py` erstellt eine eigene UEFI-Platte unter `build/compat-*/`. Der erste
Start verwendet QEMU mit vier CPUs, AHCI, OVMF, VGA und einem NAT-Netzwerk.
Der zweite Start verwendet dieselbe Platte ohne externen Netzwerkzugriff.
Das Skript bedient das Terminal über die emulierte Tastatur und prüft sowohl
die Konsolenausgabe als auch die grafischen Anwendungen.

`--lxe-only` lässt die Windows-Programme aus. Einen kurzen Rundgang durch viele
Debian-Programme startet [`linux_apps.py`](linux_apps.py). Er installiert sie
mit APT, öffnet jedes Fenster und meldet Abstürze:

```bash
python3 tests/compat/common_base.py refresh --integrated
python3 tests/compat/linux_apps.py --output build/apps-1 --shard 1/2
python3 tests/compat/linux_apps.py --output build/apps-2 --shard 2/2
```

## Voraussetzungen

Auf dem Linux-Host werden QEMU für x86, OVMF, Python 3, CMake, Ninja, NASM,
Clang, LLD, LLVM mit `llvm-dlltool`, ein C-Compiler und statische Bibliotheken
für libc, XCB, Xau und Xdmcp benötigt. Im Testsystem war die Firmware unter
`/usr/share/qemu/OVMF.fd` installiert. Bei abweichendem Pfad auch
`--ovmf` beim Test angeben. Ohne Zugriff auf KVM steht `--tcg` zur Verfügung.
Die Installationsphase benötigt Zugriff auf das Debian-Paketarchiv.

Folgende Befehle im anyOS-Verzeichnis verwenden das getestete Toolchain-Datum.

```bash
rustup toolchain install nightly-2026-06-11 --component rust-src --component llvm-tools-preview
export RUSTUP_TOOLCHAIN=nightly-2026-06-11
cmake -S . -B build -G Ninja -DANYOS_OVMF_CODE=/usr/share/qemu/OVMF.fd -DRUSTUP_EXECUTABLE=OFF
ninja -C build image bios-image
python3 tests/compat/run.py --tools
```

Der Standardlauf prüft den Aufbau eines Debian-Rootfs mit LXE, Bibliothekscache,
Shell, Entpacken, C-Compiler, Ereignisse, Prozessende, konkurrierende
Seitenfehler, Auslagern, Copy-on-Write und Dateikohärenz. WXE startet
eigenständige PE-Prozesse und öffnet native Dialoge. Der
[PE32-Test](../../docs/wxe/pe32.md) prüft den 32-Bit-Modus einschließlich
TLS, Stack, Argumenten und den Wechsel zurück zu 64-Bit-Programmen. Der XCB-Test prüft
Tastatur und Neuzeichnen. Die Linux- und Windows-Ausgaben von
[Mosaic](../../examples/compat/mosaic/) zeichnen ein Fenster und speichern
ein Bild. Zusätzliche Tests mit externen Anwendungen stehen in
[windows_apps.md](windows_apps.md).

`--tools` installiert Node.js, gh, rustc und Cargo. Die Prüfungen umfassen
Node-Timer und Dateizugriff, lokale CLI-Hilfe von gh sowie ein offline mit
Cargo gebautes und gestartetes Rust-Projekt. Die Tests benötigen kein
GitHub-Konto. Sie prüfen keine angemeldeten GitHub-Operationen.

## Textkonsole

[windows_textmode.py](windows_textmode.py) startet offline von einer
privaten Kopie der gemeinsamen `clean`-Basis. Für #2426 die flache
Kerneldatei, das Programm `wxeui` und das Sysroot mit neu gebautem Notepad
und `Libraries/libanyui.so` angeben. Die zusätzliche Probe ruft
`anyui_init` zweimal direkt auf.

```sh
mkdir -p build/textmode
bash tests/compat/build-native-anyui-init.sh build/textmode/uiinit
python3 tests/compat/windows_textmode.py --output build/textmode/text \
    --kernel "$KERNEL_BIN" --host "$WXEUI" --native build/sysroot \
    --init-probe build/textmode/uiinit
```

Für die Gegenprobe `--desktop` hinzufügen und `--output build/textmode/gui`
verwenden. Im Textmodus läuft das Konsolenprogramm mit Status 0. Die
beiden Windows-Fensterproben erhalten Fehler 1459 und enden mit Status 1.
Die direkte Probe meldet zweimal 0. Notepad erklärt, dass es einen Desktop
braucht, und endet mit Status 0. Auf dem Desktop liefern beide Aufrufe 1,
Notepad zeigt ein Fenster und alle Programme enden mit Status 0.

Für einen Versionsvergleich unter `--native` nur eine der beiden Dateien
durch die entsprechende Datei der Basis ersetzen. In der Textkonsole
funktionierte das neu gebaute Notepad auch mit der Bibliothek aus 0.6.8685.
Beim umgekehrten Versuch meldete das alte Notepad `anyui not initialized`
und endete mit Status 1. Diese Kombination muss die Prüfung ablehnen.

## Debugger

`debugger.py` startet `dbgserver` im Gast und verbindet den GDB des Hosts. Ein
64-Bit- und ein 32-Bit-Programm prüfen Haltepunkte mit Bedingung, Threads,
Einzelschritte, `fork`, Register, abgefangene Fehler und den Rückgabewert.
Der Host braucht dazu `gdb`. `dbgserver` ist nur vom eigenen Rechner
erreichbar, deshalb reicht `debugger_relay.rs` die Verbindung im Gast weiter.
Das Programm gibt es nur im Testabbild.

```bash
python3 tests/compat/debugger.py --output build/debugger
```

## USB-Hubs unter xHCI

`xhci_hub.py` startet die gemeinsame UEFI-Basis mit KVM und einem privaten
Overlay. Der Test steckt Geräte über QMP an, trennt sie einzeln und verbindet
sie erneut. Danach entfernt er den gesamten Hub samt Geräten und wiederholt
den Eingabetest. Die Tastatur öffnet den Programmstarter. Der Compositor
bestätigt die Mausbewegung. Die serielle Ausgabe muss zeigen, dass der Gast
beim Abziehen zuerst die nachgelagerten Geräte entfernt.

```bash
python3 tests/compat/xhci_hub.py --output build/usb-control --direct
python3 tests/compat/xhci_hub.py --output build/usb-hotplug --ethernet
python3 tests/compat/xhci_hub.py --output build/usb-dhcp --nested --dhcp
python3 tests/compat/xhci_hub.py --output build/usb-reconnect --nested --reconnect
python3 tests/compat/xhci_hub.py --output build/usb-nested --ethernet --nested --at-boot \
  --kernel build/kernel/x86_64-anyos/release/anyos_kernel.elf
```

Für einen Vergleich mit einer echten ISO-Installation und persönlichem Erstkonto
`--image INSTALLATION.qcow2` verwenden. Der Test erzeugt darauf eine temporäre
Wegwerfkopie und erwartet die Anmeldung mit UID 1000. Der Test bestätigt die
Kontoauswahl mit der Eingabetaste und gibt kein Kennwort ein. Eine Anmeldung
an einem kennwortgeschützten Erstkonto ist damit nicht belegt.
Der Test verwendet den installierten Kernel. Die Optionen `--root`, `--kernel` und `--base` sind
dabei ausgeschlossen. Läufe auf der gemeinsamen Basis dienen der Kerneldiagnose.

Für jeden Lauf einen neuen Ausgabeordner verwenden. Mit `--kernel` ersetzt der
Test beide Kernelkopien im privaten Overlay auf der EFI- und der Datenpartition.
Nach dem Lauf bleiben die Protokolle im Ausgabeordner. Die temporäre Testplatte
wird auch bei einem Testfehler entfernt. `--direct` prüft die Geräte ohne Hub.
`--at-boot` verbindet sie schon vor dem Start. `--nested` verwendet zwei Hubs.
`--ethernet` prüft die Anmeldung und Entfernung des USB-Netzwerkadapters.
`--dhcp` schließt diese Prüfung ein und verbindet den Adapter beim Einstecken
mit einem isolierten QEMU-Netz. Jeder Durchgang verwendet eine neue
MAC-Adresse und ein eigenes Subnetz, damit eine bestehende Adresse nicht
genügt. Der Test verlangt ein Angebot für 10.77.N.15 (N ab 1), die passende
Anfrage und eine DHCP-Bestätigung.
`--reconnect` verwendet dieselbe MAC-Adresse bei jedem Anschluss. Eine
lokale Gegenstelle über einen Unix-Socket vergibt die Adresse 192.0.2.8.
Sie erwartet pro Durchgang vier ICMP-Echoantworten von dieser Adresse
mit neuen Sequenznummern. Die Gegenstelle zählt DHCP-Bestätigungen auch
bei erneuter Vergabe derselben Adresse. Beide Netztests setzen Hotplug voraus
und messen keinen Durchsatz.
QEMUs `usb-hub` arbeitet mit 12 Mbit/s. SuperSpeed,
USB-C-Stromversorgung und Display-Ausgabe benötigen separate Hardwaretests.

## DPI

Der [Startvergleich zur Skalierung](startup_scale.md) zeigt, wie sich die
Reihenfolge von Konfigurationsdienst und Monitorlayout auf die Anmeldung
und den Desktop auswirkt.

Für einen Gast mit 2560×1440 bei 150 % (144 DPI) baut der folgende Aufruf
eine XCB-Anwendung und zwei PE32+-Programme. Die Argumente nach dem
Ausgabeordner sind Breite, Höhe und effektive DPI. Ohne diese Angaben gilt
1024×768 bei 96 DPI. Für 4K bei 200 % lauten die Werte `3840 2160 192`.

```bash
tests/compat/build-dpi.sh build/diagnose/dpi 2560 1440 144
```

In einer Testkopie des Images gehört `xdpi` nach
`/System/var/lxe/rootfs/opt/`, die beiden EXE-Dateien nach `/System/bin/`.
Debian in LXE benötigt libxcb. Nach dem Wechsel in den gewählten
Anzeigemodus im Gast ausführen

```sh
lxe gui /opt/xdpi
wxe init
wxe run /system/bin/wdpi.exe
wxe run /system/bin/wmanifest.exe
```

Die Programme melden `LXE_DPI_OK`, `WXE_DPI_OK` und `WXE_MANIFEST_DPI_OK`.
Jedes zeigt vier Sekunden lang ein 480×240 Pixel großes Streifenmuster.
Im unskalierten Bildschirminhalt müssen in der Fenstermitte in allen 240
Zeilen abwechselnd ein grüner und ein roter Pixel erscheinen. Abgerundete
Fensterecken können die äußeren Spalten verdecken. Die erste Windows-Probe
prüft zunächst die virtualisierten 96 DPI und aktiviert dann die
System-DPI. Die zweite bezieht die Einstellung aus dem PE-Manifest.

Für den Live-Test die XCB-Probe mit der erwarteten nächsten DPI starten.
Bei `lxe gui /opt/xdpi 192` und dem Wechsel von 150 % auf 200 % innerhalb
von 30 Sekunden erwartet sie je eine Benachrichtigung für die Xft-Ressourcen
und XSETTINGS. Erst nach dem erneuten Auslesen der 192 DPI meldet sie
`LXE_DPI_LIVE_OK`.

## Kernel und Swap

```bash
python3 tests/compat/run.py --swap-recovery
```

Dieser eigenständige Offline-Test verwendet 768 MiB RAM. Er prüft zusätzlich
native Speicherzugriffe, geteilte Speicherbereiche, benannte Pipes und 1.024 serielle
Datensätze aus vier Prozessen. QEMUs blkdebug meldet beim Neustart je einen
temporären Lese- und Schreibfehler im privaten Swap-Bereich der Testplatte.
Geprüft werden Fehlerbehandlung und Wiederanlauf. Das ist keine Aussage über
das Verhalten physischer Controller bei einem dauerhaften Defekt.

Der Test [native-pipe.c](native-pipe.c) prüft seitenübergreifende Nachrichten,
die Grenzen des Zwischenpuffers, atomare Schreibvorgänge bei vollem Ringpuffer
und geschlossene Pipes. Die vier Werte hinter `NATIVE_PIPE_OK` sind
TSC-Takte je leerer Abfrage mit 4.096 bzw. 16.385 Byte Platz und je
Schreib-/Lesepaar mit 32 Byte bzw. 64 KiB Nutzdaten. Zeitwerte lassen
sich bei gleicher VM-Konfiguration vergleichen. Die Funktionsprüfung
verwendet keine Zeitschwellen.

## Verzeichniswachstum unter exFAT

[Native-directory](native-directory.c) wird wie der native VFS-Test gebaut.
Beide Varianten vorab in ein separates, beschreibbares Test-Overlay legen.
Der erste Lauf erzeugt 470 Dateien mit unterschiedlich langen Namen unter
`/Users/Shared/growth-test`. Nach `GROWTH_OK` mit `sync` schreiben und den
Gast herunterfahren. Das gestoppte Overlay mit `qemu-img convert -O raw`
in eine separate Datei umwandeln. Dann die Datei mit
`python3 tests/compat/check-directory.py disk.raw` prüfen. Der Leser stoppt
am ersten Endmarker und kontrolliert Dateinamen, Prüfsummen und beide
Längenangaben gegen die FAT-Kette. Nach dem Neustart öffnet die zweite
Variante (mit `-DREOPEN` gebaut) alle Dateien ohne Anlegen erneut.
Beide Varianten müssen `GROWTH_OK` melden.

## Das UEFI-Image innerhalb von LXE bauen

```bash
python3 tests/compat/run.py --tools --self-host image --keep-image
```

Für das externe Videomodul installiert der Test auch GNU Make und mawk.
Debian legt die Verknüpfung `awk` normalerweise über seine Paketverwaltung
an. LXE ergänzt sie beim Entpacken, wenn sie fehlt. Für ältere Installationen
mit vorhandenem `mawk` oder `gawk` genügt `lxe repair`. Eine bestehende Auswahl
bleibt dabei erhalten. Der Selbstbau prüft beide Befehle vor der Konfiguration.

Der Gast erhält 6 GiB RAM und eine virtuelle Platte von 12 GiB. Für den
vollständigen Lauf ausreichend Zeit und Platz für die temporäre
Quellkopie, die virtuelle Platte, die Protokolle und das extrahierte Image
einplanen. Der erste Ausgabepfad des Skripts ist das Testverzeichnis.

1. [stage.py](selfhost/stage.py) packt die Projektdateien beider Git-Arbeitsverzeichnisse
   einschließlich lokaler Änderungen, neue Rust- und Assemblerquellen in den
   vorgesehenen Projektordnern sowie den öffentlichen crates.io-Index und das
   lokale Paketarchiv. Die Rust-Linux-Toolchain mit rust-src kommt vom Host.
   Das Projekt muss bereits alle benötigten Cargo-Pakete lokal haben.
2. LXE installiert CMake, Ninja, NASM, Clang und LLD im Gast.
   [build.sh](selfhost/build.sh) entpackt die Quellen in `/opt/selfhost`,
   prüft die Cargo-Metadaten und baut mit CMake und Ninja. Cargo läuft
   offline. Mit `--self-host check` endet der Test nach der Metadatenprüfung.
   Die weiteren Ziele heißen `kernel` und `bios-image`.
3. Nach dem Neustart prüft der Test das entpackte Projekt nochmals offline.
   Für `image` extrahiert [extract.py](selfhost/extract.py) anschließend
   `/System/var/lxe/rootfs/opt/selfhost/build/anyos-uefi.img` aus der
   geschlossenen Platte. QEMU startet dieses Image separat mit einem
   temporären Schreibbereich. Der Test meldet `SELFHOST_BOOT_OK`, wenn das
   Terminal des neu gebauten Systems `/system/bin/uname -a` ausführen kann
   und dort vier CPUs erkennt.

Der Compiler und sein Linux-Sysroot werden bereitgestellt. Dieser Test baut
anyOS aus den Quellen, einschließlich Kernel, Bibliotheken, Anwendungen und
Image. Die Rust-Toolchain selbst wird dabei nicht neu kompiliert.

Bei Erfolg stehen die Protokolle `install.log`, `reboot.log` und beim
UEFI-Selbstbau `selfhost-boot.log` im Testverzeichnis. Ohne `--keep-image`
wird die große Gastplatte beim Verlassen des Tests gelöscht. Testplatten
können lokale Quelländerungen und temporäre Anmeldedaten enthalten und
sollten privat bleiben.

## Native fault exit and reaping

Run the following checks after building the x86-64 image. The guest test
requires Clang, LLD, QEMU, OVMF and KVM access. It makes a disposable
sysroot copy and adds a small user process that deliberately
traps. The normal system image is unchanged.

```sh
rustc --edition 2021 -O --test tests/thread_cleanup.rs -o build/thread-cleanup
build/thread-cleanup
python3 tests/compat/fault_exit.py --cycles 5
```

Every cycle must produce exactly one user-space invalid-opcode report for
`traptest`, present the crash dialog, and then run `uname` successfully
from the same shell after the dialog is dismissed. No kernel panic, dropped
teardown request or spin timeout is allowed. The guest check exercises
recovery and responsiveness. The host test separately exercises 4,096
requests, arrivals during draining, and a delayed page-table switch on
64 simulated CPUs. Neither test measures the total memory reclaimed.

## Blender

Der Test benötigt das UEFI-Build, KVM, Pillow und ein frisches
Ausgabeverzeichnis. Beim ersten Start lädt LXE die Debian-Pakete und
rendert den Startwürfel mit Cycles auf der CPU. Nach dem Herunterfahren
prüft der Test die Projektdatei und die Schattierung der drei sichtbaren
Würfelflächen im PNG.

```bash
python3 tests/compat/blender.py --output build/check-blender
```

Nach einem Neustart ohne Internet öffnet der Test das Projekt. Er prüft
die OpenGL-Ausgabe von Blender, skaliert den Würfel mit `S`, `2`, `Enter`
und speichert mit `Strg+S`. Bildvergleiche prüfen die Skalierung, den
Zoom per Mausrad und das Drehen der Ansicht mit der mittleren Maustaste.
Anschließend lädt Blender die Datei noch einmal im Hintergrund und prüft
den Faktor 2 auf allen drei Achsen.

Mit `--image build/check-blender/guest.img` und einem neuen
Ausgabeverzeichnis lässt sich die Offline-Prüfung in einem Snapshot
wiederholen. Dafür muss das Abbild das Testprojekt und `/opt/scene.py`
aus der Erstinstallation enthalten.

## LibreOffice

Der LXE-Test verwendet das gebaute anyOS-Image und Pillow. Beim ersten
Start installiert er die Debian-Pakete und speichert in Writer ein neues
ODT-Dokument. Nach einem Neustart ohne Netzwerk vergleicht er den
gerenderten Text, prüft in Calc die Formel `=A1+A2` gegen eine Zelle mit
dem Wert 42 und speichert die Tabelle als ODS.

```bash
python3 tests/compat/libreoffice.py --output build/check-libreoffice
```

Mit `--image` nimmt der Test eine bereits eingerichtete Testplatte und
arbeitet in einem temporären Snapshot. In diesem Modus wird Writer in
derselben Sitzung neu gestartet. Die Dateinamen `roundtrip.odt` und
`formula.ods` müssen im Testprofil frei sein.

Der [Store-Test für Calc](https://github.com/brianmayclone/anyos/issues/921)
benötigt ein frisches Image mit vorinstallierter LXE-Basis, Pillow, Netzwerk
und das Standard-Testkonto. Der Test läuft in einem temporären Snapshot.
Er installiert die Suite über die Suche, öffnet Calc, speichert eine Formel
im privaten Benutzerverzeichnis und prüft nach einem Neustart von Calc die
Neuberechnung beim Bearbeiten. Die feste Testoberfläche verwendet 1024 × 768
Pixel, englische Menüs und die deutsche Tastaturbelegung.

```bash
python3 tests/compat/store_lxe.py build/common-base/current/anyos-uefi.img --package calc
python3 tests/compat/store_lxe.py build/common-base/current/anyos-uefi.img --package gimp --nvme
python3 tests/compat/store_lxe.py build/common-base/current/anyos-uefi.img --package godot --nvme
python3 tests/compat/store_lxe.py build/common-base/current/anyos-uefi.img --package mousepad --nvme
python3 tests/compat/store_lxe.py build/common-base/current/anyos-uefi.img --package teams-web --nvme
python3 tests/compat/store_lxe.py build/common-base/current/anyos-uefi.img --package icon-retry --nvme
python3 tests/compat/store_lxe.py build/common-base/current/anyos-uefi.img --package debian-retry --nvme
```

Der Mousepad-Test prüft beide Starter des Debian-Pakets. Beim Klick auf
„Öffnen“ muss der Store die Rechte für Mousepad anfragen und anschließend
`/usr/bin/mousepad` starten. Vergleiche das Symbol vor der Installation
(`find`) mit der Detailseite (`installed`), dem Dock (`launched-2`), dem
App-Menü (`launcher`) und dem ausgewählten Finder-Eintrag (`finder`).
Der Test für Teams (Web) installiert die Firefox-Verknüpfung und erfasst
dieselben Ansichten bis auf das Dock. Er öffnet Teams nicht.

Mit `--package icon-retry` startet der Store ohne Netzverbindung und mit
leerem persönlichem Bildcache. Der Test verbindet den Gast wieder und prüft,
ob das blaue Teams-Symbol innerhalb von 90 Sekunden in derselben Suchzeile
erscheint. Der Text der Zeile muss dabei pixelgleich bleiben. Dieser Test
installiert keine Anwendung.

Für `--package debian-retry` muss auch das Abbild frei von vorinstallierten
AppStream-Symbolarchiven sein. Der Test prüft denselben Ablauf am gelben
Mousepad-Stift aus Debian AppStream. Vor dem Wiederverbinden legt er
mit Umschalt+Tab den Fokus auf den Treffer. Der blaue Fokusrahmen muss
auch nach dem Laden des Symbols sichtbar bleiben. Danach muss die
Eingabetaste die Detailseite mit dem großen Stiftsymbol öffnen, ohne
LXE zu starten (Bild `keyboard-detail`).

Der [Rechtetest](https://github.com/brianmayclone/anyos/issues/924) prüft
`/tmp` und `/var/tmp` in einem separaten Overlay. Er erwartet zwei vom
Image-Ersteller angelegte Testdateien, die dem Systemkonto gehören. Die
Testdateien enthalten keine Benutzerdaten.

```bash
work=$(mktemp -d)
cc -static -O2 tests/compat/lxe_sticky.c -o "$work/sticky"
printf 'test\n' >"$work/package-file"
python3 tests/compat/common_base.py overlay "$work/permissions.qcow2" \
  --put "$work/sticky" /System/var/lxe/rootfs/opt/sticky \
  --put "$work/package-file" /System/var/lxe/rootfs/tmp/package-file \
  --put "$work/package-file" /System/var/lxe/rootfs/var/tmp/package-file
```

Im Gast als Standardbenutzer mit UID 1000 `lxe gui --user /opt/sticky`
starten. Im seriellen Protokoll muss `LXE_STICKY_OK` erscheinen. Das
Programm prüft den Modus 01777, eigene Dateien und Verzeichnisse sowie
den Schutz gegen fremdes Löschen, Umbenennen und Ersetzen.

Für den zusätzlichen [Calc-Test im App Store](https://github.com/brianmayclone/anyos/issues/568)
zwei Testdateien mit denselben Zellen als XLSX und ODS vorbereiten. In A1
steht `12`, in A2 `30` und in A3 die Formel `=A1+A2`.

1. In einem frischen Benutzerprofil LibreOffice über den App Store
   installieren. Nach „LibreOffice Calc“ suchen und das Ergebnis öffnen.
   Eine leere Tabelle muss erscheinen.
2. Die XLSX-Datei öffnen und A3 auf `42` prüfen. Über „Speichern unter“
   eine Kopie im selben Format im eigenen Ordner anlegen.
3. A1 auf `15` ändern, speichern, die Kopie schließen und erneut öffnen.
   A3 muss `45` zeigen und die Formelzeile weiterhin `=A1+A2` enthalten.
4. Die Kopie schließen und die Schritte 2 und 3 mit der ODS-Datei
   **im selben Prozess** wiederholen. Ein Neustart zwischen den Formaten
   verdeckt den [Abbruch beim zweiten Dokument](https://github.com/brianmayclone/anyos/issues/576).
5. Calc beenden, aus dem Programme-Ordner starten und beide Kopien prüfen.

Für den [Windows-Test](../../docs/wxe/cli.md#libreoffice) muss das originale
Programm seine Versionszeile ausgeben und mit Code 0 enden. Der Start der
grafischen Oberfläche wird getrennt in [#7](https://github.com/brianmayclone/anyos/issues/7)
verfolgt.

Mit einem privat bereitgestellten Windows-Programmordner samt x64-Laufzeit
prüft der Gasttest Versionsausgabe und Exitcode. Für die optionale Aufnahme
von Writer oder Calc jeweils ein neues Ausgabeverzeichnis wählen.

```sh
python3 tests/compat/windows_libreoffice.py --app /path/to/LibreOffice \
  --output build/check-writer-wxe --capture writer
```

Der Test verwendet das gemeinsame UEFI-Basisimage. Für einen abweichenden
Build können `--wxe` und `--kernel` zusammen übergeben werden. Die Aufnahmen
dienen der Sichtprüfung. Bearbeiten, Speichern und erneutes Öffnen müssen
separat geprüft werden.

## Blender für Windows

Der [Test für WXE](windows_blender.py) verwendet das entpackte Windows-x64-ZIP
von Blender 4.5.18 LTS. Die Prüfsumme vor dem Entpacken mit der
[SHA-256-Liste](https://download.blender.org/release/Blender4.5/blender-4.5.18.sha256)
vergleichen. Die Ordner `blender.crt` und `blender.shared` samt Manifesten
neben `blender.exe` belassen.

```sh
python3 tests/compat/windows_blender.py --app /path/to/blender-4.5.18-windows-x64 \
  --output build/check-blender-wxe --render
```

Der erste Test verlangt eine Versionsnummer und Exitcode 0. Nur mit
`--render` startet danach ein zweiter Prozess, der die Standardszene mit
Cycles auf der CPU rendert und die PNG-Datei wieder einliest. Der Test
prüft die Bildgröße von 192 × 108 Pixeln, Helligkeitsunterschiede im
Rotkanal und den Exitcode 0. Er verschiebt außerdem den Würfel, speichert
das Projekt, setzt die Position zurück und liest die gespeicherte Position
aus der neu geöffneten Datei. Die interaktive Bedienung des 3D-Fensters
ist in [#10](https://github.com/brianmayclone/anyos/issues/10) gesondert
zu prüfen. Für jeden Lauf ein neues Ausgabeverzeichnis wählen.

## Java 25 und LWJGL

Der [Java-Test](../../docs/lxe/java.md) prüft mit einem entpackten Linux-JDK
virtuelle Threads, ZIP-Dateien, TCP, NIO und OpenGL. Mit `--lwjgl` lädt der
Host zusätzlich die geprüften JAR-Dateien von Maven Central. Der Gast rendert
ein Dreieck und spielt einen Prüfton. Der Test misst die Frequenz am
AC’97-Ausgang. Den [Minecraft Launcher](../../docs/lxe/minecraft.md) prüft
ein eigener Test.

## GIMP und Geekbench

Nach einem aktuellen Image-Build startet der GIMP-Test mit einer leeren
Linux-Basis. Er installiert GIMP beim ersten Aufruf, öffnet ein Testbild,
zeichnet mit der Maus und vergleicht den Bildausschnitt nach Rückgängig
pixelgenau. Der zweite Durchlauf startet dieselbe Platte offline. Für die
Bildprüfung wird Pillow benötigt.

```bash
python3 tests/compat/gimp.py --output build/check-gimp
```

Für optionale Herstellerpakete erstellt das folgende Beispiel eine separate
Verzeichnisstruktur. Das Skript verifiziert die SHA-256-Prüfsummen und
überschreibt keine vorhandenen Installationen. Für die Windows-Pakete werden
`7z` und `innoextract` benötigt. Die Pakete können einzeln ausgewählt werden.
Die Verzeichnisstruktur kann mit `mkimage --sysroot` in ein eigenes, gestopptes
Testimage integriert werden. Für alle drei Pakete eine ausreichend große
Platte wählen, etwa 8 GiB. Keine Herstellerpakete in reguläre Images aufnehmen.

```bash
python3 scripts/stage-compat-apps.py --sysroot build/private-apps geekbench-linux geekbench-windows gimp-windows
```

Mit eingerichtetem LXE und installiertem Geekbench 7 prüft der Test zuerst
die Systeminformationen. Der optionale CPU-Test prüft alle 16 Einzelkern-
und 8 Mehrkernaufgaben. Standardmäßig sperrt QEMU das Internet. In diesem
Fall erwartet der Test den fehlgeschlagenen Upload der Free Edition.
`--upload` erlaubt ausdrücklich das Veröffentlichen von Messwerten und
Systeminformationen im Geekbench Browser. Pro Upload ein neues
Ausgabeverzeichnis wählen. Das serielle Protokoll kann einen privaten
Link zur Zuordnung des Ergebnisses enthalten. Für die Weitergabe nur
den öffentlichen Ergebnislink aus der Testzusammenfassung verwenden.

Für den Vulkan-Test nach `lxe vulkan` einen eigenen Durchlauf mit `--gpu`
starten. Der Test protokolliert die Geräteliste. Bei `llvmpipe` läuft der
Vulkan-Test auf der CPU. CPU- und Vulkan-Test lassen sich einzeln starten,
damit andere Testprozesse während der Messung ruhen können.

```bash
python3 tests/compat/geekbench.py --image build/private.img --output build/check-geekbench --cpu
```

Der Windows-Test in `run.py` baut zusätzlich zu den bisherigen Programmen
zwei eigene DLLs mit TLS-Callbacks. Er prüft statische und dynamische Importe,
die Reihenfolge der Initialisierung, TLS-Indizes und Ereignishandles.
Der Dateitest prüft eine schreibgeschützte Abbildung nach dem Schließen
beider Handles. Er prüft auch, dass Windows ungültige Offsets und
Schreibzugriffe auf die Abbildung zurückweist.
Ein angehaltener Windows-Thread prüft nach dem Fortsetzen seine lokale
Speicherung und seine Kennung. Der Hauptthread prüft den Rückgabewert
und den Aufruf des TLS-Callbacks beim Threadende.

## Vulkan in LXE

`tests/compat/lxe_vk_icd.sh` prüft den Vulkan-Loader, die Übersetzung
von SPIR-V, Befehlsfolgen und Fehlerfälle auf dem Build-Rechner. Für den
Gasttest das anyOS-Abbild auf Linux x86-64 mit Vulkan-Entwicklungsheadern
bauen. Der Test benötigt zusätzlich `glslangValidator` und Zugriff auf
den ausgewählten Renderknoten.

```bash
python3 tests/compat/linux_vulkan.py --anyos-compute --host-gpu amd --output build/lxe-grid
python3 tests/compat/linux_vulkan.py --no-anyos-compute --image build/lxe-grid/guest.img --output build/lxe-vga
```

Der erste Lauf prüft `gpuinfo --grid`, zwei verschiedene Compute-Shader
im [experimentellen anyOS-Treiber](../../docs/lxe/vulkan.md) und die
normale Vulkan-Auswahl samt X11-Fenster. Der zweite Lauf erwartet bei
expliziter Treiberwahl einen Fehler auf Standard-VGA. Beide Läufe
vergleichen einzelne Rechenergebnisse. Sie liefern keine Benchmarkpunkte.

## OpenCL in LXE

`linux_opencl.c` prüft den OpenCL-Loader im unprivilegierten Linux-Profil.
Zum Bauen unter Linux x86-64 werden OpenCL-Header und der ICD-Loader
benötigt, unter Debian etwa `ocl-icd-opencl-dev`. Gegen eine zum Gast
passende glibc bauen und die ausführbare Datei im Linux-Stammverzeichnis
des Testabbilds unter `/opt/clprobe` ablegen.

```bash
cc -std=c11 -O2 -Wall -Wextra -Werror tests/compat/linux_opencl.c -lOpenCL -o clprobe
```

Im Gast muss `libOpenCL.so.1` installiert sein. Für den GPU-Test benötigt
der Loader außerdem eine ICD für den aktiven Grafiktreiber. Der erste
Aufruf prüft alle gemeldeten GPU-Geräte. Der zweite verlangt zusätzlich
einen erfolgreichen [Grid-v1-Lauf](../graphics/compute.md) über die
native anyOS-Schnittstelle.

```sh
lxe run --user /opt/clprobe
lxe run --user /opt/clprobe --grid
```

| Ausgabe | Bedeutung |
|---|---|
| `LXE_CL_NO_PLATFORM` | Der Loader findet keine OpenCL-Plattform. Status 3. |
| `LXE_CL_NO_GPU` | Es gibt Plattformen, aber kein OpenCL-GPU-Gerät. Status 4. |
| `LXE_GRID_OK` | Der optionale native Integer-Test war erfolgreich. Der OpenCL-Test folgt separat. |
| `LXE_CL_OK` | Alle gefundenen GPUs haben den OpenCL-C-Kernel kompiliert und ausgeführt. Status 0. |

Der Test verknüpft Schreiben, NDRange und Lesen über drei Ereignisse.
Er vergleicht alle 4.096 Ergebnisse mit einer CPU-Referenz und prüft
ein unverändertes Kontrollwort hinter dem Ausgabebereich. `images=1`
gibt die Selbstauskunft des Treibers wieder. Bildoperationen und die
Geräteerkennung durch Anwendungen müssen separat geprüft werden.

## TCP und DNS während einer LXE-Installation

```sh
mkdir -p build/compat-tcp-install
python3 -u tests/compat/tcp_install.py >build/compat-tcp-install/run.log 2>&1
```

Der Test benötigt die veröffentlichte LXE-Basis, Clang, LLD, QEMU, KVM
und Internetzugriff im Gast. Ein temporäres Overlay enthält zwei native
Prüfprogramme. Die Installation von XTerm, Adwaita und LLVM läuft im
Hintergrund. Optional verwendet `--slack-deb DATEI` das passende lokale
Debian-Paket für den Slack-Installationsweg im Store.

Der Host liefert Testdaten auf einem zufälligen Port an `127.0.0.1`.
Der Gast erreicht ihn über `10.0.2.2` im QEMU-Benutzernetz. Pro Durchlauf
prüft er auf acht Verbindungen jeweils 512 KiB bytegenau. `KEEP_OK` misst
bestehende Verbindungen, `TCP_OK` schließt den Aufbau neuer Verbindungen
ein. Vor jeder neuen Gruppe leert der Test den DNS-Cache im Gast und
löst `www.debian.org` auf. `DNS_OK` misst diese Abfrage separat.
Die Auswertung erfordert Messwerte vor der Installation, beim Download,
beim Entpacken und nach erfolgreichem Abschluss. Die Zeiten stammen aus
der Gastuhr. `verify.log` enthält die serielle Ausgabe.

## Dateizugriffe unter anyOS und LXE vergleichen

Im Projektverzeichnis beide Prüfprogramme bauen und die Linux-Referenz messen.

```sh
mkdir -p build/anycompare
clang -O2 -ffreestanding -fno-stack-protector -fno-pie -mno-red-zone -I include \
  -c tests/compat/native-vfs.c -o build/anycompare/native.o
ld.lld -T libs/stdlib/link.ld --oformat=binary build/anycompare/native.o -o build/anycompare/vfshot
rustc --edition 2021 -O -C target-feature=+crt-static tests/compat/anybench_linux.rs -o build/anycompare/anycompare
python3 -c 'from pathlib import Path; Path("build/anycompare/vfsdata").write_bytes(b"Z"*4096)'
build/anycompare/anycompare > build/anycompare/host.log
```

Ein privates [VM-Overlay](../../docs/compat-vms.md) mit LXE verwenden.
`vfshot` nach `/System/bin/` kopieren, `anycompare` und `vfsdata` nach
`/System/var/lxe/rootfs/opt/`. Im Gast nacheinander `vfshot`,
`lxe run /opt/anycompare` und erneut `vfshot` ausführen. Die serielle Ausgabe
in `build/anycompare/guest.log` sichern und alle drei Exitcodes auf 0 prüfen.

`vfshot` misst pro Durchlauf dreimal die Zeit in Millisekunden für je 500.000
Dateiabfragen und 500.000 Lesezugriffe mit Zurücksetzen der Position auf 0.
Der Test prüft auch die Sichtbarkeit gepufferter Schreibvorgänge, Umbenennen
und relative Symlinks. Für Kernelvergleiche die Reihenfolge A–B–B–A verwenden
und den Median je Kernel bilden. Die Daten liegen im Cache. Die Messung
erfasst keine physische Laufwerksgeschwindigkeit.

Der HTML-Bericht vergleicht ausschließlich die beiden Linux-Binärläufe.

```sh
python3 tests/compat/anybench_report.py build/anycompare/host.log \
  build/anycompare/guest.log build/anycompare/report.html --setup 'Linux nativ und LXE in der VM'
```

Die zusätzliche Reihe `stat128` hält 128 Deskriptoren offen und wiederholt
dieselben 500.000 Abfragen. Danach muss auch eine neu angelegte Datei mit
hoher Deskriptornummer die Schreibtests bestehen. Für einen Vergleich
zwischen zwei Kernelständen dieselben Testprogramme und dieselbe Basis
verwenden. Vor dem Auswerten die Exitcodes prüfen.

Die folgenden Tests prüfen relative und absolute Pfadauflösung, Symlinks,
Dateizugriffe über Verzeichnisdeskriptoren und die Datenintegrität beim
Lesen über mehrere 128-KiB-Blöcke. Beide C-Programme zuerst unter Linux
ausführen, dann im privaten Overlay nach `/System/var/lxe/rootfs/opt/`
kopieren und im Gast mit `lxe run /opt/statread` und `lxe run /opt/readcache`
starten. Erwartet werden `STAT_READ_OK` und `READCACHE_OK`.

```sh
cc -static -O2 tests/compat/linux_stat_read.c -o build/anycompare/statread
cc -static -O2 tests/compat/readcache.c -o build/anycompare/readcache
build/anycompare/statread && build/anycompare/readcache
```

### Kleine Lesezugriffe im Blockcache

`vfshot` prüft zusätzlich 64 Byte ab Offset 17 (`part0`), 64 Byte über eine
Sektorgrenze ab Offset 489 (`part1`) und 2 KiB ab Offset 7 (`part2`). Jeder
Vorgang besteht aus Positionieren und Lesen. Für die positionsunabhängige
Linux-Variante dieselbe statische Binärdatei auf dem Host und unter LXE testen.

```sh
cc -O2 -static tests/compat/linux_small_reads.c -o build/anycompare/small
build/anycompare/small > build/anycompare/small-host.log
```

Für die Linux-Referenz in KVM dieselbe statische Binärdatei verwenden.
Der Test benötigt ein lesbares Ubuntu-Kernelimage, passende installierte
Zstandard-Kernelmodule, statisches BusyBox, cpio, exfatprogs und QEMU.
Das zweite Argument ist das Kernelimage, das dritte die zugehörige
Kernelversion. Der Test läuft als normaler Benutzer mit KVM-Zugriff.

```bash
tests/compat/linux_kvm_reads.sh build/anycompare/small "$LINUX_KERNEL" "$(uname -r)" > build/anycompare/linux-kvm.log 2>&1
```

Der Linux-Gast startet mit OVMF, vier Host-vCPUs, 6 GiB RAM und einer
temporären 16-GiB-qcow2-Platte an AHCI. Nur die Testdatei liegt auf exFAT
mit 4-KiB-Clustern. Der Linux-Gast nutzt ein kleines initramfs. Der
anyOS-Gast läuft mit Desktop und LXE. Die Messung erfasst wiederholte
Zugriffe auf gepufferte Daten. Sie misst keinen SSD-Durchsatz.

Für den Kopiertest `linux_cached_copy.c` wie oben statisch bauen. Der Test
prüft die Rechte beim Seitenwechsel, kurze Lesezugriffe am Dateiende,
die Trennung nach `fork` und die gemeinsame Dateiposition. Bei Erfolg
meldet er `COPY_OK`.

`small` in das private Overlay nach `/System/var/lxe/rootfs/opt/` kopieren.
Mit `lxe run /opt/small` ausführen. Jede Zeile `SMALL_PREAD` enthält Länge,
Offset und Millisekunden für 500.000 Aufrufe. Die vier Kombinationen laufen
je dreimal. Bei `SMALL_OK` und Exitcode 0 sind auch die Datenprüfung,
die unveränderte Dateiposition und die Sichtbarkeit gepufferter Schreibzugriffe
über einen zweiten Deskriptor bestätigt. Für die Prüfung von Überläufen am
Dateiende und nach Überschreiben einzelner Sektoren zusätzlich `readcache`
ausführen.

Für den Mischbetrieb im Gast zusätzlich `lxe run /opt/small --mixed`
ausführen. Der Test hält in einem eigenen Mount-Namespace eine Datei auf
tmpfs offen, während er dieselben Zugriffe auf dem Systemlaufwerk misst.
Er prüft dabei auch einen negativen Seek relativ zum Dateiende und die
Position nach einem abgewiesenen Seek vor den Dateianfang. Bei Erfolg
erscheinen `MIXED_OK` und `SMALL_OK`. Die Zeiten von Reihe 0 und 3
mit und ohne `--mixed` jeweils auf derselben VM vergleichen.

Die zusätzlichen Reihen `SMALL_PAGE` wechseln zwischen den ersten beiden
4-KiB-Seiten derselben Datei. Jede Zeile enthält Testnummer und Millisekunden
für 500.000 Vorgänge. Die vier Reihen werden separat gemessen. Sie lassen
sich wegen unterschiedlicher Systemaufrufe und Puffer nicht einfach addieren.

| Nummer | Vorgang |
|---|---|
| 0 | Dateiposition mit `lseek` setzen |
| 1 | 4 KiB im Benutzerprozess mit `memcpy` kopieren |
| 2 | 4 KiB mit `pread` ab wechselndem Offset lesen |
| 3 | Mit `lseek` positionieren und 4 KiB mit `read` lesen |

`readcache` prüft zusätzlich vollständige Seiten an wechselnden Positionen,
einen seitenübergreifenden Zielpuffer, einen schreibgeschützten Zielbereich
und den erneuten Lesezugriff nach Wiederherstellung der Schreibrechte.

### Parallele Lesezugriffe auf dieselbe Datei

```sh
cc -static -O2 -Wall -Wextra tests/compat/linux_parallel_reads.c -o build/anycompare/parallel
build/anycompare/parallel
```

Für den Gast die Binärdatei im privaten Overlay unter
`/System/var/lxe/rootfs/opt/parallel` ablegen und `lxe run /opt/parallel`
aufrufen. Pro Durchlauf lesen ein, zwei oder vier Prozesse zusammen
524.288 Blöcke von jeweils 4 KiB. Jeder Prozess öffnet die Datei selbst
und prüft bei jedem Zugriff die Randbytes der abwechselnd gelesenen Seiten.
Vor dem Startsignal liegen die Seiten bereits im Cache.

`total_us` umfasst die Zeit vom gemeinsamen Startsignal bis zum letzten
Leser. `batch_p95_us` ist das 95. Perzentil der Laufzeit von 128 Gruppen
zu je 4.096 Zugriffen, einschließlich Unterbrechungen durch den Scheduler.
Die Gastuhr kann auf ganze Millisekunden runden. Der Test meldet nach drei
Durchläufen je Prozesszahl `PARALLEL_OK`. Nur Messungen mit identischer
CPU-Zahl und gleichem Gastaufbau vergleichen.

### Gemeinsame Dateiposition nach fork

```sh
cc -static -O2 -Wall -Wextra tests/compat/linux_shared_cursor.c -o build/anycompare/shared
build/anycompare/shared
```

Dasselbe Programm in das private Overlay nach
`/System/var/lxe/rootfs/opt/shared` kopieren. Im Gast mehrmals
`lxe run /opt/shared` ausführen. Eltern- und Kindprozess lesen über denselben
geerbten Deskriptor 2.048 nummerierte Blöcke von jeweils 4 KiB. Ein gemeinsam
genutzter Zähler pro Block deckt doppelte oder fehlende Lesezugriffe auf.
Zusätzliche `pread`-Aufrufe dürfen die gemeinsame Dateiposition nicht
verändern. Erwartet werden `CURSOR_OK` und Exitcode 0.

Für zwei unabhängige xHCI-Controller mit identischen lokalen Portnummern:

```sh
python3 tests/compat/xhci_hub.py --dual-xhci --output build/dual-xhci
```

Der Test steckt zwei Hubs an Port 1 und eine Tastatur und Maus jeweils
an Port 1.1. Nach dem Entfernen und Wiederanschließen des Tastatur-Hubs
müssen beide Eingabegeräte weiter funktionieren. Der getrennte Netzwerktest
`tests/drivers/usb_hotplug.py --hub` prüft DHCP sowie Wiederanschließen eines
USB-Ethernet-Adapters. Der emulierte Hub arbeitet mit USB Full Speed.

## WXE-Installationen vor einem Release

Beide Tests einzeln über die VM-Warteschlange auf der veröffentlichten
`clean`-Basis starten. Für Release-Tests `$CANDIDATE` auf die Commit-ID des
Kandidaten setzen. Die Prüfung bricht bei einer abweichenden Basis vor dem
Anlegen der Testplatte ab. Für Einzelproben kann die Option entfallen.
Installer und Ausgaben bleiben lokal. Für jeden Lauf ein eigenes Verzeichnis
und einen sichtbaren Vorschautitel verwenden.

```bash
ANYOS_VM_PREVIEW_LABEL="WXE/7-Zip 25.01" python3 tests/compat/windows_7zip_close.py "$MEDIA/7z2501-x64.exe" --expected-commit "$CANDIDATE"
```

Der Offline-Test prüft die Prüfsumme, den Exit des Installers und zweimal
Fensteraufbau und Schließen von 7zFM mit Alt+F4. Bilder und Gastprotokoll
liegen im ausgegebenen Verzeichnis.

Visual Studio benötigt vorab die ausdrückliche Freigabe für beide
unbeaufsichtigten Installationen und den Online-Download. Ohne Freigabe
diesen Test auslassen und im Releasebericht als ungeprüft kennzeichnen.
`$MEDIA` enthält die [beiden Originaldateien](../../docs/wxe/README.md#visual-studio-community-2026).

```bash
ANYOS_VM_PREVIEW_LABEL="WXE/Visual Studio Community" GUEST_MEMORY=8192 GUEST_SCREEN=1600x900 \
  python3 tests/compat/windows_visual_studio.py "$MEDIA" --expected-commit "$CANDIDATE" --output build/vs-release-1 --authorized-online-install
```

Dieser Ablauf ist noch im Gast zu prüfen. Er fordert nach .NET Framework 4.8
die Desktopentwicklung für .NET an. Beide Starter müssen mit Status 0 enden.
Nach sync und VM-Stopp prüft der Test die PE-Kopfzeilen und Abschnittsgrenzen
von devenv.exe und MSBuild.exe im zuvor fehlenden Installationsordner.
SPIN TIMEOUT wird getrennt gezählt. Das private Overlay wird verworfen.
Der Versuch prüft weder IDE-Start noch Projektbau. Für die frühere interaktive
Installation standen 26 GiB bereit. Ob der Platz auf der 16-GiB-Basis
ausreicht, ist offen.
