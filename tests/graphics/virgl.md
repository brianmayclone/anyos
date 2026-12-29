# Beschleunigte Grafik unter x86-64

## Unterstützte Wege

| Gerät im Gast | Desktop | 3D |
|---|---|---|
| VirtIO VGA mit VirGL | GPU-Komposition von Texturen, Transparenz und Fenster-Meshes, direkter Scanout-Puffer, regionale Transfers und Gerätecursor | TGSI-Shader, Texturen, statische Vertex- und Indexpuffer auf dem Host. In QEMU/KVM über EGL auf AMD und NVIDIA geprüft |
| VirtIO VGA ohne VirGL | Transfer geänderter Regionen und Gerätecursor | Software |
| VMware SVGA II | FIFO und Gerätecursor, bei geeigneten Fähigkeiten GMR und Screen Objects | Der vorhandene SVGA3D-Treiber erwartet DX9-Bytecode. Der aktuelle Shaderpfad liefert TGSI. Kein nachgewiesener SVGA3D-Betrieb |
| Bochs VGA | Framebuffer und Seitenwechsel | Software |
| [AMD/ATI direkt im Gast](amd.md) | Firmware-Framebuffer mit Write Combining, Live-Scanout ohne zusätzliche Übertragungsbefehle | Kein nativer 3D-Befehlspfad |
| NVIDIA und Intel direkt im Gast | Firmware-Framebuffer | Kein nativer 3D-Befehlspfad |

### Eine Host-GPU teilen

```bash
bash scripts/run.sh --list-host-gpus
bash scripts/run.sh --uefi --kvm --virgl --headless --host-gpu nvidia --snapshot
python3 tests/graphics/shared_gpu.py --host-gpu nvidia
```

Bei mehreren Karten desselben Herstellers die PCI-Adresse aus der Liste
angeben. QEMU benötigt Zugriff auf KVM und den gewählten Renderknoten.
Der Hosttreiber behält das Gerät. Der Gast sieht VirtIO und nutzt über
VirGL den EGL-Kontext des Hostprozesses. Für die Messung auf dem
Mehrkartensystem wurde dem QEMU-Prozess zusätzlich
`__EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/10_nvidia.json`
mitgegeben. Die Auswahl des Renderknotens allein belegt keine Ausführung
auf der GPU. Die Prozess- und Treiberzähler sind unten beschrieben.

Der kurze Test prüft Transparenz, zwei Bilder mit je 6.144 Strahlen und
FP32- und Q8_0-Projektionen. Mit `--inference /q.gguf` und `--image PFAD`
prüft er zusätzlich das im Testabbild enthaltene Modell
`stories15M-q8_0.gguf`. Der Pfad hinter `--inference` liegt im Gast.
`--forger` startet eine temporäre Welt und zeichnet 15 Sekunden mit
Kamerabewegung, Sprung und Vollbildwechsel auf. Das benötigt Pillow,
FFmpeg und 2 GiB freien Platz unter `/dev/shm`. Die Aufnahme liest den
Bildpuffer aus dem temporären Gast-RAM, damit regelmäßige HMP-Anfragen
den Grafikthread von QEMU nicht anhalten.

### Gemeinsame Schnittstelle

`libs/libgpu` ist eine `no_std`-Bibliothek für Compositor, LibGL und
`gpuinfo`. `Adapter::detect()` fragt den Kerneltreiber nach seinem Namen
und den verfügbaren Schnittstellen. Bei einem isolierten 2D-Kontext oder
einem 3D-Befehlsweg lädt die Bibliothek das passende Modul aus `/System/Drivers/gpu/` und löst dessen versionierten
Einstieg `drv_features_v1` auf. Die Auswahl ist unabhängig von Hersteller- und
PCI-IDs. Ein Framebuffer allein liefert keine Shader-Fähigkeit.

`Adapter::capabilities()` zeigt die vollständig vorhandenen Schnittstellen.
Ein Treiber muss die jeweiligen Symbole und die passende Fähigkeit anbieten.
Die 2D-Auswahl setzt getrennte Kontexte und Ressourcen pro Prozess voraus
(`SYS_GPU_3D_QUERY(2)`). Sie benötigt keine 3D-Shadersymbole. Der aktuelle
3D-Pfad nutzt TGSI und benötigt Texturen, Resize und Fenster-Readback.
Alte Treiber ohne passende Schnittstelle fallen auf Software zurück. Bei
einem neuen Plugin sind die entsprechenden Exporte in dessen `exports.def`
aufzunehmen. `libs/libgpu/src/abi.rs` beschreibt die 2D-Datenstrukturen.
Eine Instanz des Treibers hat einen aktiven Besitzer pro Prozess.

