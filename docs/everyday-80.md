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
`python3 tests/compat/everyday_80.py` prüft die Liste und zählt die
vier Stufen getrennt. Nachtests bleiben außerhalb der Erstwertung.

| Nr. | ID | Quelle | Laden | Installieren | Start | Aufgabe | Beobachtung |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 01 | L01 | Store, Debian 1.38-1+b1 | ja | nein | nein | ? | Geany → Get → Install LXE and app. Beim Aufbau der Linux-Umgebung darf ldconfig die temporäre Cache-Datei nicht anlegen. Store meldet Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). LXE bleibt für den Nachtest nach System Update erhalten. |
| 02 | R011 | [7-Zip 26.07 x64 EXE](https://www.7-zip.org/download.html), Surf | ja | ja | ja | ja | Finder → Install → Close. Im Appmenü gestartet, Netzwerk und Ton abgewählt. Im Menü CRC die SHA-256 des Installers sowie später des Mac-Downloads M01 berechnet. Beide Werte stimmen. |
| 03 | A01 | Store, F-Droid 3.2.0 | ja | ja | ja | ja | OpenCalc erscheint beim Öffnen als Calculator. Ohne Netzwerk und Ton gestartet. 12 × 4 ergibt 48. |
| 04 | M01 | [Firefox 162.0.2 de DMG](https://www.firefox.com/de/download/all/desktop-release/osx/de/), Surf | ja | ja | ja | ? | Finder → Install macOS App → Mozilla Corporation → Install → Open. Willkommen-Fenster erscheint. „Weiter“ bestätigt die Nutzungsbedingungen, daher geschlossen. |
| 05 | L02 | Store, Debian 3.0.23-0+deb12u1 | ja | nein | ja | ja | VLC → „LXE is ready“ → Install. Auch hier bricht ldconfig mit Status 1 ab [#2873](https://github.com/brianmayclone/anyos/issues/2873). Nach Neustart spielt VLC 3.0.23 den von M02 erzeugten Clip sichtbar ab. |
| 06 | R050 | [SumatraPDF 3.6.1 x64](https://www.sumatrapdfreader.org/download-free-pdf-viewer), Surf | ja | ja | ja | ja | Schaltflächen auf wenige Pixel gekürzt [#2893](https://github.com/brianmayclone/anyos/issues/2893). Installation per rechter Schaltfläche. Appmenü ohne Treffer [#2298](https://github.com/brianmayclone/anyos/issues/2298). Schreibtischverknüpfung startet. Über Datei öffnen das [W3C-Testdokument](https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf) aus Downloads gelesen. |
| 07 | A02 | Store, F-Droid 1.12.2 | ja | ja | ja | ja | Fossify Calendar speichert „Testtermin“ für den 30.12. ganztägig. Klick auf den Titel führt zum 6.1. [#2897](https://github.com/brianmayclone/anyos/issues/2897). Oben in der Tageszelle öffnet sich der richtige Tag und der Termin lässt sich erneut bearbeiten. |
| 08 | M02 | [HandBrake 1.12.0 DMG](https://handbrake.fr/downloads.php), Surf | ja | ja | ja | ja | In Finder installiert. Stummes Testmuster aus Downloads mit Fast 1080p30 als H.264 in Videos gespeichert, Ausgabe in HandBrake erneut geöffnet. 45 Bilder, 320 × 180, 15 fps, 94647 Bytes. Die Bildqualität wurde nicht verglichen. |
| 09 | A03 | Store, F-Droid 50625 | ja | ja | ja | nein | Wikipedia findet Berlin mit Bildern. Beim Öffnen des Artikels endet die App nach dem zweiten Klick. Fehlende Android-WebView [#2901](https://github.com/brianmayclone/anyos/issues/2901). |
| 10 | R019 | [WinRAR 7.30 x64 deutsch](https://www.win-rar.com/download.html), Surf | ja | ? | ? | ? | Finder öffnet den Assistenten. Vor der Lizenzannahme abgebrochen. |
| 11 | L03 | Store, Debian 140.12.0esr-1~deb12u1 | ja | nein | ja | ja | Firefox ESR heruntergeladen und entpackt. ldconfig Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). |
| 12 | M03 | [Audacity 4.0.2 Universal DMG](https://www.audacityteam.org/download/mac/), Surf | ja | ja | ja | ja | Finder zeigt MuseScore als Signierer. Netzwerk aus, Konto übersprungen, UUID deaktiviert. Monospur mit 30 Sekunden Sinus bei 440 Hz angelegt, lokal als AIFF exportiert und über Öffnen erneut als Spur geladen. Wiedergabe nicht bestätigt, Zeitanzeige blieb bei 0. |
| 13 | A04 | Store, F-Droid 3.7.2 | ja | ja | ja | ja | VLC ohne Netzwerk. Der interne Ordner Download war leer. Finder → Öffnen mit → VLC spielte sowohl das Original in Downloads als auch die H.264-Ausgabe von M02 in Videos sichtbar ab. |
| 14 | R046 | [Everything 1.4.1.1032 x64](https://www.voidtools.com/downloads/), Surf | ja | ? | ? | ? | Finder → English (US) → License Agreement → Cancel. |
| 15 | L04 | Store, Debian 2.10.34-1+deb12u10 | ja | nein | ja | ja | GIMP meldet „missing runtime files or desktop caches“. Zuvor bricht ldconfig mit Status 1 ab [#2873](https://github.com/brianmayclone/anyos/issues/2873). |
| 16 | M04 | [draw.io 33.0.9 Universal DMG](https://github.com/jgraph/drawio-desktop/releases/tag/v33.0.9), Surf | ja | ja | ja | ja | Herstellerseite → Desktop App → macOS Universal. Finder zeigt DRAW.IO LTD als Signierer und bestätigt die Installation. „Start“ und ein Rechteck „Ziel“ in Dokumente gespeichert. Nach Schließen und Doppelklick im Finder wieder sichtbar. Dateiname Ablauf.drawi.drawio statt der eingegebenen Zeichenfolge Ablauf.drawio, Ursache offen. |
| 17 | A05 | Store, F-Droid 1.28.5a | ja | ja | ja | ja | MuPDF viewer ohne Netzwerk und Ton. Im Dateidialog Downloads → dummy.pdf. Seite 1 von 1 mit „Dummy PDF file“ lesbar. |
| 18 | L05 | Store, Debian 7.4.7-1+deb12u14 | ja | nein | nein | ? | LibreOffice meldet unvollständiges Setup und empfiehlt einen Terminalbefehl. Vorher ldconfig Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). Kein manueller Eingriff. |
| 19 | R032 | [WinDirStat 2.9.3 x64 MSI](https://windirstat.net/download.html), Surf | ja | nein | ? | ? | Finder → Windows Installer → Yes. Nicht unterstützte Funktionen, msiexec endet mit 1620 [#2511](https://github.com/brianmayclone/anyos/issues/2511). |
| 20 | M05 | [KeePassXC 2.8.0 Intel](https://keepassxc.org/download/#macos), Surf | ja | ja | ja | ja | Ohne Netzwerk und Ton eine lokale Testdatenbank mit Standardparametern angelegt. Nach Sperren und Entsperren ist der Eintrag „Probeeintrag“ ohne Zugangsdaten wieder sichtbar. |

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
  Firefox war der einzige registrierte PDF-Handler. SumatraPDF hatte eine
  Schreibtischverknüpfung ohne PDF-Zuordnung und eine noch nicht übernommene
  Verknüpfung im Windows-Startmenü (#2298).

Nach dem Herunterfahren meldete die Prüfung der Platte keine Fehler.
Die erste Sicherung entstand bei ausgeschalteter VM. Der nächste Start
erfolgte wieder mit derselben Arbeitsplatte.

## Nach zwanzig Versuchen

Zehn Versuche über den Store und zehn über Surf. Stand nach Neustart,
fünf Programme je Plattform.

| Stufe | Ja | Nein | Ungeprüft |
| --- | --- | --- | --- |
| Download | 20 | 0 | 0 |
| Installation | 12 | 6 | 2 |
| Start | 15 | 2 | 3 |
| Aufgabe | 13 | 1 | 6 |

Für Geany und VLC bestätigt das Paketprotokoll des ersten Durchgangs
den Download und das Entpacken. Der Store meldete bei allen fünf
Linux-Programmen einen Installationsfehler. Vor dem Neustart waren
31,8 von 39,9 GB frei, 4,2 von 5,9 GiB RAM belegt und 71 Prozesse aktiv.
Der Store bot keine Updates an.

Die zweite Sicherung erfolgte nach fehlerfreier Prüfung der ausgeschalteten
Platte. Vom Neustart bis zum ersten Schreibtischbild vergingen rund 22 Sekunden
einschließlich Anmeldung. Kein Update und keine manuelle Reparatur.

- L03 Firefox ESR erschien im Appmenü neben Firefox für macOS, fand sich
  auch im Dock und zeigte die W3C-PDF über ihre Webadresse, Seite 1 von 1.
- L04 Die Suche nach „gimp“ ergab keinen Treffer, „GNU“ fand GNU Image
  Manipulation Program. Werkzeuge zeigten fehlende Symbole, im Protokoll
  wiederholte GdkPixbuf-Fehler [#2904](https://github.com/brianmayclone/anyos/issues/2904).
  Eine Zeichnung mit Pinsel auf 1920 × 1080 Pixeln ließ sich mit erheblicher
  Verzögerung als Punkte.xcf in Dokumente speichern. Finder zeigte 49 KB.
  Nach Schließen und erneutem Öffnen über Strg+1 war die Bildfläche
  (582 × 348 Pixel ohne Rand) im Vergleich der Bildschirmfotos pixelgleich.
- L05 Writer erschien im Appmenü. Nach dem Startbild brach soffice.bin
  mit einer UNO RuntimeException ab [#2917](https://github.com/brianmayclone/anyos/issues/2917).
  Kein Dokumentfenster.
- M04 Nach Doppelklick im Finder zeigte draw.io „Start“ und „Ziel“ wieder.
  R011 7-Zip öffnete das Archiv mit dummy.pdf. Während diese Programme und
  Firefox ESR liefen, öffnete der Store A01 OpenCalc erneut. 2 × 3 ergab 6.

## Kontrollen

- R011, `7z2607-x64.exe`, 1662272 Bytes, SHA-256 wie im [Herstellerrelease](https://github.com/ip7z/7zip/releases/tag/26.07) `8e060d5a418d7f546bfe731676c8eccf7955f529f17b15a33bf4059200c37e49`.
- M01, `Firefox 162.0.2.dmg`, 168998104 Bytes, SHA-256 wie in [Mozillas Liste](https://archive.mozilla.org/pub/firefox/releases/162.0.2/SHA256SUMS) `dd0d2ce3505f8b7a603dc8ff6318b9cf22186659a3a7e3756b9df61795c944e0`.
- M02, `HandBrake-1.12.0.dmg`, 51164193 Bytes, SHA-256 in 7-Zip wie bei [HandBrake](https://github.com/HandBrake/HandBrake/releases/tag/1.12.0) `8d3de56b9a72146bb1804e53af56a97816509f98f478a520e8ea15499ed31309`. Der selbst erzeugte, drei Sekunden lange FFmpeg-Clip (`testsrc2`, MPEG-4) kam über einen lokalen Einmal-Download in Surf.
- M03, `audacity-macOS-4.0.2-universal.dmg`, 91997209 Bytes, SHA-256 in 7-Zip wie bei [Audacity](https://www.audacityteam.org/download/mac/) `73f1090b7dde6ff181c994af50dd927ea118cf9525b129133a2ae82e79a506a3`.
- R046, `Everything-1.4.1.1032.x64-Setup.exe`, 1998736 Bytes, SHA-256 in 7-Zip wie bei [voidtools](https://www.voidtools.com/Everything-1.4.1.1032.sha256) `c42efad041d4c0bb4d4ac97ae7cbe89f153ec1fe078772392e749c7f5d5282d3`.
- M04, `draw.io-universal-33.0.9.dmg`, 259514890 Bytes, SHA-256 in 7-Zip wie im [Herstellerrelease](https://github.com/jgraph/drawio-desktop/releases/tag/v33.0.9) `d237c37b027efe2102d8a7100f8d8004bffd8c150c3e9d08cd87564e43affc70`.
- R032, `WinDirStat-2.9.3-x64.msi`, 2486272 Bytes, SHA-256 in 7-Zip wie im [Herstellerrelease](https://github.com/windirstat/windirstat/releases/tag/release/v2.9.3) `96c4c4beb63c7c5ad6b1a206f96560d7a9a2b6063f3cd175a82f392977a9af5d`.
- M05, `KeePassXC-2.8.0-1-x86_64.dmg`, 49791713 Bytes, SHA-256 in 7-Zip wie im [Herstellerrelease](https://github.com/keepassxreboot/keepassxc/releases/tag/2.8.0) `28492c5535570020179150b2871b3c54abd032cbb8cdee2f1b3fa7c46cdba43e`.
- Nach zehn Versuchen frühere Programme erneut starten, Dock, Appmenü,
  Symbole und Dateizuordnungen prüfen. Speicher, Platz, Startdauer und
  Abstürze erfassen. Über die Oberfläche herunterfahren und im ausgeschalteten
  Zustand sichern. Die letzten zwei Sicherungen behalten.
