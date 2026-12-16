# NVIDIA Blackwell in anyOS auf x86-64

## Was tatsächlich läuft

| Ausführung | Beobachtung |
|---|---|
| Linux-Host, geteilte GeForce RTX 5090 | Der CUDA-Treiber führte den neuen Shader aus. FP32 mit 5 × 33 und Q8_0 mit 5 × 64 ergaben je fünf exakte CPU-Vergleichswerte. Alle sechs Randwächter blieben unverändert. |
| CPU-Test der anyOS-Warteschlange | 18 aufgezeichnete Starts, 141 korrekte Zeilen bei Interpretation der disassemblierten Instruktionen. Fünf Rust-Tests bestanden. |
| Original-Firmware GB202 570.144 auf der Festplatte | Header, FMC-CRC, Kopie des RM-Payloads, Radix3 und Startparameter mit synthetischen DMA-Adressen geprüft. |
| Nativer NVIDIA-Treiber in anyOS | Firmware-Framebuffer. Die Initialisierung eines eigenen Kanals durch GSP-RM fehlt. Der Treiber meldet deshalb keine Compute-Fähigkeiten. |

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
Der vorhandene Kernel hat bislang keinen Anbieter für `ChannelLease`.

## Geräteinitialisierung

Nach dem Einhängen des Dateisystems prüft `check_firmware` bei aktivem
NVIDIA-Framebuffer ein optionales Paket im Verzeichnis
`/System/Drivers/nvidia/gb202/gsp/`. Es erwartet die entpackten Dateien
`fmc-570.144.bin`, `bootloader-570.144.bin` und `gsp-570.144.bin`.
Die Dateien sind nicht Teil des Images. Für die Erkennung müssen weniger
als 2 KiB der großen RM-Datei gelesen werden. Die CRC prüft Übertragungsfehler.
Die Signaturprüfung durch FSP/GSP bleibt erforderlich.

[gsp.rs](../../drivers/gpu/nvidia/gsp.rs) prüft
[GB20x-Abschnitte](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/gsp/gb202.c)
und den [FMC-Container](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/gsp/gh100.c).
Der Aufrufer kann die 63.541.248 Byte von `.fwimage` in Blöcken von höchstens
64 KiB übernehmen. Für 15.513 Datenseiten entstehen 33
[Radix3-Tabellenseiten](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/gsp/rm/r535/gsp.c).
Die [R570-Startstrukturen](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/gsp/rm/r570/nvrm/gsp.h)
sind 256 und 80 Byte groß. Die Felder für die Signaturfreigabe bleiben leer.

Für den nativen Betrieb fehlen noch diese Schritte auf einem System, das die
GPU selbst verwaltet.

1. Chip und Topologie ermitteln. Die von GOP gemeldete Adresse allein
   reicht dafür nicht. DMA-Domäne und dauerhaft gebundene Seiten einrichten.
2. Speicher für Bootloader, FMC, Signaturen, LibOS-Argumente, RPC-Queues
   und Benachrichtigungen bereitstellen. Die vorbereiteten Tabellen mit
   echten DMA-Adressen füllen. FSP-Start und Firmware-Authentifizierung abwarten.
3. Über RM einen Client, Geräte- und Untergeräteobjekte, einen privaten
   GPU-Adressraum, eine Kanalgruppe sowie C96F und CEC0 zuweisen. USERD,
   Übermittlungstoken und Fehlerbehandlung an den Kanal binden.
4. Eine `ChannelLease` mit gesicherter Speicherlebensdauer an
   `nvidia_fb::attach_compute` übergeben. Vollständige Gasttests für
   Ressourcenfreigabe, gleichzeitige Clients und Gerätefehler durchführen.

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
rustc --edition 2021 -O --test tests/graphics/nvidia_gsp.rs -o "$d/gsp"
NV_FIRMWARE="$d" "$d/gsp" --include-ignored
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