`Device2d::open()` prüft die tatsächliche Ausgabe nach einem Resize. Zwei
Texturen mit bekannten Farben testen Transparenz, Kanalreihenfolge,
Y-Ausrichtung und ein Mesh aus drei Reihen. Bei Fehlern zeichnet der
Compositor per CPU. Die GPU erhält bei geeigneten Szenen einen Befehlsblock
mit allen Texturstreifen einer Region. Schatten und Blur-Caches können als
Texturen übernommen werden. Einen neuen Unschärfefilter berechnet die CPU
aus den bis dahin zusammengesetzten Ebenen. Kleine Regionen und deckende
Client-Updates wie ein scrollendes Browserfenster bleiben in der Regel
direkte CPU-Kopien. Beim Bewegen oder Verformen bleiben unveränderte
Fenstertexturen auf dem Host.

Bei kleinen Änderungen an gespeicherten Texturen ermittelt der Compositor
die geänderten Zeilen und Spalten gegenüber dem letzten Upload. Bei
maßstabsgetreuen Ebenen vergleicht er nur die sichtbare Teilfläche des
aktuellen Zeichenbereichs. Verdeckte Änderungen bleiben in der Kopie des
GPU-Zustands ausstehend und werden beim nächsten Einblenden erkannt.
Ein Mesh überprüft die vollständige Textur. Die optionale Funktion `drv_replace_rect_2d` erhält die vollständige
Quellfläche und ein Rechteck. `Device2d::open()` prüft das Ergebnis einer
versetzten 2×1-Aktualisierung sowie die unveränderten Nachbarpixel. Fehlt
die Funktion oder schlägt die Probe fehl, bleibt der vollständige DMA-Upload
aktiv. Bei einem Fehler im laufenden Rendering verwirft der Compositor
die gespeicherten Texturen und zeichnet den Bereich per CPU neu.

VirGL übermittelt nur die geänderten Bildzeilen als
`RESOURCE_INLINE_WRITE`. Die optionale Funktion `drv_prefer_rect_2d` erhält
die Abmessungen von Gesamttextur und Änderungsbereich. VirGL bevorzugt
höchstens vier Pakete mit ganzen Zeilen und höchstens einem Viertel der
Texel. Bei der Berechnung berücksichtigt der Treiber den 32-Byte-Kopf
des VirtIO-Transports und den 48-Byte-Befehl im 64-KiB-Limit. Die letzte
Übertragung kann sich eine Einreichung mit den Zeichenbefehlen teilen.
Module ohne diesen Hinweis behalten die Grenze von 96 KiB oder einem
Viertel der Textur.
Eine folgende vollständige DMA-Übertragung wartet auf noch ausstehende
Befehle, damit ältere Teiländerungen das neue Bild nicht überschreiben.

LibGL und Compositor verwenden getrennte VirGL-Kontexte. Im gemeinsamen
KVM-Test belegten sie die Kontexte 2 und 1. Die GL-Demo lief dabei mit
61–62 Anwendungsbildern pro Sekunde. Eine gemeinsam genutzte GPU-Textur
zwischen Anwendung und Compositor fehlt noch. Fenster- und Desktop-Inhalte
werden zurückgelesen, damit auch Bildschirmaufnahme, Cursor und CPU-Fallback
gültige Pixel erhalten. Der Treibername allein unterscheidet einen physischen
Host-Renderer und Software auf dem Host nicht.

### Teilaktualisierungen im Compositor nachstellen

Beim [Bau von `scroll.c`](README.md) zusätzlich `-DPARTIAL` an Clang
übergeben. Den Test mit Terminal im Hintergrund bei 1024×768 im Gast
starten und die QEMU-Ereignisse `virtio_gpu_cmd_*` aufzeichnen. Nach
fünf Aufwärmbildern wartet der Test für jedes der 180 Bilder auf die
Bestätigung des Compositors. Die Meldung `SCROLL frames=180` erscheint
fünf Sekunden vor Fensterende. In diesem Zeitraum lässt sich der
900×600 große Fensterinhalt ab (62, 68) vergleichen.

Der Test animiert eine halbtransparente 192×112 große Fläche in einem
900×628 großen Fenster einschließlich Titelzeile. Bei der ersten Version mit 48-KiB-Paketen unter KVM mit vier
vCPUs und VirGL über SDL, Xvfb und Mesa llvmpipe entfielen im stabilen
Betrieb je Änderung zwei vollständige DMA-Teiltransfers mit zusammen
2.260.800 Texturbytes. Der neue Pfad übertrug 86.016 Texturbytes in
zwei Befehlsblöcken von 49.200 und 37.540 Bytes einschließlich Geometrie
und Zeichnen. Das spart 96,2 % der hochgeladenen Texturdaten. Der erste
Upload und das Zurücklesen des Ergebnisses bleiben bestehen.

In allen Wiederholungen stimmten die 540.000 Pixel des letzten
Fensterinhalts mit der bisherigen VirGL-Ausgabe überein. Bei beiden
Varianten wichen gegenüber Standard-VGA mit CPU-Komposition 16 Pixel um
maximal zwei Kanalstufen ab, alle übrigen um höchstens eine Stufe.
Der vorherige Pfad benötigte 2.536, 2.437 und 2.545 ms für 180 Frames.
Die Teilaktualisierung benötigte 2.521, 2.429 und 4.907 ms, die abschließend
neu gebaute Fassung 2.503 ms. Der langsame Lauf hatte 149 Wartezeiten
über 20 ms. Die Ursache ist offen. Die Messung belegt eine geringere
Übertragungsmenge. Ein Vorteil bei der Bildrate oder bei konkreten
Webseiten ist daraus nicht ableitbar.

