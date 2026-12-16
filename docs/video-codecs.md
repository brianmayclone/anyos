# Externe Videocodecs für anyOS

Der Video Player lädt Decoder im Benutzerprozess. Die Bibliothek
[`libvideo`](../libs/libvideo/src/lib.rs) sucht in `/Libraries/Codecs/`
in alphabetischer Reihenfolge nach Dateien mit der Endung `.so`.
Sie prüft die angebotene Schnittstelle und versucht, die Datei mit dem
jeweiligen Modul zu öffnen. Der erste erfolgreiche Decoder bleibt bis zum
Schließen der Datei aktiv. Die MPEG- und AVC/HEVC-Decoder liegen
ausschließlich im austauschbaren Modul `ffmpeg.so`.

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

## Schnittstelle

Die verbindliche C-Deklaration steht in [codec.h](../libs/libvideo/codec.h).
Die Funktionsadressen folgen der x86-64-C-ABI.

* `anyos_video_api()` liefert eine Tabelle mit Version 1 und mindestens
  der Größe von `VideoApi` in Bytes. Die Tabelle lebt so lange wie das Modul.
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
* Der Client serialisiert Aufrufe innerhalb des Prozesses. Das mitgelieferte
  Modul verwendet einen gemeinsamen Speicherverwalter und einen Decoder-Thread.

## Umfang und Prüfung

Der Provider unterstützt MPEG-1 und MPEG-2 in MPG, H.264 und H.265 in
MP4 sowie Parser für elementare Videoströme. Die automatisierten
[Gasttests](../tests/graphics/video.md) prüfen die vier MPG- und MP4-Fälle
bei 30 Bildern pro Sekunde, einschließlich B-Frames und fehlendem Modul.
Der Test vergleicht die Zähler des Players mit der Quelldatei und kontrolliert
Bewegung anhand von Stichproben auf dem Desktop. Er misst die physische
Bildausgabe des Monitors nicht. Der derzeitige Pfad dekodiert auf der CPU.
Ton, Hardwaredekodierung und die Einbindung in Surf sind offen.
