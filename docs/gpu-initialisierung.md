# GPU-Initialisierung unter anyOS auf x86-64

Die [Übersicht nach GPU-Generation](gpu-generations.md) trennt PCI-Erkennung,
Bildausgabe, 2D-Beschleunigung, 3D und den jeweiligen Teststand.

Mit **Esc** während des UEFI-Starts lässt sich für einen Start ein
Gerätetest auswählen. Zum Prüfen des Abbilds zuerst **7** wählen und in
anyOS `gpuinfo --video` ausführen. Die Optionen **8** und **9** greifen
auf Geräteregister zu. Sie sind experimentell und für einen separaten
Testrechner mit gesichertem Datenbestand vorgesehen. Zum normalen Start
beim nächsten Einschalten die Standardauswahl verwenden.

| Auswahl | Parameter | Umfang |
|---|---|---|
| 1 oder 2 | ohne `gpu=` | Firmware-Bildschirm übernehmen, unterstützte PCI-Geräte und lokale Firmware prüfen |
| 7 | `gpu=stage` | AMD und NVIDIA nacheinander in privatem RAM vorbereiten, Speicher freigeben, keine GPU-Aufträge |
| 8 | `gpu=amd` | Granite Ridge, PCI `1002:13c0`. Geräte- und Speicherprüfung, SMU-Abfragen, kontrollierte PSP-Kommandos. Bei weiteren RDNA-Geräten IP-Erkennung und für GC 10.3 und GC11 zusätzliche Dateiprüfung |
| 9 | `gpu=nvidia` | GeForce-Chip prüfen und Speicherkapazität auslesen. Nur GB202 `10de:2b85` auf FSP prüfen und GSP-Startdaten vorbereiten |

[![UEFI-Menü mit den drei GPU-Tests](../assets/screenshots/anyos-gpu-boot.png)](../assets/screenshots/anyos-gpu-boot.png)

## Testabbild erstellen

Die fünf Firmwaredateien stammen aus einem lokalen Firmwarebaum.
[Das Kopierskript](../scripts/stage-gpu-firmware.py) akzeptiert unverpackte
Dateien und mit Zstandard komprimierte Varianten. Größe und SHA-256 müssen
zur unterstützten Version passen. Das CMake-Ziel legt eine eigene Kopie
im Build-Verzeichnis an. Das reguläre Systemabbild bleibt unverändert.

```sh
cmake -S . -B build -G Ninja -DANYOS_GPU_FIRMWARE_DIR=/lib/firmware -DANYOS_GPU_VENDOR=both
cmake --build build --target uefi-gpu-image -j4
```

Das Ergebnis liegt unter `build/gpu-init/anyos-gpu-test.img`. Der Wert
`amd` oder `nvidia` beschränkt den Kopiervorgang auf eine Familie.
Im RAM-Test meldet die jeweils andere Familie dann fehlende Dateien.
Das Standard-Repository enthält keine dieser Firmwaredateien.

| Hersteller | Unterverzeichnis in `/System/Drivers` | Dateien |
|---|---|---|
| AMD | `amdgpu` | `psp_13_0_5_toc.bin`, `vcn_3_1_2.bin` |
| NVIDIA | `nvidia/gb202/gsp` | `bootloader-570.144.bin`, `fmc-570.144.bin`, `gsp-570.144.bin` |

## Was die Ausgabe bedeutet

