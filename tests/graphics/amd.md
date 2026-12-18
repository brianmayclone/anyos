# Firmware-Anzeige für AMD/ATI und NVIDIA auf x86-64

## Unterstützter Weg

Die gemeinsame Implementierung in `firmware.rs` übernimmt für AMD und NVIDIA die von GOP oder VBE eingerichtete lineare
32-Bit-Anzeige. Die CPU zeichnet in einen separaten RAM-Puffer und
kopiert geänderte Regionen zum sichtbaren Framebuffer. Boot und
Compositor verwenden dafür PAT1 mit Write Combining. Die bestehende
`sfence` bleibt auch ohne nachfolgende GPU-Kommandos aktiv.

Die Abfrage `SYS_GPU_REGISTER_BACKBUFFER(0, pitch * height)` unterscheidet
den live gelesenen Framebuffer (2), einen erst bei der Übertragung
angezeigten, dicht gepackten RAM-Puffer (1) und den Standardpfad (0).
Nur der Wert 2 spart die leere Übertragungsanforderung pro Region und
den Registrierungsversuch eines DMA-Puffers. Ältere Kernel verwenden
weiterhin den Standardpfad. Auf der emulierten ATI RV100 prüft der
Kerneltreiber zusätzlich 2D-Befehle. Die Angabe `Driver 2D=false` in
`gpuinfo` betrifft das separate Grafikmodul im Userspace. Der Compositor
erfragt die 2D-Funktion des Kerneltreibers mit `SYS_GPU_HAS_ACCEL`.

Der Treiber nutzt die vollständige physische Firmware-Adresse für die
Seitenliste und den Kernelzugriff. Für eine Adresse oberhalb 4 GiB
liefert das alte 32-Bit-Feld null. Der aktive Modus muss auf einer
Seitengrenze beginnen und in das 64-MiB-Fenster des Compositors passen.
Nur die Firmwareauflösung wird angeboten. Der Treiber verzichtet auf
ungeprüfte Registerzugriffe und Schätzungen von BAR-Adressen oder VRAM.
Bei mehreren Grafikkarten fehlt eine Zuordnung von GOP zur PCI-Funktion.

## Reproduktion mit emulierter ATI RV100

Vorausgesetzt werden ein aktueller BIOS-Build, KVM, QEMU mit
`ati-vga` und VGA-BIOS für ATI, Python 3 mit Pillow, Clang und LLD.
Der Test erstellt keine Hostgrafikkontexte, verwendet keine
durchgereichte Hardware und bootet beide Gäste mit einem Snapshot.
OVMF lieferte für die einzelne emulierte RV100 hier kein GOP. Die
Prüfung verwendet daher SeaBIOS. Der Bootloader stellt nach INT 10h
die flachen Datensegmente wieder her. Ohne diesen Schritt blieb
der BIOS-Boot mit dieser Karte bei der seriellen Ausgabe `12345` stehen.

```sh
d=$(mktemp -d "$PWD/build/ati-XXXXXX")
cp -a build/sysroot "$d/root"
mkdir -p "$d/root/boot"
sed 's/^default=0/default=1/' sysroot/boot/boot.cfg > "$d/root/boot/boot.cfg"
clang -DPARTIAL -DPANEL -O2 -ffreestanding -fno-stack-protector -fno-pie \
  -mno-red-zone -I include -c tests/graphics/scroll.c -o "$d/panel.o"
ld.lld -T libs/stdlib/link.ld --oformat=binary "$d/panel.o" -o "$d/root/System/bin/panel"
build/buildsystem/mkimage --stage1 build/stage1.bin --stage2 build/stage2.bin \
  --kernel build/kernel/x86_64-anyos/release/anyos_kernel.elf --output "$d/test.img" \
  --image-size 4096 --sysroot "$d/root" --fs-start 128 --boot-cfg "$d/root/boot/boot.cfg" \
  --boot-logo kernel/src/graphics/boot_logo.bin --boot-font build/boot_font.bin >"$d/mkimage.log"
python3 tests/graphics/amd.py --image "$d/test.img" --output "$d/result"
rustc --edition 2021 -O --test tests/graphics/amd.rs -o "$d/addresses"
"$d/addresses"
```

Der automatisierte Gasttest läuft erst mit `-device ati-vga,model=rv100`,
dann mit Standard-VGA bei 1024×768. Im ATI-Gast identifizierte anyOS das
PCI-Gerät 1002:5159, 768 WC-Seiten ab 0xfd000000 und den Firmwarepfad.
Auf beiden Geräten meldete `gpuinfo --test` beim CPU-Test für 6.144
Primärstrahlen null Abweichungen. Das animierte Panel wartete je Bild
auf eine Bestätigung. Nach 180 Bildern stimmten alle 540.000
Client-Pixel überein. Die Abfrage der Compute-ABI v1 meldet auf dem RV100 die PCI-Kennung 1002:5159 und auf beiden Geräten keine nativen Rechenoperationen. Das Ausgabeverzeichnis enthält die seriellen
Protokolle und je drei Bildschirmaufnahmen.

