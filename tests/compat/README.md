# Kompatibilitätstests im x86-64-Gast

`run.py` erstellt eine eigene UEFI-Platte unter `build/compat-*/`. Der erste
Start verwendet QEMU mit vier CPUs, AHCI, OVMF, VGA und einem NAT-Netzwerk.
Der zweite Start verwendet dieselbe Platte ohne externen Netzwerkzugriff.
Das Skript bedient das Terminal über die emulierte Tastatur und prüft sowohl
die Konsolenausgabe als auch die grafischen Anwendungen.

## Voraussetzungen

Auf dem Linux-Host werden QEMU für x86, OVMF, Python 3, CMake, Ninja, NASM,
Clang, LLD, LLVM mit `llvm-dlltool`, ein C-Compiler und statische Bibliotheken
für libc, XCB, Xau und Xdmcp benötigt. Im Testsystem war die Firmware unter
`/usr/share/qemu/OVMF.fd` installiert. Bei abweichendem Pfad auch
`--ovmf` beim Test angeben. Ohne Zugriff auf KVM steht `--tcg` zur Verfügung.
Die Installationsphase benötigt Zugriff auf das Debian-Paketarchiv.

Der Build erwartet neben dem anyOS-Checkout das Projekt
[corefs](https://github.com/corevm-team/corefs) in `../corefs`.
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
eigenständige PE-Prozesse und öffnet native Dialoge. Der XCB-Test prüft
Tastatur und Neuzeichnen. Die Linux- und Windows-Ausgaben von
[Mosaic](../../examples/compat/mosaic/) zeichnen ein Fenster und speichern
ein Bild. Zusätzliche Tests mit externen Anwendungen stehen in
[windows_apps.md](windows_apps.md).

`--tools` installiert Node.js, gh, rustc und Cargo. Die Prüfungen umfassen
Node-Timer und Dateizugriff, lokale CLI-Hilfe von gh sowie ein offline mit
Cargo gebautes und gestartetes Rust-Projekt. Die Tests benötigen kein
GitHub-Konto. Sie prüfen keine angemeldeten GitHub-Operationen.

## DPI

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
native Speicherzugriffe, geteilte Speicherbereiche und 1.024 serielle
Datensätze aus vier Prozessen. QEMUs blkdebug meldet beim Neustart je einen
temporären Lese- und Schreibfehler im privaten Swap-Bereich der Testplatte.
Geprüft werden Fehlerbehandlung und Wiederanlauf. Das ist keine Aussage über
das Verhalten physischer Controller bei einem dauerhaften Defekt.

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
