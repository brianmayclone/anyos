# Firmware-Anzeige für AMD/ATI und NVIDIA auf x86-64

## Grafikerkennung ohne Videoencoder

Der [Tabellenleser](../../drivers/gpu/amd/vcn/discovery.rs) prüft
Gesamtlänge und Prüfsummen, 32- und 64-Bit-Einträge, die Zuordnung zu
einem Die und die Abschaltliste. Die drei erforderlichen Blöcke sind GC,
MP0 und MMHUB. Ein deaktivierter Videoencoder verhindert den Test nicht.
Die Tabellen liefern Diagnoseinformationen. Keine Registeradresse aus einer
Tabelle erteilt dem Treiber Zugriff auf die Hardware. Die Position der
[Erkennungstabelle](https://github.com/torvalds/linux/blob/v6.15/drivers/gpu/drm/amd/amdgpu/amdgpu_discovery.c#L269-L306)
bezieht sich auf das Ende des konfigurierten Speichers. Geräte mit einer
ausschließlich im System-RAM abgelegten Tabelle benötigen einen eigenen
ACPI-Pfad.

Die GFX11-Deskriptorprüfung bindet das Ergebnis an PCI-Adresse, Revision
und GC-Version. Bei einem anderen Gerät, falscher IP, beschädigten Tabellen
oder nicht passenden Speicherrechten wird kein Deskriptor erstellt.
Die Tests lesen synthetische Tabellen. Ein zusätzlicher Vergleich mit den
unter Linux exportierten Blöcken von Granite Ridge ergab GC 10.3.6,
MP0 13.0.5 und MMHUB 2.4.1. Die eigentliche MMIO-Abfrage unter anyOS
bleibt auf realer Hardware zu prüfen.

## RDNA 1 bis 4

Der [Treiber](../../drivers/gpu/amd/radeon.rs) unterscheidet die PCI-Familie
von der Grafik-IP des Warteschlangenbesitzers. Nur eine passende Kombination
darf Programme hochladen. Bei Navi 32 etwa entspricht GC 11.0.3 dem LLVM-Ziel
`gfx1101`. Die [GC-Zuordnung](https://github.com/torvalds/linux/blob/v6.15/drivers/gpu/drm/amd/amdkfd/kfd_device.c#L369-L471)
und [AMDs Prozessorübersicht](https://rocm.docs.amd.com/en/docs-7.2.2/reference/gpu-arch-specs.html)
beschreiben die beiden Nummernsysteme.

| Beispiele | GC | LLVM-Ziel |
|---|---|---|
| RX 5600 XT, 5700 XT | 10.1.0 | gfx1010 |
| Pro 5600M | 10.1.2 | gfx1011 |
| RX 5500M | 10.1.1 | gfx1012 |
| RX 6900 XT | 10.3.0 | gfx1030 |
| RX 6700 XT, 6800M | 10.3.2 | gfx1031 |
| RX 6600 XT, 6600M | 10.3.4 | gfx1032 |
| RX 6500 XT | 10.3.5 | gfx1034 |
| 680M | 10.3.3 | gfx1035 |
| Raphael, Granite Ridge | 10.3.6 | gfx1036 |
| RX 7900 XT, XTX, 7900M | 11.0.0 | gfx1100 |
| RX 7700 XT, 7800 XT | 11.0.3 | gfx1101 |
| RX 7600, 7600M | 11.0.2 | gfx1102 |
| Phoenix, Phoenix 2 | 11.0.1, 11.0.4 | gfx1103 |
| 880M, 890M | 11.5.0 | gfx1150 |
| 8050S, 8060S | 11.5.1 | gfx1151 |
| 840M, 860M | 11.5.2 | gfx1152 |
| RX 9060 XT | 12.0.0 | gfx1200 |
| RX 9070 XT | 12.0.1 | gfx1201 |

`python3 drivers/gpu/amd/codegen.py --check` baut GEMV, Grid und Glassy
für jedes der 18 Ziele. Nur wenn Deskriptoren und Maschinencode
bytegenau übereinstimmen, teilen sich mehrere Ziele eine Datei. LLVM 21
bestand alle 54 Vergleiche. Die [Tests](amd_aql.rs) prüfen zusätzlich
die Gerätezuordnung, den hochgeladenen Shader und die Rücknahme bei
ausbleibender Antwort. Remu führt nur den gfx1100-Pfad aus.
Die anderen Prüfungen simulieren Speicher und Warteschlange.
Der Code setzt für jedes Gerät eine vom Treiber isolierte und eingerichtete
Warteschlange voraus. Das Bereitstellen der Firmware und das Starten der
Warteschlange auf den neuen Geräten stehen aus.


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

### Firmware und geschützter Start

Für Granite Ridge prüft der Treiber die GC-Registersegmente, SDMA 5.2.6
und die Zuordnung des GOP-Displays zur PCI-Funktion. Das Profil
`amd-compute` kopiert das Inhaltsverzeichnis für MP0 13.0.5 und die
sechs lokalen Firmwarepakete für SDMA, CE, PFP, ME, MEC und RLC
in ein privates Sysroot. Jede Datei muss zu Größe und SHA-256 des
getesteten Pakets passen. Firmwaredateien bleiben außerhalb des Repos.

```sh
python3 scripts/stage-gpu-firmware.py --vendor amd-compute --sysroot build/private-amd
```

Der [Firmware-Lader](../../drivers/gpu/amd/vcn/gc.rs) zerlegt die
RLC-Datei gemäß dem [Headerformat 2.2](https://github.com/torvalds/linux/blob/v6.14/drivers/gpu/drm/amd/amdgpu/amdgpu_ucode.h)
in sechs Teile. Für die verwendete MEC 1 trennt er die Sprungtabelle
ab. Der [Autoload-Pfad](https://github.com/torvalds/linux/blob/v6.14/drivers/gpu/drm/amd/amdgpu/amdgpu_psp.c)
erhält ausschließlich den MEC-Befehlsteil. Der RAM-Test `gpu=stage`
bereitet alle elf Abschnitte mit insgesamt 1.267.456 Byte Nutzdaten vor.
Zusätzlich initialisiert er den Glassy-Code und 64 ungültige AQL-Pakete
in einem 6.447.104 Byte großen Puffer. Er veröffentlicht keine
Geräteadressen. Die optionale Compute-Diagnose läuft unabhängig vom
Ergebnis der VCN-Prüfung. Bei beschädigter Compute-Firmware meldet
das Bootprotokoll `AMD AQL: CPU staging unavailable`. Die separaten
Video-Prüfungen können weiterhin erfolgreich sein.

Nur der exklusive Gerätebesitzer kann den [physischen Ladepfad](../../kernel/src/drivers/gpu/amd_fb/boot.rs)
aufrufen. Grafik und Video nutzen dieselbe VRAM-Reservierung und denselben
PSP-Ring. Ein zweiter Start ist während der Reservierung gesperrt. Die
[GPCOM-Befehle](https://github.com/torvalds/linux/blob/v6.14/drivers/gpu/drm/amd/amdgpu/psp_gfx_if.h)
laden zuerst die TOC und richten den geschützten Speicherbereich TMR ein.
Elf `LOAD_IP_FW`-Aufträge folgen. Der Treiber prüft jede Antwort auf
Status, Befehlskennung, Zieladresse und Überlappungen. Auf
`AUTOLOAD_RLC` muss eine neue Fertigmeldung des RLC folgen und
`CP_STAT` muss null sein. Erst dann erhält der Besitzer einen Nachweis
für die aktuelle PCI-Funktion und Reset-Generation.

Der [Transporttest](amd_vcn/gc.rs) prüft diese 14 Befehle mit lokalen
Firmwaredateien und simulierten Rückmeldungen. Er verwirft unter anderem
falsche Zieladressen, alte Fertigmeldungen, beschädigte Dateien und einen
dauerhaft beschäftigten Befehlsprozessor.

```sh
rustc --edition 2021 -O --test tests/graphics/amd_vcn.rs -o build/amd-vcn
zstd -dc /lib/firmware/amdgpu/vcn_3_1_2.bin.zst | build/amd-vcn --include-ignored --test-threads=1
```

### Gerätebesitz und DMA

Die [Geräteanbindung](../../kernel/src/drivers/gpu/amd_fb/compute.rs)
vergleicht PCI-ID, Bus, Slot, Funktion, Revision, GOP-Besitz und
IP-Discovery. Für die GC-Register nutzt sie drei zuvor geprüfte
MMIO-Seiten in BAR5. Sie verlangt eine bereits authentifizierte,
laufende MEC, einen aktiven Leistungszustand, konfigurierte SH-Register,
VM0 und eine funktionierende Fehlerbehandlung per Interrupt. Die
[gemeinsame AMD-Vi-Anbindung](../amdvi.md) trennt die frühe Übernahme
des Controllers von der späteren Freigabe der GPU. Die Gerätefunktion
bleibt beim Einlesen der Firmware gesperrt.

| Schritt | Aufgabe |
| --- | --- |
| `Lease::take` | Vor dem Start anderer Treiber die PCIe-Gruppe und den bestätigten Gerätestillstand prüfen und die GPU sperren. |
| `QueueOwner::claim` | Für die reservierte IOVA-Spanne VM0-Platz und Doorbell sichern. |
| `Lease::map` | Die fünf RAM-Bereiche mit 4-KiB-Seiten abbilden und physische Aliase abweisen. |
| `Lease::commit` | Übersetzung veröffentlichen, Invalidierung bestätigen und Bus-Mastering freigeben. |
| `QueueOwner::activate` | Die MQD-Seite in der privilegierten VM0 einrichten. |
| `QueueOwner::stop` und `Lease::retire` | DMA anhalten, den VMID zurücknehmen, Bus-Mastering sperren und die Geräteabbildungen zurücknehmen. Bei unklarem Status bleiben die Seiten bis zum Reset reserviert. |

CPU-Zeiger, physische RAM-Adressen, IOVA und GPU-VA sind getrennte Größen.
AMD reserviert zusätzlich einen 64-Bit-Doorbell-Eintrag, den GRBM-Selektor,
VMID 8, Invalidierungs-Engine 16 und MEC 1, Pipe 1, Queue 0.

### Start der Hardware-Queue

Die [Implementierung](../../drivers/gpu/amd/gfx1036/queue.rs) trennt fünf
DMA-Bereiche. Ring, Zähler, EOP und Arbeitsfläche sind schreibbar.
Der Shader ist in GCVM ausführbar, das Szenenbild nur lesbar. Dazwischen
bleiben zwei Seiten ungemappt. Die MQD-Seite und die vierstufigen
Seitentabellen liegen außerhalb der Shader-VM. Der Treiber prüft die
Invalidierungsbestätigung und schreibt die 56 HQD-Register aus dem
[v10-MQD](https://github.com/torvalds/linux/blob/v6.14/drivers/gpu/drm/amd/include/v10_structs.h).
Erst danach folgen [Doorbell, EOP-Fetcher und Aktivierung](https://github.com/torvalds/linux/blob/v6.14/drivers/gpu/drm/amd/amdgpu/amdgpu_amdkfd_gfx_v10_3.c).
Ein erfolgreicher Start liefert ein `AqlLease` für den verpflichtenden
Glassy-Bildtest. Bei der Freigabe wartet der Treiber auf die letzte
Speicherreferenz und prüft erneut, ob die Queue noch ihm gehört.

Die [Registertests](amd_gfx1036.rs) simulieren das Gerät. Sie prüfen
Seitentabellen und DMA-Rechte, belegte und neu zugewiesene Slots,
veraltete Bestätigungen, fehlende Registerrückmeldungen, das vollständige
Leeren der Queue und die Quarantäne nach einem Fehler.

## Vorbereitung von RDNA 2

Der [Treiber](../../drivers/gpu/amd/gfx1036.rs) prüft für den ersten
MEC die zum GC-Block passende [Firmwaredatei](https://codebrowser.dev/linux/linux/drivers/gpu/drm/amd/amdgpu/gfx_v10_0.c.html).
Ein gleich großes Fremdimage derselben Generation wird verworfen.

| Gerät | GC-Version | Datei unter `/System/Drivers/amdgpu/` |
| --- | --- | --- |
| Navi 21, etwa RX 6900 XT | 10.3.0 | `sienna_cichlid_mec.bin` |
| Navi 22 | 10.3.2 | `navy_flounder_mec.bin` |
| Rembrandt | 10.3.3 | `yellow_carp_mec.bin` |
| Navi 23 | 10.3.4 | `dimgrey_cavefish_mec.bin` |
| Navi 24 | 10.3.5 | `beige_goby_mec.bin` |
| Raphael und Granite Ridge | 10.3.6 | `gc_10_3_6_mec.bin` |

Auf den sechs getesteten GC-Versionen bereitet der [Queue-Code](../../drivers/gpu/amd/gfx1036/queue.rs)
im Arbeitsspeicher den [v10-MQD](https://codebrowser.dev/linux/linux/drivers/gpu/drm/amd/amdkfd/kfd_mqd_manager_v10.c.html)
mit vier Shader-Masken und 0x53 vorzuladenden Wörtern vor. Für die
Geräteprüfung bleiben Doorbell und Queue ausgeschaltet. Der
Registerzugriff für Granite Ridge bleibt auf PCI `1002:13c0` begrenzt.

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

- `prepare_glass` schreibt bei gültiger Zuweisung den inaktiven MQD,
  die GCVM-Tabellen, 64 ungültige Slots und das geprüfte Shaderprogramm
  in einen privaten Puffer. Die [Aufteilung](../../drivers/gpu/amd/glass_queue.rs)
  ist dieselbe wie für Granite Ridge. Zwei Schutzseiten bleiben im IOMMU
  und in der GCVM ausgespart. Der MQD und die Seitentabellen bleiben
  außerhalb des Shader-Adressraums.
- Der Speichertest prüft Navi 31, Navi 32, Strix Point und Strix Halo.
  Ein fremdes Gerät, VMID 7 oder eine im Puffer liegende Doorbell lassen
  den Puffer unverändert. Ein Hardwarestart benötigt weiterhin die
  Firmware-Authentifizierung, einen exklusiven MES-Kontext, tatsächlich
  installierte DMA-Zuordnungen und ein geprüftes Ergebnis vom Gerät.

### MES-Scheduler

Der [Treiber](../../drivers/gpu/amd/gfx11/mes.rs) baut für GC11 die
Nachrichten zum Einrichten und Entfernen einer AQL-Queue. Jeder Auftrag
enthält zwei Frames mit je 64 Wörtern. Die Rückmeldung gilt nur für die
erwartete Sequenz und eine bestätigte erste Nachricht. Im
[MES-Format](https://codebrowser.dev/linux/linux/drivers/gpu/drm/amd/include/mes_v11_api_def.h.html)
liegen die Rückmeldungen ab Wort 37 (Hinzufügen), 5 (Entfernen) und 2
(Status). Diese Positionen sowie die Flags wurden separat mit einem
C-Programm gegen den AMD-Header aus Linux 6.17 geprüft.

Die [Scheduler-Version](https://codebrowser.dev/linux/linux/drivers/gpu/drm/amd/amdgpu/mes_v11_0.c.html)
bestimmt die Adresse des Schreibzeigers. API 1 erhält die virtuelle
Queue-Adresse. Für API 2 ist eine separate, vom Treiber gehaltene
Abbildung der Zählerseite in VM0 erforderlich. Andere Versionen bleiben
gesperrt. Die [Zeitscheiben](https://codebrowser.dev/linux/linux/drivers/gpu/drm/amd/amdkfd/kfd_device_queue_manager.c.html)
betragen 10 ms für den Prozess und 1 ms für die Queue-Gruppe.
Die Tests prüfen den Nachrichteninhalt ohne Ringübertragung an ein Gerät.

### Prüfung der GC11-Firmware

Der [Treiber](../../drivers/gpu/amd/gfx11/firmware.rs) ordnet der erkannten
GC-Version drei getrennte Dateien zu. MEC verwendet auf Navi 31 bis 33
das [RS64-Format](https://codebrowser.dev/linux/linux/drivers/gpu/drm/amd/amdgpu/amdgpu_ucode.h.html).
Phoenix, Phoenix 2, Strix Point, Strix Halo und Krackan verwenden das
Format 1 mit einer Sprungtabelle in 32-Bit-Wörtern. Die beiden
[MES-Pipelines](https://codebrowser.dev/linux/linux/drivers/gpu/drm/amd/amdgpu/amdgpu_mes.c.html)
verwenden Byte-Offsets und getrennte Instruktions- und Datenbereiche.

Der Test verwendet die unkomprimierten Dateien aus linux-firmware
`217ca6e4` (Ubuntu `20260319.git217ca6e4.1ubuntu`). Er prüft für acht
GC-Versionen alle 24 Dateien auf Größe, SHA-256, Header und CRC. Eine
vertauschte, gekürzte oder veränderte Datei wird verworfen. Bei
`gc_11_0_2_mes1.bin` fehlt im Summenfeld des Headers ein Umfang von
512 Byte. Nur für diese konkrete SHA-256-Prüfsumme akzeptiert der Treiber
diese Abweichung. Die Längen beider Abschnitte müssen weiterhin exakt
bis zum Dateiende reichen. Die PSP-Authentifizierung bleibt erforderlich.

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
for family in sienna_cichlid navy_flounder yellow_carp dimgrey_cavefish beige_goby; do
    name="${family}_mec.bin"
    zstd -qd -c "$(realpath "/lib/firmware/amdgpu/$name.zst")" >"$d/$name"
done
for gc in 0_0 0_1 0_2 0_3 0_4 5_0 5_1 5_2; do
    for fw in mec mes_2 mes1; do
        name="gc_11_${gc}_${fw}.bin"
        zstd -qd -c "$(realpath "/lib/firmware/amdgpu/$name.zst")" >"$d/$name"
    done
done
for fw in me pfp; do
    name="gc_11_0_0_${fw}.bin"
    zstd -qd -c "/lib/firmware/amdgpu/$name.zst" >"$d/$name"
done
"$d/amd-isa" --include-ignored --nocapture --test-threads=1
```

Alle 58 Tests einschließlich der vier Firmwareprüfungen bestanden. Das [Testgerät](amd_aql.rs)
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

Die physische AMD-Inbetriebnahme ist offen. Die AMD-Vi-Domäne ist im Treiber
angebunden. Die Plattform muss vor dem Start der übrigen Treiber die
Freigabe durch die Firmware und den Stillstand aller DMA-Geräte bestätigen.
Es fehlen außerdem die Freigabe durch den Besitzer der Stromversorgung
und Interrupts, die MEC-Inbetriebnahme nach RLC-Autoload, die SH-Konfiguration
sowie die Bereitstellung von VM0 und Doorbell. Daher ruft die normale
PCI-Erkennung den physischen Firmware- und Queue-Start noch nicht auf. anyOS verwendet auf dieser Hardware weiter den
Firmware-Framebuffer und CPU-Inferenz. Für natives 3D fehlen zusätzliche GFX-Befehle und
Shader-Übersetzung. Die Ergebnisse von VirGL, RV100 und Remu belegen
weder physische RDNA-Ausführung noch eine bestimmte Inferenzleistung.
