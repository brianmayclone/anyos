# Externe Videocodecs für anyOS

Surf und der Video Player laden Decoder im Benutzerprozess. Die Bibliothek
[`libvideo`](../libs/libvideo/src/lib.rs) sucht in `/Libraries/Codecs/`
in alphabetischer Reihenfolge nach Dateien mit der Endung `.so`.
Sie prüft die angebotene Schnittstelle und versucht, die Datei mit dem
jeweiligen Modul zu öffnen. Der erste erfolgreiche Decoder bleibt bis zum
Schließen der Datei aktiv. Die MPEG- und AVC/HEVC-Decoder liegen
ausschließlich im austauschbaren Modul `ffmpeg.so`.

## Optionaler Bildpfad und Rückfall (#3124)

Der Video Player öffnet eine Datei über `Decoder::open`. Surf verwendet
denselben Einstieg oder `Decoder::from_prefix` für Speicherinhalte. Bei
vollständigen Quellen kann `libvideo` nach dem Öffnen des bisherigen
Decoders zusätzlich die Funktion `anyos_video_gpu_api` aus dem reservierten
Systemmodul `/Libraries/Codecs/video_gpu.so` anfragen. Ton, unvollständige
Präfixe und Quellen unbekannter Länge bleiben beim bisherigen Anbieter.
Ein späteres Anhängen von Daten schaltet den Anbieter nicht um.

Das Modul muss das Profil und die Karte selbst prüfen und darf nur
synchron abgeschlossene Bilder mit den gleichen Zeitstempeln liefern.
Auflösung, Bildrate und Dauer müssen übereinstimmen. Fehlt das Modul,
lehnt es den Film ab oder weichen die Metadaten ab, bleibt der ursprüngliche
Decoder aktiv. Bei einem Fehler schließt die Bibliothek den zweiten
Anbieter für diesen Film. Nach einem Sprung wiederholt sie ihn beim
ursprünglichen Decoder. Nach bereits ausgegebenen Bildern sucht sie
den letzten Zeitstempel vom vorherigen Schlüsselbild aus und liefert
erst das nächste Bild mit größerem Zeitstempel.

Surf und Video Player fragen mit `poll_frame` nach dem nächsten Bild.
`Pending` verschiebt die Suche auf einen weiteren Aufruf. Währenddessen
bleibt der sichtbare Puffer erhalten. Erst `Ready(Some(pts))` gibt den
neuen Puffer zur Anzeige frei. Die Bibliothek prüft nach jedem Bild, ob
vier Millisekunden vergangen sind. Spätestens nach 16 Bildern gibt sie
die Kontrolle zurück und rechnet mindestens eine Millisekunde an.
Einen einzelnen synchronen Aufruf
kann sie dabei nicht unterbrechen. Nach zehn Sekunden Suchzeit oder bei
fehlendem Zielzeitstempel erfordert die Fortsetzung einen erfolgreichen
expliziten Sprung. Zeiten zwischen Aufrufen zählen nicht mit. Das letzte
Bild kann deshalb länger als zehn Sekunden stehen bleiben, während der
Ton weiterläuft. Für
Aufrufer ohne Ereignisschleife bleibt `next_frame` blockierend verfügbar.

Es wird kein GPU-Modul installiert. Die Einzelbild- und Cliptests mit
`libvideo_gpu` bleiben wegen ihrer Anforderungen an Eingabe und
Prozessende vom Abspieler getrennt. Es fehlt ein für laufende Filme
geeigneter Anbieter mit Demux, Referenzbildern und sicherer Behandlung
ausstehender Aufträge. **Keine Hardwarewiedergabe belegt.**

`tests/graphics/video_fallback.py --base <Basis> --output <Protokollordner>`
verwendet ein Modell nur im privaten Gast-Overlay. Bei einer älteren
UI-Schnittstelle der Basis ergänzt `--anyui <Pfad zu libanyui.so>` die zum
Client passende Bibliothek im Overlay. Der Test vergleicht
Zeitstempel und Pixelprüfwerte nach dem Wechsel mit dem installierten
FFmpeg-Modul. Ein AVC-Clip enthält 300 Bilder bei 60 Bildern pro Sekunde
und nur ein Schlüsselbild. Nach 280 Modellbildern muss FFmpeg die
restlichen 20 Bilder liefern. In einem zweiten Lauf unterbricht ein
Sprung zum Anfang die Suche nach dem ersten FFmpeg-Dekodierschritt.
Die ersten 20 Bilder müssen sofort mit den ursprünglichen Zeitstempeln
und Pixelprüfwerten erscheinen. Der abgelehnte Anbieter bleibt geschlossen.
Der Test prüft auch den Video Player
mit AVC und HEVC. Ein zusätzlicher HEVC-Clip mit 128 × 96 Pixeln liegt
unter der auf der RTX 5090 gemessenen Vulkan-Grenze von 144 × 144.
Das Modell lehnt den Clip beim Öffnen ab. Für Datei und Speicherquelle
müssen alle 25 Bilder und Zeitstempel mit dem reinen FFmpeg-Lauf
übereinstimmen. Der Test prüft den Rückfall nach einer Ablehnung.
Die Größenentscheidung des Treibers selbst wird im Gast nicht ausgeführt.
Für Surf deckt der Test die Eingabeschnittstelle ab. Die Browseroberfläche und die
Synchronisation mit Ton sind nicht Teil dieses Tests.

## Bauen und installieren

