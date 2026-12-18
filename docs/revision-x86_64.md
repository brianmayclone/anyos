# anyOS auf x86-64

Testbericht vom 16. Dezember 2026 für die Änderungen seit `36f395b`.
Die Messungen stammen aus mehreren Entwicklungsständen. Alle Gastläufe
verwendeten QEMU. Das Testsystem hat 32 Hardware-Threads. Ergebnisse mit
64 virtuellen CPUs enthalten Wartezeit auf die Einplanung durch den Host.

Die [Anleitung zu Assistant, MCP und Inferenz](ai-inferenz.md) enthält
die neuen Gasttests und den CPU-Vergleich mit llama.cpp.

## Ergänzung vom 17. Dezember 2026

| Bereich | Ergebnis und Grenze |
|---|---|
| [LXE](lxe/cli.md) | GIMP 2.10.34 öffnete ein Testbild, zeichnete eine Linie und stellte die ursprünglichen Pixel per Rückgängig wieder her. Der Offline-Neustart gelang. |
| [WXE](wxe/cli.md) | Die Windows-Version von GIMP meldete ihre Version. Die Oberfläche benötigt noch DirectWrite. Die Tests für DLLs, TLS, Threads, Ereignisse und Dateiabbildungen decken jeweils einzelne Win32-Funktionen ab. |
| [LibreOffice](../tests/compat/libreoffice.py) | LXE installierte Writer und Calc aus Debian Bookworm. Writer öffnete nach dem Offline-Neustart das gespeicherte Dokument. Calc berechnete 12 + 30 und speicherte die Tabelle als ODS. WXE gab die Windows-Version 26.8.3.1 aus. Der Editor bleibt bei der Profileinrichtung stehen. |
| [Blender 3.4.1](../tests/compat/blender.py) | LXE lud 373 Debian-Pakete. Cycles renderte den Startwürfel mit sechs Samples auf der CPU. Nach dem Offline-Neustart liefen die 3D-Ansicht mit Mesa llvmpipe, Zoom, Drehung und Skalierung. Beim erneuten Öffnen der gespeicherten Datei betrug die Skalierung auf allen drei Achsen 2. Der [WXE-Test](https://github.com/brianmayclone/anyos/issues/10) steht aus. |
| Geekbench 7.1.2 | LXE erreichte 2.618 Punkte mit einem Kern und 7.166 mit mehreren Kernen. Der Lauf verwendete vier fest zugeordnete vCPUs und 6 GiB RAM. Der Gast meldete damals einen Kern mit vier Threads. Die spätere Topologiekorrektur ist in diesen Werten noch nicht enthalten. WXE scheiterte beim Start der C++-Laufzeit. Es gibt keinen abgeschlossenen GPU-Wert. |
| [Vulkan](lxe/vulkan.md) | Die CPU-Ausgabe zeigte den animierten Würfel. Im separaten Compute-Test mit aufgewärmtem VirGL-Kontext und sieben Serien von je 64 Aufrufen sank der Median für Berechnung und Rücklesen von 4.096 Werten von 812,5 auf 140,625 µs. Das Ergebnis gilt für diesen Mikrobenchmark. |
| [RDP](rdp.md) | Bei 40 Eingaben über lokales FreeRDP mit 1024 × 768 Pixeln betrug die Zeit bis zum sichtbaren Zeichen im Median 3,33 ms für Bitmaps und 8,92 ms für Software-AVC420. Das 95. Perzentil lag bei 4,40 und 10,10 ms. Netzlaufzeit außerhalb des Hosts ist nicht enthalten. |
| [Agenten](ai-inferenz.md#fenster-über-system-mcp-bedienen) | System-MCP wies veraltete Ziele ab und bediente den Taschenrechner anhand der Steuerelemente. Der [Dienstmanager](services.md) startete den Logger nach Ausfall neu und respektierte einen manuellen Stopp. |
| [GPU-Start](gpu-initialisierung.md) | RAM-Test, fehlende und beschädigte Firmware, normaler Start und beide Herstelleroptionen ohne passende GPU erreichten den Desktop. Ein weiterer Test prüfte zwei PCI-Grafikfunktionen. Der Start mit physischen GPUs bleibt offen. |
| Plattform | [Intel VT-d](intel-vtd.md) lässt sich für einen E1000-Controller getrennt einschalten. [AVM](avm-control-center.md#media-checks-and-concurrent-access) prüft Medien vor dem Start und sperrt beschreibbare Disk-Images gegen weitere Schreiber. |

## Bauen und starten

Die [Testanleitung](../tests/compat/README.md) beschreibt die Abhängigkeiten,
die Rust-Toolchain und das Schwesterprojekt CoreFS. Die lokalen Images
entstehen mit den folgenden Befehlen.

```bash
cmake -S . -B build -G Ninja -DANYOS_OVMF_CODE=/usr/share/qemu/OVMF.fd -DRUSTUP_EXECUTABLE=OFF
ninja -C build -j 6 image bios-image
bash scripts/run.sh --uefi --kvm --std --snapshot
```

Der letzte Befehl setzt KVM-Zugriff voraus und verwendet Standard-VGA.
Der [Grafiktest](../tests/graphics/README.md#gpu-contexts-readback-and-fullscreen)
zeigt, wie man VirGL mit Mesa llvmpipe isoliert prüfen kann. Das Startmenü
ist in den unten genannten Startzeiten enthalten.

## Desktop, Browser und Grafik

| Versuch | Beobachtung |
|---|---|
| UEFI bis Anmeldung auf vier KVM-CPUs, 4 GiB und AHCI | Median einer Serie von 12,427 auf 9,399 Sekunden. Andere Serien schwankten mit der Hostlast. |
| Compositor, 180 Verschiebungen einer transparenten Fläche über Terminal | 2,494 auf 2,466 Sekunden bei gleichbleibendem Präsentationstakt. QEMU-CPU-Zeit 1,11 auf 0,70 Sekunden. |

### Fenster und Skalierung

Die Fensterdekoration und der Inhalt erhalten dieselbe Kantenglättung.
Der Compositor speichert die Deckkraft der Rundung in seiner eigenen
Fensterkopie. Beim Aktualisieren eines Ausschnitts behandelt er nur neu
kopierte Pixel. Auf dem zweiten Bildschirm entfällt die bisherige zweite
Maske. Das Dock und die Fenster verwenden dasselbe 8 × 8-Abtastraster für
die Randpixel. Der [Pixeltest](../tests/compositor_pixels.rs) prüft
Symmetrie, Durchmesser, Deckkraft und wiederholtes Neuzeichnen.

Ein KVM-Gast mit 64 MiB VGA-Speicher wechselte bei geöffnetem Terminal von
1024 × 768 über 1920 × 1080 bei 125 %, 2560 × 1440 bei 150 % und 3840 × 2160
bei 200 % zurück zur Ausgangsauflösung. Die Schriften werden auf der
physischen Zeichenfläche gerastert. Das leere Benachrichtigungsfenster
blieb bei der Vergrößerung außerhalb der sichtbaren Fläche. Die
4K-Ausgabe wurde auch mit VirtIO ohne GL geprüft. Auf VGA mit 16 MiB
reicht der Grafikspeicher für 4K in 32 Bit Farbtiefe nicht aus.

### Speedometer 3.1

Alle Messungen in der Tabelle stammen von der unveränderten Seite
`https://browserbench.org/Speedometer3.1/` in Surf im anyOS-Gast mit
vier vCPUs, 4 GiB und Standard-VGA bei 1024 × 768. Die
[Protokollprüfung](../tests/browser/guest_speedometer.py) bestätigte für
jeden Lauf 200 geladene Testframes und zehnmal die gleichen 20 Gruppen.
Die Punkte und Unsicherheiten stammen von der Ergebnisseite. Die letzte
Spalte summiert die zehn gemessenen Runden einschließlich Vorbereitung.

| Stand | Punkte | Dauer in s |
|---|---:|---:|
| Ausgangslauf mit Darstellungsfehlern in Diagrammen | 0,502 ± 0,015 | 1.208,608 |
| Erster Mitschnitt | 0,690 ± 0,015 | 766,487 |
| Zweiter Mitschnitt, zeitweise parallele 64-CPU-Tests | 0,683 ± 0,027 | 771,177 |
| 113 mit parallelem LXE-Build | 0,784 ± 0,019 | 708,849 |
| 116 mit überarbeiteter Selektorsuche | 0,807 ± 0,015 | 695,544 |
| 119 mit neuem Interpreterpfad, Layout und direktem Aufwecken | 1,06 ± 0,021 | 501,061 |
| 120 mit korrigierten Zeitabständen für verkettete Timer | 1,06 ± 0,017 | 504,760 |
| 121 mit asynchronen Snapshots eingebetteter Seiten | 0,989 ± 0,031 | 533,936 |
| 122 mit optimierten JS-Objektzugriffen | 1,01 ± 0,033 | 526,191 |
| 123 mit nativen Rechenfunktionen, zusammengefassten VM-Befehlen und neuer Rasterisierung | 1,06 ± 0,033 | 506,809 |
| 127 mit schnellerem Systemaufruf, weniger JS-Allokationen und wiederverwendetem Layout | 1,40 ± 0,067 | 385,496 |
| 128 mit direktem Indexzugriff in zusammenhängenden JS-Arrays | 1,57 ± 0,082 | 348,567 |
| 129 mit neuer Positionssuche und parallelen Gasttests | 1,45 ± 0,098 | 381,325 |
| 130 mit schnellerer Suche in der Prototypkette und parallelen Builds | 1,26 ± 0,087 | 434,333 |
| 131 mit korrigierten CSS-Drehungen, maximiertem Fenster und parallelen GPU-Tests | 1,24 ± 0,061 | 430,635 |
| 133 mit korrigierter CSS-Kaskade und verschachtelten Flex-Zeilen, maximiertes Fenster | 1,89 ± 0,045 | 285,623 |
| 134 mit optimierten JS-Vergleichen und korrigierten Eingabefeldern, maximiertes Fenster | 2,04 ± 0,056 | 278,625 |

Lauf 133 auf Stand `78e731a59` lief mit serieller Protokollierung ohne
weitere Testgäste und ohne Bildschirmaufnahme. Die Prüfung bestätigte 200
Frames und 580 vollständige Aktionspaare. Die höchsten Medianzeiten ohne
Vorbereitung hatten TodoMVC-Preact-Complex-DOM (3.302 ms),
React-Stockcharts-SVG (1.924,5 ms) und TodoMVC-jQuery (1.781,5 ms).
Allein das Abhaken der Preact-Liste dauerte im Median 1.570 ms.
Die Unterschiede in der Systemlast erlauben keine isolierte Aussage zur
Wirkung der Layoutänderungen. Das [Zwischenziel von 5 bis 7 Punkten](https://github.com/brianmayclone/anyos/issues/517)
bleibt offen.

Lauf 134 mit Surf und libwebview auf Stand `5c7515ea1` lief ohne weitere
Testgäste. Die Prüfung bestätigte 200 Frames und 580 vollständige
Aktionspaare. TodoMVC-Preact-Complex-DOM benötigte im Median 3180,5 ms,
davon 1349,5 ms zum Abhaken der Liste. Bei React-Stockcharts-SVG stieg
der asynchrone Anteil der Render-Aktion von 25 ms in Runde 1 auf
469 ms in Runde 10. Bereits in Lauf 133 stieg er von 27 auf 498 ms.
Die Ursache ist offen.

Ein separater [Test der Speicherverwaltung](https://github.com/brianmayclone/anyos/issues/562)
zeigte einen Fehler in libheap. Beim Teilen eines freien Blocks gingen
16 Byte große Reststücke verloren. Ein Host-Test rasterte dasselbe
SVG-Diagramm mit 300 Kerzen 24-mal bei 800 × 600 Pixeln. Für kleine
Allokationen nutzte der Test die Freiliste von anyOS mit simuliertem
Speicherwachstum, ab 64 KiB den Host-Allocator. Vor der Korrektur wuchs
die Freiliste von 306 auf 2.206 Einträge. Danach blieb sie bei einem
Eintrag. Der Median der letzten vier Renderzeiten sank von 286,7 auf
14,8 ms bei identischen Pixelprüfsummen. Eine weitere Messung im Gast
muss klären, wie stark sich das auf Speedometer auswirkt.

Ein ergänzender Host-Test mit dem Preact-Bundle von Speedometer 3.1
verglich vier Laufpaare in wechselnder Reihenfolge. Nach dem Anlegen von
100 Aufgaben wurden in einem DOM mit 6.034 Knoten alle 100 Kontrollkästchen
umgeschaltet. Mit den optimierten Vergleichssprüngen und Nullprüfungen in
libjs sank der Median der Ereignisverarbeitung einschließlich DOM-Änderungen
von 1.280 auf 1.185 ms. Die Zahl der Aufrufe der Interpreter-Hauptschleife
sank im Profil von 54.141.067 auf 48.606.523. Die Hostlast schwankte.
Dieser Teiltest lässt Layout und Darstellung aus und ergibt keinen
Speedometer-Punktwert.

Lauf 131 endete mit 200 Frames und 580 vollständigen Aktionspaaren.
Die Aufnahme `build/videos/speedometer-anyos-131.mp4` dauert 440,167 Sekunden.
Von 13.205 Ausgabe-Frames wurden bei 90 Abtastzeitpunkten Bilder wiederholt.
Der Test mit der höchsten medianen Zeit ohne Vorbereitung war
`TodoMVC-Preact-Complex-DOM` mit 6.213 ms.

Die Last war unterschiedlich. Für Lauf 129 und 130 bestätigte der Prüfer jeweils alle 580
Messpaare. Der isolierte Bibliothekstest mit 2.000 Listeneinträgen und
25 Abfragen von `li:nth-child(odd):not(.hidden)` brauchte rund 2 statt
29 ms. Die Suche nach geerbten Eigenschaften im isolierten
JS-Test verkürzte sich im Median von 15,23 auf 8,77 ms. Beide neuen
Gesamtläufe waren langsamer als Lauf 128. Der Einfluss der parallelen
Arbeiten lässt sich mit diesen Messungen nicht trennen. Ein Effekt der GPU-Unterstützung lässt sich aus
diesen VGA-Läufen nicht ableiten. Die separate Vergleichsmessung in Chrome
auf dem Host ergab 38,8 ± 6,7 Punkte. Die unterschiedlichen Umgebungen
erlauben keinen direkten Leistungsvergleich der Engines.

Stand 128 liegt 12 Prozent über Stand 127. Das Ziel von 10
Punkten bleibt offen. Bei Stand 120 entfielen 177,702 der insgesamt
296,587 synchron gemessenen Sekunden auf drei Testgruppen. Ihre Medianzeiten
ohne Vorbereitung lagen bei 6,497 s für NewsSite-Next, 5,871 s für
TodoMVC-Preact-Complex-DOM und 5,482 s für NewsSite-Nuxt. Der Median aller
580 asynchronen Teilmessungen sank von 73 ms bei Stand 116 auf 29 ms bei
Stand 120. Die synchronen und asynchronen Zeiten sind Messwerte der Seite.
Sie enthalten keine Aufschlüsselung nach CPU-Funktionen. In den Durchgängen 119 und
120 wurden alle 58 Messpaare je Runde geprüft. Der Export
unter `build/benchmarks` enthält `speedometer-120.csv` für die Gruppen und
`actions-120.csv` für die einzelnen Aktionen.

Für Stand 127 liegen alle 580 Messpaare in `actions-127.csv` und die
Gruppenergebnisse in `speedometer-127.csv`. Die längste Gruppe war
TodoMVC-Preact-Complex-DOM mit 5,278 Sekunden im Median ohne Vorbereitung.
Die Aufnahme `build/videos/speedometer-anyos-127.mp4` dauert 394,9 Sekunden.
In 27 von 11.847 Aufnahmeintervallen wurde das vorherige Bild wiederholt.
Der separate Scrolltest fand bei 150 Abtastungen keine weißen Lücken.
Der Abstand zwischen Bildänderungen betrug im Median 33 ms und maximal
355 ms. Der Test belegt daher keine durchgehend flüssige Darstellung.

Stand 128 bestand die Prüfung aller 580 Messpaare. Die Medianzeit
von TodoMVC-Preact-Complex-DOM sank auf 4,548 Sekunden. Die Dateien
`actions-128.csv` und `speedometer-128.csv` enthalten die Einzelwerte.
Die Aufnahme `build/videos/speedometer-anyos-128.mp4` dauert 358,5 Sekunden
mit 10.755 Bildern und 63 verspäteten Abtastungen. Die Skala auf der
Ergebnisseite wird teilweise abgeschnitten. Während dieses Laufs
liefen zeitweise weitere KVM-Gäste und Builds auf dem Host.

Der x86-64-Einstieg für Systemaufrufe liest die logische CPU-Nummer
auf geeigneten Prozessoren über RDPID aus TSC_AUX. Alternativ nutzt
er RDTSCP oder den lokalen APIC. Im KVM-Test benötigten 250.000 Aufrufe
von getpid vor der Änderung 871 ms und mit RDPID 26 ms im Median von
drei Messungen. Bei ausgeblendetem RDPID ergaben sich mit RDTSCP 51 ms.
Ohne beide CPU-Funktionen dauerte der APIC-Pfad 6.463 ms. Diese
Einzelmessung lässt sich nicht auf die Gesamtlaufzeit von Surf übertragen.

In Stand 123 belegten dieselben drei Testgruppen 179,824 von 300,294
synchron gemessenen Sekunden. Alle 580 Messpaare wurden geprüft. Der Median
der asynchronen Zeiten lag bei 30,5 ms. Die Ergebnisse von 120 und 123
unterscheiden sich beim Punktwert nicht. Die 15.480 Bilder der Aufnahme
`speedometer-anyos-123.mp4` umfassen 516 Sekunden ohne ausgelassene
Abtastung. Die Aufnahme entstand vor dem Vorziehen der Layoutberechnung
bei langem Scrollen und dem späteren Aufschub der Rasterisierung in
eingebetteten Seiten. Die Reihen 122 und 123 liegen auch als CSV vor.

Die [JavaScript-VM](../libs/libjs/EXECUTION.md) verwendet für ausgewählte
numerische Aufrufe vorkompilierte Funktionen. Sie kann Objekte, Strings,
BigInts, Debugging und die Prüfung des Schrittlimits weiterhin im
Interpreter behandeln. Dynamische Maschinencodeerzeugung bleibt offen.
Ein [Aufruftest](../tests/browser/numeric.html) im Gast prüft sieben
Animationsframes mit je 150.000 Aufrufen und die endgültige Breite eines
Fortschrittsbalkens. Die mediane Rechenzeit pro Durchgang fiel in der
Standard-VGA-VM von 32 auf 20 ms. Der spätere VirGL-Lauf mit llvmpipe
brauchte 22 ms. Die JS-VM räumt jetzt die Kopie des Ergebnisses auf,
die zuvor nach jedem Skript auf dem Operandenstapel blieb.

Die [Rastermessung](../tests/browser/README.md#isolated-tile-rasterization)
ergab für eine gemischte Testkachel 3,274 und 0,270 ms. Dieser Vorteil
gilt nur für die isolierte Zeichenoperation. Im [Scrolltest](../tests/browser/guest_scroll.py)
mit 360 Abschnitten und 120 Radschritten erreichte Surf nach dem Vorziehen
des progressiven Layouts die Abschnitte 132 und 133 statt 86 und 87.
Es gab in beiden neuen Läufen bei je 150 Stichproben keine weiße Lücke
im geprüften Streifen. Die längste Zeit zwischen zwei sichtbaren Änderungen
schwankte zwischen 134 und 396 ms. Die Messung belegt keinen durchgängigen
Bildtakt und prüft keine extern geladenen Bilder.

Die komplette Aufnahme `speedometer-anyos-120.mp4` unter `build/videos` zeigt
den Start und das Ergebnis. In 514,867 Sekunden zeichnete der Recorder
15.446 Bilder ohne verpasste Abtastungen auf. Die Skala über dem Zahlenwert
wird weiterhin verzerrt dargestellt.
Die 30 Bilder pro Sekunde bezeichnen die Aufnahmerate. Surf kann einzelne
Bilder wesentlich länger anzeigen. Die kurzen Clips `bild-anyos-119.mp4`,
`strati-anyos-119.mp4`, `forger-showcase.mp4` und `fensteranimation.mp4` stammen aus
verschiedenen Revisionen. Zum Aufnehmen einer weiteren Sitzung mit einem freien
QEMU-Monitorsocket den folgenden Befehl verwenden und mit Strg+C beenden.

```bash
python3 tests/browser/record_desktop.py /pfad/zum/monitor.sock build/videos/test.mp4
```

Zwischen den Mitschnitten wurden Bildauswahl, Blocklayout und Mausereignisse
weiterbearbeitet. [Browsertests](../tests/browser/README.md) beschreiben
die Einzelmessungen. Ein Hosttest ohne fehlende Kacheln misst die
Rasterisierung. Er sagt nichts über noch ausstehende Bilder, Animationen
oder die vollständige Ausführung des Seiten-JavaScripts aus. Offene Punkte
sind unter anderem React-Hydration, SVG, Canvas und CSS-Details.

Beide Startwege erreichten den Desktop und führten `uname -a` aus.
Mit dem [Fehlertest](../tests/compat/fault_exit.py) lösten fünf
unabhängige Testprogramme absichtlich einen ungültigen Maschinenbefehl
aus. In allen fünf Fällen kehrte die Sitzung nach dem Absturzdialog
zur Shell zurück und startete ein neues Programm. Das prüft die
Wiederherstellung der Sitzung. Die insgesamt freigegebene Speichermenge
wurde nicht erfasst.

### Browser und Netzwerk

Zwei abwechselnde [Layoutmessungen](../tests/browser/layout-captures.md)
mit demselben BILD-Dokument von 10.461 Knoten ergaben bei identischen
Pixelprüfsummen einen Rückgang von rund 197 auf 81 MiB Spitzenspeicher.
Neun Durchgänge mit schrittweiser Berechnung tieferer Seitenbereiche
dauerten 2,48–2,56 statt 5,09–5,17 Sekunden. STRATI stimmte beim letzten
Vergleich an Kopfzeile und Dock mit Chromium überein.

In je drei frischen Gaststarts mit der Live-Seite von BILD wurden ab
Navigationsbeginn folgende Mediane gemessen. Die Werte stammen aus den
Surf-Protokollen. Die Netzantworten und die Hostlast schwankten.

| Arbeitsschritt | Vor der Priorisierung | Nur Bilder im Rückstau zählen | Zusätzlich zwei frühe Bildanfragen |
|---|---:|---:|---:|
| HTML an die Ansicht übergeben | 297 ms | 510 ms | 264 ms |
| Erstes fertiges Layout | 1.447 ms | 1.315 ms | 931 ms |
| Erstes dekodiertes Foto von images.bild.de | 3.724 ms | 1.444 ms | 555 ms |
| Interne Phase interactive | 6.500 ms | 5.276 ms | 4.953 ms |

Unmittelbar vor den beiden frühen Anfragen lagen die Mediane mit dem
neuen Layoutcode bei 1.225 ms für das erste Foto und 5.723 ms für
interactive. Beim Warten auf CSS bleiben Bilder mit `loading=lazy` oder
`fetchpriority=low` von der frühen Auswahl ausgeschlossen. Nach dem Layout
entscheidet die Position im sichtbaren Bereich. Die Auswahl der nächsten
Anfragen sortiert jeweils nur noch eine kleine Gruppe. Ein dekodiertes
Foto ist noch kein auf dem Monitor sichtbares Bild.

Die neuere Bildwarteschlange berücksichtigt den sichtbaren Anteil beider
Achsen und reserviert vier Plätze für sichtbare Bilder. Im Gast mit 75 kleinen
Symbolen und 110 großen Bildern begann die erste große Anfrage nach 396 statt
1.610 ms. Nach 34 Mausradschritten war die sichtbare Füllung in beiden
Varianten erst bei der Stichprobe nach 1,28 s nachweisbar.

Die neue BILD-Aufnahme zeigt nachladende Bilder. Im zweiten Live-Lauf blieb
ein großer Bereich auch bei Rückwärtsbewegung und nach dem Laden leer.
Das gespeicherte Layout enthält dort einen Werbeplatz vor zwei kleineren
Artikeln. Die kurze Aufnahme zeigte keine Weiterleitung zum Blockerhinweis.
Die komplette Skriptausführung und die Funktion der Werbeinhalte sind offen.

Bei den [lokalen Netztests](../tests/network/README.md) stieg der
Durchsatz einer HTTP-Verbindung nach der geordneten Zustellung aus IRQ
und Polling für VirtIO von 11,43 auf 67,01 MiB/s und für E1000 von 17,91
auf 124,11 MiB/s. Bei vier parallelen Verbindungen wurden 72,12 bzw.
74,73 MiB/s gemessen. Diese Werte betreffen lokale Übertragungen in QEMU.

Der Compositor übersetzt die Mausradrichtung von der Kernelkonvention
(positiv nach unten) zu AnyUI (positiv nach oben). VMMouse liefert die
Kernelrichtung direkt, USB HID und VirtIO konvertieren beim Einlesen.
Mit den Standardeinstellungen erreichten das USB-Tablet und VMMouse auf
der lokalen Testseite das Seitenende. Nach der Rückkehr entsprach der
Vergleichsbereich von 883 × 534 Pixeln dem Anfangsbild. Ein erster
VMMouse-Lauf direkt nach dem Fensterstart zeigte keine Bewegung. Nach
Zeigerbewegung und in einer weiteren Probe funktionierte das Scrollen.
Änderungen an „Natürliches Scrollen“ werden beim Compositorstart geladen.

### Browser, JavaScript und Ereignisverarbeitung

* Der Interpreter übergibt Funktionsargumente direkt an lokale Variablen
  und behandelt häufige Zugriffe auf Array-Indizes ohne den Umweg über
  eine Zeichenkette. Sieben isolierte JS-Aufgaben mit 15 abwechselnden
  Messungen benötigten zusammen im Median 127,73 statt 189,24 ms.
  Ein zusätzlicher Vergleich von 120 Aktualisierungen einer Liste mit
  512 Zeilen benötigte 109,90 statt 130,51 ms für dieselben 3.840 Änderungen.
* JavaScript liest eine Dezimalzahl in einem Schritt. Das verhindert, dass
  ein gerundeter Wert beim Zugriff auf eine Objekteigenschaft einen anderen
  Schlüssel erhält. Die Zahlenformatierung berücksichtigt Überträge,
  Nachkommastellen, Exponentialschreibweise und Rundung an der Halbgrenze.
  Der Vergleich mit Node.js umfasste 40.989 Eingaben und fünf Formate.
* Selektoren werden einmal pro DOM-Abfrage aufbereitet. Bei 100 Abfragen in
  einem Teilbaum mit 6.002 Knoten sank der Median von 41,49 auf 7,78 ms.
  Die CSS-Auflösung und das Layout zweier Listen mit 640 Zeilen sowie
  einer Liste mit 400 Zeilen und Geschwisterselektor benötigten im
  isolierten Vergleich 20 bis 69 Prozent weniger Zeit. Für jeweils zwei
  Zustände blieben alle sechs Pixelprüfsummen gleich.
* Bei synchronen Geometrieabfragen kann ein eingebettetes Dokument mit
  weniger als 4.096 Knoten ein vorheriges vollständiges Layout wiederverwenden.
  Attributwerte müssen genau übereinstimmen. Änderungen an Text, Baum,
  Schriften oder Stylesheets verwerfen die Wiederverwendung. Tests vergleichen
  Geometrie und gezeichnete Pixel mit einem vollständigen Neuaufbau.
* Der [AnyUI-Test](../tests/anyui_queue.rs) prüft 16.384 Aufträge von vier
  Produzenten und den Übergang in den Wartezustand. Die erste Übergabe
  weckt bei Bedarf den UI-Thread über dessen Event-Kanal. Surf weckt
  seinen JavaScript-Worker ebenfalls per Nachricht. Bei aktiven Tabs gilt
  für kurze Timer eine Untergrenze von 4 ms. Animationsframes fordern
  weiterhin 16 ms an. Ruhende Hintergrundtabs werden gedrosselt.
  Die VM hatte zusätzlich jeden erneuten Aufruf derselben Funktion nach
  einer stillen Phase um mindestens 250 ms verzögert. Nach dem Entfernen
  dieser zweiten Drosselung benötigt der [Test](../tests/browser/script_timer_handoff.html)
  zwischen dem letzten Intervall und dem Animationsframe 890 statt 3.321 ms
  auf Standard-VGA und 909 statt 3.334 ms auf VirGL mit llvmpipe. Die Werte
  enthalten eine bewusst gewählte Ruhepause von 800 ms.

### AnyUI und Videowiedergabe

Schalter, Checkboxen, Optionsfelder und Schaltflächen teilen sich einen
Animationstakt. Die Titelleiste übernimmt beim Themewechsel die neue Palette
vor dem nächsten Zeichnen. Schatten, abgerundete Rahmen und Fokusringe
berücksichtigen den geänderten Ausschnitt. So dunkeln unveränderte Pixel
bei Teilaktualisierungen nicht mehr nach. Die horizontale Optionsgruppe
aktualisiert die Geschwister vor den Ereignisrückrufen. Der Gastmitschnitt
`anyui-controls.mp4` zeigt die Demo bei 100 und 150 Prozent. Isolierte
Geometrieprüfungen decken zusätzlich 125, 200 und 300 Prozent ab. Der
Schriftbenchmark mit 2.000 Zeilen SF Pro benötigte auf dem Host im Median
23,984 statt 31,714 ms. Die Messung gilt für den Textpfad.

Der [Video Player](video-codecs.md) verwendet ein ladbares FFmpeg-Modul.
Im wiederholten [Gasttest](../tests/graphics/video.md) mit MPEG-1, MPEG-2,
H.264 und H.265 meldete er 480 ausgegebene und null verworfene Frames.
Die Full-HD-Quellen mit 30 Bildern pro Sekunde wurden auf einen kleineren
Desktop skaliert. Das Video `anyos-hevc-player.mp4` zeigt einen in HEVC
kodierten Ausschnitt aus Forger, der in anyOS wiedergegeben wurde.

### Grafik

[LibGPU](../tests/graphics/virgl.md) vermittelt zwischen Treibermodulen,
Compositor, LibGL und Surf. Der Kernel trennt die VirGL-Kontexte nach
Adressraum. Der Desktop kann Transparenzen, Texturen und Fensterverformung
auf dem GPU-Pfad zusammensetzen. Neue Unschärfefilter und der Rückweg
zum Framebuffer kosten weiterhin CPU-Zeit. Fensteranimationen beginnen
nach vier schnellen Bildern und pausieren bei Überschreiten des Zeitbudgets.
Die Wiederaufnahme erfordert zwölf schnelle Bilder.

Surf prüft die ersten drei geeigneten Ausschnitte jeder Operation gegen
die CPU. Die [Testseite](../tests/graphics/paints.html) zeigte unter
VirGL mit llvmpipe einen Vorteil für große radiale Farbverläufe.
Gedrehte Ebenen waren auf der CPU schneller. Bei BILD und STRATI blieben
die untersuchten deckenden Bilder auf dem optimierten CPU-Pfad. Ein
Geschwindigkeitsgewinn der ganzen Webseiten durch die GPU ist offen.

Kleine Änderungen an transparenten Fenstern können den betroffenen
Texturausschnitt per `replace_rect` aktualisieren. Im Test mit einer
192 × 112 großen Animation im 900 × 628 großen Fenster sank die
Übertragungsmenge von 2.260.800 auf 86.016 Bytes. Alle 540.000 Pixel des
Fensterinhalts stimmten mit dem bisherigen VirGL-Pfad überein. Die Zeiten
für 180 Bilder streuten deutlich. Daraus folgt keine gesicherte FPS-Aussage.

Der [Gasttest für Surf](../tests/browser/guest_paint.py) prüft CSS-Selektoren
und diagonale Farbverläufe auf drei Kacheln. Konkurrierende Selektoren
derselben Regel werden pro Element und Pseudoelement nach Spezifität
ausgewertet. Für lineare Farbverläufe ersetzt ein Zeichenbefehl die bisherige
Zerlegung in Rechtecke. VirGL tastet eine eindimensionale Farbtextur entlang
der Gradientenachse ab. Der Referenzvergleich fand in den drei Proben keine
Abweichungen über der Kanaltoleranz von zwei Stufen. Die CPU war hier
schneller als der vollständige Weg über llvmpipe und blieb aktiv.

[Forger und GL Demo](../tests/graphics/forger.md) unterstützen den
Vollbildwechsel mit Alt+Enter. In gleichartigen Forger-Traces sank der
Median von 170 auf drei Übergaben pro Bild. Im späteren Showcase mit
zusätzlicher Wiederverwendung der Schattenkarte war es bei ruhender
Startkamera eine Übergabe im Median. Beide Reihen umfassen je 300 Bilder
nach 30 Aufwärmbildern im 800×600-Fenster. Der neue Mitschnitt
`forger-revision.mp4` zeigt den Wechsel zu 1024×768, Inventar, Handwerk,
Abbau und eine Fackel. Er stammt von VirGL mit llvmpipe auf der Host-CPU.

Der [Forger-Lauf mit neuen Waldtexturen](../tests/graphics/forger.md)
nutzte VirGL und den NVIDIA-EGL-Kontext der geteilten RTX 5090. Der
Median lag im Fenster bei 61,5 und im Vollbild bei 62 FPS. Bei der
Aufnahme kamen 6 von 900 Bildern verspätet an. Die Reflexionen entstehen
durch Strahlen im Fragmentshader. Die getrennte [Path-Tracing-Vorschau](../tests/graphics/paths.md)
nutzt eine optionale Treiberschnittstelle für bis zu vier Kugeln und
zwei Reflexionen. Alle 49.152 geprüften Pixel lagen innerhalb der Toleranz
von einer Stufe pro Farbkanal.

**Offener Fehler auf AMD.** Bei einem früheren VirGL-Lauf der GL Demo
kam es beim Abschalten der Schatten mit aktiven Reflexionen zu einem
automatischen Reset der Host-GPU. Der korrigierte Ablauf wurde auf
llvmpipe überprüft. Die Ursache des Resets und die Wiederholbarkeit auf
der Hardware sind ungeklärt. Native NVIDIA-, AMD- und Intel-Treiber im
Gast nutzen den Firmware-Framebuffer. Allgemeines OpenCL, GPU-Tensoren und
dedizierte Raytracing-Einheiten bleiben offen. Die verfügbaren Reflexionen
verwenden Grafikshader. Der [Plan für externe Treiber](externe-treiber.md)
belässt die Privilegstufen unverändert.

### Linux-OpenGL und Chrome

[LXE mit GLX](lxe/glx.md) unterstützt drei Wege. Im Standard-VGA-Gast
lief Mesa llvmpipe im Linux-Prozess. Der Test verglich Farben im
Vorder- und Rückpuffer nach dem Tausch. Mit `lxe gui --indirect`
verarbeitete der anyOS-Treiber einen Teil der GLX-Zeichenbefehle auf der
geteilten RTX 5090. Der Test verglich die Farben eines Dreiecks im Gast
und auf dem Desktop. Mit `lxe gui --virgl` erzeugt das Debian-Mesa des
Linux-Prozesses die Grafikbefehle. Der direkte Test meldete
`vendor=Mesa/X.org renderer=virgl`. Beide Pfade bestanden zusätzlich
sechs Pixelvergleiche für ein transformiertes Dreieck und ein Viereck.
Für 120 Pufferwechsel bei 448 × 256 Pixeln benötigte der direkte Pfad
in zwei Entwicklungsständen 3.099 und 585 ms. Der Fensterserver liest
das Bild weiterhin zurück.

Chrome 159 hat mit vier vCPUs und 6 GiB mehrfach die lokale Seite geladen,
auf die Tastatur reagiert, eine zweite Seite geöffnet, per Suchfeld ein
Canvas-Diagramm aktualisiert und gescrollt. Mit Standard-VGA sperrte
Chrome WebGL für den erkannten Software-Renderer. Über
`lxe chrome --virgl /opt/webgl.html` funktionierte WebGL 2 auf der
geteilten RTX 5090. Die Seite kompilierte zwei Shader, zeichnete ein
Dreieck und bestätigte die Farben per `gl.readPixels` im Dreieck und
im Hintergrund. Die Desktopprüfung bestätigte den Farbwechsel und das
saubere Beenden. Chrome lief als UID 1000 mit getrenntem Profil.
Die Tests verwendeten lokale Dateien im abgeschotteten Gast. Der
Grafikprozess meldete bei der VGA-Prüfung `Sandboxed = no`.
Linux-Seccomp bleibt offen.

## Kernel

### Anonyme Pipes und Unix-Sockets

Beim Chrome-Start unter LXE waren die 64 Einträge der alten Pipe-Tabelle
belegt. Ein separater Test erreichte in vier Runden jeweils 32 verbundene
Socketpaare. Jedes Paar braucht zwei Übertragungsrichtungen. Der Kernel
verwaltet jetzt bis zu 320 Richtungen in einer gemeinsamen Tabelle.
Puffer und Wartelisten werden nur für belegte Plätze angelegt. Eine
vollständige ID-Prüfung beim Tabellenzugriff unterscheidet nacheinander
vergebene Einträge desselben Platzes.

Der [LXE-Gasttest](../tests/compat/linux_namespace.c) baut in vier Runden
jeweils 96 Socketpaare gleichzeitig auf. Er prüft für jedes Paar den
Inhalt, das Dateiende nach Schließen des Senders und die Wiederverwendung
der freigegebenen Plätze. Der [Chrome-Test](../tests/compat/linux_gui.md)
verlangt zusätzlich sichtbaren Seiteninhalt und eine Reaktion auf Eingaben.

### Speicher und Scheduling

* Die [x86-Topologie](architecture.md#x86-64-processor-topology) umfasst bis
  zu 64 logische CPUs, NUMA-Zuordnung per SRAT, Entfernungen per SLIT,
  lokale Speichervergabe und eine Lastverteilung mit Berücksichtigung der
  Entfernung bei gleicher Last. `sysinfo --numa` zeigt die CPU-Masken und
  die Distanzmatrix. Das aktuelle xAPIC-Verfahren benötigt IDs unter 255.
* Der Test mit vier NUMA-Knoten und 1 TiB adressiert 1.024 belegbare
  GiB-Bereiche. Pro Bereich prüft KUnit eine Seite, die Rückübersetzung
  der Adresse und einen unabhängigen CoW-Zähler. Mit 5.644 Einzel- und
  155 Integrationsprüfungen liefen auch die vier lokalen Zuteilungen durch.
  Der Speicher des KVM-Gasts wird bei Bedarf belegt. Ein physischer Rechner
  mit 1 TiB oder ein Schreibtest über die gesamte Kapazität steht aus.
* Für die häufige Prüfung leerer Signalwarteschlangen speichert der
  Kernel die zuletzt geprüfte Thread-ID und verwirft den Eintrag bei
  Änderungen. Im instrumentierten 64-CPU-Vergleich sanken die Zugriffe
  auf den Scheduler-Lock von 17,46 auf 1,31 Millionen und die umkämpften
  Zugriffe von 8,47 Millionen auf 32.495. Die über alle vCPUs summierte
  Wartezeit sank von 131,82 auf 0,44 Sekunden. Das ist keine Messung der
  Gesamtlaufzeit. Frühere Paralleltests hatten Wartezeiten von über 200 ms
  und einen Timeout gemeldet.
* Die frühere 128er-Warteschlange für aufgeschobene Aufräumarbeiten
  konnte noch benötigte Einträge überschreiben. Jetzt tragen die
  betroffenen Threads die Aufträge selbst. Der Reaper übernimmt sie in
  Gruppen von 32 und bearbeitet sie außerhalb des Scheduler-Locks.
  Auch der Auftrag für den letzten Adressraum eines abgestürzten
  Prozesses bleibt am Thread. Der Reaper wartet auf den CR3-Wechsel
  und prüft weitere Benutzer des Adressraums vor der Freigabe.
  [Der Hosttest](../tests/thread_cleanup.rs) erzeugt 4.096 Aufträge
  mit 64 Produzenten und prüft die Freigabe in zwei Etappen.
* Der Kernel hält bis zu zwei private Rücklesepuffer von höchstens
  je 8 MiB vor. Er gibt sie beim Prozessende oder Verdrängen frei.
  Bei einer Größenänderung bleibt das bisherige Renderziel bis zur
  erfolgreichen Umschaltung verfügbar.
* Die Seitentabellen werden vor der Veröffentlichung genullt, damit ein
  zweiter Kern keinen uninitialisierten Eintrag verwendet. Der gemeinsame
  Seitenfehler-Test `ptwalk` und der Abbruchtest `exitgroup` prüfen
  Prozessende bei parallelen Speicherzugriffen.
* Private Seiten können bei `fork` per Copy-on-Write geteilt werden.
  Das [Swap-Verfahren](kernel-config.md) verwendet einen exFAT-Bereich und
  unterstützt explizit auslagerbare native und ausgewählte anonyme
  Linux-Abbildungen. Es umfasst noch keine beliebige Auslagerung von
  gemeinsamem Speicher, Geräteabbildungen oder allen mehrfädigen Prozessen.
* Gleichzeitige Änderungen des Heap-Endes über `brk` und `sbrk` werden
  pro Adressraum serialisiert. Der Kernel bündelt die Freigabe vieler
  Speicherblöcke. Der Test mit 4.097 Blöcken und einer fragmentierten
  Freiliste benötigte im Modell 2,17 statt 133,37 ms. Eine einmalige
  Heap-Lock-Warnung beim Start des Rechner-Tests war im nächsten gemeinsamen
  Win32-Lauf nicht reproduzierbar. Ihre Ursache ist nicht nachgewiesen.
* Zusätzliche AHCI-Ports reservieren den Hardware-Slot exklusiv bis zum
  Abschluss des gepollten Befehls. Dies gilt auch für das Leeren der
  Schreibpuffer.
* AHCI-Tests umfassen Neustarts, Datenpersistenz, Zeitgrenzen und simulierte
  Lese- und Schreibfehler am Swap-Bereich. Während des langen Selbstbaus
  traten einzelne lange Haltezeiten des I/O-Locks auf. Tests auf realen
  AHCI-Controllern stehen aus.

## Linux- und Windows-Programme

Die [Kompatibilitätstests](../tests/compat/README.md) starten jeweils vom
Desktop im Gast. Ein frischer Debian-Bootstrap, Entpacken, `ldconfig`,
XCB und die beiden Mosaic-Editoren wurden auch offline nach dem Neustart
geprüft. Node.js führte Timer und Dateizugriffe aus. Rust und Cargo bauten
und starteten ein Offline-Projekt. Der Test für `gh` prüft die lokale CLI.

LXE erzeugte ein eigenes UEFI-Image. Auf dem früheren Stand waren es
322 Schritte. Beim erneuten Selbstbau mit dem externen Videomodul fehlte
anfangs die Debian-Verknüpfung von `awk` auf das vorhandene `mawk`. LXE
ergänzt die Verknüpfung nun beim Entpacken und über `lxe repair`. Nach
dieser Reparatur liefen im bereits eingerichteten, vom Netz getrennten Gast
die 233 verbleibenden Ninja-Schritte durch. Der Test extrahierte das 4-GiB-Image,
startete es separat und las über `uname -a` vier CPUs und x86-64 aus.

Eine Kopie dieses Selbstbaus erhielt Testvideos und eine Kurzbezeichnung
für den enthaltenen Player. Kernel, Bootloader und die 4.825.944 Bytes große
`ffmpeg.so` stammten aus LXE. Die Tests für MPEG-1, MPEG-2, H.264 und H.265
erkannten bewegte Bilder. Der Player meldete je 120 ausgegebene Frames ohne
Auslassungen. Das ist ein inkrementeller Build mit bereitgestellter
Linux-Toolchain. Spätere Änderungen an Surf, JavaScript und AnyUI sind in
diesem Selbstbau noch nicht enthalten. Einschränkungen der Linux-ABI betreffen
unter anderem `mprotect` und die Prozessaffinität.

[Externe Win32-Tests](../tests/compat/windows_apps.md) verwenden die
Wine-10-Ausgaben von Notepad und WordPad und einen separaten Win32-Rechner.
Die Tests prüfen Dialoge, Eingaben, Speichern von Text und einfache Rechnungen.
Die Microsoft-Originalprogramme sind ungeprüft. Die getestete Textbearbeitung
ist auf 64 KiB begrenzt. Die nativen Dialoge für Öffnen und Speichern
unterstützen UTF-16, Abbruch, Dateifilter, Standarderweiterung und
Rückfrage vor dem Überschreiben. Der gemeinsame Gastlauf prüfte beide
Editoren, lange Dateien, UTF-16-Rundlauf und den Rechner. RTF-Bearbeitung,
OLE und die vollständige Windows-API bleiben offen.

## Geometrie eingebetteter Dokumente

Bei einem Dokument mit vielen nicht mehr verbundenen DOM-Knoten erzeugt
LibWebview eine kompakte Darstellung für das Layout. Eine synchrone
JS-Abfrage der Geometrie braucht an dieser Stelle noch keine fertigen
Bildkacheln. Sie werden bei der nächsten Bildausgabe mit dem Bildspeicher
des untergeordneten Dokuments erzeugt. Die [Gegenprobe](../libs/libwebview/src/js/element/live_frame/synchronous.rs)
vergleicht die Maße und die vollständigen Pixelpuffer nach mehreren
Zustandswechseln. Sechs abwechselnde Läufe auf einem CPU-Kern ergaben
für 40 Abfragen mit einer Bildausgabe 9,504 ms vor und 9,264 ms nach
der Änderung im Median. Der Effekt auf ganze Webseiten ist offen.

## Eingabe, Terminal und Netzwerk

Der [Terminaltest](../tests/graphics/terminal_tabs.py) öffnet das Netzwerkmenü
und klickt anschließend auf den rechten Fensterrand. Vor der Korrektur
wechselte der Compositor dabei trotz unveränderter Maße den Puffer.
LibNUI hatte eine vollständige Neuzeichnung angefordert. Die gleichzeitig
aktive Aktualisierung des Terminals verkleinerte sie aber auf den Bereich
ab Zeile 28. Die ersten 28 Zeilen im gemeinsamen Speicher blieben leer.
Beim Klick bleibt jetzt der bisherige Puffer erhalten. Beim echten
Größenwechsel behält der Compositor die letzte gültige Darstellung, bis die
Anwendung das erste vollständige Bild liefert. Der Vergleich prüft auch
Vergrößern, Verkleinern und ein partielles Neuzeichnen nach dem Kontextmenü.

Die PS/2-Mausinitialisierung läuft vor dem Freigeben der Eingabeinterrupts.
Vorher konnte das Bestätigungsbyte eines Kommandos einen zusätzlichen
Rechtsklick auslösen. Im QEMU-Test lässt sich das WLAN-Menü jetzt direkt mit
der ersten Mausaktion bedienen.

* Das [Netzwerkmenü](../tests/wifi/README.md) verbindet Ethernet und WLAN.
  Im isolierten Gast wurden die verdeckte Eingabe, ein Verbindungsabbruch,
  der automatische Wiederaufbau und manuelles Trennen getestet.
  Die Profile gelten für die Sitzung. Der Test verwendet einen simulierten
  Adapter. Für reale WLAN-Hardware fehlt die Anbindung des Funkdatenpfads.
* Die WLAN-Verwaltung prüft die Identität des Adapters, den letzten Scan
  und Zeitüberschreitungen auch bei späten Treiberrückmeldungen.
  [EAP-TLS](../tests/wifi/EAP-TLS.md) wurde mit beidseitiger
  Zertifikatsprüfung und synthetischen Testidentitäten erprobt. Eine
  Anmeldung über einen physischen Access Point mit RADIUS steht noch aus.
* Das separate [Bluetooth-Menü](../tests/network/README.md) zeigt den
  Controller und die Ergebnisse einer Gerätesuche an. An einem emulierten
  USB-Full-Speed-Controller unter UHCI liefen Suche, Abbruch, Timeout,
  Abziehen und Einstecken. BLE, Kopplung und Bluetooth-Audio bleiben offen.
* Die [Audiotests](../tests/audio/README.md) prüfen die WAV-Ausgabe von
  AC97 und zwei HDA-Varianten. Der [AMD-Test](../tests/graphics/amd.md)
  prüft den Bootpfad und den Desktop mit einem emulierten ATI-RV100.
  Native 3D-Beschleunigung auf AMD-Hardware ist weiterhin offen.

## Lokale Wiederholung

```bash
rustc --edition 2021 --test tests/numa.rs -o build/numa-test
build/numa-test
for test in thread_cleanup signal_return program_break ahci_polled anyui_controls anyui_damage anyui_queue graphics/video_clock graphics/virgl_commands graphics/gpu_surface; do
    rustc --edition 2021 -O --test tests/$test.rs -o build/host-test && build/host-test || exit 1
done
python3 tests/browser/guest_paint.py
xvfb-run -a python3 tests/browser/guest_paint.py --virgl
python3 tests/graphics/video.py --size 1920x1080 --frames 120 --max-dropped 2
python3 tests/smp64.py
python3 tests/smp64.py --case large
python3 tests/compat/fault_exit.py --cycles 5
python3 tests/compat/run.py --swap-recovery
python3 tests/compat/run.py --tools --self-host image --keep-image
```

Die Ausführung erfordert Linux, KVM und die in der Testanleitung
beschriebenen Pakete. ARM wurde bei diesem Ausbau zurückgestellt.