Bei erfolgreichem RAM-Test erscheint für beide Familien
`firmware-checked=true staged=true checks=00000006`. Hinter
`GPU-STAGE` bestätigt `released=true` im seriellen Protokoll die Freigabe
der reservierten Seiten. Fehlende Dateien ergeben `00000400`. Eine
abweichende SHA-256-Prüfsumme ergibt `00000100`. Die Kernelschnittstelle
liefert [getrennte Statusbits](syscalls.md#desktop-and-native-video) für die einzelnen
Schritte. Erst eine erfolgreiche Kodierung eines Schlüsselbilds und
eines Folgeframes erlaubt `hardware-avc420=true`.

Der [Bootloader](../bootloader/uefi/src/main.rs) ermittelt die PCI-Adresse
des aktiven Bildschirms über den Gerätepfad und
[EFI_PCI_IO_PROTOCOL.GetLocation](https://github.com/tianocore/edk2/blob/master/MdePkg/Include/Protocol/PciIo.h).
Bei mehreren Bildkarten ohne eindeutige Zuordnung bleibt der allgemeine
Firmware-Bildschirm erhalten. Der [Kernel](../kernel/src/drivers/gpu/video/probe.rs)
prüft die aktuelle PCI-Konfiguration, den Energiezustand, die MMIO-Grenzen
und Überschneidungen mit RAM und Bildspeicher. Die aktive Auswahl verlangt
genau einen Treffer. Eine doppelte oder unbekannte `gpu=`-Option
deaktiviert den Test.

### Intel HD und Systeme mit mehreren GPUs

Bei [ausgewählten Geräten](../drivers/gpu/intel/blt.rs) mit Sandy Bridge,
Ivy Bridge, Haswell, Broadwell, Skylake, Kaby Lake, Coffee Lake, Comet Lake oder
Ice Lake prüft der
[native Treiber](../drivers/gpu/intel/native.rs) die Zuordnung des aktiven
Bildschirms und die Speicherabbildung. Für den 2D-Test reserviert er eigene
Seiten in der Grafikspeichertabelle und aktiviert den Zugriff auf die
Register über Forcewake. Der Blitter muss eine Fläche füllen und kopieren.
Erst nach Abschluss der Befehle und dem Vergleich der zurückgelesenen
Pixel lässt sich der Erfolg auf der jeweiligen GPU bestätigen.

Gen6, Gen7 und Gen7.5 nutzen den klassischen Befehlsring. Bei Gen8, Gen9 und Gen11
[übergibt der Treiber](../drivers/gpu/intel/execlists.rs) einen eigenen
Kontext mit separaten Seitentabellen an die Blitter-Engine. Ice Lake
verwendet eine eigene Warteschlange und zwölf Statuseinträge. Der Treiber
prüft die Medienblöcke und lehnt bereits belegte Einträge ab.

Im normalen Start fasst anyOS die Karte nicht an und behält das Bild der Firmware. Der
Blitter startet nur über den Startmenüpunkt „Intel 2D acceleration test“ (`gpu=intel2d`),
weil er noch auf keiner echten Karte lief. Der Compositor
kann nach dem Selbsttest große einfarbige Bereiche füllen und identische
Bildhälften kopieren. Dafür prüft er sämtliche betroffenen Pixel. Bei
belegter GPU oder einem Fehler schreibt die CPU den vollständigen Bereich.
Bei dauerhaftem Ausfall schaltet der Compositor diesen Pfad ab.

Die Beschleunigung startet erst, wenn die Datenträger eingebunden sind.
Vorher legt der Treiber `/System/etc/gpu-start` an und löscht die Datei, wenn das
System danach 20 Sekunden läuft. Endet der Start zweimal hintereinander
vorzeitig, bleibt es beim Zeichnen mit dem Prozessor, bis jemand die Datei löscht.
Bei der Installation bleibt sie immer aus.

Der Treiber übernimmt das Bild der Firmware auch mit Skalierung, Gammatabelle,
anderer Farbreihenfolge oder um 180 Grad gedreht, denn er schreibt dieselben Bytes
an dieselbe Stelle wie der Prozessor. Gekachelte, komprimierte oder verschobene
Bilder lehnt er ab. Pixel schreibt er am Cache vorbei, weil die Anzeige ihn nicht
mitliest. Die Zeilen `Intel pipe`, `Intel buffer`, `Intel wanted` und `Intel firmware picture not
usable` im Protokoll nennen die gelesenen Register und den Grund. Ist die
Bildkompression oder die Selbstauffrischung des Bildschirms an, bleibt der Treiber
ebenfalls weg, denn beide könnten ein älteres Bild weiter zeigen.

Manche Firmware lässt die Karte allen Speicher über den Cache lesen und schreiben, so
auf einem ThinkPad P15s. Dann fehlt ein Speichertyp für Pixel am Cache vorbei. Der
Startmenüpunkt erlaubt dem Treiber, dafür
den unbenutzten Eintrag 3 der Tabelle (PAT) zu ändern, wie es auch i915 tut. Er prüft
den Eintrag vor jedem Auftrag und stellt ihn zurück, wenn er aufgibt, außer die Karte
hängt noch an einem Auftrag. Danach kopiert die Karte 16 Bildpunkte in der ersten
Zeile, und der Prozessor liest sie aus dem Bildspeicher nach. Stimmen sie nicht, bleibt
die Beschleunigung aus. Im normalen Start nennt das Protokoll den Menüpunkt. Der tiefe Ruhezustand betrifft den Eintrag nicht: anyOS
lehnt ihn ab, solange nur dieser Treiber die Anzeige hat.

Von Skylake bis Comet Lake kann die Anzeige den Mauszeiger selbst einblenden. Beim
Bewegen muss der Prozessor dann keine Bildteile neu zeichnen. Der
[Zeigertreiber](../drivers/gpu/intel/cursor.rs) startet nur über den Startmenüpunkt
„Intel hardware pointer test“ (`gpu=pointer`), denn ein unsichtbarer Zeiger fiele beim
Start nicht als Fehler auf. Er braucht genau einen aktiven Bildschirm und 32 Blöcke im
Anzeigepuffer. Hat das Bild den ganzen Puffer, gibt es diese am Ende ab, sofern es mehr
behält, als seine Pegel verlangen. Zeigt die Anzeige nach zwei Bildern nicht auf den
neuen Zeiger, stellt der Treiber alles zurück und der Desktop zeichnet ihn selbst.

Die [Registertests](../tests/graphics/intel_blt.md) liefen im Modell.
[`intel_boot.py`](../tests/drivers/intel_boot.py) startet dazu ein ganzes System mit
einer nachgebildeten Karte und prüft gezeichnete Bildpunkte, ein gekacheltes Bild,
eine Karte, die nie antwortet oder später ausfällt, und Abstürze beim Start. Ein
erfolgreicher Test auf echter Intel-Hardware steht aus. Viel schneller wird der
Desktop dadurch nicht: Bis zum Anmeldebild nutzte er den Blitter im Test nie.
Diese Tests treffen keine Aussage über 3D oder Videokodierung.

Nennt die Firmware den Besitzer des Bildes nicht, sucht anyOS die Karte, in deren
Speicherbereich das Bild liegt. Findet es keine, zeigt ein neutraler Treiber das Bild in
seiner einen Größe, ohne eine Karte anzufassen. Für einen unbenutzten zweiten Grafikchip
kann der Startmenüpunkt „Second graphics chip asleep“ (`gpu=rest`) D3hot anfordern.
Dafür muss die Firmware den Bildbesitzer nennen. Der Kernel überspringt aktive,
gebundene und gemeinsam genutzte Karten. Er prüft die PCI-Fähigkeiten und
liest nach dem Abschalten des Busmasters das Befehlsregister zurück.
Bei PCIe liest der Kernel anschließend nochmals die Kennung der PCIe-Fähigkeit
und den Gerätestatus. Stehen noch Transaktionen aus, entfällt der Wechsel
nach D3hot. Ist der Status unlesbar oder hat sich die Kennung geändert,
unterbleiben weitere Schreibzugriffe.
Bleibt sie in D0, stellt der Kernel das ursprüngliche Befehlsregister nur bei
unveränderter Gerätekennung, PM-Kopfzeile und bestätigtem Befehlswert wieder her.
Eine Antwort von `0xffff` bestätigt keinen Schlafzustand.
Ganz stromlos wird er dadurch nicht, denn dafür müsste ACPI die Leitung abschalten.
[`two_cards.py`](../tests/drivers/two_cards.py) prüft beides mit nachgebildeten Chips eines
Dell Precision 7520.

Beschleunigung auf Maxwell-Karten wie der Quadro M2200 (GM206) braucht signierte Firmware
von NVIDIA. Deren [Lizenz](https://gitlab.com/kernel-firmware/linux-firmware/-/blob/main/LICENCE.nvidia)
erlaubt die Weitergabe unverändert und mit Lizenztext für Betriebssysteme unter einer von
der OSI anerkannten Lizenz. anyOS enthält sie nicht. NVIDIAs offener Kerneltreiber beginnt
erst mit Turing.

Mit `gpuinfo --adapters` lassen sich Anzeige und Renderer getrennt prüfen.
`gpuinfo --gpu 1 --test` verwendet den Adapter mit Index 1 für den Testprozess.
Die Auswahl gilt vor der ersten Nutzung. Aktive Grafikkontexte bleiben an
ihre GPU gebunden. Im [Hybridtest](../tests/graphics/routing.md) übernahm
Bochs die Anzeige und VirGL das Rendering. Alle 49.152 Vergleichspixel
stimmten überein. Das Umschalten auf einem physischen Notebook und der
Ausfall einer aktiven GPU bleiben [offen](https://github.com/brianmayclone/anyos/issues/1959).

Im [Taskmanager](https://github.com/brianmayclone/anyos/issues/1960)
lassen sich die GPUs einzeln auswählen. Die Ansicht zeigt die Rolle,
den Treiberstand und die verfügbaren Speicher- und Aktivitätswerte.
Übertragene Bytes und eingereichte Befehlsgruppen pro Sekunde ergeben
keine prozentuale GPU-Auslastung. Für Grafik, Speicher, Kodierung und
Dekodierung bleiben fehlende Hardwaremesswerte als nicht verfügbar markiert.

### Diagnose der zweiten Grafikkarte

Der Startparameter `gpu=peek` protokolliert einmalig den Zustand der Grafikkarten
nach dem Start der Treibermodule. Er muss der einzige `gpu=`-Parameter sein.
Die Diagnose schreibt weder PCI-Konfiguration noch Kartenregister. Sie erteilt
keine Freigabe für einen Wechsel des Stromzustands. Der normale Start und
`gpu=rest` bleiben getrennt von dieser Prüfung.

Bei unbekanntem Bildbesitzer, gebundenen Treibern, Verwendung als Rendergerät,
auf Bus 0 und am Bildbesitzer selbst entfällt die Abfrage. Für eine weitere
VGA- oder 3D-Karte liest die Diagnose an Funktion 0 den PCI-Stromzustand
auch bei eingeschaltetem Busmaster oder weiteren Funktionen am Steckplatz.
Die beiden Stichproben müssen auch bei Position und Inhalt der PM- und
PCIe-Köpfe übereinstimmen. Bei übereinstimmenden Werten erscheint `later_pm=D0`, `later_pm=D1`, `later_pm=D2` oder
`later_pm=D3hot`. Bei fehlenden oder widersprüchlichen Daten, unbekanntem Aufbau
der PCI-Fähigkeiten, aktivem MSI oder MSI-X oder ausstehenden PCIe-Transfers
erscheint `later_pm=unknown`. Das gilt auch für ausgelassene Abfragen.

Die Eignungsprüfung läuft zuerst. Der danach getrennt gelesene Wert
`later_pm` kann bei einem Zustandswechsel bereits abweichen. Er zeigt weder den Verbrauch noch
den späteren Zustand beim Wechsel auf Akku. Die zusätzliche Prüfung auf
Eignung für D3hot bleibt auf das Modell der Quadro M2200 (`10de:1436`)
ohne weitere Funktion am Steckplatz beschränkt.
`bus master` bedeutet, dass die Karte auf den Speicher zugreifen darf. Ob
tatsächlich ein Auftrag läuft, ist damit offen. Auch `D0 idle sample only`
ist nur eine Momentaufnahme. Vor D3hot müssen unter anderem die Besitzrechte
bis zum Aufwecken gesichert und die Abhängigkeiten der Plattform geprüft sein.

Die Hostprobe in `tests/drivers/gpu_idle.rs` läuft mit `rustc --edition 2021 --test`.
Für die VM-Probe in `tests/drivers/gpu_idle.py` bezeichnet `--build` die gemeinsame
UEFI-Basis und `--flat` den flachen Testkernel. Für `--loader` eine private
Testkopie des UEFI-Loaders bauen, deren Eintrag für die Taste V die Parameter
`verbose gpu=peek` übergibt. Mit `--nvme --output DIR` starten.
Ohne `--loader` läuft die Gegenprobe mit unverändertem Startmenü.

Mit dem Diagnose-Loader und `--multifunction` setzt die Probe das
Multifunktionsbit von Funktion 0. Sie erwartet `shared device later_pm=D0`
und beim Bildbesitzer `later_pm=unknown`. Das Modell stellt keine zweite
Funktion bereit. Die Probe erfasst MMIO-Zugriffe und prüft, dass bei
gefülltem seriellem Protokoll kein Schreibzugriff auf PMCSR erfolgt.

Mit `--multifunction --hdmi` ersetzt das Modell die M2200 durch
`10de:28e0` (3D) und ergänzt `10de:22be` (HD Audio) als Funktion 1
am selben Steckplatz. Die Prüfung erwartet für die GPU weiterhin
`shared device later_pm=D0`. Der HDA-Controller meldet keinen Codec.
Die Probe prüft dessen Rücksetzung und Abschaltung der Befehlsringe.
Sie liefert keine Aussage zu HDMI-Ton oder zum Verbrauch eines Notebooks.

Für die Gegenprobe mit demselben Funktionspaar die Loaderkopie mit
`verbose gpu=rest` wählen und `--rest --multifunction --hdmi` setzen.
Beide Funktionen müssen im PCI-Protokoll stehen. Die Meldung
`GPU rest: 01:00.0 10de:28e0 skipped (shared device)` benennt die
ausgeschlossene Grafikkarte. Sie muss in D0 bleiben. Die Meldung
`no other PCI display function` ist für den Fall vorgesehen, dass neben
dem bekannten Bildbesitzer keine weitere PCI-Grafikfunktion erkannt wurde.
Die Option `--pcie` prüft einen tatsächlichen Umschaltversuch und ist
deshalb nur für die Einzelkarte vorgesehen.

Die Gegenprobe mit einer Grafikkarte mit `--rest --primary-only` und dem privaten
`gpu=rest`-Loader startet ohne zusätzliche PCI-Grafikkarte. Sie verlangt
genau eine VGA-Funktion `1234:1111`. Deren PCI-Adresse muss mit dem
GOP-Besitzer und dem Grafikeintrag nach der Prüfung übereinstimmen.
Der Steckplatz hängt von der virtuellen Maschine ab.

Für die gesonderte D3hot-Probe im Modell `verbose gpu=rest` in der privaten
Loaderkopie verwenden und `--rest` angeben. Die Probe erfasst die Zugriffe auf
das Energiezustandsregister ab Beginn der seriellen Ausgabe. Die Fehlerfälle
simuliert `rustc --edition 2021 --test tests/drivers/gpu_rest.rs -o gpu_rest`
mit anschließendem Aufruf von `./gpu_rest`. Für die zweite PCIe-Prüfung
`tests/drivers/gpu_pending.rs` entsprechend übersetzen und starten.
In der VM ergänzt `--rest --pcie clear` das Modell um einen freien PCIe-Endpunkt.
Mit `--rest --pcie pending` meldet er erst beim Abschalten des Busmasters
eine ausstehende Transaktion. Diese Prüfungen erlauben keine
Aussage zur Leistungsaufnahme eines Notebooks.

### AMD

Bei genau einer [gelisteten RDNA-GPU](gpu-generations.md) liest `gpu=amd`
die Geräteinformationen unabhängig vom Videoencoder. Außerhalb von
Granite Ridge sind nur drei feste Registerseiten freigegeben. Der Treiber
prüft die Firmwarebereitschaft und liest die Erkennungstabelle zweimal
über die Indexregister. Er stellt die ursprünglichen Indizes wieder her.
Die Diagnose schreibt weder in den Grafikspeicher noch in die PSP-Mailbox.

Bei noch nicht abgeschlossener [Initialisierung der Gerätefirmware](https://codebrowser.dev/linux/linux/drivers/gpu/drm/amd/amdgpu/amdgpu_discovery.c.html)
prüft der explizite AMD-Start das MP0-Bereitschaftsbit bis zu einer
Sekunde lang mit mindestens einer Millisekunde Abstand. Eine unerreichbare
Karte oder ein stehender Zeitgeber beenden die Prüfung vorzeitig. Der
normale Start wartet nicht auf die Firmware.

Für GC 10.3 prüft der Treiber die [gerätespezifische MEC-Datei](../tests/graphics/amd.md#vorbereitung-von-rdna-2).
Bei der RX 6900 XT ist es `sienna_cichlid_mec.bin`.
Für GC11 sucht die Diagnose im Verzeichnis `/System/Drivers/amdgpu/`
nach `gc_11_<Minor>_<Revision>_mec.bin`, `..._mes_2.bin` und `..._mes1.bin`.
Die Dateien sind optional und werden nicht mitgeliefert. Die
[Formatprüfung](../tests/graphics/amd.md#prüfung-der-gc11-firmware)
erfolgt im Arbeitsspeicher. Eine fehlende oder falsche Datei verhindert
die Vorbereitung der Queue. Die Firmware-Bildausgabe bleibt erhalten.

Die Zeile `AMD: ... GC=... MP0=... MMHUB=... (inventory only)` bestätigt
die Erkennung. Die PCI-Funktion einschließlich Revision und die Grafik-IP
müssen zum Warteschlangendeskriptor passen. Der Taskmanager kann die
gemessene Speicherkapazität einer gebundenen dedizierten Radeon anzeigen.
Bei integrierten GPUs bleibt diese Angabe leer. Der reservierte Teil des
Arbeitsspeichers sagt nichts über den gesamten verfügbaren Speicher aus.
Mehrere passende Geräte, ein fehlender VRAM-Bereich oder eine unbekannte
Topologie verhindern die Freigabe. Die neuen GPUs führen dabei noch
keine Befehle aus.

Die [VFCT-Auswertung](../kernel/src/drivers/gpu/video/vfct.rs) prüft
ACPI-Prüfsumme, Länge und die PCI-Funktion der einzelnen
[VBIOS-Einträge](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/include/atombios.h).
Der Treiber vergleicht vorhandene ATOM-Kopien und die Angaben beider
Speichercontroller. Für den PSP benötigt er 20 MiB in vollständig
reserviertem UMA-Speicher außerhalb der Anzeige. Bei einem unklaren
Abschluss bleibt dieser Bereich gesperrt. [Die AMD-Dokumentation](../tests/graphics/amd_vcn.md)
beschreibt SMU 13.0.5, den PSP-Ring, die VCN-Authentifizierung und die
drei vorbereiteten Video-Warteschlangen. Für den Betrieb stehen noch
die koordinierte Stromfreigabe, Interrupt-Zustellung, isolierte
GPU-Adressräume und der VCPU-Start aus.

### NVIDIA

Bei genau einer [gelisteten GeForce](gpu-generations.md#nvidia) gleicht
`gpu=nvidia` die Chipkennung im BAR0 vor und nach der Messung mit der
PCI-Gerätekennung ab. Bei abweichenden Werten entfällt die Messung. Die
Zuordnung zur Anzeige nutzt den PCI-Bus, das Gerät, die Funktion und die
Revision. Auf einer mobilen RTX 5090 (GB203) bleibt es bei der lesenden
Prüfung.

Der [GB202-Treiber](../tests/graphics/nvidia.md) prüft den sicheren
FSP-Start und die Belegung von GSP und WPR2. Er fragt bei freiem
Kommunikationskanal die Taktfähigkeit ab. Die Frequenz bleibt unverändert.
Er erstellt die Speicherlisten und bei bestätigtem Bildschirmbesitzer
die beiden ersten GSP-RM-Nachrichten. Die Übergabe an den GSP bleibt
gesperrt, bis der Treiber DMA-Adressen und geschützte VRAM-Bereiche
eindeutig zuweisen kann. Für NVENC fehlt außerdem das CFB7-Bildformat.

#### Treiberkern als Modul

Für Karten ab Turing entsteht ein zweiter Weg, der die handgeschriebenen
Startstufen ablösen soll: NVIDIAs offene Ressourcenverwaltung und ihr
Anzeigekern laufen unverändert als ladbares Modul. Die Dateien in
[`drivers/gpu/nvidia/rm`](../drivers/gpu/nvidia/rm) verbinden sie mit den
[Kerneldiensten für Module](../drivers/module/include/anyos_module.h).

```bash
scripts/build_nvidia_module.sh
python3 tests/drivers/module_boot.py --log build/module.log
python3 tests/drivers/module_boot.py --test nvidia-port --log build/port.log
python3 tests/drivers/module_boot.py --module build/nvidia/nvidia.mod \
  --expect 'display core ready' --log build/nvidia.log
```

Der zweite Befehl prüft die Kerneldienste, der dritte Sperren, Warteschlangen
und Zeitgeber der Verbindungsschicht. Der letzte startet beide Kerne in einer
VM ohne NVIDIA-Karte.

Nach dem Start setzt [`picture.c`](../drivers/gpu/nvidia/rm/picture.c) auf einem
Bildschirm den bevorzugten Modus, zuerst auf dem eingebauten. Mit
`gpu=nvidia-open` zeigt er den Desktop, sonst ein Testbild. Lehnt der
Anzeigekern den Modus bei der Probe ab, bleibt das Bild der Firmware stehen.
`tests/graphics/nvidia_picture.sh` prüft diese Schritte gegen einen
nachgebildeten Anzeigekern. Auf einer echten Karte ist das Modul noch nicht
gelaufen, der Bildschirm kann dabei dunkel bleiben. Einen Eintrag im
Startmenü gibt es deshalb nicht. Es liegt nicht im Abbild. Der Kernel lädt nur Module, die
`/System/etc/modules.conf` nennt. Der Starteintrag „Textmode“ übergeht sie.

#### NVIDIA mit dem Treiber nouveau

Der freie Linux-Treiber `nouveau` (Stand Linux 6.14) läuft als Modul auf denselben Schichten
wie AMD und Intel. Er soll Karten von Pascal (GTX 10) bis Ada (RTX 40) tragen und bietet
Programmen über `/dev/dri` die Schnittstelle, die Mesas Vulkan-Treiber NVK braucht.
Ob er die beiden anderen Wege oben ablöst, entscheidet sich nach dem ersten Lauf auf einer Karte.

```bash
scripts/build_drm_module.py --driver nouveau --output build/nouveau
echo 1 > build/unload
python3 tests/drivers/module_boot.py --module build/nouveau/nouveau.mod \
    --file build/unload=System/etc/linuxkpi-unload \
    --expect 'linuxkpi: devices released' --log build/nouveau.log
```

| Geprüft | Offen |
|---|---|
| Bauen, Laden und Entladen in einer VM ohne NVIDIA-Karte, Aufgeben bei nachgebildeten Karten, die nicht antworten | Alles auf einer Karte: Start der Firmware, Speicher, Kopien, Bild, 3D |

Beim Start kopiert der Treiber 4 MiB in den Speicher der Karte und zurück und vergleicht jedes
Wort (`copy engine:` im Protokoll). [`nouveau_client.c`](../tests/drivers/nouveau_client.c)
macht dasselbe aus einem Programm. Die Firmware holt
[`nvidia_firmware.py`](../tests/lab/nvidia_firmware.py) nur für Tests.

- **GTX 10 bleibt beim Starttakt.** nouveau hat für sie keine Taktsteuerung, sie ist deshalb langsam.
  Ab Turing regelt die Firmware der Karte den Takt.
- **Ab 0.6 liegt das Modul ausgeschaltet im System**, ohne Firmware. Nichts lädt es und das Startmenü
  bietet es nicht an, denn es lief noch auf keiner Karte. Bei 53 Kopfdateien ist die
  [Lizenz](../third_party/ORIGINS.md#linux-graphics-drivers) offen, der Projektinhaber hat dem zugestimmt.

#### AMD-Treiber als Modul

AMDs freier Linux-Treiber `amdgpu` läuft ebenfalls als Modul. Drei Schichten
liegen übereinander:

| Schicht | Herkunft |
|---------|----------|
| `amdgpu` und der gemeinsame Grafikkern DRM, Stand Linux 6.14 | FreeBSD drm-kmod |
| Linux-Funktionen wie Arbeitswarteschlangen und Sperren | FreeBSD linuxkpi |
| Fäden, Speicher, Zeitgeber, PCI und Unterbrechungen | [`drivers/linuxkpi`](../drivers/linuxkpi) auf den Kerneldiensten für Module |

Unterbrechungen und Zeitgeber laufen in eigenen Fäden. Geräte sehen physische
Adressen. Fehlt eine Funktion, steht ihr Name beim Aufruf im Protokoll.

```bash
scripts/build_drm_module.py
scripts/build_drm_module.py --test tests/drivers/linuxkpi.c
python3 tests/drivers/module_boot.py --module build/amdgpu/linuxkpi.mod --log build/linuxkpi.log
python3 tests/drivers/module_boot.py --module build/amdgpu/amdgpu.mod --memory 4096 \
    --expect 'linuxkpi: started' --log build/amdgpu.log
```

Geprüft sind die Schicht selbst und das Laden aller Teile des Treibers in einer
VM ohne AMD-Karte. Firmware sucht es unter `/System/Drivers/firmware/amdgpu/`.

Der Abbild-Bau nimmt das Modul mit [`stage_amdgpu.py`](../scripts/stage_amdgpu.py) auf, dazu die
Lizenztexte und unverändert AMDs Firmware aus linux-firmware 20250917
([Liste mit Prüfsummen](../drivers/gpu/amd/linux/firmware.sha256), 82 MiB): Polaris, Vega, RDNA 1 bis 4
und die Ryzen-Grafik dieser Jahre. Karten vor 2016 und Rechenbeschleuniger ohne Bildausgang fehlen.
Der fertige Bau liegt in `~/.cache/anyos/amdgpu` und wird wiederverwendet. `-DANYOS_AMDGPU=OFF`
lässt alles weg und entfernt es aus einem vorhandenen Bauverzeichnis. Fehlt clang oder das
Netz, warnt der Bau und lässt den Treiber weg. Der nächste Bau versucht es erneut.

**Stand auf echter Hardware (22.12.2026):** In einer VM mit der durchgereichten
Grafik eines Ryzen (1002:13c0, GC 10.3.6, DCN 3.1.5) lief der Treiber einmal
vollständig hoch: Firmware geladen, Speicher, Anzeigekern und alle Ringe
eingerichtet. Bildausgabe (`picture.c`), Rechenbefehle und 3D sind auf echter
Hardware noch nicht geprüft.

**Bildausgabe an einer Nachbildung:** [`amd_gpu.py`](../tests/drivers/amd_gpu.py) bildet eine
Radeon der Reihe RX 6000 (1002:73bf, DCN 3.0) mit einem DisplayPort-Monitor nach:

```bash
python3 tests/drivers/amd_boot.py --module build/amdgpu/amdgpu.mod --output build/amd-boot
```

Der Treiber findet die Karte über deren Teileliste und BIOS, liest den Monitor aus und zeigt
das Testbild in 1920x1080 mit 60 Bildwechseln je Sekunde. Bilder und Unterbrechungen laufen
über AMDs Anzeigekern. Teileliste, BIOS und Firmware der Nachbildung sind selbst erzeugt.
Der Anzeigeprozessor (DMUB) nimmt dort jeden Befehl nur an, Leitungen und Takte werden also
nicht geprüft. 3D und Energiesteuerung lässt der Test weg; dafür ändert er
Einstellungen in einer Kopie des Moduls.

**Kopiereinheit an derselben Nachbildung:** [`amd_copy.py`](../tests/drivers/amd_copy.py) führt die
Befehle beider Einheiten (SDMA 5.2) aus, über die Adresstabellen, die der Treiber angelegt hat.
Der Treiber besteht seine eigenen Ringprüfungen und lässt die Einheit Speicher löschen und
Adresstabellen schreiben (`--no-copy`: ohne sie, der Prozessor schreibt die Tabellen). Mit
`--client tests/drivers/amd_client.c` nutzt ein Linux-Programm (64 Bit, mit `--bits 32` auch 32 Bit)
die Karte über `/dev/dri/renderD128`: kopieren und füllen zwischen Rechner und Karte, krumme
Adressen, Adressen neu vergeben, ein zweites Programm mit eigenem Adressraum. Jedes Wort wird
verglichen. Die Firmware der Einheit ist dabei eine leere Datei. Nicht geprüft sind Zugriffe auf
ungültige Adressen, gekachelte Bilder und echte Hardware. Der Desktop nutzt die Einheit ebenfalls,
siehe [Kopieren für den Desktop](#kopieren-für-den-desktop).

**Energiesteuerung:** nicht am Modell geprüft. Takte, Spannungen und Lüfter regelt die Firmware auf
der Karte, der Treiber schickt ihr Nachrichten und liest ihre Tabellen. Eine Nachbildung würde nur
selbst erfundene Werte bestätigen. Das bleibt einer echten Karte vorbehalten.

Wird eine solche VM hart beendet, kann der Grafikkern ohne Strom zurückbleiben,
alle Register lesen sich dann als Einsen. Ein MODE2-Reset in diesem Zustand hat
die Energiesteuerung blockiert, sie nahm danach keine Nachrichten mehr an. Der
Treiber setzt deshalb nicht zurück. Er versucht, den Kern zu wecken (Erfolg noch
nicht belegt), und bricht sonst mit einer Meldung ab. Tests geben die Karte mit
`/System/etc/linuxkpi-unload` (Wartezeit in Sekunden, eine Ziffer) vor dem
Ausschalten zurück.

#### Intel-Treiber als Modul

Intels freier Linux-Treiber `i915` läuft auf derselben Schicht. Er ist für
Prozessorgrafik ab Gen6 gedacht, ältere Chips brauchen Teile des Chipsatzes, die
hier fehlen.

```bash
scripts/build_drm_module.py --driver i915
python3 tests/drivers/module_boot.py --module build/amdgpu/i915.mod --memory 3072 \
    --expect 'linuxkpi: started' --log build/i915.log
```

Auf Intel-Hardware ist das Modul noch nicht gelaufen. Geprüft sind das Laden in
einer VM ohne Intel-Grafik und der Startweg an einer Nachbildung der Register
([`tests/drivers/intel_gpu.py`](../tests/drivers/intel_gpu.py), Comet Lake,
8086:9b41). Dort meldet der Treiber ein Gerät an, liest über
DisplayPort die Daten eines nachgebildeten Monitors und zeigt das Testbild mit
1920x1080 und 60 Bildern je Sekunde. Das Bild wird dabei über die Adresstabelle
der Grafik aus dem Speicher der VM gelesen. Die vier Rechenwerke (Render, Kopieren,
Video, Bildaufbereitung) führen die Befehle des Startwegs aus, soweit sie Speicher,
Register und Sprünge betreffen
([`tests/drivers/intel_commands.py`](../tests/drivers/intel_commands.py)).
Vor dem Testbild füllt und kopiert das Modul 4 MiB mit dem Kopierwerk und
vergleicht jedes Wort (`copy engine: result 0, 0 of 1048576 words wrong`).
Mit `--id 191b` steht dort eine HD Graphics 530 (Skylake) wie im Dell Precision 7520.
Zeichenbefehle überspringt die Nachbildung, über 3D sagt sie also nichts aus.

Mit `--panel` ist statt des Monitors das eingebaute Display eines Notebooks
angeschlossen (eDP). Das Modul übernimmt dann über `ak_backlight` die Helligkeit
von der Energieverwaltung. In der VM stellt ein Programm 40 % ein, und genau
dieser Wert steht danach in den Registern. War das Display beim Start aus, findet
der Treiber die Helligkeit 0 vor. Die Schicht stellt dann 80 % ein. Zusätzlich zu AMD braucht der Treiber gemeinsamen
Speicher (`shmem`), den der Selbsttest der Schicht abdeckt, und den von der
Firmware reservierten Speicherbereich, den `drivers/gpu/intel/linux/stolen.c`
aus dem Konfigurationsraum liest.

#### Desktop auf dem Bild des Moduls

Der Startmenüpunkt „Intel 3D driver test“ (`gpu=i915`) lädt das Modul für genau
diesen Start und lässt den eingebauten 2D-Treiber aus. Der Kernel wartet bis zu 30 Sekunden
auf das Modul. Dieses übergibt mit `ak_display` seinen Bildpuffer, bevorzugt den
des eingebauten Displays, und dort erscheint der Desktop
([`gpu/picture.rs`](../kernel/src/drivers/gpu/picture.rs)). Weil der Treiber davon nichts
erfährt, sind Bildkompression (FBC) und Selbstauffrischung (PSR) aus. Den Puffer
gibt das Modul nie zurück. Fehlt das Modul oder lässt es sich nicht laden, startet
der Desktop auf dem Bild der Firmware. Das gilt auch, wenn die Karte nicht antwortet
oder das Modul länger als 30 Sekunden braucht: Vor dem Umschalten fragt es mit `ak_display_begin`,
ob der Desktop noch wartet. Hängen nur die Rechenwerke, zeigt i915 das Bild trotzdem. Antwortet
das eingebaute Display nicht, gibt i915 auf, bevor es etwas abschaltet, und das Bild der Firmware bleibt. Gespeichert wird nichts, der nächste Start ist wieder normal.

Läuft der gewählte Treiber schon bei der ersten Anmeldung eines Administrators nicht, sagt ein
Fenster vor dem Desktop, dass die Grafikbeschleunigung nicht gestartet ist und der Bildschirm ohne
sie funktioniert. Startet er erst später nicht mehr, sagt es eine Benachrichtigung oben rechts, je
Benutzer und Karte nur einmal. Nach einem Treiber gesucht wird in beiden Fällen nicht. Das gilt für
i915, amdgpu und den NVIDIA-Treiber.

Fällt die Karte während der Sitzung aus oder kopiert sie falsch, sagt eine zweite Benachrichtigung
innerhalb von etwa 20 Sekunden, dass die Beschleunigung aus ist, ebenfalls nur einmal je Benutzer und
Karte. Das gilt auch für den eingebauten 2D-Treiber von Intel. Der Desktopdienst fragt dafür die
Geräteliste ab. Der Grund steht in allen Fällen nur im Protokoll. Der Start ist geprüft mit Karten, deren Register sich nur als Einsen lesen
([`graphics_stopped.py`](../tests/drivers/graphics_stopped.py)), der Ausfall in der Sitzung mit
nachgebildeten Karten ([`desktop_copy.py`](../tests/drivers/desktop_copy.py)).

#### Auflösung im Betrieb

Das Modul nennt dem Desktop mit `ak_display_modes` alle Größen, die der Bildschirm meldet, höchstens
32. Bei einem eingebauten Display kommen übliche kleinere Größen dazu, die Karte vergrößert sie. Zu
jeder Größe gehört der Modus, den der Bildschirm bevorzugt, sonst der schnellste, der nicht schneller ist
als der beim Start. Der Bildpuffer ist von Anfang an so groß wie die größte Auflösung, höchstens
64 MiB. Ein Wechsel ändert deshalb nur den Bildmodus, Adresse und Zeilenabstand bleiben. Der Treiber
prüft den neuen Modus vorher. Lehnt er ihn ab, bleibt das alte Bild. Der Wechsel läuft in einem
Arbeitsthread des Moduls ([`picture.c`](../drivers/gpu/linux/picture.c)), der Aufrufer wartet
darauf. NVIDIAs Modul bietet weiterhin nur eine Größe an.

`desktop_copy.py --sizes` stellt im Gast über den Anzeigedienst um, wie es die Einstellungen tun:
kleiner, größer als die bevorzugte Größe, eine unbekannte Größe und zurück. Nach jedem Schritt und
nach dem Rollen eines Terminals wird jeder Bildpunkt verglichen. Mit `--panel` (Intel) ist das
eingebaute Display eines Notebooks angeschlossen.

Wird ein Bildschirm angesteckt, fragt das Modul alle Anschlüsse neu ab und nennt dem Kernel die neuen
Größen und die Kennung des Bildschirms (EDID). Ein anderer Bildschirm als vorher bekommt seine
bevorzugte Größe, höchstens so groß wie der Bildpuffer vom Start. Danach stellt der Anzeigedienst her,
was für diesen Bildschirm gespeichert ist. Ist der Anschluss des Desktops leer und ein anderer belegt,
zieht der Desktop dorthin um. Ohne Bildschirm bleibt alles, wie es war. `desktop_copy.py --replug` (AMD)
steckt einen kleineren Bildschirm an und dann wieder den ersten. Der Umzug auf einen anderen Anschluss
ist nicht geprüft, die Nachbildung hat nur einen. Auf echter Hardware ist beides nicht gelaufen.

#### Kopieren für den Desktop

Für AMD und Intel gilt derselbe Weg: Der Compositor zeichnet mit dem Prozessor in einen Bildspeicher
im Arbeitsspeicher und nennt die geänderten Rechtecke. Die Karte holt sie von dort selbst auf den
Schirm (`ak_display_copy`, [`desktop.c`](../drivers/gpu/linux/desktop.c); je Karte nur `copy.c`).
Verschobene Fenster und gerollter Text sind dabei gewöhnliche Rechtecke. Fenster zeichnet und mischt
weiterhin der Prozessor. Intel kopiert so von Gen8 bis Gen12.0 mit gemeinsamem Cache (LLC), andere
Generationen bleiben beim Prozessor.

Bevor der Desktop die Karte nutzt, kopiert der Kernel ein Muster und vergleicht es. Flächen unter
32 KiB kopiert immer der Prozessor. Ist das Muster falsch oder braucht eine Kopie länger als eine
Sekunde, kopiert der Prozessor bis zum nächsten Start alles, der Compositor merkt davon nur die
Pause. Gibt die Karte den Bildspeicher danach nicht mehr frei, bleibt er bei einem Wechsel der
Auflösung belegt, und der Compositor zeichnet in einen neuen. Lässt sich eine hängende
Kopiereinheit nicht neu starten, legt amdgpu hier nur sie still. Die ganze Karte zurückzusetzen,
wie unter Linux, würde das Bild abschalten.

```bash
python3 tests/drivers/desktop_copy.py --card amd --sysroot DIR --bootloader FILE --output DIR
```

Der Test meldet sich an, rollt in einem Terminal und verschiebt dessen Fenster. Nach jedem Schritt
vergleicht die Nachbildung jeden Bildpunkt auf dem Schirm mit dem Bildspeicher des Compositors.
Mit `--fault` kopiert die Einheit falsch (`wrong`), bleibt im Betrieb stehen (AMD `stop`, `dead`
ohne möglichen Neustart, Intel `lose`) oder antwortet nie (Intel `hang`). Mit `--load` (AMD) benutzt
ein Linux-Programm gleichzeitig dieselben Kopiereinheiten über `/dev/dri`, greift auf nicht belegte
Adressen zu und hängt danach beide Einheiten auf. Die Zugriffe gehen ins Leere, der Schreibtisch
steht beim Hänger etwa eine Sekunde, und nach dem Neustart der Einheiten rechnet das Programm wieder richtig. Mit `--sleep` geht
der Computer über das Systemmenü schlafen. Die nachgebildete Karte verliert dabei ihren Strom, ihre
Register und (AMD) ihren Bildspeicher. Danach vergleicht der Test das Sperrbild und den entsperrten Schreibtisch. Auf echter Hardware ist
dieser Weg noch nicht gelaufen, und ob er dort schneller ist, ist nicht gemessen.

Für AMD gibt es denselben Weg über den Startmenüpunkt „AMD 3D driver test“ (`gpu=amdgpu`), auch er
gilt nur für diesen einen Start. Mit der
Nachbildung einer Radeon steht der Anmeldebildschirm auf AMDs Anzeigekern. Lehnt der Treiber
die Karte ab, startet der Desktop auf dem Bild der Firmware. Auf echter Hardware lief das noch nicht. `tests/drivers/dead_cards.sh`
lädt die Module von AMD und NVIDIA mit Karten, deren Register nur Einsen oder Nullen liefern.
Beide geben nach wenigen Sekunden auf und nennen den Grund im Protokoll. AMDs Anzeigewerk kann ein stehendes Bild aus einem eigenen
Zwischenspeicher zeigen. Das Modul lässt deshalb die Bildwechsel-Unterbrechung laufen,
solange der Desktop darauf zeichnet.

Das Intel-Modul kommt mit den Lizenztexten daneben nur auf Wunsch ins Abbild:

```bash
scripts/build_drm_module.py --driver i915
cmake -B build -DANYOS_DRIVER_MODULES="$PWD/build/amdgpu/i915.mod"
python3 tests/drivers/intel_boot.py --build build --output build/intel \
    --desktop SYSROOT --module build/amdgpu/i915.mod
```

Das Startmenü zeigt „Intel 3D driver test“ und „AMD 3D driver test“ nur, wenn das passende
Modul in `ANYOS_DRIVER_MODULES` steht. Der Bootloader schreibt die angebotenen Zeilen in das
serielle Protokoll (`[UEFI] Start menu: …`), danach richten sich die Tests.

Dateien der Vorlagen ohne jede Lizenzangabe ersetzt der Bau durch eigene: `devices.c`,
`drm_os_freebsd.h` und `ttm_sysctl_freebsd.h` in `drivers/gpu/linux` sowie `gmch.c` und
`i915_trace.h` in `drivers/gpu/intel/linux`. Welche übrig sind, steht nach dem Bau in
`without-licence.txt`. Karten vor Sandy Bridge lehnt `gmch.c` ab: Ihre Seitentabelle liegt im
Chipsatz, und dafür gibt es in anyOS keinen Treiber.

Der Test wählt den Menüpunkt und prüft an der Nachbildung den Anmeldebildschirm auf dem
eingebauten Display und auf einem Monitor. Ein weiterer Start (`module-lit`) übergibt ein
eingebautes Display, das schon leuchtet und dessen Bild im reservierten Speicher liegt,
wie es ein Notebook tut. Der Treiber schaltet es dabei einmal aus und wieder ein, die Helligkeit
der Firmware bleibt. Den Registerstand dafür hinterlässt der erste Start. Vier weitere Starts
(`module-hang`, `module-gone`, `module-deaf`, `module-slow`) prüfen die Fehlerfälle. Der
Stand einer echten Firmware kann abweichen. Auf echter Hardware ist das nicht gelaufen.

#### Schlaf

Ein Modul meldet mit `ak_power` zwei Funktionen für seine Karte an. Vor dem
Schlaf ohne Strom (S3) legt der Kernel die Karte damit schlafen, danach weckt er
sie, auch wenn der Schlaf nicht zustande kam. Für Linux-Treiber ruft die Schicht
deren eigene Schritte auf (`dev_pm_ops`). Ohne Anmeldung bleibt der Rechner im
leichteren Schlaf.

Eine zweite Grafikkarte, die kein Treiber und kein Modul benutzt, verhindert S3
nicht, solange das Startbild auf einer anderen Karte liegt, die ihr Treiber
zurückholt. Geprüft mit der Nachbildung und einer zweiten Karte von QEMU.

```bash
python3 tests/drivers/intel_gpu.py --socket /tmp/gpu.sock --panel --picture build/gpu.png &
python3 tests/drivers/module_boot.py --module build/amdgpu/i915.mod --memory 3072 \
    --shared-memory --client tests/drivers/gpu_client.c --sleep 6 --brightness 60 \
    --device '{"driver":"vfio-user-pci","addr":"2.0","socket":{"type":"unix","path":"/tmp/gpu.sock"}}' \
    --log build/sleep.log
```

Die Nachbildung verliert dabei alle Register und die Adresstabelle. Danach
stehen Testbild und Helligkeit wieder wie zuvor, und das Programm besteht ein
zweites Mal. Offen sind echte Hardware, ein Programm, das während des Schlafs
auf der Karte rechnet, und amdgpu.

#### Zugriff für Programme

Meldet ein Modul Gerätedateien an, erscheinen sie für Linux-Programme in LXE
unter `/dev/dri` (`card0` nur für root, `renderD128` für alle). Aufrufe,
Deskriptoren und Fehlernummern haben die Form von Linux. Der Kernel verwaltet
Dateien und Abbildungen
([`module/device.rs`](../kernel/src/drivers/module/device.rs),
[`vma/devices.rs`](../kernel/src/memory/vma/devices.rs)), die Schicht übersetzt
([`files.c`](../drivers/linuxkpi/files.c)).

Abgebildete Seiten füllt der Treiber erst beim Zugriff. Er kann sie jederzeit in
allen Prozessen zurücknehmen, danach hat kein Prozessor mehr eine alte
Übersetzung. Signale beenden das Warten im Treiber.

32-Bit-Programme nutzen dieselben Dateien. Für Anfragen, deren Aufbau sich
unterscheidet, rufen Modul und Schicht die Übersetzung des Treibers auf
(`compat_ioctl`). `--bits 32` baut das Testprogramm entsprechend.

Unter `/sys` stehen Hersteller, Gerät und PCI-Adresse der Karte an den Stellen,
an denen libdrm sie sucht (`/sys/dev/char/226:128/device`,
[`sysfs.rs`](../kernel/src/fs/vfs/tmpfs/sysfs.rs)).

```bash
python3 tests/drivers/module_boot.py --log build/module.log
python3 tests/drivers/intel_gpu.py --socket /tmp/gpu.sock --trace build/gpu.trace &
python3 tests/drivers/module_boot.py --module build/amdgpu/i915.mod --memory 3072 \
    --shared-memory --client tests/drivers/gpu_client.c --expect 'CLIENT PASS' \
    --device '{"driver":"vfio-user-pci","addr":"2.0","socket":{"type":"unix","path":"/tmp/gpu.sock"}}' \
    --log build/client.log
```

Der erste Test nimmt eine Abbildung 3000-mal zurück, während drei andere Prozesse
sie lesen. Im zweiten nutzt ein Linux-Programm den i915-Treiber an der
Nachbildung: Es legt Puffer an, bildet sie ab, lässt 1 MiB kopieren, wartet über
einen Zaun, teilt einen Puffer und einen Speicherbereich mit einem Kindprozess
und beendet ein Kind mitten im Warten. Auf echter Hardware ist das nicht geprüft.

Mesa 22.3.6 aus Debian Bookworm läuft unverändert mit diesen Gerätedateien. An
der Nachbildung nennen `vulkaninfo` und
[`gles_client.c`](../tests/drivers/gles_client.c) die Karte „Intel(R) UHD
Graphics (CML GT2)“ mit Vulkan 1.3 und OpenGL ES 3.2. Das zweite Programm
übersetzt Shader und schickt eine Zeichnung ab, die der Treiber bis zum Ende
begleitet. **Ein richtiges Bild ist damit nicht gezeigt:** Die Nachbildung
überspringt 3D-Befehle, der Bildvergleich schlägt dort immer fehl. Das bleibt
echter Hardware vorbehalten. Programme aus einem Linux-Verzeichnis startet

```bash
python3 tests/drivers/module_boot.py … --root VERZEICHNIS \
    --run '/usr/bin/vulkaninfo --summary' \
    --run 'EGL_PLATFORM=surfaceless /usr/bin/gles'
```

#### Ausgabe in Fenster

Programme reichen Puffer der Karte als Deskriptoren über einen Unix-Socket an
`lxegui` weiter (DRI3) und nennen das Bild, das gezeigt werden soll (Present).
`lxegui` bildet die Puffer ab, wartet auf die Karte, kopiert ins Fenster und gibt
den Puffer über einen Zaun zurück. Der Prozessor kopiert also jedes Bild einmal.
Direkt aus dem Puffer der Karte zeigt der Compositor noch nichts an.

[`card_window.py`](../tests/drivers/card_window.py) startet dafür einen ganzen
Desktop mit der Nachbildung. Ein Linux-Programm füllt drei Puffer mit dem
Prozessor und zeigt 60 Bilder in knapp einer Sekunde. Geprüft werden Ereignisse,
Zäune, Bildpunkte im Fenster und das Bild auf dem Desktop. Unveränderte Programme
aus Debian laufen dort ebenfalls: `glxinfo` meldet direktes Rendern mit OpenGL 4.6,
`es2gears_x11` und `vkcube` laufen im Takt. Ihre Fenster bleiben schwarz, weil die
Nachbildung nicht zeichnet.

```bash
python3 tests/drivers/card_window.py --sysroot SYSTEM --client card_window \
    --libraries MESA --output build/fenster --run 'lxe gui /opt/es2gears_x11'
```

Mit `userptr` liest und schreibt die Karte den Speicher eines Programms direkt.
Der Kernel hält die Seiten fest (`ak_user_hold`), bis der Treiber sie freigibt,
auch wenn das Programm sie abgibt oder endet. Vor jedem Auftrag vergleicht der
Treiber, ob unter der Adresse noch dieselben Seiten liegen, und holt sonst die
neuen. Andere Prozesse, die sich die Gerätedatei teilen, bekommen `EFAULT`.
Schreibgeschützter Speicher, private Abbildungen von Dateien und Abbildungen der
Karte werden abgelehnt. In geteilten Abbildungen von Dateien gilt eine Seite, die
nur die Karte beschrieben hat, nicht als geändert. Ob sie auf den Datenträger
gelangt, ist nicht geprüft.
Bei geteilten Puffern meldet `poll` immer Bereitschaft. Der alte Aufruf
`I915_GEM_MMAP` ist abgeschaltet, Programme nutzen `I915_GEM_MMAP_OFFSET`.

## Reproduzieren

```sh
rustc +stable --edition 2021 --test tests/graphics/gpu_boot.rs -o build/gpu-init/check
build/gpu-init/check >build/gpu-init/check.log 2>&1
python3 tests/graphics/gpu_boot.py --fresh --mode stage \
  --image build/gpu-init/anyos-gpu-test.img --output build/gpu-init/verify \
  >build/gpu-init/verify.log 2>&1
```

Der zweite Test braucht KVM, OVMF und eine Testinstallation mit direkter
Anmeldung. Er verwendet ein temporäres Laufwerk über dem unveränderten
Abbild. Mit `--mode amd` und `--mode nvidia` prüft er, ob der Kernel
Standard-VGA korrekt ablehnt. Für eine bereits eingerichtete Testplatte
entfällt `--fresh`. Die Varianten `--expect missing` und `--expect damaged`
erwarten ein entsprechend vorbereitetes Abbild.

Alle sechs Startfälle erreichten den Desktop. In einem weiteren Lauf mit
zwei VGA-Funktionen stimmte die GOP-Zuordnung mit dem PCI-Scan überein.
Für die echte AMD-ACPI-Tabelle bestand der Parser-Test mit simulierten
Controller-Adressen. Beide physischen GPUs benötigen noch den aktiven
Test unter anyOS. [Die RDP-Messwerte](rdp-hardware.md) sind getrennt
von diesen Initialisierungstests zu bewerten.