Der separate Rust-Test prüft die Adressberechnung mit einem
simulierten 64-Bit-Framebuffer, Zeilenpadding und einer nur teilweise
belegten letzten Seite. Die NVIDIA-Probe läuft im Rust-Test ohne einen
einzigen PCI- oder MMIO-Zugriff. Die Test-Queue prüft Registrierung,
Eigentümerschaft, Größen, Ausfall eines Uploads, die Lebensdauer von
Gerätespeicher und den Abbau bei Prozessende. Der Test `live_firmware_scanout` aus
`tests/compositor_pixels.rs` überprüft 180 Updates, Cursorschreiben,
den Verzicht auf leere GPU-Befehle und die Rückkehr zur normalen
Benachrichtigung bei einem Wechsel der Speicherart.

## 2D-Befehle der ATI RV100

[amd_rv100.rs](../../kernel/src/drivers/gpu/amd_rv100.rs) akzeptiert
ausschließlich die PCI-Kennung 1002:5159 mit QEMU-Subsystem 1af4:1100,
passendem BAR0 und einem 32-Bit-Modus mit linearer Zeilenbreite. Der
Treiber prüft vor der ersten sichtbaren Ausgabe Füllung, überlappende
Kopie und alle 256 Kontrollpixel in einer freien Seite nach dem Scanout.
Bei fehlender Übereinstimmung bleibt der CPU-Pfad aktiv. Die Übertragung
verwendet die [Register von QEMU ATI](https://github.com/qemu/qemu/blob/v10.2.1/hw/display/ati.c)
und den [emulierten 2D-Block](https://github.com/qemu/qemu/blob/v10.2.1/hw/display/ati_2d.c).
Nur dieser besitzt hier das geprüfte, bei null beginnende VRAM-Layout.
Für physische Radeon-Karten ist diese Initialisierung ungeeignet.

Im folgenden Test ersetzt ein kleiner [Test-Compositor](amd_blit.c) auf
einer temporären Kopie des Systemabbilds den normalen Desktop. Er prüft die
Berechtigungen und das Befehlsformat über die regulären Systemaufrufe.
Die 2D-Befehle benutzen `SYS_GPU_COMMAND` mit Typ 2 und 3. Der Test
vergleicht alle 786.432 Pixel mit einer CPU-Referenz und prüft ungültige
Koordinaten, leere Flächen, Kopien mit Überlappung in beiden Achsen und
den unteren rechten Bildschirmrand.

```sh
python3 tests/graphics/amd_blit.py --output build/amd-blit
```

Messung mit QEMU 10.2.1, KVM, vier vCPUs und 2 GiB RAM. Alle Werte
sind TSC-Ticks pro Auftrag als Median aus sieben Wiederholungen nach
einem Aufwärmdurchlauf. Der Gerätepfad enthält den Systemaufruf. Die
CPU-Vergleiche verwenden dieselbe schreibkombinierende Abbildung der
Anzeige. Die letzte Spalte misst den zeilenweisen Upload der bereits
komponierten Fläche aus dem RAM wie beim Desktop ohne Rotation.

| Operation | Fläche | CPU in VRAM | Emulierte RV100 | RAM nach VRAM |
|---|---:|---:|---:|---:|
| Füllen | 64 × 16 | 6.536 | 106.898 | 10.277 |
| Kopieren | 64 × 16 | 30.100 | 106.941 | 10.277 |
| Füllen | 256 × 64 | 33.196 | 117.433 | 50.052 |
| Kopieren | 256 × 64 | 510.969 | 120.787 | 50.095 |
| Füllen | 1024 × 256 | 238.693 | 219.343 | 293.604 |
| Kopieren | 1024 × 256 | 7.336.015 | 229.534 | 254.431 |

Für kleine Flächen überwiegen die Kosten der Registerzugriffe. Der
Treiber behält den Zustand der Rasteroperation, des Pitches und der
Kopierrichtung bei. Die große Kopie ohne Überlappung nutzt die
Vorwärtsrichtung. Gegenüber dem RAM-Upload betrug der Zeitgewinn für
diese wiederholte große Kopie rund zehn Prozent. Der normale Desktop
setzt seinen RAM-Puffer weiter ein. Im separaten Desktop-Test dauerten
180 Bilder auf RV100 2.468 ms und auf Standard-VGA 2.477 ms. Kein Bild
dauerte länger als 20 ms. Daraus lässt sich keine allgemeine Aussage über
die Leistung einer physischen Grafikkarte ableiten.

## Native AMD-Compute-Befehle

[Der AMD-Treiber](../../drivers/gpu/amd/mod.rs) unterstützt die
[AMDHSA-Kerneldeskriptoren](https://llvm.org/docs/AMDGPUUsage.html)
für GFX 10.3.6 und 11.0.0. Die genaue IP-Version kommt vom Gerätemanager.
Die [AMD-IP-Tabelle](https://docs.kernel.org/gpu/amdgpu/amd-hardware-list-info.html)
ordnet beispielsweise Granite Ridge dem GFX-IP 10.3.6 zu.
Die [OpenCL-Quelle](../../drivers/gpu/amd/gemv.cl) enthält zwei feste
Projektionen für FP32 und das GGUF-Format Q8_0. Eine Workgroup umfasst
eine Wave mit 32 Ausgabewerten. Die letzte Wave prüft die Zeilenanzahl.

[grid.cl](../../drivers/gpu/amd/grid.cl) führt die vom Kernel geprüften
[Integerprogramme](compute.md) auf der GPU aus. Der Treiber lädt den
festen Maschinencode zusammen mit den Projektionsprogrammen hoch.
Die Anwendungsbefehle liegen als Daten im kohärenten Arbeitsbereich.
Pro Paket verarbeitet die Queue bis zu 131.072 Werte. Der globale Index
läuft über Paketgrenzen weiter.

`amd_fb::attach_compute` nimmt eine exklusiv bereitgestellte AQL-Queue an.
Die Gerätekennung muss mit der ausgewählten PCI-Funktion übereinstimmen.
Der Treiber legt pro Matrix einen schreibgeschützten Puffer an. Jeder
Aufruf erzeugt ein [64-Byte-Dispatch-Paket](https://github.com/ROCm/rocm-systems/blob/develop/projects/rocr-runtime/runtime/hsa-runtime/inc/hsa.h).
Er veröffentlicht den Header zuletzt und schreibt die Paketnummer an die
64-Bit-Doorbell. Das [Abschlusssignal](https://github.com/ROCm/rocm-systems/blob/develop/projects/rocr-runtime/runtime/hsa-runtime/inc/amd_hsa_signal.h)
steuert die Wiederverwendung des Arbeitsspeichers. Bei Fehler oder
Zeitüberschreitung muss der Gerätemanager DMA stoppen oder die Seiten
bis zum Abbau des Geräts reserviert halten. Die Queue meldet dann keine
Compute-Funktionen mehr. Bevor der Treiber sie überhaupt freigibt, müssen
beide Projektionen und ein Test mit 64 Integerwerten exakte Ergebnisse liefern.

## Glassy und GFX 10.3.6

Der Treiber lädt den [Glassy-Shader](../../drivers/gpu/amd/glass.cl) auf
eine eigene AQL-Queue. Vor der Freigabe prüft er das zurückgelesene
32 × 32-Bild. Die Hintergrundszene bleibt während des gesamten Auftrags
als schreibgeschützte Fläche verfügbar. Damit kann die Brechung auch
über eine Kachelgrenze hinweg auf die richtigen Pixel zugreifen.
Eine Kachel enthält bis zu 131.056 Pixel und 16 Parameterwörter.
Der Test mit 513 × 370 Pixeln prüft den Übergang zur zweiten Kachel
und die letzte unvollständige Wave.

Für Granite Ridge prüft der vorhandene Discovery-Pfad die GC-Version
und protokolliert die GOP-Zuordnung der PCI-Funktion. Die optionale
[MEC-Prüfung](../../drivers/gpu/amd/gfx1036.rs) liest die lokale
Firmware, validiert Header, Größe und SHA-256 und trennt Mikrocode und
Sprungtabelle. Das Staging erfolgt in einem privaten Sysroot.

```sh
python3 scripts/stage-gpu-firmware.py --vendor amd-compute --sysroot build/private-amd
```

Dieser Schritt startet die Firmware noch nicht. Die PSP-Authentifizierung,
die Speicherabbildungen der GPU und die Aktivierung der Queue stehen aus.

## Vorbereitung von GFX11-Geräten

[gfx11.rs](../../drivers/gpu/amd/gfx11.rs) bereitet Daten für einen
inaktiven Gerätekontext vor. Freigabe und Hardwarestart bleiben getrennt.

- Der RS64-Parser prüft das [GFX-Firmwareformat 2.0](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/amdgpu_ucode.h)
  für IP 11.0. Der Test las die lokalen Dateien MEC 2680, ME 2470 und PFP
  2640 und trennte Anweisungen und Daten. Alle drei CRC32-Werte ab Byte
  32 stimmten. Manipulierte Testkopien und verkürzte Dateien wurden
  abgewiesen. Die CRC prüft die Daten auf Übertragungsfehler. Für die
  Authentifizierung benötigt der Treiber den AMD Platform Security Processor.
- `Tables::build` erzeugt vierstufige Tabellen mit 4-KiB-Seiten und je
  512 Einträgen für zusammenhängende IOVA-Bereiche im Systemspeicher.
  Es gelten die [GPUVM-Seitenattribute](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/amdgpu_vm.h)
  und die [GMC-11-Speichertypen](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/gmc_v11_0.c).
  Die Konfiguration erfordert GCVM-Tiefe 3, Blockgröße 0 im Register
  und deaktiviertes Translate Further. Der Test prüft die 512-GiB-Grenze,
  überlappende DMA-Adressen und die Rechte für RX-Code, schreibgeschützte
  Gewichte und kohärente RW-Daten. Kein Datenpuffer darf ausführbar sein.
- `Placement::descriptor` prüft Ring, Zeiger, EOP-Puffer und Arbeitsbereich
  gegen diese Tabellen und baut ein [GFX11-MQD mit 512 Wörtern](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/include/v11_structs.h).
  Die [AQL-Felder](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdkfd/kfd_mqd_manager_v11.c)
  beziehen sich auf einen exklusiven Kontext ohne CWSR. Queue und Doorbell
  bleiben deaktiviert.

## Offline-Tests ohne physische GPU

LLVM 21.1.8 mit AMDGPU-Backend und LLD erzeugten die sechs Binärdateien.
`--check` vergleicht den Build bytegenau. Andere LLVM-Versionen können
abweichende Maschinencodes erzeugen. Das reguläre System benötigt keinen
OpenCL-Compiler. Alle Tests laufen ohne Zugriff auf Grafikgeräte.

```sh
python3 drivers/gpu/amd/codegen.py --check
d=$(mktemp -d)
git clone https://github.com/Qazalin/remu "$d/remu"
git -C "$d/remu" checkout 043fe6297065a3c3ec202f1cffda3eff8d5d0e7f
(cd "$d/remu" && cargo build --locked --release)
export LD_LIBRARY_PATH="$d/remu/target/release"
rustc --edition 2021 -O --cfg remu --test tests/graphics/amd.rs \
    -L "$LD_LIBRARY_PATH" -o "$d/amd-isa"
"$d/amd-isa" --nocapture --test-threads=1
```

Optional lassen sich lokal installierte Firmwaredateien in einem
temporären Verzeichnis prüfen. Der Test benötigt die unkomprimierten
Binärdateien. Es wird keine Firmware in das anyOS-Abbild kopiert.

```sh
export ANYOS_AMD_FIRMWARE="$d"
export ANYOS_AMD_MEC="$d/gc_10_3_6_mec.bin"
zstd -qd -c /lib/firmware/amdgpu/gc_10_3_6_mec.bin.zst >"$ANYOS_AMD_MEC"
for fw in mec me pfp; do
    name="gc_11_0_0_${fw}.bin"
    zstd -qd -c "/lib/firmware/amdgpu/$name.zst" >"$d/$name"
done
"$d/amd-isa" --include-ignored --nocapture --test-threads=1
```

Alle 24 Tests einschließlich beider Firmwareprüfungen bestanden. Das [Testgerät](amd_aql.rs)
bildet nur Speicher, Ringkonsument, Doorbell und Signale in Prozessspeicher
nach. [Remu](https://github.com/Qazalin/remu) führt die echten GFX1100-
Instruktionen aus dem vom AQL-Paket adressierten Kernel aus. 80 Aufträge
einschließlich Ringumlauf lieferten exakt die 8.948 erwarteten FP32- und
Q8_0-Ausgabewerte sowie 131.198 geprüfte Integerwerte. Der längere
Integerlauf umfasst zwei Pakete und eine unvollständige letzte Wave. Zu den geprüften Formen gehören wie beim VirGL-Test
37 × 384 und 4.104 × 288. Ein simulierter Stillstand entzog die Fähigkeiten.
GFX1036 wurde kompiliert und auf sein Binärformat geprüft. Remu führt
diese Generation nicht aus.

## Grenzen im laufenden System

Die physische AMD-Inbetriebnahme ist offen. Der Gerätemanager muss die
IP-Blöcke ermitteln, Firmware über den PSP authentifizieren und starten,
die IOMMU konfigurieren, Seiten reservieren, VMID und TLB verwalten,
Fehler überwachen und eine Queue aus dem MQD aktivieren. Noch stellt
kein physischer Treiber ein solches `AqlLease` bereit. Daher verwendet
anyOS auf physischen AMD-Geräten weiterhin den Firmware-Framebuffer und
die CPU-Inferenz. Für natives 3D fehlen zusätzliche GFX-Befehle und
Shader-Übersetzung. Die Ergebnisse von VirGL, RV100 und Remu belegen
weder physische RDNA-Ausführung noch eine bestimmte Inferenzleistung.