### Mittlere Teilflächen

Mit `-DPARTIAL -DPANEL` vergrößert sich die animierte Fläche auf 384×144.
Beim gleichen Aufbau mit vier vCPUs und llvmpipe über SDL/Xvfb lagen die
Textur-Uploads nach der Aufwärmphase bei 221.184 statt 2.260.800 Bytes pro
Änderung. Das entspricht 90,2 % weniger Nutzdaten. Im QEMU-Trace umfasst
die Übertragung drei Pakete zu 64.560 Bytes und eines zu 28.324 Bytes
einschließlich der Zeichenbefehle. Die Ausgabe aller 540.000 Client-Pixel
entsprach der bisherigen VirGL-Ausgabe. Gegen Standard-VGA lagen 54 Pixel
um maximal zwei Kanalstufen auseinander, alle übrigen um höchstens eine.

| 180 Frames mit Bestätigung | Lauf 1 | Lauf 2 | Lauf 3 | Median |
|---|---:|---:|---:|---:|
| Vorher | 2.506 ms | 2.494 ms | 2.481 ms | 2.494 ms |
| Mit Treiberhinweis und sichtbarer Teilfläche | 2.513 ms | 2.455 ms | 2.469 ms | 2.469 ms |

Die Messbereiche überlappen sich. Belegt ist die geringere
Übertragungsmenge. Eine höhere Bildrate lässt sich daraus nicht ableiten.
Der isolierte Vergleich einer unveränderten 1920×1080-Textur in
`tests/compositor_damage.rs` benötigte für 300 Wiederholungen 35,58 ms
auf der vollen Fläche und 0,82 ms für die 384×144 sichtbaren Texel.
Der Test mit `--ignored --nocapture` misst nur den Vergleich auf der CPU.

### Fähigkeiten prüfen

Die [vtest-Probe](virpipe_caps.rs) für #504 vergleicht die Kernelabfragen
mit den Antworten einer `libvirpipe::Session` im selben Prozess.
Der [Testlauf](virpipe_caps.py) baut `vcaps`, spielt es in ein privates
Overlay ein und startet QEMU mit SDL im Offscreen-Modus. Er benötigt
Mesa EGL mit llvmpipe, VirGL mit Capset 2 und isolierten Kontexten sowie
die [gemeinsame Gastbasis](../../docs/compat-vms.md). Für jeden Lauf ein
neues Ausgabeverzeichnis wählen.

```sh
. scripts/toolchain_env.sh
python3 tests/graphics/virpipe_caps.py --build build/common-base/current \
    --output build/virpipe-check
```

Der Test verlangt alle drei PASS-Meldungen, Exit 0 und ein fehlerfreies
Ergebnis von `guest_diagnostics`. Bei einem Fehler bleibt das Overlay
erhalten. Mit dem installierten QEMU ohne Venus meldete T24802 auf
derselben LXE-Basis wie unten beide Erfolge einschließlich 324 Antwortbytes.
Vor dem Programmstart bei 10069 ms meldete der Desktop bei 4252 ms einen
Stillstand von 603 ms. Mesa EGL warnte beim Start vor der erzwungenen
Softwarewahl bei expliziter Geräteauswahl. Der Test fordert llvmpipe an
und fragt den tatsächlichen Host-Renderer nicht ab.

Auf der LXE-Basis `6fe6ecbe7f40` (0.6.8375, 1af4:1050) mit Software-VirGL
lieferte der Kernel 352 Wörter für Capset 2. Die Probe las die Anfragen
in bis zu drei Bytes und schrieb je höchstens 13 Bytes der Antworten.
Nach drei aktiven Poll-Runden stimmten beide Kopfzeilen und alle 344
weitergegebenen Wörter von Capset 2 sowie 77 von Capset 1 mit den erwarteten
Werten überein. Das GLSL-Feld blieb bei 460. Ohne vereinbarte gemeinsame
Puffer änderte sich Wort 98 von `dff7ffff` auf `5bf5bfff`. Die Probe prüft
weder einen Mesa-Socket noch die GL-Version eines laufenden Kontexts oder
die Bildausgabe auf einer physischen GPU.

Die erweiterte Probe prüfte auf derselben Basis zwei Verbindungen im
Speicher. Beide fragten zunächst die Fähigkeiten ohne Versionsaushandlung
ab und boten dann nacheinander Version 2, 1 und 2 an. Ohne gemeldete
Pufferunterstützung antwortete der Server mit 0, 0 und 0. Mit gemeldeter
Unterstützung antwortete er mit 2, 0 und 2. Dabei wechselte Wort 98 von
`dbf5bfff` auf `5bf5bfff` und wieder zurück. Alle acht Antwortpaare
bestanden den Wortvergleich. Die Probe handelt die Unterstützung aus,
ohne gemeinsame Speicherbereiche anzulegen.

