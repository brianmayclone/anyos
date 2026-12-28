# NVIDIA in anyOS auf x86-64

## Welcher Treiber wurde geprüft?

- **Nouveau** aus Linux 6.14 liegt in anyOS 0.6.7867 als
  [nouveau.mod](../../docs/gpu-initialisierung.md#nvidia-mit-dem-treiber-nouveau)
  ohne Firmware im System. Es bleibt beim normalen Start ausgeschaltet.
  Das Startmenü bietet es in dieser Version nicht an.
- **NVIDIAs offene Kernelmodule** ergeben mit dem
  [separaten Bauskript](../../scripts/build_nvidia_module.sh) die Datei
  `nvidia.mod`. Sie fehlt im Abbild von 0.6.7867. Der Kernelparameter
  [gpu=nvidia-open](../../kernel/src/drivers/module.rs) wählt dieses Modul.
  Die [Bildschirmprobe](nvidia_picture.sh) verwendet einen nachgebildeten Anzeigekern.
- **Der native Blackwell-Code** in [mod.rs](../../drivers/gpu/nvidia/mod.rs)
  bereitet Rechenaufträge vor. Die folgenden CUDA-Messungen auf einer
  GeForce RTX 5090 liefen unter Linux auf dem Host.

## Nouveau in der VM (#2180)

| anyOS | Gerät | Beobachtung |
| --- | --- | --- |
| 0.6.7866 (`0840f15c69`) | Keine NVIDIA-Karte | Laden und Freigabe gelangen. |
| 0.6.7866 (`0840f15c69`) | GTX 1080, 10DE:1B80 | Nouveau gab beim Start des nicht antwortenden Modells `-19` zurück. Der Kernel lief weiter. |
| 0.6.7900 (`22acbee0c433`) | RTX 4000 SFF Ada, 10DE:27B0 | Der [Modelltest](nouveau.md) ergab `-19` für das Gerät und `0` für die Modulinitialisierung. LinuxKPI gab die Geräte frei. |

Die VM-Proben belegen die Fehlerbehandlung. Firmwarestart, Bildausgabe
und 3D mit Nouveau auf einer physischen Karte sind offen.

## Blackwell und die GeForce RTX 5090

| Ausführung | Beobachtung |
|---|---|
| Linux-Host, geteilte GeForce RTX 5090 | Der CUDA-Treiber führte den neuen Shader aus. FP32 mit 5 × 33 und Q8_0 mit 5 × 64 ergaben je fünf exakte CPU-Vergleichswerte. Alle sechs Randwächter blieben unverändert. |
| CPU-Test der anyOS-Warteschlange | 18 aufgezeichnete Starts, 141 korrekte Zeilen bei Interpretation der disassemblierten Instruktionen. Elf Rust-Tests einschließlich Glassy bestanden. |
| Original-Firmware GB202 570.144 auf der Festplatte | 14 Offline-Tests bestanden. Sie prüfen unter anderem SHA-256, Radix3, Startparameter, Speicherfreigabe und FSP-Protokollfehler mit synthetischen Adressen und Registerantworten. |
| R570.144 und NVENC im Speichermodell | 15 Tests bestanden. Dazu gehören die Erzeugung und Freigabe privater Grafikobjekte, das Binden von Pufferadressen und der Umgang mit abgewiesenen oder abweichenden Zuordnungen. |
| Glassy, geteilte GeForce RTX 5090 unter Linux | Der SM120-Shader bestand die Pixelprobe und zehn weitere Bilder mit zwei ungeraden Fenstergrößen. |
| Nativer NVIDIA-Treiber in anyOS | Firmware-Framebuffer. Für den Kanalaufbau fehlt ein aktiver GSP-RM mit privatem Grafikadressraum. Der Treiber meldet deshalb beim Start keine Shaderfähigkeit. |

Die Messung auf der RTX verwendete den normalen CUDA-Treiber des Hosts im
vorhandenen Modus 0. Sie liefert keine FPS- oder Durchsatzaussage. Weder
der GPFIFO-Pfad von anyOS noch das Laden der Firmware wurden dabei auf der
physischen Karte ausgeführt. Beim Teilen mit einem laufenden Host verbleibt
die Kontrolle der Karte beim Host. Der Gast kann über VirGL zeichnen.

## Aufbau des Compute-Treibers

[gemv.ptx](../../drivers/gpu/nvidia/gemv.ptx) verarbeitet vier Zeilen pro
Threadblock. Ein Warp reduziert eine Zeile. Q8_0 verwendet je 32 vorzeichenbehaftete
Bytes und einen FP16-Faktor. Das vorassemblierte Programm umfasst 1.408 Byte
mit 18 Registern und ohne Stack oder Spills. Die
[CUDA-Zielarchitektur](https://developer.nvidia.com/cuda/gpus) ist SM 12.0.
Die [Hardwareversion in GR_INFO](https://github.com/tinygrad/tinygrad/blob/master/tinygrad/runtime/ops_nv.py)
ist 0x0a04, im QMD entsprechend 0xa4.

[launch.rs](../../drivers/gpu/nvidia/launch.rs) baut den
[QMD 5.0](https://github.com/NVIDIA/open-gpu-doc/blob/master/classes/compute/clcec0qmd.h)
und die [CEC0-Methoden](https://github.com/NVIDIA/open-gpu-doc/blob/master/classes/compute/clcec0.h)
für [C96F](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/main/src/common/sdk/nvidia/inc/class/clc96f.h).
Der [Treiber](../../drivers/gpu/nvidia/mod.rs) schreibt eine private
Ringposition, GP_PUT und das zugewiesene Doorbell-Token. Die Abschlussmeldung
muss die richtige Sequenz enthalten. Fehler im Notifier oder ein Timeout
sperren den Kanal. Vor der Wiederverwendung des Speichers muss der
Ressourcenverwalter ausstehendes DMA stoppen oder die Seiten gesperrt halten.

Der [Anschluss an den Kernel](../../kernel/src/drivers/gpu/nvidia_fb.rs)
setzt eine reservierte **Warteschlange** voraus. Andere Kontexte können die
GPU gleichzeitig verwenden. Vor der Freigabe über Syscall 520 müssen
Gerät und Funktion übereinstimmen und zwei Projektionen richtige Werte liefern.
Für GEMV fehlt noch die Bereitstellung eines aktiven Kanals mit Gewichtsspeicher.

## Glassy auf GB202

[Der Übersetzer](nvidia_glass.py) übernimmt die optischen Berechnungen aus
[glass.frag](../../system/compositor/compositor/src/glass.frag) und verwendet
[glass.cu](../../drivers/gpu/nvidia/glass.cu) für die bilineare Abtastung und
den Zugriff auf drei getrennte ARGB-Flächen. Der vorübersetzte Shader für
SM 12.0 umfasst 14.464 Byte und verwendet 40 Register. Jede Gruppe mit
128 Threads berechnet bis zu 128 Pixel. Die letzte Gruppe prüft die Bildgrenze.
Die beiden Eingaben, das Ergebnis und der Programmcode liegen in einem
privaten Arbeitsbereich des Grafikkanals. Der Treiber übernimmt das Ergebnis
erst nach dem passenden Abschlusswort und der Prüfung aller Alphawerte.

[Der Kanalaufbau](../../drivers/gpu/nvidia/channel.rs) setzt einen laufenden
R570.144-Ressourcenmanager mit einem eigenen Client, einer leeren Grafikgruppe
und fest gebundenem Speicher voraus. Er prüft die gemeldeten Klassen, fordert
den [C96F-Kanal](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/common/sdk/nvidia/inc/alloc/alloc_channel.h)
und das CEC0-Objekt an, liest das
[Übermittlungstoken](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/common/sdk/nvidia/inc/ctrl/ctrlc36f.h)
und aktiviert die [Kanalgruppe](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/common/sdk/nvidia/inc/ctrl/ctrla06c.h).
Der Treiber gibt die Objekte in umgekehrter Reihenfolge frei. Bei einem
unklaren Abschluss muss der Besitzer die Speicherbereiche bis zum
nachgewiesenen DMA-Stillstand sperren.

Vor der Übergabe an den Compositor muss der [Treiber](../../drivers/gpu/nvidia/glass.rs)
auf seinem eigenen Kanal die 32 × 32 große Pixelprobe bestehen. Im separaten
CUDA-Test betrug der Blauwert in der Mitte 132, oben 83 und unten 203.
Bei 641 × 97 sowie 533 × 79 Pixeln änderten sich die erwarteten Farbkanäle
mit Zeigerposition, Bewegung, Erscheinungsbild und Linsenstärke. Die
Wächterpixel beiderseits des Ziels blieben unverändert. Die Ausführung mit
dem anyOS-Treiber auf der physischen Karte steht noch aus.

## Geräteinitialisierung

Der [PCI-Startpfad](../../kernel/src/drivers/gpu/video/probe.rs) prüft
nach dem Einhängen des Dateisystems Geräteklasse, PCI-ID `10de:2b85` und
Chipkennung `0x1b2` aus `PMC_BOOT_0`. Der [GB202-Treiber](../../kernel/src/drivers/gpu/nvidia_fb/bootstrap.rs)
erwartet die entpackten Dateien `fmc-570.144.bin`, `bootloader-570.144.bin`
und `gsp-570.144.bin` unter `/System/Drivers/nvidia/gb202/gsp/`. Das
[Installationsskript](../../scripts/stage-gpu-firmware.py) übernimmt sie
optional aus einer lokalen Installation. Das Repository enthält keine dieser Dateien.

| Bootparameter | Verhalten bei GB202 |
|---|---|
| Ohne `gpu=` | Liest bei bestätigtem Chip Firmwareheader und FMC-CRC. `IMAGE_OK` allein bestätigt diese Erkennung. Sie liest weniger als 2 KiB der großen RM-Datei. |
| `gpu=stage` | Prüft und kopiert die vollständige Firmware in Kernel-Speicher. Funktioniert auch ohne PCI-Gerät. Die GPU erhält keine Adressen. Das Bootprotokoll meldet `GPU-STAGE nvidia` und prüft die Freigabe der Seiten. |
| `gpu=nvidia` | Erlaubt die FSP-Abfrage bei genau einem passenden, bestätigten Gerät mit zugehörigem GOP-Framebuffer. Die vollständige Speicherprüfung läuft auch bei fehlgeschlagener Abfrage. |

### FSP und Zustand des GSP

[fsp.rs](../../drivers/gpu/nvidia/fsp.rs) wartet auf den Wert `0xff` im
[GB202-Startregister](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/src/kernel/gpu/fsp/arch/blackwell/kern_fsp_gb202.c).
Er liest die [Speichergröße in MiB](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/fb/ga102.c)
über die auch für [GB202](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/fb/gb202.c)
definierte Abfrage. Ein gesetztes [WPR2](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/src/kernel/gpu/gsp/arch/turing/kernel_gsp_tu102.c),
laufende Speicherbereinigung, ein aktiver [RISC-V-Kern](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/src/kernel/gpu/falcon/arch/ampere/kernel_falcon_ga102.c)
oder belegte Warteschlangen führen zu `IN_USE`. Bei gesperrtem GSP oder
aktivem Reset bleibt das RISC-V-Steuerregister unangetastet.

Bei freiem RM-Port fragt der Treiber mit [CAPS_QUERY](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/src/kernel/gpu/fsp/arch/blackwell/kern_fsp_gb100.c)
die Verfügbarkeit des Befehls `CLOCK_BOOST` ab. Der Takt bleibt unverändert.
Nur die [EMEM-Schnittstelle](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/src/kernel/gpu/fsp/arch/hopper/kern_fsp_gh100.c)
wird beschrieben. Die Wartezeiten sind auf 5.000 Abfragen beim Start und
1.000 Abfragen für die Antwort mit je maximal etwa einer Millisekunde Pause
begrenzt. `FSP_READY` setzt eine passende Antwort voraus. Eine gültige
Negativantwort zum Taktbefehl zeigt ebenfalls einen funktionsfähigen FSP.
Eine fremde Antwort bleibt unbestätigt.

### Firmware im Arbeitsspeicher

[gsp.rs](../../drivers/gpu/nvidia/gsp.rs) prüft die
[GB20x-Abschnitte](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/gsp/gb202.c)
und den [FMC-Container](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/gsp/gh100.c).
[stage.rs](../../drivers/gpu/nvidia/stage.rs) übernimmt die 63.541.248 Byte
von `.fwimage` in 970 Blöcken von höchstens 64 KiB und erstellt für 15.513
Datenseiten 33 [Radix3-Tabellenseiten](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/gsp/rm/r535/gsp.c).
Die SHA-256-Prüfung umfasst alle drei vollständigen Dateien. Sie verwendet
die bereits kopierten Daten und liest nur die Lücken nach. Eine Abweichung
verhindert `IMAGE_OK` und `DMA_STAGED`.

Der Treiber legt [LibOS-Regionen](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/common/uproc/os/common/include/libos_init_args.h)
für `LOGINIT`, `LOGINTR`, `LOGRM` und `RMARGS`, je 256 KiB für Befehle und
Antworten sowie die [R570-Startstrukturen](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/gsp/rm/r570/nvrm/gsp.h)
an. Die CPU initialisiert nur ihre Befehlswarteschlange. Der GSP muss die
Antwortseite selbst einrichten.

Nach gültiger FSP-Antwort und bestätigter UEFI-GOP-Zuordnung bereitet
[RPC](../../drivers/gpu/nvidia/encode/rpc.rs) die beiden
[asynchronen Startbefehle](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/src/kernel/vgpu/rpc.c)
in der Befehlswarteschlange vor. `GSP_SET_SYSTEM_INFO` (72) enthält die
[928 Byte große Systembeschreibung](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/gsp/rm/r570/nvrm/gsp.h).
Dafür prüft der Treiber alle drei Speicher-BARs gegen die laufende PCI-Funktion.
Bei 32-Bit-BAR0 und 64-Bit-BAR1 sind die unteren Register 0, 1 und 3.
`SET_REGISTRY` (73) enthält ausschließlich `RMForcePcieConfigSave=1`.
Sekundärbus-Reset und Ausnahmen von der PCI-ID-Prüfung bleiben unangefordert.
Die [MSGQ-Hüllen](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/gsp/rm/r535/rpc.c)
tragen die Folgenummern 0 und 1. In beiden VRPC-Köpfen bleibt die
Folgenummer null. Ohne zugehöriges PCI-Gerät bleiben die Nachrichten aus.

Bei der Startdiagnose bleibt das 868 Byte lange [COT-Paket](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/inc/kernel/gpu/fsp/kern_fsp_cot_payload.h)
im Arbeitsspeicher. Die GPU erhält weder das Paket noch DMA-Adressen.
Bei Erfolg meldet der Kernel `DMA_STAGED` und gibt alle 15.826 Seiten wieder frei.

### Voraussetzungen für den Start

Für eine 32-GiB-Karte ergibt die [Heap-Berechnung](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/inc/kernel/gpu/gsp/gsp_fw_heap.h)
135 MiB. Der Treiber berechnet die Mindestbelegung im oberen 256-MiB-Bereich.
Bei fehlender Größenangabe gilt die 32-GiB-Annahme ausschließlich für die
Speicherprüfung ohne Übergabe. Die [ACR-Firmware](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/src/kernel/gpu/gsp/arch/hopper/kernel_gsp_gh100.c)
bestimmt die endgültige WPR2-Platzierung. Selbst wenn `FSP_READY` und
`DMA_STAGED` vorliegen, meldet der Treiber `UNSUPPORTED`, solange die
folgenden Voraussetzungen fehlen.

### Vom Speicherplan zum privaten Grafikclient

Die [Adressübersetzung](../../drivers/gpu/nvidia/stage/address.rs)
verteilt die 15.826 Seiten aus 982 physischen Bereichen auf einen
zusammenhängenden, 4 KiB ausgerichteten Geräteadressbereich unterhalb
von 2⁴⁷. Sie ersetzt die Adressen in den Radix3-Tabellen, den Protokoll-
und Warteschlangenlisten sowie den Firmwareargumenten. Schreibrechte benötigen
nur die drei Protokollbereiche, die WPR-Daten und der gemeinsame Queue-Bereich.
Die Startdiagnose prüft die Übersetzung, verwirft den Plan und gibt die Seiten frei.

Der [Startpfad](../../drivers/gpu/nvidia/stage/boot.rs) benötigt zusätzlich
exklusiven Zugriff auf die PCI-Funktion. Die belegten VRAM-Bereiche einschließlich
Scanout müssen aus dem Displaytreiber stammen. Eine BAR1-Adresse reicht dafür
nicht aus. Der Treiber schließt Überschneidungen mit den oberen 256 MiB aus.
Er übergibt das COT-Paket erst nach der Reservierung, der Einrichtung aller
Gerätezuordnungen und der Synchronisation des IOMMU-TLB. Falls der Besitzer
das Ende der DMA-Zugriffe nicht bestätigen kann, bleiben die Seiten gesperrt.

Die [AMD-Vi-Anbindung](../amdvi.md) reserviert 512 MiB im Geräteadressraum.
Davon stehen 128 MiB für den GSP-Start und 384 MiB für den Grafikkanal bereit.
Die GPU bleibt gesperrt, bis alle Bereiche eingerichtet sind. Gehört die
HDMI-Audiofunktion zur selben Gruppe, bleibt ihr DMA bis zum Reset gesperrt.
Die physische Aktivierung setzt eine bestätigte Übergabe des Controllers
vor dem Start der übrigen Treiber voraus.

Der [Kernelanschluss](../../kernel/src/drivers/gpu/nvidia_fb/runtime.rs)
prüft die Mailbox, schreibt nach der Freigabe die
[Version des Bootloaders](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/gsp/rm/r535/gsp.c)
und wartet auf den RISC-V-Kern sowie eine gültige Antwortwarteschlange.
Erst das [Ereignis GSP_INIT_DONE](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/inc/kernel/vgpu/rpc_global_enums.h)
erlaubt dem [privaten Grafikclient](../../drivers/gpu/nvidia/encode/context.rs)
die Zuweisung von Geräte- und Untergeräteobjekten, GPU-Adressraum,
Kanalgruppe A06C und Kontext 9067. Bei Ablehnung einer Zuweisung werden
erfolgreich erzeugte Objekte in umgekehrter Reihenfolge freigegeben.
Bei unklarem Gerätezustand bleibt der Kontext bis zur Wiederherstellung gesperrt.

### Speicher für Glassy

Der [Kanal](../../drivers/gpu/nvidia/channel.rs) erhält einen privaten
[Speicherplan](../../drivers/gpu/nvidia/stage/graphics.rs). Die GPU sieht
für jedes Objekt einen zusammenhängenden IOVA-Bereich. Der Treiber berechnet
die Größe des lokalen Speichers aus der reservierten TPC-Kapazität und
prüft die tatsächliche Topologie über `NV2080_CTRL_CMD_GR_GET_INFO_V2`.
Jeder TPC erhält 1.769.472 Byte. Die physische Belegung erfolgt in Blöcken
bis 256 KiB. Der CPU-seitig beschreibbare Shader-Arbeitsbereich benötigt
derzeit einen zusammenhängenden physischen Bereich.

| Privates Objekt | Größe | Zugriff der GPU |
|---|---:|---|
| GPFIFO | 4 KiB, 512 Einträge | Nur lesbar ab 4 GiB im Grafikadressraum |
| USERD | 4 KiB | Über RM-Handle am Kanal |
| Fehlerbenachrichtigung | 4 KiB | Über RM-Handle am Kanal |
| Shader, QMD, Texturen und Ausgabe | Nach maximaler Pixelzahl | Ab 8 GiB im Grafikadressraum |
| Lokaler Speicher | Nach TPC-Kapazität | Ab 12 GiB im Grafikadressraum |

Die [Speicherbefehle](../../drivers/gpu/nvidia/encode/memory.rs) verwenden
[R570 ALLOC_MEMORY und MAP_MEMORY_DMA](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/src/kernel/vgpu/rpc.c).
Die Zuordnung muss genau die angeforderte virtuelle Adresse zurückgeben.
Bei einer abweichenden Adresse oder einer fehlgeschlagenen Freigabe bleiben
Kontext und Seiten bis zur sicheren Wiederherstellung gesperrt.

Die [GB202-Doorbell](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/common/inc/swref/published/blackwell/gb202/dev_vm.h)
liegt im Registerfenster der virtuellen Funktion bei Offset `0x30090`.
Der Treiber unterstützt hier nur die
[physische Funktion](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/src/kernel/gpu/arch/turing/kern_gpu_tu102.c)
mit dem [vollen BAR0-Offset](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/common/inc/swref/published/turing/tu102/dev_vm.h)
von `0xb80000`. Er verwendet das RM-Token für den eigenen Kanal.
SR-IOV-Gäste benötigen eine andere Zuordnung und sind ausgeschlossen.

### Offen für Bare Metal

1. Der Kernel benötigt noch einen Besitzer für die NVIDIA-Gerätedomäne.
   Dieser muss PCI-ID, Bus, Gerät, Funktion, Revision und GOP-Zuordnung
   prüfen, den VRAM reservieren, beide IOVA-Bereiche einrichten und bei
   DMA-Fehlern die Freigabe bis zum sicheren Stillstand verhindern.
2. Erst mit dieser Instanz kann der Geräteverwalter `start_glass` aufrufen.
   Der Aufruf bindet die Speicherobjekte, beantragt C96F und CEC0 und
   übergibt den Kanal an die Pixelprobe. Der Ablauf muss auf einer dedizierten
   Karte geprüft werden. Für NVENC ist zusätzlich das GB202-spezifische
   Format der H.264-Aufträge erforderlich.

Kein Offline-Test meldet `GSP_READY`. Ein nativer Start auf der RTX 5090
und ein damit kodiertes Bild stehen aus.

## Tests

Die ersten Tests verwenden ausschließlich CPU-Speicher und die Offline-Tools
`ptxas` 12.8.93 sowie `nvdisasm` 12.8.90. Den einfachen Ringtest kann man
ohne CUDA-Installation ausführen.

```sh
d=$(mktemp -d)
rustc --edition 2021 --test tests/graphics/nvidia.rs -o "$d/queue"
"$d/queue"
python3 tests/graphics/nvidia_shader.py --ptxas ptxas --nvdisasm nvdisasm
```

Der Python-Test vergleicht den neu assemblierten Code byteweise mit
`gemv.sm120`. Die Option `--regenerate` aktualisiert ihn bei bewusst
geändertem Quelltext. Der kleine Interpreter deckt die verwendeten
Instruktionen und exakt darstellbare Testdaten ab. Er simuliert weder
PCIe noch die GPU-Speicherordnung oder das Zeitverhalten der Hardware.

Der optionale Firmware-Test verwendet die lokal vorhandenen Dateien.
Er entpackt sie ausschließlich in das temporäre Testverzeichnis.

```sh
for i in fmc bootloader gsp; do
    f="$i-570.144.bin"
    zstd -qd -c "$(realpath "/lib/firmware/nvidia/gb202/gsp/$f.zst")" > "$d/$f"
done
rustc +stable --edition 2021 -O -D warnings --test tests/graphics/nvidia_gsp.rs -o "$d/gsp"
NV_FIRMWARE="$d" "$d/gsp" --include-ignored --test-threads=1 > "$d/gsp.log" 2>&1
cat "$d/gsp.log"
rustc +stable --edition 2021 -O -D warnings --test tests/graphics/nvidia_encode.rs -o "$d/encode"
"$d/encode" --test-threads=1 > "$d/encode.log" 2>&1
cat "$d/encode.log"
```

Der folgende **optionale physische Test** benötigt Linux mit
[CUDA Driver API](https://docs.nvidia.com/cuda/cuda-driver-api/group__CUDA__EXEC.html).
Er überprüft den gemeinsamen Modus und die Architektur vor dem Anlegen
der Pufferspeicher. Er beendet sich bei abweichenden Voraussetzungen mit
Code 77. Zwei kleine Grids verwenden 1.280 Byte expliziten Gerätespeicher
zuzüglich Treiber- und Kontextaufwand. Es gibt keinen Reset und keine
Änderung der Gerätekonfiguration.

```sh
ptxas -arch=sm_120 -O3 -v drivers/gpu/nvidia/gemv.ptx -o "$d/gemv.cubin"
cc -std=c11 -O2 -Wall -Wextra -Werror -I/usr/local/cuda/include \
  tests/graphics/nvidia_cuda.c -o "$d/nvidia_cuda" -lcuda
"$d/nvidia_cuda" --shared "$d/gemv.cubin"
```


### Glassy reproduzieren

Der Offline-Vergleich benötigt NVCC 13.3.73. Er prüft auch die Lage der
Parameter, die Registerzahl und den Verzicht auf externe Datenreferenzen.
Nach Änderungen an `glass.frag` erzeugt `--regenerate` die neue Binärdatei.
Bei einer geänderten Größe oder Registerbelegung müssen auch die Annahmen
in `glass.rs` und der Test der QMD-Felder geprüft werden.

```sh
python3 tests/graphics/nvidia_glass.py --nvcc /usr/local/cuda/bin/nvcc --cubin "$d/glass.cubin"
```

Der optionale Test mit demselben Linux-Prüfprogramm wie für GEMV setzt eine
SM-12.0-Karte im gemeinsamen Modus voraus. Die elf Bilder verwenden
zusammen einen wiederverwendeten Gerätepuffer von weniger als 1 MiB.

```sh
"$d/nvidia_cuda" --shared-glass "$d/glass.cubin"
```
