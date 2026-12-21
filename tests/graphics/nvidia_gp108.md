# Quadro P520 im ThinkPad P15s

Der Treiber für die PCI-ID `10de:1d34` prüft die GP108-Firmware im
Arbeitsspeicher. Bei einem Hybridgerät mit Intel UHD `8086:9b41` als
GOP-Eigentümer bleibt Intel für die Bildausgabe zuständig. Die Prüfung
setzt eine eingeschaltete NVIDIA-Funktion im Zustand D0, einen gültigen
BAR und eine stabile GP108-Kennung in BOOT0 voraus. Eine schlafende Karte
bleibt aus.

## Privates Testimage

Das folgende Kommando liest die 19 lokal installierten Dateien aus
`/lib/firmware/nvidia/gp108`. Es unterstützt unverpackte Dateien und Zstandard
sowie die gemeinsamen GP102- und GP107-Dateien über symbolische Links.
Die Quelle muss zum [Manifest](../../drivers/gpu/nvidia/gp108.manifest)
passen. Alle Dateien werden vor dem ersten Kopiervorgang geprüft.

```sh
python3 scripts/stage-gpu-firmware.py --vendor nvidia-gp108 --sysroot build/private-p520
rustc +stable --edition 2021 --test tests/graphics/nvidia_gp108.rs -o build/private-p520-tests
ANYOS_GP108="$PWD/build/private-p520/System/Drivers/nvidia/gp108" \
    build/private-p520-tests --include-ignored
```

Der zweite Schritt testet die Dateien im privaten Overlay. Für den
Bootversuch muss dieses Overlay beim Erstellen des Testimages eingebunden
sein. Die Option `--vendor both` bleibt auf die bisherigen Videotreiber
beschränkt.

## Ergebnis einordnen

Bei `GPU-INIT ... 10de:1d34 ... chip=true image=true` stimmen die
Prüfsummen für ACR, SEC2 und Grafik-Firmware. Der Treiber hat FECS und
GPCCS mit 256-Byte-Ausrichtung im RAM vorbereitet und die
Initialisierungstabelle für die Grafikklassen gelesen. Die Meldung
`CPU staging only` markiert das Ende dieser Prüfung. Bei fehlenden
Dateien bleibt die vorhandene Bildausgabe nutzbar.

Eine beschleunigte Ausgabe erfordert weiterhin eine exklusiv zugewiesene
GPU, isolierte Speicherzuordnungen, die Authentifizierung über ACR auf der
Karte, den Start der Grafik-Engine und einen nachgewiesenen Renderdurchlauf.
Für diese Schritte liegt kein Hardwaretest auf einer P520 vor.

Die Formate folgen den Linux-Referenzen für
[GP108-Grafik](https://codebrowser.dev/linux/linux/drivers/gpu/drm/nouveau/nvkm/engine/gr/gp108.c.html),
[ACR](https://codebrowser.dev/linux/linux/drivers/gpu/drm/nouveau/nvkm/subdev/acr/gp108.c.html),
[SEC2](https://codebrowser.dev/linux/linux/drivers/gpu/drm/nouveau/nvkm/engine/sec2/gp108.c.html)
und [Falcon-Programme](https://codebrowser.dev/linux/linux/drivers/gpu/drm/nouveau/nvkm/subdev/acr/lsfw.c.html).