Eine dritte Sitzung prüft die [Texturübertragung](virpipe_pixels.rs)
über vtest 0. Auf derselben Basis las `vcaps` eine RGBA8-Textur mit 7×5
Pixeln nach `WAIT` und `GET` vollständig zurück. Dann ersetzte die Probe
ab (2, 1) ein 3×2-Rechteck mit 16 Bytes je Quellzeile. Für die zweite
Abfrage folgte `WAIT` auf `GET`. `VIRPIPE_PIXELS_PASS` bestätigt den
Vergleich aller 324 Antwortbytes. Dazu gehören die beiden Antworten auf
`WAIT` mit je 12 Bytes, das erste Bild mit 140 Bytes und das zweite mit
160 Bytes. Die Nachbarpixel blieben unverändert und die vier Füllbytes
jeder Zeile im zweiten Bild waren null. Die Probe prüft keine Fensterausgabe.

Für #1244 las eine vierte Sitzung auf derselben LXE-Basis dieselbe Textur
mit 1366×850 Pixeln dreimal über `GET` und anschließendes `WAIT` zurück.
Jedes Pixel kodiert seine x- und y-Koordinaten. Bei höchstens 4093 Bytes
je Schreibvorgang können einzelne Pixel auf zwei Aufrufe verteilt sein.
`VIRPIPE_FRAME_PASS` bestätigte alle 2550 Zeilen mit 5464, 5504 und wieder
5464 Bytes Zeilenabstand. In der mittleren Antwort waren die 40 Füllbytes
jeder Zeile null. Zusammen mit den drei Synchronisationsantworten zu je
12 Bytes ergaben sich 13.967.236 Bytes. T12315 endete mit Code 0.
Bildwechsel, Ausgabezeit und Leistung auf einer geteilten GPU bleiben offen.

