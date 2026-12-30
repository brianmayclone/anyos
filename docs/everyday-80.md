# Alltagstest mit 80 Programmen auf einer Installation

[Prüfreihe #2884](https://github.com/brianmayclone/anyos/issues/2884) · 30.12.2026 · [Einzeltests für Windows](wxe/popular-programs.md)

## Umgebung und Wertung

Eine einzige fortlaufende Kopie der aus dem ISO installierten Version
0.6.9436 (`84c2e0fd67`), persönliches Erstkonto mit Administratorrolle,
VGA 1024 × 768, vier virtuelle CPUs und 6 GiB RAM. Kein vorinstalliertes LXE.
Die installierten Programme bleiben auf der Platte. Alle Bedienung erfolgt
mit Maus und Tastatur. Ein erfolgreicher Download oder eine Meldung des
Installers allein belegt keine Benutzbarkeit.

Die vier Spalten enthalten je 20 Kandidaten. Für Windows gelten die
[festen R-Nummern](wxe/popular-programs.md). Die übrigen Spalten sind eine
Auswahl bekannter Programme nach Verfügbarkeit und Aufgabenvielfalt aus
[Store](../apps/store/catalog.tsv) und [Kompatibilitätsübersicht](app-compatibility.md).
Für diese drei Spalten fehlen vergleichbare Nutzungszahlen. Jede Zeile
steht für vier getrennte Versuche. Programme derselben Marke auf zwei
Plattformen werden getrennt erfasst.

| Windows | Linux | Android | macOS |
| --- | --- | --- | --- |
| R011 7-Zip | L01 Geany | A01 OpenCalc | M01 Firefox |
| R050 SumatraPDF | L02 VLC | A02 Fossify Calendar | M02 HandBrake |
| R019 WinRAR | L03 Firefox ESR | A03 Wikipedia | M03 Audacity |
| R046 Everything | L04 GIMP | A04 VLC | M04 draw.io |
| R032 WinDirStat | L05 LibreOffice | A05 MuPDF | M05 KeePassXC |
| R002 Chrome | L06 Inkscape | A06 AntennaPod | M06 GIMP |
| R003 Firefox | L07 Thunderbird | A07 Joplin | M07 calibre |
| R005 Zoom Workplace | L08 Blender | A08 Organic Maps | M08 Inkscape |
| R008 Python (IDLE) | L09 Audacity | A09 Fennec | M09 Joplin |
| R009 Notepad++ | L10 FileZilla | A10 NewPipe | M10 FreeCAD |
| R012 Drive for desktop | L11 Krita | A11 Material Files | M11 Cyberduck |
| R013 Git for Windows (Git GUI) | L12 Kdenlive | A12 Thunderbird | M12 DB Browser for SQLite |
| R014 VLC | L13 Mousepad | A13 KeePassDX | M13 DBeaver |
| R015 TreeSize Free | L14 GNOME Calculator | A14 Nextcloud | M14 darktable |
| R018 paint.net | L15 Qalculate! | A15 Shattered Pixel Dungeon | M15 Krita |
| R021 Visual Studio Code | L16 Okular | A16 Open Camera | M16 LibreOffice |
| R026 LibreOffice | L17 GParted (nur Anzeige) | A17 LibreOffice Viewer | M17 OBS Studio |
| R027 PuTTY | L18 KeePassXC | A18 Lichess | M18 VS Code |
| R031 FileZilla Client | L19 GNOME 2048 | A19 Open Sudoku | M19 Thunderbird |
| R043 KeePass | L20 Transmission (nur Oberfläche) | A20 KOReader | M20 Zotero |

## Laufprotokoll

Die Nummer links steht für den Beginn des Versuchs. Mehrere Programme
können gleichzeitig offen sein. Ein Fragezeichen bedeutet ungeprüft.

| Nr. | ID | Quelle | Laden | Installieren | Start | Aufgabe | Beobachtung |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 01 | L01 | Store, Debian | ? | nein | nein | ? | Geany → Get → Install LXE and app. Beim Aufbau der Linux-Umgebung darf ldconfig die temporäre Cache-Datei nicht anlegen. Store meldet Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). LXE bleibt für den Nachtest nach System Update erhalten. |
| 02 | R011 | [7-Zip 26.07 x64 EXE](https://www.7-zip.org/download.html), Surf | ja | ja | ja | ja | Finder → Install → Close. Im Appmenü gestartet, Netzwerk und Ton abgewählt. Im Menü CRC die SHA-256 des Installers sowie später des Mac-Downloads M01 berechnet. Beide Werte stimmen. |
| 03 | A01 | Store, F-Droid 3.2.0 | ja | ja | ja | ja | OpenCalc erscheint beim Öffnen als Calculator. Ohne Netzwerk und Ton gestartet. 12 × 4 ergibt 48. |
| 04 | M01 | [Firefox 162.0.2 de DMG](https://www.firefox.com/de/download/all/desktop-release/osx/de/), Surf | ja | ja | ja | ? | Finder → Install macOS App → Mozilla Corporation → Install → Open. Willkommen-Fenster erscheint. „Weiter“ bestätigt die Nutzungsbedingungen, daher geschlossen. |
| 05 | L02 | Store, Debian | ? | nein | ja | ja | VLC → „LXE is ready“ → Install. Auch hier bricht ldconfig mit Status 1 ab [#2873](https://github.com/brianmayclone/anyos/issues/2873). Nach Neustart spielt VLC 3.0.23 den von M02 erzeugten Clip sichtbar ab. |
| 06 | R050 | [SumatraPDF 3.6.1 x64](https://www.sumatrapdfreader.org/download-free-pdf-viewer), Surf | ja | ja | ja | ja | Schaltflächen auf wenige Pixel gekürzt [#2893](https://github.com/brianmayclone/anyos/issues/2893). Installation per rechter Schaltfläche. Appmenü ohne Treffer [#2298](https://github.com/brianmayclone/anyos/issues/2298). Schreibtischverknüpfung startet. Über Datei öffnen das [W3C-Testdokument](https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf) aus Downloads gelesen. |
| 07 | A02 | Store, F-Droid 1.12.2 | ja | ja | ja | ja | Fossify Calendar speichert „Testtermin“ für den 30.12. ganztägig. Klick auf den Titel führt zum 6.1. [#2897](https://github.com/brianmayclone/anyos/issues/2897). Oben in der Tageszelle öffnet sich der richtige Tag und der Termin lässt sich erneut bearbeiten. |
| 08 | M02 | [HandBrake 1.12.0 DMG](https://handbrake.fr/downloads.php), Surf | ja | ja | ja | ja | In Finder installiert. Stummes Testmuster aus Downloads mit Fast 1080p30 als H.264 in Videos gespeichert, Ausgabe in HandBrake erneut geöffnet. 45 Bilder, 320 × 180, 15 fps, 94647 Bytes. Die Bildqualität wurde nicht verglichen. |
| 09 | A03 | Store, F-Droid 50625 | ja | ja | ja | nein | Wikipedia findet Berlin mit Bildern. Beim Öffnen des Artikels endet die App nach dem zweiten Klick. Fehlende Android-WebView [#2901](https://github.com/brianmayclone/anyos/issues/2901). |
| 10 | R019 | [WinRAR 7.30 x64 deutsch](https://www.win-rar.com/download.html), Surf | ja | ? | ? | ? | Finder öffnet den Assistenten. Vor der Lizenzannahme abgebrochen. |

## Erste zehn Versuche

Fünf über den Store, fünf über Surf. Sieben abgeschlossene Installationen,
acht sichtbare Starts und sechs erledigte Aufgaben. Die Installationsspalte
wertet den Abschluss des Assistenten oder Stores. Darum kann ein trotz
Fehlermeldung startbares Programm bei „Installieren“ ein Nein haben.

Vor dem Neustart zeigte Disk Usage 34,6 GB frei von 39,9 GB. Der Activity
Monitor meldete 4,2 GiB von 5,9 GiB belegt und 91 Prozesse. Store ohne
angebotene Updates. Nach dem Herunterfahren dauerte es rund 15 Sekunden
vom erneuten VM-Start bis zum ersten gespeicherten Schreibtischbild,
einschließlich Anmeldung und Wartepausen.

- 7-Zip öffnete Downloads erneut, packte dummy.pdf als dummy.7z und zeigte
  nach Öffnen des Archivs die enthaltene PDF. SumatraPDF öffnete über die
  Schreibtischverknüpfung die zuletzt gelesene PDF.
- Nach dem Neustart erschienen beide Linux-Einträge. VLC mit den angefragten
  Rechten spielte das Video aus Videos ab. Geany ohne Netzwerk startete
  wegen verweigertem tcp_listen nicht [#2903](https://github.com/brianmayclone/anyos/issues/2903).
  Nach Einschalten der Netzwerkberechtigung brach GTK beim Lesen des
  Adwaita-Symbols ab [#2904](https://github.com/brianmayclone/anyos/issues/2904).
- OpenCalc, Fossify Calendar und Wikipedia ließen sich erneut über den
  Store öffnen. Der Kalendereintrag blieb erhalten. HandBrake erschien
  im Dock und öffnete nach Auswahl den Dateidialog.

- Im Finder öffnete die Programmauswahl für dummy.7z das Archiv in 7-Zip.
  Doppelklick auf dummy.pdf startete Firefox für macOS. Der Prozess erhielt
  den Dateipfad, der Lesezugriff wurde verweigert [#2906](https://github.com/brianmayclone/anyos/issues/2906).
  Die Wahl der Standardanwendung ist getrennt zu prüfen.

Nach dem Herunterfahren meldete die Prüfung der Platte keine Fehler.
Die erste Sicherung entstand bei ausgeschalteter VM. Der nächste Start
erfolgte wieder mit derselben Arbeitsplatte.

## Kontrollen

- R011, `7z2607-x64.exe`, 1662272 Bytes, SHA-256 wie im [Herstellerrelease](https://github.com/ip7z/7zip/releases/tag/26.07) `8e060d5a418d7f546bfe731676c8eccf7955f529f17b15a33bf4059200c37e49`.
- M01, `Firefox 162.0.2.dmg`, 168998104 Bytes, SHA-256 wie in [Mozillas Liste](https://archive.mozilla.org/pub/firefox/releases/162.0.2/SHA256SUMS) `dd0d2ce3505f8b7a603dc8ff6318b9cf22186659a3a7e3756b9df61795c944e0`.
- M02, `HandBrake-1.12.0.dmg`, 51164193 Bytes, SHA-256 in 7-Zip wie bei [HandBrake](https://github.com/HandBrake/HandBrake/releases/tag/1.12.0) `8d3de56b9a72146bb1804e53af56a97816509f98f478a520e8ea15499ed31309`. Der selbst erzeugte, drei Sekunden lange FFmpeg-Clip (`testsrc2`, MPEG-4) kam über einen lokalen Einmal-Download in Surf.
- Nach zehn Versuchen frühere Programme erneut starten, Dock, Appmenü,
  Symbole und Dateizuordnungen prüfen. Speicher, Platz, Startdauer und
  Abstürze erfassen. Über die Oberfläche herunterfahren und im ausgeschalteten
  Zustand sichern. Die letzten zwei Sicherungen behalten.