Für x86-64 aktiviert [CMake](../cmake/Video.cmake) standardmäßig
`ANYOS_VIDEO_FFMPEG=ON`. Der Bau benötigt zusätzlich eine POSIX-Shell,
awk, GNU Make, Clang, NASM und LLD. CMake prüft die Prüfsumme des
[Quellarchivs](../third_party/ORIGINS.md#ffmpeg) und entpackt es lokal.
[`build-codecs.sh`](../libs/libvideo/build-codecs.sh) erstellt die
ausgewählten FFmpeg-Bibliotheken ohne Netzwerk- und Thread-Unterstützung.
[`link.sh`](../libs/libvideo/link.sh) verbindet sie mit den
Laufzeitfunktionen und dem Provider in einer eigenen Shared Library.
Das Image enthält den zugehörigen Lizenztext unter
`/System/share/licenses/ffmpeg/COPYING.LGPLv2.1`.

Für einen Test ohne mitgeliefertes Modul ein neues Build-Verzeichnis mit
`-DANYOS_VIDEO_FFMPEG=OFF` konfigurieren. Ein bestehender Sysroot kann
eine vorher installierte Datei enthalten. Ein neues Modul kann unabhängig
vom Kernel und vom Player in das Codec-Verzeichnis kopiert werden.
Die nächste Öffnung in einem frischen Prozess verwendet die neue Version.

### Optionaler AV1-Decoder

Für den AV1-Decoder wird das [Quellarchiv von libaom 3.14.1 bei Debian](https://deb.debian.org/debian/pool/main/a/aom/aom_3.14.1.orig.tar.xz)
lokal benötigt. Ein frisches Build-Verzeichnis verhindert, dass ein früheres
Modul im Image verbleibt. Zusätzlich müssen `pkg-config` und Perl vorhanden sein.

```sh
cmake -S . -B build-av1 -G Ninja \
  -DANYOS_VIDEO_AOM_ARCHIVE=/absoluter/pfad/aom_3.14.1.orig.tar.xz
cmake --build build-av1
```

CMake prüft SHA-256 vor dem Entpacken. Es baut den Decoder mit SSE2 und
einem Thread und installiert die Lizenz- und Patenthinweise unter
`/System/share/licenses/aom/`. Ohne Angabe des Archivs bleibt der
Standard-Build unverändert. Surf fragt beim ersten passenden Codec die
Funktion `anyos_video_supports_av1` des installierten FFmpeg-Moduls ab.
Bei älteren Modulen ohne dieses Symbol meldet Surf keine AV1-Unterstützung.

In Surf ist der Testumfang auf unverschlüsselte AV1-Spuren in MP4 mit kurzem
Codec-String für Main Profile, 8 Bit und Main Tier bis 4096 × 2304 begrenzt.
Getestet wurde eine lokale fragmentierte MP4-Datei mit 320 × 180 Pixeln und
20 Bildern pro Sekunde zusammen mit einer separaten Opus-Spur in WebM.
Die maximalen Abmessungen beschreiben die Decodergrenze. Die erreichbare
Bildrate hängt von CPU, Auflösung und Inhalt ab.

## Schnittstelle

Die verbindliche C-Deklaration steht in [codec.h](../libs/libvideo/codec.h).
Die Funktionsadressen folgen der x86-64-C-ABI.

* `anyos_video_api()` liefert eine Tabelle mit Version 1 und mindestens
  der Größe der ursprünglichen Tabelle bis einschließlich `close`. Die Tabelle lebt so lange wie das Modul.
* `open` kopiert den Quelldeskriptor und erhält über `read_at` synchron
  Dateiausschnitte. Der Player hält den Kontext bis zur Rückkehr aus
  `close` gültig. Der FFmpeg-Eingabepuffer umfasst 128 KiB.
  Die aktuelle Dateischnittstelle begrenzt die Länge auf 2.147.483.647 Bytes.
* `next` erhält die Kapazität in Pixeln. Es liefert ein Bild in
  Präsentationsreihenfolge als `0xFFRRGGBB` mit Zeitstempel in Millisekunden.
  Rückgabewert 1 bedeutet Erfolg, 0 bedeutet Dateiende, negative Werte
  melden einen Fehler. Am Ende werden auch verzögerte B-Frames ausgegeben.
* `seek` springt zu einem erreichbaren Schlüsselbild am oder vor dem Ziel.
  Der Player verwirft veraltete Bilder und richtet die Wiedergabezeit neu aus.
* Die optionalen Felder `open_audio` und `next_pcm` stehen hinter `close`.
  Clients prüfen vor dem Zugriff die Tabellengröße. Eine eigene Instanz
  dekodiert die Tonspur und liefert Stereo-Samples mit 48 kHz als S16.
  `next_pcm` zählt Stereopaare und meldet den Zeitstempel des ersten
  Paars in Millisekunden. Beide Spuren beziehen sich auf den Containerstart.
* Der Client serialisiert Aufrufe innerhalb des Prozesses. Das mitgelieferte
  Modul verwendet einen gemeinsamen Speicherverwalter und einen Decoder-Thread.

## Umfang und Prüfung

Der Provider unterstützt MPEG-1 und MPEG-2 in MPG, H.264 und H.265 in
MP4 und VP8 und VP9 in WebM. Für den Ton unterstützt er AAC, Opus, MP3,
FLAC, Vorbis und unkomprimiertes PCM, auch als reine Tondatei (MP3, FLAC,
Ogg, WAV, ADTS). `play DATEI` gibt solche Dateien in der Konsole wieder. Die automatisierten
[Gasttests](../tests/graphics/video.md) prüfen die vier MPG- und MP4-Fälle
bei 30 Bildern pro Sekunde, einschließlich B-Frames und fehlendem Modul.
Der Test vergleicht die Zähler des Players mit der Quelldatei und kontrolliert
Bewegung anhand von Stichproben auf dem Desktop. Er misst die physische
Bildausgabe des Monitors nicht. Der derzeitige Pfad dekodiert auf der CPU.

## Direkte Videowiedergabe in Surf

Surf öffnet lokale WebM- und MP4-Dateien sowie direkte Antworten mit
`video/webm` oder `video/mp4`. Lokale Dateien werden abschnittsweise gelesen.
Bei HTTP muss die Antwort vollständig vorliegen, bevor die Wiedergabe beginnt.
Bild und Ton teilen sich dafür denselben Speicher. Ein Klick pausiert das Video
oder setzt es fort. Ein Tabwechsel pausiert den vorherigen Tab.

Der [Gasttest](../tests/browser/guest_media.py) erzeugt mit FFmpeg einen
sechssekündigen VP9/Opus-Clip und startet ein privates QCOW2-Overlay
der [gemeinsamen UEFI-Basis](compat-vms.md) ohne Netzwerk.
Er prüft die Präsentationszähler, Bewegung auf dem Desktop und den
440-Hz-Testton am virtuellen AC97-Ausgang. Den Test mit
`python3 tests/browser/guest_media.py` ausführen. Die Option `--surf`
erlaubt ein eigenes Surf-Binary im Overlay. Für die Auswertung ist
Pillow erforderlich.

## Eingebettete Videos

Für `<video controls>` startet ein Klick die Wiedergabe innerhalb der Seite.
Surf lädt die HTTP- oder HTTPS-Quelle aus `src` oder dem ersten
`<source src>` im Hintergrund. Pro Tab ist ein Player aktiv. LibWebView
verwendet die Videoabmessungen aus HTML oder CSS und aktualisiert nur
die betroffenen Kachelzeilen. Ein weiterer Klick pausiert den Film.

Mit `python3 tests/browser/guest_media.py --embedded` prüft der Gasttest
auch den Klick, den HTTP-Abruf und die eingebettete Darstellung. Dazu
aktiviert er das QEMU-Benutzernetzwerk und stellt die Testseite und
den Clip temporär über die Loopback-Adresse des Hosts bereit.

Mit `--javascript` startet die Testseite das Video über einen Klick-Handler.
Das Promise von `play()` wartet auf die erste Bildausgabe. Surf liefert
`playing`, `pause`, `timeupdate`, `ended` und `error` über den JavaScript-Worker
aus. Für den Start mit Ton ist ein kürzlich erfolgter Klick erforderlich.
Der Gasttest prüft die Wiedergabe direkt adressierbarer Videos.

Mit `--mse` übergibt die Testseite getrennte VP9- und Opus-Spuren in
32-KiB-Blöcken über `SourceBuffer.appendBuffer()`. Surf unterstützt
unverschlüsselte Medien mit einer Videospur und optionalem
Ton im selben oder einem eigenen Puffer. Pro Dokument stehen insgesamt
64 MiB für die Mediendaten zur Verfügung. Bei WebM mit festgelegter
Segmentlänge kann Surf bei laufender Pufferung starten. Dazu muss jede
Spur vollständig sein oder auswertbare, vollständige Cluster mit Zeitstempeln
bis mindestens 2,5 Sekunden enthalten. Sind weniger als 450 ms gesichert,
wartet die Wiedergabe auf weitere Daten. Beide Decoder behalten ihre
Position. Sprünge werden nach dem vollständigen Laden ausgeführt.
Bei unbekannter Länge und anderen Containern wartet Surf weiterhin auf
`MediaSource.endOfStream()`.

Mit `--progressive` übergibt die Seite zunächst 80 Prozent jeder Spur
an die MediaSource. Erst wenn die Wiedergabezeit voranschreitet, folgen
die restlichen Daten. Mit `--stall` verzögert der Test diese Übergabe
zusätzlich und kontrolliert, ob die Uhr beim Nachladen stehen bleibt
und die Wiedergabe anschließend vollständig endet.

Mit `--late-end` schließt die Seite die MediaSource erst nach der ersten
sichtbaren Änderung von `currentTime`. Mit `--seek` pausiert sie nach etwa
einer Sekunde, setzt `currentTime` auf drei Sekunden und wartet auf
`seeked`. Der Gasttest prüft die stabile Position und die Audioausgabe
in der Pause, anschließend das Fortsetzen bis zum Ende. Beide Optionen
lassen sich kombinieren.

Das Entfernen alter Segmente und unbegrenzte Livestreams sind noch offen.
Die erzeugten Testclips prüfen den Browser
und die Audioausgabe im Gast. Den Stand der öffentlichen YouTube-Seiten
und der dortigen Medienanfragen dokumentiert
[Issue #771](https://github.com/brianmayclone/anyos/issues/771).

## Hardwaredecodierung prüfen (#3124)

Eine Hardwarewiedergabe ist noch nicht belegt. Surf und Video Player öffnen
weiterhin denselben Decoder in `libvideo`. Die Proben installieren keinen
Codec und ändern weder die Auswahl der Module noch die Medienunterstützung
im Browser.

Die native Probe verwendet über `libvulkan_client` den Vulkan-Lader von
anyOS. Für jede integrierte und diskrete GPU prüft sie die Erweiterungen,
eine zum Codec passende Warteschlange, Profilgrenzen, Referenzbilder und
ein auslesbares Zielformat. Für H.264 High und HEVC Main prüft sie NV12,
für HEVC Main10 P010. Ohne Testdateien verwendet die Probe 1920 × 1088.
Mit `--samples` verwendet sie für jedes IDR-Bild Profil und codierte
Größe aus dem referenzierten SPS. Sie prüft beide Achsen gegen
`minCodedExtent` und `maxCodedExtent`, bevor sie das Gerät und eine
[Vulkan-Videositzung](https://docs.vulkan.org/refpages/latest/refpages/source/VkVideoSessionCreateInfoKHR.html)
anlegt. Die Probe ermittelt die Speicheranforderungen, bevorzugt lokalen
Gerätespeicher und [bindet die angeforderten Blöcke](https://docs.vulkan.org/refpages/latest/refpages/source/vkBindVideoSessionMemoryKHR.html)
mit den vom Treiber vergebenen Indizes. Bei einem Fehler räumt sie auch
teilweise zugewiesenen Speicher auf. Sie zerstört das Parameterobjekt vor der Sitzung,
danach die Speicherblöcke und zuletzt das Gerät. Der Sitzungsspeicher
enthält weder den Eingabestrom noch die Referenz- und Ausgabebilder.

Nach der Speicherbindung legt die Probe ein leeres Parameterobjekt für
[H.264](https://docs.vulkan.org/refpages/latest/refpages/source/VkVideoDecodeH264SessionParametersCreateInfoKHR.html)
oder [HEVC](https://docs.vulkan.org/refpages/latest/refpages/source/VkVideoDecodeH265SessionParametersCreateInfoKHR.html)
an. Es bietet Platz für je einen SPS und PPS sowie bei HEVC für einen VPS.
`parameters=empty` bedeutet, dass die Probe das Objekt anlegen konnte.
Im Dateitest aktualisiert die Probe das Objekt vor der Bildzuweisung.
Nur bei erfolgreicher Einrichtung meldet sie `parameters=avc-sps-pps`
oder `parameters=hevc-vps-sps-pps`. Scheitert die Erstellung oder
die Aktualisierung, legt die Probe keine Bilder an. Fehlt der Aufruf zur Freigabe, öffnet sie keine Sitzung.

Die Vulkan-Probe prüft außerdem, ob die Bildgröße und die Zahl der
Ebenen zulässig sind. Für AVC reserviert sie zusätzlich zu den aktiven
Referenzbildern aus dem SPS eine Ebene zum Rekonstruieren des nächsten
Bildes. Für HEVC bestimmt die Puffergrenze der Sequenz die Anzahl
der Ebenen, mindestens zwei. Ohne Parametersätze prüft sie zwei Ebenen. Jede Ebene kann zugleich das
Ausgabebild sein, falls der Treiber diese Kombination einschließlich
Kopieren zum Auslesen unterstützt. Andernfalls prüft die Probe ein
separates Ausgabebild. Sie reserviert für jedes Bild eigenen Speicher,
bindet ihn und erstellt die Bildansicht. Die Meldung `images=ready`
belegt nur die Einrichtung. Die Geräteabfrage selbst dekodiert kein Bild.

Die Eingabeprobe liest die Konfigurationsdaten aus `avcC` und `hvcC`
nach der Trennung der MP4-Spuren. Sie ermittelt das angegebene Profil
und die Breite der Längenfelder und hält die originalen SPS- und
PPS-Einheiten sowie bei HEVC die VPS-Einheiten vor. Sie prüft dabei den
Aufbau des Konfigurationsblocks und die NAL-Köpfe. Aus dem Anfang eines
Sequenzparametersatzes liest `Config::sequence` die Kennung, die codierte
Größe, den sichtbaren Ausschnitt und die Farbtiefe. Sie prüft dabei das
angegebene Profil und die 4:2:0-Farbunterabtastung. AVC mit Zeilensprung
wird abgelehnt. Bei HEVC liest die Probe die Puffergrenzen der zeitlichen
Unterebenen und die Blockgrößen. Breite und Höhe vor dem Beschnitt müssen
Vielfache der kleinsten Luma-Blockgröße sein.

Die Probe verarbeitet ein bereits aus MP4 entnommenes Paket mit
NAL-Längenfeldern von einem, zwei oder vier Byte. Sie schreibt die
Slices mit Annex-B-Startcodes und merkt sich die Position jedes Startcodes
für [AVC](https://docs.vulkan.org/refpages/latest/refpages/source/VkVideoDecodeH264PictureInfoKHR.html)
oder [HEVC](https://docs.vulkan.org/refpages/latest/refpages/source/VkVideoDecodeH265PictureInfoKHR.html).
Das Paket darf einschließlich Auffüllung höchstens 16 MiB groß sein und
bis zu 4096 NAL-Einheiten enthalten. Die Probe prüft Längen und NAL-Köpfe.
Endmarkierungen der Sequenz und des Stroms (AVC 10/11 und HEVC 36/37)
meldet das Paket getrennt als `end_of_sequence` und `end_of_stream`.
Sie gelangen nicht in den Slice-Puffer. Markierungen allein liefern kein
Bild. Ein weiterer Slice nach einer Endmarkierung im selben Paket führt
zum Abbruch.

`HevcStream::push` verarbeitet die Pakete in Dekodierreihenfolge.
Nach einem Sprung oder Sequenzende beginnt ein CRA-Bild eine neue Folge.
Die zugehörigen RASL-Bilder markiert die Bibliothek mit `suppress_rasl`.
Bei einem CRA innerhalb der laufenden Folge entfällt diese Einschränkung.
Nach dem Stromende (Typ 37) muss der Aufrufer bei aneinandergereihten
Dateien vor dem nächsten Anfang selbst `reset` aufrufen. Ändert sich
die Konfiguration, muss er die Objekte neu erstellen. Der Gasttest
vergleicht das Auslassen der RASL-Bilder für beide Profile mit den Zeitstempeln
von `ffprobe`. Bei beiden Profilen enthielt die Probe je 13 Pakete.
Im durchgehenden Lauf markierte der Gast kein Bild zum Auslassen.
Nach dem Sprung und nach einem eingefügten Sequenzende markierte er
jeweils dieselben drei RASL-Bilder. Der Test wertete die Paketköpfe aus.

`HevcOrder` berechnet für Bilder mit einem Slice und einer zeitlichen
Ebene den vorzeichenbehafteten Picture Order Count aus dem Slice-Kopf.
Die Bibliothek sortiert die Paketnummern mit der im SPS angegebenen
Obergrenze für verzögerte Bilder. Beim Springen verwirft `reset` die
zurückgehaltenen Nummern. Am Dateiende gibt `finish` die restlichen
Nummern auch ohne Endmarkierung aus. Der Gast vergleicht die Reihenfolge
mit den von `ffprobe -show_frames` ermittelten Dateipositionen.
Bei Main und Main10 stimmten jeweils alle 13 Paketnummern im durchgehenden
Lauf, die fünf ab dem Sprungziel und die zehn bei eingefügtem Sequenzende
mit der Referenz überein.
`HevcOrder::plan` liest die im Slice angegebenen kurzfristigen Referenzen.
Die Zuordnung behält Bilder für spätere Zugriffe und trennt die aktuell
benötigten Referenzen vor und nach dem Bild in Anzeigereihenfolge.
Eine fehlende aktive Referenz führt zum Abbruch. Der Gast prüft jede
benutzte Platznummer gegen die Bildnummer aus FFmpegs `trace_headers`.
Bei Main und Main10 stimmten die aktiven Referenzen aller 13 Bilder je
Profil im fortlaufenden Test mit der Referenz überein.
Das Modell verarbeitet die Bilder seriell. Bei einem Sprung oder dem Verwerfen früherer Bilder muss der
Aufrufer die zugehörigen Ausgabepuffer selbst freigeben.

`HevcReferences::with_slots` ordnet jedem aktiven Referenzplatz eine
Ebene derselben Vulkan-Bildansicht zu. Für die Rekonstruktion bleibt
eine eigene Ebene frei, auch bei Bildern ohne spätere Referenzfunktion.
Bei `maxDpbSlots > 0` verlangt
[`vkCmdDecodeVideoKHR`](https://docs.vulkan.org/refpages/latest/refpages/source/vkCmdDecodeVideoKHR.html)
ein gültiges `pSetupReferenceSlot`. `setup == None` bedeutet bei einem
dekodierten Bild nur, dass der Platz danach frei wird. Übersprungene
RASL-Bilder erhalten keinen Dekodierauftrag.
Die Zeiger auf die Bildbeschreibungen und HEVC-Strukturen gelten nur
während des Rückrufs. Die Hosttests prüfen die Zeigerketten und Ebenen.
Der Gast verwendet eine simulierte Bildansicht ohne Treiberaufruf.
`HevcReferences::with_decode_info` baut für ein Bild mit einem Slice die
Vulkan-Dekodierbeschreibung samt Parametersatznummern, Bildreihenfolge,
kurzfristigen Referenzen und aufgefüllter Eingabelänge auf. Das Paket
beginnt bei Pufferposition null. Bei gemeinsamer Ausgabe nutzt sie dieselbe Ebene wie die Rekonstruktion.
`with_coding_scope` erzeugt dazu die passende Beschreibung für
[`vkCmdBeginVideoCodingKHR`](https://docs.vulkan.org/refpages/latest/refpages/source/vkCmdBeginVideoCodingKHR.html).
Aktive Referenzen behalten ihre Platznummern. Die Ebene für die
Rekonstruktion beginnt ohne Zuordnung (Platz −1). Erst der Dekodierauftrag
legt ihren Zielplatz fest. Der Aufrufer muss die vorangegangene Dekodierung
abgeschlossen haben und die benötigten Bilder erhalten.
Der Gast prüft die Beschreibungen vor und nach einem Sprung mit simulierten
Handles. Er sendet keine Befehle an eine Karte.

`HevcRecorder::record` zeichnet pro Bild die Speicherbarrieren, die
Statusabfrage, die Dekodierung und die Kopie beider Ausgabeebenen auf.
Nur das erste Bild setzt die Sitzung zurück. Die Referenzbilder bleiben
im selben Layout. Der Hosttest prüft die Vulkan-Aufrufe für ein IDR und
ein Folgebild über eine simulierte Funktionstabelle. Der VGA-Gast prüft
mit `with_frame` die Barrieren und Referenzen für Main und Main10.

`HevcQueue::execute` reicht jeweils einen Auftrag auf derselben
Warteschlange ein. Nur nach bestätigtem Abschluss und Dekodierstatus
`COMPLETE` ruft es die Auswertung der Kopie auf. Jeder Fehler sperrt
die Bildfolge dauerhaft. Die Frist von zwei Sekunden gilt nur für das
Warten auf die Fence. Bleibt die Einreichung oder der Abschluss ungewiss,
meldet `pending()` weiter laufende Arbeit als möglich. Der isolierte
Testprozess muss dann enden, ohne Fence oder Ressourcen freizugeben.

Die Hosttests simulieren Geräteverlust, Fristablauf und Fehler beim
Dekodieren und Auslesen. Der Gast prüft beide Profile mit einer lokalen
Vulkan-Funktionstabelle, einmal mit Erfolgsmeldungen und einmal mit
Fristablauf beim ersten Auftrag. Der Rückruf im Erfolgsfall vergleicht
für Main und Main10 jeweils 13 Bilder mit je 18.432 sichtbaren YUV-Werten.
Beide Bildfolgen stammen aus FFmpeg. Ein Lauf erzeugt planare Referenzen
in Anzeigereihenfolge, der zweite NV12 oder P010 für die simulierte
Rückgabe in Dekodierreihenfolge. Die Paketpositionen aus ffprobe
verbinden beide Reihenfolgen.

`FrameComparison` akzeptiert bis zu 256 Bilder mit genau einem sichtbaren
Bild pro Paket. Fehlende, zusätzliche oder vertauschte Bilder mit
abweichenden Werten verhindern einen erfolgreichen Abschluss. Der Test
prüft die Zuordnung und alle sichtbaren Komponenten.

`HevcComparison` verbindet diesen Vergleich mit dem Vulkan-Ausgabepuffer.
Vor jedem Auftrag füllt es den Puffer so, dass mindestens der erste
sichtbare Helligkeitswert vom Sollwert abweicht. Eine ausgebliebene Kopie
fällt damit auch bei wiederholten Bildern auf. Erst nach bestätigtem
Abschluss und erfolgreichem Dekodierstatus liest es den Puffer aus.
Bei nicht kohärentem Speicher schreibt es vor dem Auftrag die Änderungen
zurück und invalidiert vor dem Lesen den CPU-Cache für die Zuordnung.
Bleibt der Abschluss ungewiss, bleibt der Puffer bis zum Prozessende
reserviert. Der Aufrufer muss auch die übrigen Ressourcen erhalten.

Im Gast simuliert eine lokale Vulkan-Funktionstabelle Speicher und Kopie
mit den FFmpeg-Testbildern. Ein Vergleich mit dem Ausgabepuffer einer
echten Karte steht aus. Hardwarewiedergabe ist weiterhin nicht belegt.

Für IDR-Bilder liest `Config::idr` die PPS-Kennung aus jedem Slice und
verfolgt die Verweise auf den SPS und bei HEVC den VPS. Die Reihenfolge
im Konfigurationsblock spielt dabei keine Rolle. Fehlende oder mehrdeutige
Verweise und wechselnde PPS-Kennungen im selben Bild führen zum Abbruch
der Probe. Sie prüft nur den Beginn der Slice-Köpfe. Ob die Slices
zusammen ein vollständiges Bild ergeben, ist damit noch offen.
Für AVC High mit 8 Bit überträgt `Idr::avc_pps` den ausgewählten PPS in
eine `StdVideoH264PictureParameterSet`-Struktur. Ohne PPS-Erweiterung
übernimmt der zweite Chroma-Offset den Wert des ersten. Mehrere
Slice-Gruppen und eigene Skalierungsmatrizen im PPS unterstützt die Probe
noch nicht. `Idr::avc_parameters` liest den zugehörigen SPS bis zum
Abschlussbit einschließlich optionaler VUI-Daten. Unterstützt sind
die Bildreihenfolgetypen 0 und 2 ohne eigene SPS-Skalierungsmatrizen
und ohne HRD. Die Probe prüft den Level gegen die Vulkan-Grenze und
übergibt beide Datensätze mit dem ersten Aufruf von
`vkUpdateVideoSessionParametersKHR`. Das Modell prüft die Kennungen,
die fünf Ebenen bei vier Referenzen und den Abbruch bei einem Updatefehler.

Für HEVC Main und Main10 liest `Idr::hevc_parameters` die drei verknüpften
Parametersätze bis zu ihren Abschlussbits. VPS und SPS müssen Profil,
Tier und Level gemeinsam haben. Die Probe prüft die Puffergrenzen und den
Level der Karte und übergibt VPS, SPS und PPS zusammen in einem Update.
Die Verweise auf Profil, Puffergrenzen und optionale VUI-Daten setzt sie
erst für die Dauer des Aufrufs. Das Modell prüft beide Farbtiefen und
die Freigabe nach einem fehlgeschlagenen Update.

Die Übergabe unterstützt eine Bildschicht und eine zeitliche Ebene.
HRD, Kacheln, Skalierungslisten, PCM, Referenzbildsätze im SPS,
Halbbildfolgen und Parametersatzerweiterungen lehnt die Probe ab.
Bei Wellenfrontverarbeitung (WPP) unterstützt der Einzelbildversuch ein
unabhängiges Slice pro IDR-Bild. Für jede weitere Zeile von Coding Tree
Blocks muss ein Einstiegspunkt vorliegen. Die Probe prüft die Anzahl,
die Feldbreite und die Summe der Byteabstände im ursprünglichen NAL
einschließlich der Schutzbytes gegen Startcode-Verwechslungen. Für die
letzte Zeile muss mindestens ein Byte übrig bleiben. Die Probe prüft
keine Entropiedaten. Mehrere WPP-Slices und abhängige Segmente bleiben
ausgeschlossen.
Die Probe lehnt eingebettete Parametersätze
ab, bis die Sitzung entsprechend aktualisiert werden kann.

Der Versuch kopiert synthetische Bytes an Offset null in einen CPU-seitig
beschreibbaren Vulkan-Eingabepuffer. Die Bereichsgröße berücksichtigt
die vom Gerät verlangte [Ausrichtung](https://docs.vulkan.org/spec/latest/chapters/videocoding.html).
Die Probe akzeptiert Werte von 1 bis 4096 Byte, auch 96 Byte. Bei nicht kohärentem Speicher macht
die Probe die Schreibzugriffe vor dem Aufheben der Abbildung sichtbar.
Sie reicht keinen dieser Testdatenblöcke zur Decodierung ein.

### AVC High mit einem Referenzbild

`AvcChain` beginnt mit einem IDR und verarbeitet fortlaufend nummerierte
P-Bilder mit je einem Slice. Unterstützt sind progressive Referenzbilder
mit POC-Typ 2 und genau einem kurzfristigen Referenzbild. Gewichtete
Vorhersage, Listenänderungen, adaptive Referenzverwaltung und B-Bilder
bleiben ausgeschlossen. Nach einer abgelehnten Eingabe bleibt der
vorige Zustand erhalten. Ein neues IDR beginnt eine neue Kette.

Der Gast vergleicht die Bildnummern, die beiden POC-Werte und die
wechselnden Referenzplätze für 19 x264-Bilder. Beim Übergang von 15
auf 0 läuft der POC von 30 auf 32 weiter. FFmpeg prüft die Header und
ffprobe die Anzeigereihenfolge. `AvcFrame::with_coding_scope` stellt
die Beschreibungen für Beginn und Dekodierung innerhalb eines Rückrufs
bereit. Die neue Rekonstruktion beginnt ohne Platzzuordnung. Beim P-Bild
bleibt das vorige Bild im jeweils anderen Platz aktiv. Bei gemeinsamer
Ausgabe folgt die Zielebene der Rekonstruktion, bei getrennter Ausgabe
bleibt sie null. Der Gast prüft beide Varianten für jedes Bild mit
simulierten Vulkan-Handles. Er sendet keine AVC-Bildfolge an die Karte.

Für DXVA verwendet `DxvaAvcChain` dieselben Regeln zur Bildfolge.
Die beiden Ausgabeplätze wechseln nach jedem angenommenen Bild. Der
erste Referenzeintrag nennt den vorigen Platz, seine Bildnummer und
beide POC-Werte. Die Rückmeldenummer zählt auch beim Umlauf weiter.
Der WXE-Diagnosedienst prüft unter `/video-check` alle vier Puffer der
19 Bilder gegen die Hostreferenz im simulierten D3D11-Kontext. Vor
Bildnummer 15 versucht er zuerst Nummer 0 und prüft nach der Ablehnung
erneut Nummer 15. Nach einem echten Übergabefehler muss der Aufrufer
die Kette verwerfen.

`AvcRecorder` und `HevcRecorder` verwenden dieselbe Aufzeichnung für
Speicherbarrieren, Statusabfrage und Bildkopie. Der AVC-Pfad prüft vor
jedem P-Bild Platz, Bildnummer und beide POC-Werte des Vorgängers.
Bei einem Fehler im Rückruf bleibt das letzte aufgezeichnete Bild erhalten.
Der Gast prüft das am Umlauf auf Bildnummer null und lehnt dasselbe P-Bild
ohne Vorgänger ab. Nach einem Fehler beim Einreichen oder Abschließen
muss der Aufrufer den Recorder verwerfen.

`AvcQueue` und `HevcQueue` binden die Bildfolge an ein Gerät und eine
Warteschlange. Im Gastmodell laufen die 19 AVC-Bilder mit beiden
Ausgabearten durch lokale Vulkan-Funktionstabellen. Bei abgelaufener
Fence-Frist bleibt der Auftrag offen und der Leseschritt entfällt.
Scheitert das Lesen nach bestätigtem Abschluss, ist kein Auftrag mehr offen.
In beiden Fällen bleibt die Folge für weitere Einreichungen gesperrt.

Für den AVC-Vergleich erzeugt FFmpeg auf dem Host dieselben 19 Bilder
als planares YUV420P und als NV12. Das Gastmodell kopiert NV12 in den
Lesepuffer und prüft je Ausgabeart alle 350.208 Komponentenwerte gegen
die planare Referenz. Ein dritter Durchlauf lässt beim Übergang von
Bildnummer 15 auf 0 die Kopie aus und meldet den Auftrag als abgeschlossen.
Der vorher gesetzte Füllwert muss dann einen Pixelfehler auslösen.
Dieser Test prüft den Vergleich mit simulierten Übertragungen.
Ein Bildnachweis über den Herstellertreiber steht aus.

Die native Probe `videodecode --verify-avcp VENDOR:DEVICE` und der
Diagnosedienst mit `/video avcp` verwenden dieselbe AVC-Folge. Sie prüfen
alle Pakete vor der Geräteauswahl und bemessen den Eingabepuffer nach
dem größten ausgerichteten Paket. Die Folge verwendet eine Sitzung.
Nur nach 19 bestätigten Aufträgen und vollständigem Vergleich mit der
planaren Referenz darf `matched=350208 decoded=19` erscheinen.
Die Datei `avcp.gop` enthält je Paket eine 32-Bit-Länge in Little Endian
und die MP4-Nutzdaten. Die Bildreihenfolge entspricht der Paketreihenfolge.

### HEVC-Clipprüfung für Main und Main10

`videodecode --verify-og8 VENDOR:DEVICE` und
`videodecode --verify-og10 VENDOR:DEVICE` prüfen jeweils 13 Bilder in
einer Sitzung. Die gleichen Auswahl- und Prozessregeln wie beim
Einzelbildtest gelten. Bei `DPB_AND_OUTPUT_COINCIDE` kopiert die Probe
beide Ebenen für Luma und Chroma aus der aktuellen Rekonstruktionsschicht
und stellt deren DPB-Layout wieder her. Bei ausschließlich
`DPB_AND_OUTPUT_DISTINCT` verwendet sie ein eigenes Ausgabebild. Vor der Geräteauswahl prüft die Probe alle
Pakete und die Anzeigereihenfolge. Sie verwendet einen Eingabepuffer
für das größte ausgerichtete Paket. Nach jedem bestätigten Auftrag
vergleicht sie die Ausgabe, bevor sie den Puffer erneut beschreibt.
Nur wenn alle 239.616 Komponentenwerte übereinstimmen, meldet sie
`matched=239616 decoded=13`. Die Fence-Frist gilt je Bild.

`tests/graphics/video_decode.py --package` mit einem neuen Zielordner
sichert das getestete Programm, die Einzelbilddaten, die Clipdateien
`.cfg`, `.gop`, `.order` und `.planar` sowie SHA-256-Prüfsummen.
Die Hardwareprobe liest keine `.planes`-Dateien. Nur die erzeugten,
vertrauenswürdigen Testclips in einem isolierten Prozess verwenden.
Der Standard-VGA-Gast prüft die Ablehnung des Softwareadapters. Ein
positiver Durchlauf auf einem Herstellertreiber steht aus.

### Clipprüfung im Windows-Grafikdienst

`tests/graphics/video_decode.py --service --output ZIEL` baut zusätzlich
eine Diagnosefassung des Grafikdienstes mit lokal erzeugten Clips
und Einzelbildern. Diese Fassung darf nie ins Release-Abbild.
Sie nutzt den ICD-Lader des Dienstes direkt. Venus bleibt unverändert.
Der reguläre Dienst enthält weder Testdaten noch Videooptionen.
`MINGW_CC` wählt den Compiler. Optional nennt `ANYOS_VIRGL_SOURCE`
ein lokales Git-Repository mit dem festgelegten virglrenderer-Tag.

Der Standard-VGA-Gast ruft `graphics-video.exe /video-check` mit einer
lokalen Vulkan-Funktionstabelle ohne Geräte auf. Er prüft die kleinen Modellbilder und die größeren HEVC-Eingaben
sowie den Abbruch bei fehlendem AVC-Bild 15 vor der Geräteauswahl.
Er prüft die Ablehnung unbekannter Profile und relativer Manifestpfade ohne Treiberzugriff.
Anschließend lädt der Dienst für `avc`, `avcp`, `og10` und `hd8` über ein JSON-Manifest
eine lokal gebaute Test-DLL. Sie meldet einen CPU-Adapter mit der angeforderten
Kennung `1234:5678`. Der Test verlangt die Abfrage der Geräteart, die Ablehnung
und die Freigabe der Instanz. Die DLL bleibt im temporären Gast.
Das Zielverzeichnis erhält das Programm und `service.sha256`.

Nur nach Freigabe im isolierten Test mit vertrauenswürdigem installiertem
Herstellertreiber je Profil einen eigenen Prozess starten. Die Form ist
`graphics-video.exe /video og8 VVVV:DDDD ABSOLUTER_JSON_PFAD`,
für Main10 mit `og10`. Die Einzelbildvarianten `avc`, `hevc` und `main10`
prüfen jeweils das erste IDR-Bild gegen FFmpeg. Die neuen HEVC-Eingaben
entstehen mit FFmpeg aus `testsrc2`. Die Tabelle gilt nur für `/video`.

| Auswahl | Sichtbare Größe | matched | decoded |
| --- | --- | ---: | ---: |
| avc, dxva-avc | 126 × 94 | 17766 | 1 |
| avcp | 128 × 96 | 350208 | 19 |
| hevc, main10 | 320 × 192 | 92160 | 1 |
| og8, og10 | 320 × 192 | 1198080 | 13 |
| hd8 | 1920 × 1080 | 40435200 | 13 |

Für HEVC nennt das Protokoll vor der Prüfung die angeforderte codierte
Größe, die minimalen und maximalen Abmessungen sowie Bedarf und Grenzen
für DPB-Plätze und aktive Referenzen. Bei den HEVC-Clips misst
`verification_fps` Bilder pro Sekunde für den gesamten seriellen Prüflauf
einschließlich Geräteauswahl, Einrichtung, Rücklesen und Vergleich.
Der Wert enthält auch den Abbau der Sitzung. Die Kennungen haben je vier Hexziffern.
Manifest und aufgelöster DLL-Pfad brauchen einen Windows-Laufwerksbuchstaben
und einen absoluten Pfad. Der Manifestpfad steht zuletzt ohne Anführungszeichen.
Ein positives Ergebnis belegt nur den Bildvergleich im Dienstprozess.
Im Lauf `video-1` auf der RTX 5090 (10DE:2B85) stimmten beide AVC-Einzelbildläufe
und alle 19 Bilder des AVC-Clips mit FFmpeg überein. Alle vier bisherigen
HEVC-Proben mit 128 × 96 codierten Pixeln scheiterten vor der Dekodierung
an der gemeinsamen Größen- und Referenzprüfung. Im Lauf `video-2` meldete
die Karte für HEVC mindestens 144 × 144 Pixel. Bei 320 × 192 stimmten
Main und Main10 für je ein Einzelbild mit allen 92 160 Referenzwerten überein.
Bei `og8`, `og10` und `hd8` meldete die Statusabfrage einen abgelehnten
Dekodierauftrag. Das betroffene Bild war im Protokoll nicht erkennbar.

Für `og8`, `og10` und `hd8` vergleicht `/video-check` den Referenzplan aller
13 Bilder je Clip mit FFmpegs `trace_headers`. Die Datei `.rps` enthält je
Bild die Bitlänge des Kurzzeitreferenzsatzes, NAL-Typ, Anzahl der aktiven
Referenzen, Bildordnungswert und die Bildordnungswerte der Referenzen.
Auch ungenutzte Einträge zählen zur Bitlänge. Das Modell prüft die Belegung
der Rekonstruktionsebenen und lehnt Änderungen an Bitlänge und Referenzwert
getrennt ab. Für jedes der 39 Bilder erzeugt das Modell mit
`with_coding_scope` die Vulkan-Strukturen für getrennte und gemeinsame
Ausgabe- und Referenzbilder. Es liest die Platznummern und Bildordnungswerte
aus den Referenzlisten von `vkCmdBeginVideoCodingKHR` und `vkCmdDecodeVideoKHR` zurück.
Die neue Rekonstruktion muss mit Platz −1 in den Bereich eintreten.
Das Modell prüft außerdem die Ausgabeebene und die StdVideo-Bildparameter.
Es reicht keine Aufträge beim Treiber ein.

Der Dienst protokolliert jetzt jede HEVC-Statusabfrage in Dekodierreihenfolge.
`frame` beginnt bei 1. `before` und `after` enthalten Paare aus DPB-Platz
und POC. `setup=-1` bedeutet, dass der Rekonstruktionsplatz nicht als
Referenz erhalten bleibt. `vk_result` ist der Rückgabewert der Abfrage.
Nur bei Erfolg enthält `status` den vorzeichenbehafteten Dekodierstatus.

Für Venus, Direct3D Video, Surf und Videoplayer steht der Nachweis aus.
Bei abgelehnter GPU-Sitzung behält `libvideo` den bereits geöffneten
Softwaredecoder ohne Fehlermeldung. Das Diagnoseprogramm meldet die
Ablehnung ausdrücklich, damit ein Rückfall keinen Hardwareerfolg vortäuscht.

### Einzelbildprüfung für AVC High, HEVC Main und Main10

Die Optionen `--verify-avc`, `--verify-hevc` und `--verify-main10` von
`videodecode` erwarten jeweils `VENDOR:DEVICE`. Die hexadezimalen Kennungen müssen genau eine
integrierte oder diskrete GPU ergeben. Der Versuch läuft als eigener
Prozess im privaten Testgast mit den erzeugten Dateien `.cfg`,
`.nal` und `.yuv` zum jeweiligen Profil (`avc`, `hevc`, `main10`). Nur vertrauenswürdige Testdaten verwenden.
Der Parser prüft die Slice-Köpfe des ersten progressiven Referenz-IDR
mit Bildreihenfolge null. HEVC akzeptiert unabhängige I-Segmente
der IDR-Typen 19 und 20 in aufsteigender Reihenfolge ohne frühere
Referenzen. Der Parser validiert keine komprimierten Blockdaten.

Die Probe verlangt Vulkan 1.3, Synchronization2 und eine gemeinsame
Warteschlange für Videodekodierung und Transfer mit Statusabfragen.
Sie lädt den echten IDR mit der vom Gerät verlangten Ausrichtung,
setzt die Sitzung zurück und zeichnet einen Dekodierauftrag für Platz
null auf. Nach dem Wechsel in das Transferlayout kopiert sie beide
Ebenen in einen eigenen Puffer und synchronisiert den Hostzugriff.
Die Fence-Frist beträgt zwei Sekunden. Bei Geräteverlust während
`vkQueueSubmit` gilt der Auftrag für die Ressourcenverwaltung
[als eingereicht](https://docs.vulkan.org/spec/latest/chapters/devsandqueues.html#devsandqueues-lost-device).
Nur bei einer eindeutigen Speicherablehnung darf die Probe sofort aufräumen. Bleibt der Abschluss unbestätigt,
endet der Testprozess ohne Freigabe der möglicherweise noch benutzten
Vulkan-Objekte. Eine solche Sitzung darf nicht weiterverwendet werden.
Die Frist begrenzt nur das Warten auf die Fence. Ein blockierender
Treiberaufruf braucht zusätzlich eine äußere Frist.

Nur bei erfolgreicher Statusabfrage und exakter Übereinstimmung aller
sichtbaren Y-, U- und V-Werte mit der planaren FFmpeg-Referenz meldet
der Versuch `decoded=1`. Ein solcher Lauf auf Hardware steht aus.
Der normale Start und `--samples` reichen keine Aufträge ein.

Die Windows-Probe fragt DXGI und Direct3D 11 Video in WXE ab. Sie vergleicht
den gewählten Adapter mit dem Gerät nach der Erstellung und prüft das
Decoderprofil, die Ausgabeformate und Konfigurationen für 1920 × 1080.
Für die unverschlüsselten Testdaten akzeptiert die Probe nur
`DXVA_NoEncrypt` für den Bitstrom. Die Auswahl von `ConfigBitstreamRaw`
orientiert sich an [FFmpegs DXVA-Konfigurationswahl](https://ffmpeg.org/doxygen/trunk/dxva2_8c_source.html).
Bei AVC versucht sie zuerst 2 und danach 1, bei HEVC nur 1.
Die Probe protokolliert die vom Treiber verlangte Mindestzahl an
Ausgabeflächen. Das WXE-Modell prüft die Auswahl bei fehlerhaften,
verschlüsselten und unbekannten Einträgen sowie den zweiten Versuch
nach einem fehlgeschlagenen AVC-Erstellungsaufruf.

Zusätzlich fordert sie am unmittelbaren Kontext `ID3D11VideoContext` an.
Nach `CreateVideoDecoder` prüft sie eine Textur mit `D3D11_BIND_DECODER`
und eine Ausgabeansicht für dasselbe Profil. AVC High und HEVC Main
verwenden NV12, HEVC Main10 verwendet P010. Der Test legt nur eine
Ausgabefläche an. Er übermittelt keinen Bitstrom und meldet `decoded=0`.

Das separate WXE-Modell `voutput.exe` prüft je Profil fünf Fälle.
Es simuliert Erfolg, Fehler und ausbleibende Objekte bei der Erstellung
von Textur und Ansicht. Es prüft auch, dass zuerst die Ansicht und danach
die Textur freigegeben wird. Das Protokoll liegt in `output-model.log`.

Für kurze DXVA-Slice-Einträge nutzt `DxvaPacket` denselben MP4-Parser
wie Vulkan. Die Aufbereitung folgt dem FFmpeg-Pfad für
[AVC](https://ffmpeg.org/doxygen/trunk/dxva2__h264_8c_source.html)
und [HEVC](https://ffmpeg.org/doxygen/trunk/dxva2__hevc_8c_source.html).
Jeder Slice beginnt mit `00 00 01`. Der letzte enthält zusätzlich 1 bis
128 Nullbytes bis zur nächsten 128-Byte-Grenze. Das gilt für AVC mit
`ConfigBitstreamRaw=2` und HEVC mit `ConfigBitstreamRaw=1`. AVC mit
langen Slice-Einträgen benötigt einen eigenen Pfad. Der Diagnosedienst
vergleicht unter `/video-check` die Bitströme und die zehn Byte je Eintrag
für alle drei Schlüsselbilder mit den auf dem Host erzeugten Referenzen.

In Gegenrichtung übernimmt `Packet::from_dxva` vollständig beschriebene,
zusammenhängende Slices mit kurzen Einträgen. Die letzte Längenangabe
schließt die DXVA-Füllbytes ein. Der Import erhält sie, erweitert jeden
Startcode auf vier Byte und richtet den Puffer für Vulkan Video aus.
`/video-check` vergleicht die Offsets und Nutzdaten aus den drei
Host-Referenzen mit dem direkten MP4-Pfad.

Für die Arbeit an DXVK baut `tests/graphics/video_dxvk.py --base BASIS
--output ZIEL` eine eigene 64-Bit-DLL. Sie verwendet die vier lokal
gespeicherten Quellarchive aus `build-d3d11.sh` mit denselben Prüfsummen
und zusätzlich `dxvk-video.patch` sowie `dxvk-video-submit.patch`.
Nur der private Testgast erhält diese
DLL. Das reguläre Systemabbild bleibt unverändert.

Der erste Test prüft `CreateVideoDecoderOutputView` für H.264 VLD ohne
Film Grain auf einer NV12-Textur. Er wählt die zweite Ebene, prüft die
COM-Identität und gibt die ursprünglichen Referenzen vor der Abfrage
der Textur frei. Eine ungültige Ebene oder ein abweichendes Profil
muss die Ausgabe auf null setzen. Die Profilzahl bleibt null. Der
Testmarker `VIDEO DXVK output view PASS decoded=0` betrifft die
Verwaltung der Ausgabeansicht, eine Bilddekodierung steht noch aus.

Der Gast prüft den Bildtransfer getrennt von der Dekodierung. Dazu schreibt
er ein synthetisches NV12-Muster mit 160 Byte Zeilenabstand über
`UpdateSubresource` in die zweite Schicht einer 128 × 96 großen Textur.
Er liest beide Schichten über eine Staging-Textur zurück und prüft Y und UV
sowie das unveränderte Muster der ersten Schicht. Die Übertragungsfunktion
ist im Testprogramm eingebunden. Der Decoder ruft sie noch nicht auf.

Der Puffertest fordert in der privaten DLL ausdrücklich die unverschlüsselte
AVC-Konfiguration mit kurzen Slice-Einträgen an. Für vier Bilder verwendet
er denselben Decoder und übergibt die Puffer über `ID3D11VideoContext`.
Jeder Puffer muss genau einmal angefordert und vor der Übergabe
freigegeben werden. Ein doppelter Puffertyp scheitert vor dem Rust-Aufruf.
Eine veränderte Matrix lehnt der Importer ab. Das gültige Bild muss vor
und nach den beiden Fehlern den Importer erfolgreich durchlaufen.

Die private DLL verknüpft `libvideo_gpu` für die Prüfung der Eingabedaten.
Als Untergrenze für den AVC-Level dienen die Makroblockzahl, der
Referenzbedarf und das DXVA-Flag `MinLumaBipredSize8x8`. Damit lässt sich
die Bitrate des Films nicht bestimmen. Nach erfolgreicher Prüfung liefert
`SubmitDecoderBuffers` weiterhin `E_NOTIMPL`, weil der Dienstauftrag fehlt.
Die Ausgabeansicht bleibt unverändert. `DecoderEndFrame` gibt die Puffer
und die Ansicht auch nach einem abgelehnten Auftrag frei.

DXVK 2.7.1 und [3.2.1](https://github.com/doitsujin/dxvk/blob/v3.2.1/src/d3d11/d3d11_device.cpp)
melden null Decoderprofile. Auch die
[Pufferübergabe](https://github.com/doitsujin/dxvk/blob/v3.2.1/src/d3d11/d3d11_video.cpp)
liefert dort `E_NOTIMPL`. Der Paketvergleich läuft im Diagnosedienst.
`decode_dxva_avc` gibt dem isolierten Dienst nach bestätigtem Abschluss,
erfolgreicher Statusabfrage und Rücklesen ein eigenes NV12-Bild mit der
DXVA-Schichtnummer zurück. Die Zeilenbreite entspricht der codierten Breite.
Außerhalb des sichtbaren Ausschnitts stehen in beiden Ebenen Nullen.
Das Bild bleibt nach Freigabe der Vulkan-Ressourcen gültig. Der Vergleich
mit FFmpeg erfolgt erst an dieser Kopie. Im Gastmodell stammen die
Eingabepixel von FFmpeg. Es prüft die Kopie und alle Ränder ohne GPU.
Mit `--transfer` startet die DXVK-Probe den Diagnosedienst als eigenen
WXE-Prozess. Über ein geerbtes, unbenanntes Speicherobjekt erhält sie
18 432 Byte NV12 für 128 × 96 Pixel aus dem FFmpeg-Modell. Die Probe
verlangt Exitcode 0 und vergleicht jedes Byte mit der unabhängig aus
planarem YUV erzeugten Referenz. Sie lädt das Bild in Schicht 1 der
DXVK-Textur und vergleicht alle Zeilen nach dem Rücklesen erneut.
Nur der Diagnosedienst kennt `/video-nv12-model`. Der Test verwendet
keine Karte und nimmt keine Bitströme aus fremden Prozessen entgegen.
Die Übergabe aus einem echten Dekodierauftrag bleibt offen.

Der Diagnoseaufruf `/video dxva-avc` übernimmt vier DXVA-Puffer für ein
progressives AVC-High-IDR. Er prüft die flache Matrix, die Bildparameter
und alle Slice-Köpfe. Der Level stammt aus dem FFmpeg-Headerprotokoll,
die sichtbare Größe aus der Testbeschreibung. DXVA allein liefert diese
Angaben nicht vollständig. Die Sitzung verwendet SPS 0 und die PPS-Nummer
aus dem ersten Slice. Nur ein übereinstimmendes Bild mit POC und
Bildnummer null erreicht die Geräteauswahl. Der Upload verwendet den
geprüften Annex-B-Puffer mit der vom Gerät gemeldeten Ausrichtung.

Der VGA-Gast prüft die Ablehnung eines CPU-Adapters. Für eine Dekodierung
aus DXVK fehlen noch der Dienstaufruf aus den D3D11-Schnittstellen und
die Rückgabe an die D3D11-Textur. Der Kartenbeleg für `avc` gilt nicht
für `dxva-avc`.

Das Modell prüft auch den Aufruf von `SubmitDecoderBuffers` für ein Bild.
Es übergibt synthetische Bildparameter, optional eine Quantisierungsmatrix,
Slice-Steuerdaten und einen Bitstrom. Nach jedem erfolgreichen
`GetDecoderBuffer` gibt es den Puffer auch bei fehlender Adresse oder zu
geringer Kapazität zurück. Nur vollständig übertragene Daten werden
eingereicht. Jeder erfolgreiche `DecoderBeginFrame` hat genau einen
`DecoderEndFrame`.

Für das erste progressive AVC-High-IDR erzeugt `dxva_avc_picture` die
1040 Byte von `DXVA_PicParams_H264` und die 224 Byte von `DXVA_Qmatrix_H264`.
Die Feldbelegung orientiert sich am [AVC-Decoder von FFmpeg](https://ffmpeg.org/doxygen/trunk/dxva2__h264_8c_source.html).
Der Parser prüft alle Slice-Köpfe des Bildes. Unterstützt sind 8 Bit,
4:2:0, Bildnummer und beide Bildordnungswerte null, ohne Langzeitreferenz,
Transformationsumgehung oder eigene Skalierungsmatrizen. Der WXE-Selbsttest
vergleicht die Parameter mit einer aus FFmpegs `trace_headers` abgeleiteten
Referenz und prüft alle Matrixwerte auf 16.

Für das erste IDR in HEVC Main und Main10 erzeugt `dxva_hevc_picture`
jeweils 232 Byte für `DXVA_PicParams_HEVC`. Die Feldbelegung folgt dem
[HEVC-Pfad von FFmpeg](https://ffmpeg.org/doxygen/trunk/dxva2__hevc_8c_source.html).
Die Abmessungen zählen die kleinsten Codierblöcke vor dem Zuschnitt.
Die Referenzliste und alle drei Referenzmengen enthalten nur ungültige
Indizes (`0xff`). Es gelten die Grenzen des HEVC-Parsers, darunter nur
eine zeitliche Ebene, keine Tiles und keine Skalierungslisten. Das Modell
vergleicht beide Parameterblöcke mit unabhängig aus `trace_headers`
erzeugten Referenzen.

Für HEVC-Folgen mit einem Slice je Bild setzt `HevcReferences::dxva_picture`
die Texturebenen und Bildordnungswerte in `RefPicList` und
`PicOrderCntValList` ein. Die beiden Kurzzeitmengen verweisen über Indizes
auf diese Tabelle. Sie enthält auch Bilder, die erst später wieder benötigt
werden. Nach einem Sprung entfällt der Auftrag für unterdrückte RASL-Bilder.
Der native Gasttest prüft die Tabellen für `og8` und `og10` mit je 13 Bildern
gegen die Referenzwerte des Hosts.

Im Diagnosedienst führt `/video-check` die drei Schlüsselbilder durch
die D3D11-Pufferübergabe an einen simulierten Videokontext. Dieser prüft
bei der Rückgabe jedes Puffers dessen Inhalt gegen die Hostreferenz und
bei der Übergabe die Deskriptoren. AVC verwendet vier Puffer, HEVC drei.
Im zweiten Durchlauf fehlt dem Bitstrom-Puffer ein Byte. Er muss unverändert
zurückgegeben werden und das Bild muss ohne `SubmitDecoderBuffers` enden.
Die Obergrenze von 64 KiB pro Puffer gilt für die Diagnosebilder.

Nur der mit `--service` erzeugte Diagnosedienst kennt den Aufruf
`graphics-video.exe /video-d3d11 avc 10de:2b85`. Für `hevc` und
`main10` ist jeweils ein eigener Prozess vorgesehen. Die PCI-Kennung
muss genau einen Hardwareadapter auswählen. Der Test merkt sich die
vollständige 64-Bit-LUID aus der Aufzählung und prüft sie zusammen mit
der PCI-Kennung vor und nach dem Anlegen des Geräts. Zwei passende Karten,
eine unvollständige Aufzählung oder ein Lesefehler führen zum Abbruch.
Das WXE-Modell prüft die Auswahl und die Freigabe der Adapter. Der Test verlangt kurze
Slice-Einträge und prüft ein einzelnes IDR ohne frühere Referenzbilder.
Bei AVC prüft der Dienst vor der Adapterwahl die kodierte Größe von
128 × 96 Pixeln und das 8-Bit-Format. Erst beim Vergleich des Einzelbilds
gilt der sichtbare Ausschnitt von 126 × 94 Pixeln. Das Einzelbild verwendet
POC-Typ 0, die Bildfolgen verwenden Typ 2.
Dieser Dienst gehört in kein Release-Abbild.

Bei Fehlern meldet die D3D11-Diagnose den betroffenen Aufruf und dessen
HRESULT in Hexadezimaldarstellung. Bei der Konfigurationssuche erscheint
der letzte Treiberfehler erst, wenn kein Decoder erstellt werden konnte.
Für Pufferfehler nennt sie den Puffertyp und die benötigte Bytezahl.
Nach erfolgreichem `GetDecoderBuffer` gibt sie auch die verfügbare Größe
an. Auch wenn anschließend `ReleaseDecoderBuffer` und `DecoderEndFrame`
scheitern, bleiben alle drei Fehler im Protokoll. Die Bildzählung beginnt bei null.

Der separate Aufruf `graphics-video.exe /video-d3d11 avcp 10de:2b85`
prüft ein IDR und 18 P-Bilder. Alle 76 Puffer werden vor der Adapterwahl
aufbereitet. Bei beiden Durchlauflängen prüft der Dienst vor der Adapterwahl
die NAL-Typen, Bildnummern, Feedbacknummern und Referenzen. Dazu gehört
der Sprung der Bildnummer von 15 auf 0 innerhalb eines Durchlaufs.
Zwei Ansichten derselben NV12-Textur wechseln sich als
Ausgabe und Referenz ab. Nach jedem Bild kopiert `CopySubresourceRegion`
nur die aktuelle Ebene in die Staging-Textur. Erst nach vollständigem
Vergleich mit der zugehörigen FFmpeg-Referenz folgt das nächste Bild.
Ein Fehler beendet den Versuch. Für einen erfolgreichen Lauf müssen
`frames=19 matched=350208 decoded=1` und der Rückgabewert 0 vorliegen.
Das Modell prüft die Kopieraufrufe für beide Ebenen und lehnt einen
ungültigen Index vor dem Anlegen der Staging-Textur ab.

Mit `/video-d3d11 avcp-replay 10de:2b85` durchläuft derselbe Decoder die
19 Bilder zweimal. Die Diagnose ergänzt am Ende jedes Durchlaufs die
AVC-Endmarken 10 und 11. Die Kette lehnt danach weitere P-Bilder ab.
Das zweite IDR beginnt ohne alte Referenzen und setzt Bildnummer und
Bildordnungswerte zurück. Die Ausgabe wechselt weiter zwischen den zwei
Texturebenen, die Feedbacknummer steigt von 1 bis 38. Das Modell prüft
die 152 Puffer gegen die Hostreferenz und weist alte Referenzen am
Wiedereinstieg zurück. Für den Nachweis auf einer Karte müssen
`frames=38 matched=700416 decoded=1` und der Rückgabewert 0 vorliegen.

Für HEVC Main und Main10 gibt es im selben Diagnosedienst die Aufrufe
`graphics-video.exe /video-d3d11 og8 10de:2b85` und
`graphics-video.exe /video-d3d11 og10 10de:2b85` in getrennten Prozessen.
Vor der Adapterwahl prüft der Dienst alle 39 Puffer, die Referenzebenen
und die Anzeigereihenfolge. Bei allen HEVC-Proben beginnt die Feedbacknummer
jeder neuen Sitzung bei 1 und steigt je übermitteltem Bild um 1. Übersprungene
RASL-Bilder verbrauchen keine Nummer. Für ein einzelnes IDR prüft der Dienst
zusätzlich die leere Referenzliste, Bildordnungswert 0 und Ausgabeebene 0.
Die FFmpeg-Referenzen in NV12 oder P010
liegen in Dekodierreihenfolge vor. Der Dienst gleicht sie anhand der
Bildnummern mit den planaren Bildern in Anzeigereihenfolge ab.
Nach jedem Auftrag liest er die aktuelle Ebene der Textur zurück und
vergleicht alle sichtbaren Werte. Erfolg erfordert Rückgabewert 0 und
`frames=13 matched=1198080 decoded=1`. Das Modell prüft zusätzlich
veraltete Referenzen, zu kurze Puffer und ungültige Zeilenabstände.
Es meldet immer `decoded=0`.

Die Varianten `/video-d3d11 og8-seek 10de:2b85` und
`/video-d3d11 og10-seek 10de:2b85` beginnen jeweils in einem neuen Prozess
am CRA-Bild mit leerem Referenzspeicher. Die Parameter stammen aus dem
ersten IDR. Drei RASL-Bilder vor dem Einsprung in Anzeigereihenfolge
erhalten keinen Auftrag. Für die fünf übrigen Bilder gelten die gleichen
FFmpeg-Referenzen wie im vollständigen Lauf. Am letzten Paket ergänzt
die Diagnose EOS und EOB. Der Parser muss alle verzögerten Bilder freigeben
und ein weiteres Paket ablehnen. Die Endmarken gelangen nicht in die
DXVA-Slice-Daten. Erfolg erfordert Rückgabewert 0 und
`frames=5 matched=460800 decoded=1`.

Für den Rücksprung in derselben D3D11-Sitzung dienen
`/video-d3d11 og8-replay 10de:2b85` und `/video-d3d11 og10-replay 10de:2b85`.
Der Decoder und die Textur bleiben nach den ersten 13 Bildern bestehen.
Die nächsten fünf Bilder beginnen wieder am CRA mit leerer Referenzliste.
Die Feedbacknummern laufen von 1 bis 18 weiter. Beim zweiten Durchlauf
wählt die Diagnose für jedes Bild eine freie Ebene, auf der noch keine
identische Referenzkopie liegt. Sie passt die Ebenennummern der folgenden
Referenzen entsprechend an. Erfolg erfordert Rückgabewert 0 und
`frames=18 matched=1658880 decoded=1`. Das Modell prüft die vorbereiteten
Aufträge und lehnt alte Referenzen und zurückgesetzte Feedbacknummern ab.
Nur der Kartenlauf kann die tatsächliche Wiederverwendung des Decoders belegen.

Der Einzelbildvergleich liest die Textur über eine Staging-Textur zurück.
Bei AVC prüft er alle 17 766 sichtbaren Werte im Ausschnitt von 126 × 94
aus 128 × 96 Pixeln. Für HEVC Main und Main10 verwenden die D3D11-Kartenproben
dieselben 320 × 192 Pixel wie die Vulkan-Proben und prüfen 92 160 Werte je Bild.
Damit liegen sie über der in Vulkan gemessenen Mindestgröße von 144 × 144.
Die kleinen HEVC-Bilder bleiben für die Zuschnittprüfung im Modell erhalten. Die Farbebene beginnt bei
`RowPitch × Texturhöhe`. Zeilenfüllung und die unteren sechs Bits eines
P010-Werts bleiben unberücksichtigt. Nach einmaligem Flush sind höchstens
201 nicht blockierende Map-Versuche mit jeweils 1 ms angeforderter Pause
zwischen den Versuchen erlaubt. Das begrenzt keine anderen Treiberaufrufe.
Nur ein vollständiger Treffer liefert `decoded=1`. Standard-VGA prüft
die Ablehnung. Ein Bildnachweis auf der Karte steht aus.

### Tests

```sh
cargo test --offline --manifest-path libs/libvideo_gpu/Cargo.toml
python3 tests/graphics/video_decode.py --base build/common-base/current --output build/video-decode
```

Der erste Test verwendet ein Modell der Vulkan-Aufrufe. Der zweite startet
eine VM mit Standard-VGA und erwartet, dass beide Programme den fehlenden
Hardwarepfad erkennen. Das Skript erstellt ein privates Overlay für die
beiden Programme. Es benötigt die [gemeinsame VM-Basis](compat-vms.md),
Clang, LLD und llvm-dlltool. Für `videodecode --samples` erzeugt der Host
mit FFmpeg, libx264 und libx265 drei kurze MP4-Dateien. Der Gast prüft die
von ffprobe bestimmten Konfigurationsblöcke und jeweils das erste
Schlüsselbild. Für den AVC-PPS vergleicht das Skript die Gastwerte für
CABAC, 8×8-Transformation, den anfänglichen QP-Offset und beide Chroma-Offsets
mit der Ausgabe des FFmpeg-Filters `trace_headers` auf dem Host.
Für den SPS vergleicht es zusätzlich zehn Felder zu Level, Referenzen,
Bildnummer, Reihenfolge, Beschnitt, Timing und Puffergrenzen.
Bei HEVC Main und Main10 prüft der Test je elf Felder zu Profil,
Farbtiefe, Puffergrenzen, Bildreihenfolge, Blockgrößen, Timing,
Quantisierung und gewichteter Vorhersage.
Der Gast vergleicht die aufbereiteten IDR-Slices byteweise mit
den vom Host extrahierten Slices. Dieser Vergleich erfasst die komprimierten
Daten vor dem Decodieren. Die Testdateien liegen nur im temporären Verzeichnis und
im privaten Overlay.

Für den Vergleichstest erzeugt FFmpeg auf dem Host das erste Bild separat
als planare Referenz und als NV12 bzw. P010LE. Das Skript ergänzt die
Ränder auf die codierte Größe. Der Gast prüft die 17.766 sichtbaren
Komponentenwerte und verändert Y, U und V einzeln. Er muss jeden Fehler
in der richtigen Komponente finden. `source=fixture` bezeichnet diese
Testdaten. Der Einzelbildversuch liest die Datei `.planes` nie.
Die Standard-VGA-VM prüft außerdem, dass auch bei expliziter Auswahl
des Softwareadapters kein Auftrag eingereicht wird. Die Ausgaben stehen
in `native.log`, den sechs `*-negative.log` und `wxe.log` im Ausgabeordner.

Für die Freigabe müssen AVC und HEVC getrennt auf der ausgewählten Karte
einen Datenstrom verarbeiten. Das Warten auf den GPU-Auftrag muss zeitlich
begrenzt sein. Bei Zeitüberschreitung darf der Decoder kein Bild als fertig
melden. Speicher, den die GPU noch verwendet, darf erst nach bestätigtem
Abschluss oder sicherem Zurücksetzen freigegeben werden. Nach erfolgreichem
Abschluss müssen die zurückgelesenen Bilder mit der Ausgabe des vorhandenen
Decoders verglichen werden.
Auch Zeitstempel, verzögerte Bilder am Dateiende, Springen und Nachladen
in Surf gehören zum Test. Erst danach soll `libvideo::Decoder` automatisch
einen geeigneten Hardwarepfad wählen.

Das Vulkan-Modell prüft 23 Fälle mit jeweils drei Profilen.
Für das Parameterobjekt simuliert es eine fehlende Freigabefunktion,
einen Speicherfehler und eine Erfolgsmeldung mit ungültigem Null-Handle. Es prüft unter anderem die Bindungsindizes 3 und 11, fehlende
oder unvereinbare Speicheranforderungen, doppelte Indizes, einen Abbruch
bei der zweiten Zuweisung und einen fehlgeschlagenen Bindungsaufruf.
Für die Bilder prüft es gemeinsame und getrennte Ausgabe, zu wenige
Bildebenen, einen Fehler beim Binden des Bildspeichers und den Abbruch
beim Erstellen der zweiten Bildansicht. Es kontrolliert die Reihenfolge
der Freigaben auch auf diesen Fehlerpfaden.
Für die Eingabe prüft es die Aufbereitung im nicht kohärenten Speicher,
ungültige Ausrichtungen und Fehler beim Abbilden und Synchronisieren.
Acht Tests prüfen die Paketaufbereitung und ihre Grenzen. Sieben weitere
Tests prüfen die Konfigurationsblöcke einschließlich abgeschnittener
Felder, mehrerer Parametersätze und der Übergabe an die Paketaufbereitung.
Neun Tests prüfen die Sequenzparameter, darunter ungültige Farbtiefen,
Beschnitt an allen vier Seiten und HEVC-Unterebenen. Fünf weitere Tests
prüfen die IDR-Verweise, darunter von null verschiedene Kennungen,
fehlende und doppelte Parametersätze sowie einen 70.000 Byte langen Slice.
Das Vulkan-Modell prüft zusätzlich für jedes Profil eine Sitzung mit
128 × 96 statt der sichtbaren 126 × 94 Pixel. Eine zu kleine Breite
und eine zu große Höhe müssen schon vor der Geräteerstellung scheitern.
Ein eigener Test prüft Speichergrenzen und die Auswahl des Speichertyps.

Die Standard-VGA-VM auf Basis `5647ae911dbe` bestätigte in allen drei
Profilen für je zwei synthetische Slices die Positionen, Bytefolge und
Nullauffüllung auf 96 Byte. Beide Endmarkierungen ließen diese Slices
unverändert. Der Gast lehnte abgeschnittene Pakete ab.
Für zwei zusätzliche x265-Dateien mit 320 × 256 Pixeln bestätigte
FFmpeg je einen WPP-Slice mit drei Einstiegspunkten. Der Gast prüfte
die Kopfzeilen für Main und Main10. Er übergab diese beiden Proben
an keinen Decoder.

Bei den drei ursprünglichen MP4-Dateien stimmte der erste IDR-Slice jeweils
byteweise mit der Hostreferenz überein. Die Bilder verwiesen jeweils auf
PPS 0 und SPS 0, bei HEVC zusätzlich auf VPS 0. Ohne PPS lehnte der Gast
alle drei Bilder ab. Alle drei Sequenzen codierten
128 × 96 Pixel mit einem sichtbaren Ausschnitt von 126 × 94 Pixeln ab
Position (0, 0). Sichtbare Größe und Farbtiefe stimmten mit `ffprobe`
überein. Die gemessenen Paketgrößen hängen vom Encoder ab.

| Profil | Farbtiefe | IDR mit Startcode | Auf 96 Byte ausgerichteter Bereich |
| --- | ---: | ---: | ---: |
| AVC High | 8 Bit | 2193 Byte | 2208 Byte |
| HEVC Main | 8 Bit | 1719 Byte | 1728 Byte |
| HEVC Main10 | 10 Bit | 1703 Byte | 1728 Byte |

Der Vulkan-Lader meldete Vulkan 1.4.305 auf dem CPU-Gerät `10005:0001`. DXGI kennzeichnete den einzigen
Adapter als Software- oder Remoteadapter. Beide Proben lehnten die Geräte
vor dem Erstellen einer Sitzung ab. Die Vulkan-Version gilt nur für das
CPU-Gerät. Auf der VM wurde kein Bild decodiert.