Im Gast zeigt `gpuinfo` Treiber- und Softwarepfade getrennt.
`gpuinfo --test` prüft zusätzlich echte Renderziele und Rechenergebnisse.
Bei `libgpu::rays::SphereRenderer` berechnet ein Fragmentprogramm Primärstrahlen,
den ersten analytischen Schnitt mit einer Kugel oder einem affin transformierten
Ellipsoid und die sichtbaren Oberflächennormalen. Der [Pixelfehlervergleich](forger.md#shared-ray-and-shader-checks)
prüft zuerst ein Ellipsoid mit 32×24 Pixeln gegen die CPU. Bei einem
Fehler verwendet es den CPU-Pfad. `cpu::trace_triangles` liefert die nächste
Strahl-Dreiecks-Überschneidung. `cpu::matmul_f32` berechnet dichte
zweidimensionale FP32-Matrixprodukte. Für FP32- und Q8_0-Projektionen gibt es einen eigenen
[Compute-Pfad](compute.md) mit CPU-Vergleich. Eine OpenCL-Laufzeit,
allgemeine Compute-Shader und dedizierte Raytracing-Beschleunigung
sind derzeit nicht verfügbar.

| QEMU/KVM, vier vCPU, 2 GiB | Alpha-Test | Primärstrahlen 96×64 | Abweichungen über eine Farbstufe |
|---|---|---|---:|
| AMD Granite Ridge über VirGL | bestanden | Fragmentprogramm | 0 |
| GeForce RTX 5090 über VirGL | bestanden | Fragmentprogramm | 0 |
| SVGA II unter QEMU | Software | CPU | 0 |

Die CPU-Tests für FP32-Matrixprodukt und Strahl-Dreiecks-Schnitt bestanden
in allen drei VMs. Bei SVGA II wird nur der Softwarepfad ausgeführt.
Der Bildschirmvergleich des 900×600-Alpha-Fensters aus `scroll.c` mit
Terminal dahinter ergab auf AMD und NVIDIA für alle 540.000 Pixel höchstens
eine Rundungsstufe Unterschied pro Farbkanal. Das entspricht der Differenz
zwischen CPU-Ganzzahldivision und Rundung im Hardware-Blender. Während des
Schließens auf NVIDIA benötigten drei aufeinanderfolgende GPU-Pässe
5, 4 und 1 ms bei unverändertem Textur-Uploadzähler. Die in Millisekunden
gemessenen Zeiten enthalten den Readback. Im Scrolltest lagen die
180 präsentierten Frames bei 2543 ms per CPU und 2475–2549 ms für die
GPU-Varianten. In einem weiteren AMD-Lauf lagen 27 Frames über 20 ms.
Die mit dem Compositor synchronisierte Bildfolge erlaubt daraus keine
belastbare Aussage über einen Geschwindigkeitsgewinn.

Für die Ausgabe im Fenster benötigt LibGL einen Treiber mit Rücklesefunktion.
Fehlt sie oder schlägt die Rückübertragung oder Größenänderung fehl, verwendet
LibGL den Software-Renderer. So bleibt der Desktop auch auf Systemen mit einem
reinen 2D-Gerät nutzbar.

## Stabilität und Reproduktion

Bei einem früheren Test der GL Demo über VirGL auf AMD kam es zu
einem Reset der Host-GPU. Der Test schaltete die Schatten bei aktiven
Reflexionen ab. Die Demo bindet jetzt auch ohne Schatten eine gültige
Ersatztextur. Der Treiber löst die Bindung der Tiefentextur vor dem nächsten
Schreibzugriff und behält bei einem fehlgeschlagenen Resize die alten
Renderziele. Der Ablauf einschließlich Vollbild, Software-Umschaltung und
Rückkehr zur 3D-Ausgabe gelang anschließend mit Mesa llvmpipe. Die Ursache
des Host-Resets ist weiterhin ungeklärt. Für die automatisierten Prüfungen
den [SDL-Pfad mit Xvfb und llvmpipe](README.md#gpu-contexts-readback-and-fullscreen)
verwenden. Ein expliziter EGL-Renderknoten kann die Softwareauswahl umgehen.

Für die Messung der 3D-Befehle startet man Forger im Fenster mit
`/Applications/Forger.app --showcase --fps-log` und aktiviert in QEMU
`-trace 'enable=virtio_gpu_cmd_*' -trace file=forger.trace`.

```sh
python3 tests/graphics/virgl_trace.py --forger forger.trace
```

Im 800×600-Fenster unter KVM mit vier vCPUs und llvmpipe sank der Median
von 170 auf 31, dann 21 und zuletzt 3 Submit-Aufrufe je Bild. Das Werkzeug
überspringt 30 Aufwärmbilder und zählt 300 vollständige Rückübertragungen
pro Lauf für genau den Kontext des Fensters. Die letzten drei Läufe
verwendeten dasselbe Gastimage mit jeweils ausgetauschtem VirGL-Modul.
Bei jeweils 11.276 Bytes im Median entfielen zuerst separate Übertragungen
für Status und Geometrie, dann die Synchronisation pro Bindung der
Schattentextur. Diese Messung erfasst weder die Zahl der Pixeloperationen
noch die gesamte Bildzeit. Die Sichtweite von Forger passt sich an die
Laufzeit an.

## Ausführen

Für einen interaktiven Linux-Host mit Zugriff auf KVM und einen GL-fähigen
Anzeigetreiber reicht nach dem Build folgender Aufruf.

```sh
ninja -C build image
bash scripts/run.sh --uefi --kvm --virgl --snapshot --res 1024x768
```

Für den Betrieb ohne Fenster kann der Render-Knoten vorgegeben werden.
Die Nummer hängt vom Host ab. Den PCI-Pfad zeigt `ls -l /dev/dri/by-path`.
Das Skript respektiert die EGL-Auswahl des Hosts.

```sh
ANYOS_RENDER_NODE=/dev/dri/renderD129 bash scripts/run.sh \
    --uefi --kvm --virgl --snapshot --headless --res 1024x768
```

Für reproduzierbare Gerätetraces wurde QEMU direkt mit einem temporären
Disk-Snapshot und lokalem Monitor gestartet. Aus einem zweiten Terminal lässt
sich der Monitor für Tastatur- und Mauseingaben nutzen. Bei EGL ohne Fenster
kann QEMU für `screendump` den Fehler `no surface` melden.

```sh
d=$(mktemp -d "$PWD/build/gl-XXXXXX")
qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 2048M \
  -drive if=pflash,readonly=on,format=raw,file=/usr/share/qemu/OVMF.fd \
  -drive if=none,id=disk0,format=raw,snapshot=on,file=build/anyos-uefi.img \
  -device ahci,id=ahci0 -device ide-hd,drive=disk0,bus=ahci0.0 \
  -device virtio-vga-gl,xres=1024,yres=768 \
  -display egl-headless,rendernode=/dev/dri/renderD129 \
  -usb -device usb-tablet -netdev user,id=net0,restrict=on \
  -device virtio-net-pci,netdev=net0 -serial file:"$d/guest.log" \
  -trace 'enable=virtio_gpu_cmd_*' -trace file="$d/gl.trace" \
  -monitor stdio
python3 tests/graphics/virgl_trace.py "$d/gl.trace"
```

Pro Test eine neue VM starten. Nach der Anmeldung mit Alt+R die Anwendung
`GL Demo` öffnen und die FPS-Protokollierung aktivieren. Schatten eingeschaltet
lassen. Der Trace-Auswerter trennt die GL-Demo anhand der Zielgröße und der
Ressourcenzuordnung von anderen Kontexten. Er erwartet eine Rückleseoperation
pro Bild. Das ist bei 520×460 Pixeln und einem 2-MiB-Puffer der Fall.

Für den Spieltest im Gast `/Applications/Forger.app --fps-log` im Terminal
starten, über **Spielen** eine neue Welt erstellen und mindestens 17
Protokollintervalle im Spiel aufzeichnen. `--software` schaltet für eine
Vergleichsmessung die CPU-Rasterisierung ein. Der Spieltimer fordert im
GPU-Betrieb alle 16 ms ein Bild an, im CPU-Betrieb alle 33 ms.
Die Ausgabe zählt fertig berechnete Bilder der Anwendung. Die tatsächliche
Bildfolge des Monitors ist davon unabhängig. Die Host-GPU lässt sich für
NVIDIA mit dem Grafikprozess in `nvidia-smi` und für AMD über die
`drm-engine-gfx`-Zähler des QEMU-Prozesses in `/proc/PID/fdinfo` überprüfen.

## Messungen

QEMU/KVM mit 4 vCPU, 2 GiB und einem Desktop von 1024×768 Pixeln.
Für Forger wurde pro Karte eine neue Spielwelt erzeugt. Nach zwei
Anlaufintervallen wurden 15 vollständige Intervalle mit `game=1 hw=1`
ausgewertet. Die Welten und die parallele Hostlast unterschieden sich
zwischen den Läufen. Das schränkt die Vergleichbarkeit ein.

| Forger 800×600 | Bilder | Zeit | Mittel | Median | Schwächstes Intervall |
|---|---:|---:|---:|---:|---:|
| Radeon Granite Ridge über VirGL | 932 | 15,079 s | 61,8 FPS | 62 FPS | 59 FPS |
| GeForce RTX 5090 über VirGL | 801 | 15,232 s | 52,6 FPS | 62 FPS | 16 FPS |

Während der Einbrüche im NVIDIA-Lauf lief auf derselben Maschine ein weiterer
Gast mit 64 vCPU. Ein früherer NVIDIA-Lauf lag bei einem Median von 47 FPS.

Die GL-Demo auf AMD mit aktivierten Schatten nutzt statische Geometrie in
mehreren Durchgängen. Die Medianwerte im Trace betreffen nur die Nutzdaten
von SUBMIT_3D. Farbflächen, Display-Transfers und Kontrollnachrichten sind
davon getrennt. Nach 30 Bildern wurden 300 vollständige Bilder ausgewertet.

| Messwert pro Bild | Vor persistenten Indexpuffern | Mit persistenten Indexpuffern |
|---|---:|---:|
| SUBMIT_3D | 32 | 20 |
| Nutzdaten | 74.000 Byte | 6.944 Byte |
| Median der ersten 15 protokollierten FPS-Intervalle | 61 FPS | 62 FPS |

Bei der GL-Demo war die Zahl der Anwendungsbilder bereits durch den Timer
begrenzt. Der wesentliche Gewinn liegt bei den pro Bild übermittelten Daten.
Das Ergebnis enthält weiterhin die Kosten der Rückübertragung der Farbfläche.

Ein weiterer Test mit demselben Gastimage und sieben Messintervallen pro Lauf
ergab 61–62 FPS mit AMD über VirGL (`hw=1`) und 21–23 FPS mit der SVGA-II-Emulation
von QEMU (`-vga vmware`, `hw=0`). Im zweiten Fall lief die 3D-Szene auf der CPU.
Die FIFO-Fähigkeiten der emulierten Karte waren `0x0000`. Ein Test unter
VMware mit aktivierter SVGA3D-Hardware steht aus.

In einer Aufnahme des VirGL-Desktops fehlte der Würfel. In zwölf über einen
weiteren Lauf verteilten Kontrollen waren Kugel, Würfel, Boden und Schatten
sichtbar. Die Ursache des einzelnen Aussetzers ist offen.

## Surf und der neue Forger-Showcase

Für diese Messungen lief QEMU mit VirGL, SDL in Xvfb und Mesa llvmpipe
mit drei Worker-Threads auf dem Host. Der Gast nutzte den VirGL-Treiber.
Die Rasterisierung auf dem Host geschah in Software. Der Test folgte auf
einen AMD-Kontextverlust bei einem parallelen Test. Auf der Radeon
blieb der neue Forger-Showcase nach diesem Vorfall aus.
Die früheren Werte für AMD und NVIDIA oben stammen aus älteren Spielständen
ohne die neuen Wasser- und Reflexionsshader.

Ein späterer Test mit dem neuen Showcase auf der geteilten RTX 5090
umfasste Schatten, Wasserreflexionen, Gehen, Springen und zwei Wechsel
des Fenstermodus. In allen 15 Messintervallen meldete Forger
`hw=1 game=1`. QEMU lief als Grafikprozess auf der Karte. Bei Aufnahme
mit 60 Hz lag der Median bei 62 FPS im Fenster (800×600) und 61 FPS im
Vollbild (1024×768). Beim Rückwechsel fiel ein Intervall auf 48 FPS.
Die Aufnahme umfasste 900 Bilder und drei verspätete Abtastungen.
Eine Wiederholung nach den letzten Kerneländerungen erreichte in
beiden Modi jeweils 62 FPS im Median und mindestens 61 FPS in allen
15 Messintervallen. Die Datei `build/videos/forger-rtx5090-final.mp4`
zeigt diesen Lauf. Die Spielrate und die Rate der Aufnahme sind getrennt
zu betrachten. Die Option `--capture-fps 60` wählt 60 statt 30 Abtastungen
pro Sekunde.
Die Reflexionen werden im Shader berechnet. Der Test belegt keine
Nutzung dedizierter Raytracing-Einheiten.

Surf ruft beim Start `libwebview::prepare_gpu_paint()` auf. Die Funktion
prüft zuerst die Kontexttrennung. Ein Hintergrundthread testet die
optionalen Modi des Treibers über `Device2d::enable_paints()`. Er prüft
die Ausgabe einer Farbrampe und einer vormultiplizierten Ebene. Ohne
diese Erweiterung ist die normale Fensterkomposition weiter verfügbar.
Bei belegtem Gerät oder fehlender Unterstützung zeichnet Surf lokal.
Die Referenzprobe im Hintergrund dauerte im Test 19 bis 28 ms.

Zum Nachstellen `tests/graphics/paints.html` nach `/System/paints.html` in
einem Testimage kopieren, in einem neuen Surf-Prozess öffnen, ganz nach
unten und wieder nach oben scrollen. Die serielle Ausgabe enthält
`[webview/gpu]`. Die ersten drei geeigneten Ausschnitte jeder Operation
laufen mit beiden Renderern. Die CPU liefert währenddessen das sichtbare
Bild. Bei mehr als zwei Stufen Unterschied in einem Farbkanal oder
fehlendem Zeitgewinn bleibt die CPU aktiv. Dasselbe gilt nach zwei
aufeinanderfolgenden GPU-Zeiten über 6 ms. Beim Zeitvergleich sind Kopien,
Upload und Rücklesen im GPU-Wert enthalten. Die Timerauflösung beträgt 1 ms.

| Drei Ausschnitte | CPU | VirGL mit llvmpipe | Entscheidung |
|---|---:|---:|---|
| Radialverläufe, je 760×256 | 3, 2, 2 ms | 3, 1, 1 ms | GPU-Pfad |
| Radialverläufe, Wiederholung | 3, 3, 3 ms | 4, 1, 2 ms | GPU-Pfad |
| Gedrehte Ebenen, 584×252 bis 584×214 | <1, 1, 1 ms | 3, 2, 1 ms | CPU |
| strati.de, Hintergrund, je 900×256 | jeweils <1 ms | 6, 13, 1 ms | CPU |
| bild.de, Bilder, 380×240 bis 488×240 | jeweils <1 ms | 2, 2, 1 ms | CPU |

Alle untersuchten Ausschnitte blieben innerhalb der Farbtoleranz.
Gegen eine VM mit Standard-VGA betrug die maximale Differenz im sichtbaren
758×570-Bereich der Testseite vor und nach dem Scrollen eine Kanalstufe
außerhalb des separat dargestellten Gerätezeigers. Die untersuchten
Webseiten nutzten bei diesen Abrufen keine großen Radialverläufe.
Die Messung betrifft einzelne Zeichenbefehle und erlaubt keine Aussage
über einen Geschwindigkeitsgewinn beim vollständigen Seitenaufbau.

Aufgrund der Messergebnisse bleiben deckende Bilder direkt auf der CPU.
Sie berechnet die Quellspalten nur einmal je Bildausschnitt. Der
GPU-Pfad verarbeitet Ausschnitte von 65.536 bis 524.288 Pixeln. Er kann
Kacheln mit einem Radialverlauf und Quellen mit Alpha verarbeiten.
Jede Bildversion hat eine eigene Kennung, damit neu geladene Bilder mit
gleicher URL keine alten Texturen zeigen. Zwei wiederverwendbare
CPU-Puffer benötigen zusammen höchstens 4 MiB Pixeldaten.

Forger nutzt getrennte RGB- und Alpha-Faktoren, um Wellen über den Grund
des Sees zu legen. Der Reflexionsstrahl prüft zehn Punkte einer
128×128-Höhenkarte und eine Wolkenebene. Höhlen und Überhänge sind darin
nicht enthalten. In `--showcase --fps-log` mit Schatten und Reflexionen bei
800×600 lagen typische Intervalle vor Wiederverwendung des Schattenpuffers
bei 34–38 FPS, danach bei 42–48 FPS. Die Lichtmatrix und der Puffer gehören
zusammen und werden bei Geländeänderungen, größerer Kamerabewegung oder
nach 100 ms neu berechnet.

## Texturwechsel und Schatten

Ein VirGL-Kontext behält pro Farbtextur eine Ansicht und merkt sich pro
Fragment-Sampler getrennt die Ansicht und den Filter. 2D-Streifen und
3D-Zeichenbefehle verwenden dieselbe Logik. Beim Löschen trennt der Treiber
alle noch aktiven Bindungen vor der Freigabe. Ein neuer Tiefenpass trennt
nur die Slots, die tatsächlich die Schattenkarte enthalten. Eine inzwischen
an derselben Stelle gebundene Farbtextur bleibt gültig.

LibGL setzt bei fehlender Farbtextur einen undurchsichtigen schwarzen
Texel ein. Ein ungültiger oder gerade beschriebener interner Schattenpuffer
liefert Tiefe 1. Diese Ersatztexturen werden einmalig hochgeladen, weil ein
Shader auch bei deaktiviertem Effekt eine Textur lesen kann. Scheitert ein
Upload, meldet der Draw einen GL-Fehler. Bei einem Fehler im Befehlsstrom
erhält das Entfernen des Unterkontexts einen separaten Sendeversuch.

### Regressionstest im Gast

Den Test aus dem Wurzelverzeichnis in eine temporäre Kopie des Sysroots
einfügen. Die [Anleitung für ein separates Testimage](README.md#disposable-x86-64-guest)
beschreibt die weiteren Schritte mit `mkimage`.

```sh
d=$(mktemp -d "$PWD/build/samplers-XXXXXX")
cp -a build/sysroot "$d/root"
cargo rustc --release --manifest-path tests/graphics/samplers/Cargo.toml \
  --target "$PWD/x86_64-anyos-user.json" --target-dir "$d/guest" \
  -Zbuild-std=core,alloc -Zbuild-std-features=compiler-builtins-mem \
  -- -C link-arg=-T"$PWD/libs/stdlib/link.ld"
build/buildsystem/anyelf bin "$d/guest/x86_64-anyos-user/release/samplerprobe.elf" \
  "$d/root/System/bin/samplerprobe"
```

QEMU mit `-device virtio-vga-gl -display sdl,gl=on` unter
`xvfb-run -a` und den Umgebungsvariablen `SDL_VIDEODRIVER=x11`,
`LIBGL_ALWAYS_SOFTWARE=1`, `GALLIUM_DRIVER=llvmpipe`,
`__GLX_VENDOR_LIBRARY_NAME=mesa` und `LP_NUM_THREADS=3` starten. Im Gast
`samplerprobe` ausführen. Die Sollausgabe lautet `[samplers] passed=true`.
Jeder Durchgang prüft zuletzt, ob abgewandte Flächen wegfallen (`GL_CULL_FACE`), und davor alle Pixel von 17 Bildern mit 32×32 Pixeln,
einschließlich zweier Slots für dieselbe Textur, ihrer Ersetzung und
Löschung sowie vier Wechseln der Schattenkarte. Der zweite Durchgang
erzeugt im selben Prozess einen neuen GL-Kontext.

Mit dem alten Treiber und der alten LibGL erschien nach Lösen der ersten
Textur weiterhin `ff137742`. Mit der Änderung erschien `ff007700`.
Alle 34 Bilder beider Durchgänge stimmten pixelgenau. In Forger wurden
viermal nacheinander Schatten aus, Reflexionen aus, Schatten ein und
Reflexionen ein geschaltet. Alle 16 Zustände waren am Desktop sichtbar
und der VirGL-Pfad blieb aktiv.

### Befehlsvolumen

Forger mit `--showcase --fps-log` im KVM-Gast bei 800×600, vier vCPUs und
2 GiB RAM. Der Host nutzte die oben beschriebene Softwarekonfiguration.
Die Auswertung mit
`python3 tests/graphics/virgl_trace.py "$trace" --forger --warmup 180 --frames 300`
ergab 9.000 Byte pro Bild vor der Änderung und 6.042 Byte danach, jeweils im
Median bei einem Submit. Das sind 32,9 % weniger Befehlsdaten. Das
Rücklesen der Bildfläche bleibt unverändert. Der Median der ersten 14
FPS-Intervalle lag bei 52,5 und 53. Die Messung belegt keinen belastbaren
FPS-Gewinn und macht keine Aussage zur Stabilität physischer Grafikkarten.

## Regressionstests auf dem Host

```sh
cargo test --locked --manifest-path libs/libgpu/Cargo.toml
for t in gpu_shaders gpu_surface forger_visuals virgl_commands gl_framebuffer; do
    rustc --edition 2021 --test tests/graphics/$t.rs -o build/$t &&
        build/$t > build/$t.log 2>&1 || exit 1
done
bash scripts/test-anyrc-host.sh --manifest-path "$PWD/libs/libwebview/Cargo.toml" \
    --features host --release --locked --lib > build/webview-tests.log 2>&1
```

Die Tests prüfen vollständige DMA-Zeilen, Größen- und Überlaufgrenzen,
Freigabe und Wiederverwendung von GL-Puffern, skalare Shader-Komponenten,
erneutes Lesen der Clip-Position und wiederholte Texturzugriffe auf Einheit 0.
Die Formatwerte richten sich nach [virgl_hw.h](https://android.googlesource.com/platform/external/virglrenderer/%2B/68429e8e1106d0861d9f9f180583bd8381b8bf96/src/virgl_hw.h).

## Texturen in Teilen schreiben

`tests/graphics/texture_upload` wird wie `samplerprobe` gebaut (Programm
`textureupload`) und unter denselben Bedingungen gestartet. Es schreibt eine
Textur mit 4096 x 4096 Punkten (64 MB), große und kleine Ausschnitte sowie
einzelne Stufen und vergleicht jeden Punkt der Bilder, auch neben den
Ausschnitten. Danach folgen BC1, BC3, BC5 und BC7 mit allen Stufen,
Ausschnitten und abgewiesenen Aufrufen, soweit die Karte sie anbietet, und Textur-Arrays mit bis zu 80 Ebenen neben einer
einfachen Textur. Die Sollausgabe lautet `[texture] passed=true`.
