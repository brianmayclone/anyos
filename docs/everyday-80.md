# Alltagstest mit 80 Programmen auf einer Installation

[Prüfreihe #2884](https://github.com/brianmayclone/anyos/issues/2884) · 30.12.2026 · [Einzeltests für Windows](wxe/popular-programs.md)

## Stand nach 80 Erstversuchen

25 Programme bestanden alle vier Stufen. Bei neun weiteren lief die
Aufgabe trotz unvollständiger Linux-Installation. Die Nachtests auf
0.6.10009 verändern die Erstwertung auf 0.6.9436 nicht.

| Plattform | Laden | Installieren | Start | Aufgabe |
| --- | ---: | ---: | ---: | ---: |
| Windows | 17 / 3 / 0 | 2 / 7 / 11 | 2 / 0 / 18 | 2 / 0 / 18 |
| Linux | 20 / 0 / 0 | 0 / 20 / 0 | 11 / 9 / 0 | 9 / 2 / 9 |
| macOS | 20 / 0 / 0 | 16 / 4 / 0 | 13 / 3 / 4 | 11 / 1 / 8 |
| Android | 20 / 0 / 0 | 20 / 0 / 0 | 20 / 0 / 0 | 12 / 3 / 5 |
| Gesamt | 77 / 3 / 0 | 38 / 31 / 11 | 46 / 12 / 22 | 34 / 6 / 40 |

Je Zelle steht zuerst die Zahl der erfolgreichen, dann der gescheiterten
und zuletzt der ungeprüften Fälle. Alle 20 Linux-Installationen scheiterten
an der Paketpflege (#2873). Nach dem Systemupdate und der ersten erfolgreichen
Paketpflege öffneten Geany und Inkscape. In drei Android-Apps fehlten weiterhin
Webinhalte (#2901). Bei Windows blieben elf Installationen ungeprüft,
unter anderem wegen Lizenzdialogen.

## Umgebung und Wertung

Eine einzige fortlaufende Kopie der aus dem ISO installierten Version
0.6.9436 (`84c2e0fd67`), persönliches Erstkonto mit Administratorrolle,
VGA 1024 × 768, vier virtuelle CPUs und 6 GiB RAM. Kein vorinstalliertes LXE.
Die Versuche 1–76 liefen auf 0.6.9436, die Versuche 77–80 nach dem
[Systemupdate](#nachtest-auf-derselben-installation) auf 0.6.10009.
Die installierten Programme bleiben auf der Platte. Alle Bedienung erfolgt
mit Maus und Tastatur. Ein erfolgreicher Download oder eine Meldung des
Installers allein belegt keine Benutzbarkeit.

Die vier Spalten enthalten je 20 Kandidaten. Für Windows gelten die
[festen R-Nummern](wxe/popular-programs.md). Die übrigen Spalten sind eine
Auswahl bekannter Programme nach Verfügbarkeit und Aufgabenvielfalt aus
[Store](../apps/store/catalog.tsv) und [Kompatibilitätsübersicht](app-compatibility.md).
Die öffentlichen [Verbreitungszahlen](#verbreitung) sind je Plattform unterschiedlich erhoben. Jede Zeile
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
vier Stufen getrennt. Mit `--details` zeigt das Skript zusätzlich die
Zahlen je Plattform und alle noch nicht begonnenen Programme. Ungeprüfte
Stufen zählen nur bei begonnenen Versuchen. Nachtests bleiben außerhalb
der Erstwertung.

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
| 21 | A06 | Store, F-Droid 3.13.0 | ja | ja | ja | nein | AntennaPod → Suche tagesschau → Search online → Die 20 Uhr Nachrichten (Audio). Vorschau sichtbar. Erste Folge öffnet Fehlerfenster statt Detailansicht, WebViewFactory wie A03 [#2901](https://github.com/brianmayclone/anyos/issues/2901). Wiedergabe ungeprüft. |
| 22 | R002 | [Chrome](https://www.google.com/chrome/), Surf | nein | ? | ? | ? | Download Chrome ohne Aktion. Chrome-Familie → Andere Plattformen zeigt zweimal „Default label“, erste Liste nur eine Leerzeile [#2867](https://github.com/brianmayclone/anyos/issues/2867). |
| 23 | M06 | [GIMP 3.2.8 Apple Silicon](https://www.gimp.org/downloads/), Firefox ESR | ja | ja | ja | ja | Finder nennt GNOME Foundation. Punkte.xcf aus L04 geöffnet, achten Punkt ergänzt und als Punkte.png exportiert. Finder → Bildanzeige zeigt alle acht Punkte bei 1920 × 1080. |
| 24 | L06 | Store, Debian 1.2.2-2+b1 | ja | nein | nein | ? | Inkscape mit 43 Paketen. Nach Entpacken ldconfig Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). |
| 25 | R003 | [Firefox 162.0.2 Windows x64, Deutsch](https://www.firefox.com/de/download/all/desktop-release/win64/de/), Surf | ja | nein | ? | ? | Finder-Doppelklick startet PE32-Lader. Kein Fenster. Meldung zu `_EH_prolog`, danach Status 0 [#2866](https://github.com/brianmayclone/anyos/issues/2866). |
| 26 | R005 | [Zoom Workplace](https://zoom.us/download), Surf | nein | ? | ? | ? | Downloadbereich zwischen Kopf und Fuß leer, auch nach Klick auf „Client“ und Ablehnung der Cookies [#2869](https://github.com/brianmayclone/anyos/issues/2869). |
| 27 | M07 | [calibre 9.21.0](https://calibre-ebook.com/download_osx), Firefox ESR | ja | ja | ja | ja | Adresse aus Surf eingefügt, DMG in 7-Zip geprüft. Finder nennt Kovid Goyal. Ohne Netzwerk und Ton mit Standardgerät eingerichtet. Add books → Downloads → dummy.pdf. Bibliothek zeigt zwei Bücher und PDF-Vorschau. |
| 28 | R008 | [Python Install Manager 26.5 MSIX](https://www.python.org/downloads/release/pymanager-265/), Surf | ja | nein | ? | ? | Finder → Doppelklick. anyOS vertraut der Paketsignatur nicht, appxdeploy endet mit 0x8009200D [#2875](https://github.com/brianmayclone/anyos/issues/2875). |
| 29 | A07 | Store, F-Droid 3.7.14 | ja | ja | ja | nein | Joplin ohne Netzwerk und Ton. Willkommensliste erscheint. Plus → New note beendet die App mit UnsupportedOperationException in WebViewFactory wie A03 und A06 [#2901](https://github.com/brianmayclone/anyos/issues/2901). |
| 30 | A19 | Store, F-Droid 5.1.5 | ja | ja | ja | ja | Open Sudoku ohne Netzwerk und Ton. Erstes Basic-Rätsel mit Rechenhilfe über die Bildschirmtasten gelöst. Liste zeigt 1 von 50 gelöst, 01:14, null Fehler. |
| 31 | R009 | [Notepad++ 8.9.9.1 x64](https://github.com/notepad-plus-plus/notepad-plus-plus/releases/tag/v8.9.9.1), Surf | ja | ? | ? | ? | „Optionen verwalten“ auf der Herstellerseite ohne sichtbare Reaktion [#2876](https://github.com/brianmayclone/anyos/issues/2876). Offizielle Projektveröffentlichung → Assets → EXE. Finder → English → Next → Lizenzdialog, abgebrochen. |
| 32 | L07 | Store, Debian 1:140.12.0esr-1~deb12u1 | ja | nein | ja | ja | Thunderbird entpackt, Erstellen der temporären Cache-Datei nicht erlaubt. Store meldet ldconfig Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). |
| 33 | M08 | [Inkscape 1.4.4 Apple Silicon](https://inkscape.org/release/inkscape-1.4.4/mac-os-x/dmg-arm64/dl/), Surf | ja | nein | ? | ? | Manueller Downloadlink → Finder → Install. Die Linux-Verknüpfung L06 belegt /Applications/Inkscape.app. Installer meldet Namenskonflikt, keine Änderung [#2952](https://github.com/brianmayclone/anyos/issues/2952). |
| 34 | A08 | Store, F-Droid 2026.12.23-1-FDroid | ja | ja | ja | ja | Organic Maps ohne Ton. Standort nicht verfügbar. Übersichtskarte geladen, vergrößert, Punkt auf Madagaskar gespeichert und über My Places wieder geöffnet. |
| 35 | R013 | [Git for Windows 2.56.1.2 x64](https://git-scm.com/install/windows), Surf | ja | ? | ? | ? | Finder → Doppelklick. Leeres Informationsfeld, Fenstertitel „WXE: document not loaded, Ctrl+S disabled“. Abgebrochen [#2880](https://github.com/brianmayclone/anyos/issues/2880). |
| 36 | L09 | Store, Debian 3.2.4+dfsg-1 | ja | nein | ja | nein | Audacity neben M03 im Store. Nach Entpacken ldconfig Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). |
| 37 | M12 | [DB Browser for SQLite 3.13.1](https://sqlitebrowser.org/dl/), Surf | ja | ja | ja | ja | Ohne Netzwerk und Ton in Dokumente Bestand.db erstellt. Tabelle artikel mit Spalte stueck und Wert 37 gespeichert. Beendet, Finder-Doppelklick startet DB Browser erneut. Browse Data zeigt 37. |
| 38 | A11 | Store, F-Droid 1.7.5 | ja | ja | ja | ja | Material Files ohne Netzwerk und Ton. Leere Probe38.txt im internen Ordner Documents erstellt, über Save file nach Download kopiert und dort in der Liste geprüft. |
| 39 | L19 | Store, Debian 3.38.2-3 | ja | nein | nein | ? | GNOME 2048 nach Entpacken ldconfig Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). |
| 40 | M11 | [Cyberduck 9.7.0](https://cyberduck.io/download/), Surf | ja | nein | ? | ? | Finder-Doppelklick importiert ZIP zweimal in calibre [#2956](https://github.com/brianmayclone/anyos/issues/2956). Öffnen mit → 7-Zip meldet neun Fehler beim Entpacken, darunter symbolische Links. Finder verweigert die Installation des unvollständigen Pakets bei der Signaturprüfung [#2958](https://github.com/brianmayclone/anyos/issues/2958). |
| 41 | R015 | [TreeSize Free 4.8.1](https://www.jam-software.com/treesize_free), Surf | ja | ? | ? | ? | Free Download → Download TreeSize Free. Finder → Install for me only → English → bei sichtbarer Lizenz abgebrochen. |
| 42 | A09 | Store, F-Droid 162.0.1 | ja | ja | ja | ? | Fennec zeigt das Begrüßungsfenster. Continue würde die Nutzungsbedingungen bestätigen, deshalb hier geschlossen. |
| 43 | L13 | Store, Debian 0.5.10-2 | ja | nein | ja | nein | Mousepad nach Entpacken ldconfig Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). Nach Maximieren zwei Zeilen sichtbar. Strg+S bricht mit GTK-Fehler beim Laden von image-missing.png ab [#2904](https://github.com/brianmayclone/anyos/issues/2904). |
| 44 | R014 | [VLC für Windows](https://www.videolan.org/vlc/download-windows.html), Surf und Firefox ESR | ja | ? | ? | ? | Surf meldet zweimal TLS-Fehler −7 [#2881](https://github.com/brianmayclone/anyos/issues/2881). Firefox ESR öffnet dieselbe Adresse und lädt 3.0.24 x86. Im offenen Finder erst nach Ordnerwechsel sichtbar [#2963](https://github.com/brianmayclone/anyos/issues/2963). Englisch → Next → GPL, abgebrochen. |
| 45 | M09 | [Joplin 3.7.27 Apple Silicon](https://joplinapp.org/help/install/), Surf | ja | ja | ja | ja | macOS M1 → Finder, Signaturanzeige Laurent Cozic. Ohne Netzwerk oder Ton über New note zwei Zeilen geschrieben, die Liste zeigt „Testnotiz 45“. |
| 46 | L14 | Store, Debian 1:43.0.1-2 | ja | nein | nein | ? | GNOME Calculator entpackt, ldconfig Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). Zweiter Calculator-Eintrag im Menü. GLib meldet fehlende GSettings-Schemata [#2960](https://github.com/brianmayclone/anyos/issues/2960). |
| 47 | A16 | Store, F-Droid 1.57.1 | ja | ja | ja | ? | Open Camera ohne Netzwerk und Ton. AXE meldet fehlende Kamera. Die App zeigt „Permissions not available“. Foto mangels Kamera in der VM ungeprüft. |
| 48 | R027 | [PuTTY 0.85 x64 MSI](https://www.chiark.greenend.org.uk/~sgtatham/putty/latest.html), Surf | ja | nein | ? | ? | Finder → Windows Installer → Yes. AfterFiles scheitert, Status 1603. Kein Treffer im Appmenü [#2964](https://github.com/brianmayclone/anyos/issues/2964). |
| 49 | A18 | Store, F-Droid 0.33.1 | ja | ja | ja | ja | Lichess ohne Konto und Ton. Puzzles → Puzzle of the day. Nach falschem Zug und Hinweis drei richtige Züge, „Puzzle complete!“. |
| 50 | L15 | Store, Debian 4.5.1-1 | ja | nein | nein | ? | Qalculate! entpackt, ldconfig Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). GTK-Abbruch bei image-missing.png vor der ersten Eingabe [#2904](https://github.com/brianmayclone/anyos/issues/2904). |
| 51 | A13 | Store, IzzyOnDroid 4.6.3 | ja | ja | ja | ja | KeePassDX Free ohne Netzwerk und Ton. Leere Probe51.kdbx in Dokumente angelegt, gesperrt und mit dem Testkennwort erneut geöffnet. |
| 52 | R021 | [VS Code User x64 1.151.1](https://code.visualstudio.com/Download), Surf | ja | ? | ? | ? | Finder-Doppelklick öffnete den Lizenzdialog mit RTF-Quelltext [#2886](https://github.com/brianmayclone/anyos/issues/2886). Ohne Zustimmung abgebrochen. |
| 53 | L10 | Store, Debian 3.63.0-1+deb12u3 | ja | nein | nein | ? | FileZilla entpackt. ldconfig darf die temporäre Cache-Datei nicht anlegen [#2873](https://github.com/brianmayclone/anyos/issues/2873). Direkt danach kein Treffer im Appmenü. Nach Neustart vorhanden, GTK-Abbruch beim Laden von image-missing.png [#2904](https://github.com/brianmayclone/anyos/issues/2904). |
| 54 | M18 | [VS Code 1.151.1 Apple Silicon](https://code.visualstudio.com/Download), Surf | ja | ja | nein | ? | Finder zeigt Microsoft als Signierer. Ohne Netzwerk und Ton beim Öffnen und erneut über das Appmenü dunkles Fenster, dann Abbruch. MXE meldet fehlendes SCDynamicStoreCreateWithOptions [#2969](https://github.com/brianmayclone/anyos/issues/2969). |
| 55 | A14 | Store, F-Droid 35.1.1 | ja | ja | ja | ? | Nextcloud ohne Netzwerk und Ton. Zugriff auf Bilder und Videos abgelehnt. Startseite mit Anmeldung, Registrierung und eigenem Server. Keine Anmeldung, Synchronisierung ungeprüft. |
| 56 | L17 | Store, Debian 1.3.1-1 | ja | nein | nein | ? | GParted entpackt, ldconfig Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). Keine Änderungen an Partitionen. Nach Neustart beendet pkexec den Start mit Status 127 [#2974](https://github.com/brianmayclone/anyos/issues/2974). |
| 57 | R018 | [paint.net 5.2.1 x64](https://github.com/paintdotnet/release/releases/tag/v5.2.1), Surf | ja | nein | ? | ? | Auf der Downloadseite reagierte die Verwaltung der Werbeeinwilligung nicht [#2876](https://github.com/brianmayclone/anyos/issues/2876). Offizielles ZIP über GitHub geladen, mit R011 geprüft und entpackt. EXE im Finder zweimal „Cannot secure output file“ [#2972](https://github.com/brianmayclone/anyos/issues/2972). |
| 58 | A12 | Store, F-Droid 26.1 | ja | ja | ja | ? | Thunderbird ohne Netzwerk und Ton. Get started öffnet Add Account. Ohne E-Mail-Adresse oder Anmeldung beendet. |
| 59 | L18 | Store, Debian 2.7.4+dfsg.1-2 | ja | nein | ja | ja | KeePassXC für Linux neben installiertem M05 ausgewählt. ldconfig Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). Nach Neustart Probe51.kdbx von A13 geöffnet und die Gruppe „Probe 60“ gespeichert. M05 zeigt sie beim erneuten Öffnen. |
| 60 | R031 | [FileZilla Client 3.72.1 x64](https://filezilla-project.org/download.php?type=client), Surf | nein | ? | ? | ? | Hauptknopf kündigt mögliche Zusatzangebote an. „Show additional download options“ führt zu HTTP 403 mit ausdrücklicher Ablehnung automatisierter Zugriffe. Hier beendet. |
| 61 | A10 | Store, F-Droid 0.29.1 | ja | ja | ja | ? | NewPipe ohne Netzwerk und Ton. Subscriptions → New → Create meldet für eine leere Kanalgruppe „No subscription selected“. Keine Abos hinzugefügt, Wiedergabe ungeprüft. |
| 62 | R043 | [KeePass 2.62](https://keepass.info/download.html), Surf | ja | nein | ? | ? | Herstellerlink zu SourceForge. Beide Einwilligungen abgelehnt. Nach Prüfsummenvergleich zweimal Finder-Doppelklick. ShellExecuteEx verweigert Zugriff mit Code 5 wie bei CutePDF [#2882](https://github.com/brianmayclone/anyos/issues/2882). |
| 63 | M20 | [Zotero 11.0 Universal](https://www.zotero.org/download/), Surf | ja | ja | nein | ? | Other versions → macOS. Nach Installation ohne Netzwerk und Ton beim Öffnen und erneut über das Appmenü Fehler in FileUtils_getDir beim Ermitteln des Datenordners [#2977](https://github.com/brianmayclone/anyos/issues/2977). |
| 64 | L16 | Store, Debian 4:22.12.3-1+deb12u1 | ja | nein | ja | ja | Okular entpackt, ldconfig Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). Nach Neustart über Open Document → Downloads → dummy.pdf geöffnet. Eine Seite mit „Dummy PDF file“ sichtbar. |
| 65 | M19 | [Thunderbird 162.0 Universal](https://www.thunderbird.net/en-US/thunderbird/all/), Surf und Firefox ESR | ja | nein | ? | ? | Surf behält Windows trotz Wahl von macOS bei, EXE abgebrochen [#2978](https://github.com/brianmayclone/anyos/issues/2978). Firefox ESR lädt die DMG. Finder meldet nach Install einen Namenskonflikt bei /Applications/Thunderbird.app [#2952](https://github.com/brianmayclone/anyos/issues/2952). L07 und A12 vorhanden. |
| 66 | A15 | Store, F-Droid 4.0.4 | ja | ja | ja | ja | Shattered Pixel Dungeon ohne Netzwerk und Ton. Als Warrior auf Ebene 1 zur Brücke gelaufen, rotes Buch aufgenommen und die Einführung im Journal geöffnet. |
| 67 | A17 | Store, F-Droid 26.8.4.1 | ja | ja | ja | ja | LibreOffice Viewer ohne Netzwerk und Ton. Über Select File to Open aus Downloads dummy.pdf geöffnet. Die Suche nach „Dummy“ markiert das Wort in „Dummy PDF file“. |
| 68 | L20 | Store, Debian 3.00-2.1+deb12u1 | ja | nein | nein | ? | Transmission GTK entpackt, ldconfig Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). Kein Dateiaustausch. Nach Neustart ohne Netzwerk und Ton vor dem ersten Fenster tcp_listen verweigert, Status 1 [#2903](https://github.com/brianmayclone/anyos/issues/2903). |
| 69 | M17 | Store, OBS Studio 33.0.3 Apple Silicon | ja | ja | nein | ? | Ohne Netzwerk und Ton nach Continue zweimal Abbruch vor der Aufnahme. Nach verweigertem Audiozugriff meldet libobs im Hauptthread eine Anforderung von 0 Byte und Signal 5. Erst danach folgt der Grafikfehler [#2979](https://github.com/brianmayclone/anyos/issues/2979). |
| 70 | A20 | Store, F-Droid v2026.07.1 | ja | ja | ja | ja | KOReader ohne Netzwerk und Ton. Im achtseitigen Quickstart Guide von der Einleitung über „User Interface“ zu „User Interface Tips“ geblättert und zurück auf Seite 2. |
| 71 | L11 | Store, Debian 1:5.1.5+dfsg-2+deb12u1 | ja | nein | ja | ja | Krita entpackt, ldconfig kann die temporäre Cache-Datei nicht anlegen [#2873](https://github.com/brianmayclone/anyos/issues/2873). Die Linux-Version öffnete Probe72.png aus M15. Einen vierten Punkt ergänzt und Probe71.png nach Schließen des Dokuments mit vier Punkten erneut geöffnet. |
| 72 | M15 | [Krita 5.3.5 Universal](https://krita.org/en/download/), Surf | ja | ja | ja | ja | Ohne Netzwerk und Ton Punkte.png aus M06 geöffnet, links drei schwarze Punkte untereinander gezeichnet. Als Probe72.png gespeichert, Dokument geschlossen und über Recent Images mit allen drei Punkten erneut geöffnet. |
| 73 | R026 | [LibreOffice 26.8.4.1 x64 MSI](https://www.libreoffice.org/download/), Surf | ja | nein | ? | ? | SHA-256 bestätigt. Finder → Windows Installer → Yes. „The installation could not be completed“. SysWOW64 PE32 meldet zuerst unzureichende Administratorrechte, LaunchConditions 1603. Später CostFinalize 1620, Prozessende 1603 [#7](https://github.com/brianmayclone/anyos/issues/7). |
| 74 | L08 | Store, Debian 3.4.1+dfsg-2+b1 | ja | nein | ja | ja | Blender entpackt. Nach ldconfig Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873) meldet der Store unvollständige Einrichtung und schlägt eine Terminaleingabe vor. Keine manuelle Reparatur. Würfel auf X = 2 verschoben. Blender bestätigte das Speichern von Cube74.blend im Ordner Dokumente (866 560 Bytes). Nach Strg+Q erschien „Blender quit“ im Protokoll, der Prozess endete mit Status 1. |
| 75 | M13 | [DBeaver Community 26.3.1 Apple Silicon](https://dbeaver.io/download/), Surf | ja | ja | ja | nein | Ohne Netzwerk und Ton. Zusatzdownload für SQLite abgebrochen. New SQL script zweimal geöffnet. Eingegebener Text unsichtbar, Save deaktiviert, Script.sql laut Protokoll zweimal leer [#2987](https://github.com/brianmayclone/anyos/issues/2987). |
| 76 | L12 | Store, Debian 22.12.3-2+deb12u2 | ja | nein | ja | ja | Kdenlive entpackt. ldconfig kann die temporäre Cachedatei nicht schreiben, Status 1 [#2873](https://github.com/brianmayclone/anyos/issues/2873). Den von M02 erzeugten Clip pattern.mp4 importiert und im Clipmonitor bis zum Ende abgespielt. Kein Exportversuch. |
| 77 | M14 | Store, macOS 5.8.0 | ja | ja | ja | ja | darktable ohne Netzwerk und Ton. Probe71.png aus Linux-Krita im Finder nach Bilder kopiert, über „Öffnen mit“ in der Dunkelkammer angezeigt. Vier Sterne vergeben, XMP-Datei im Finder sichtbar. |
| 78 | R012 | [DriveFS 135.0.1.0 PE32+](https://support.google.com/drive/answer/10838124), Surf | ja | ? | ? | ? | „Für Windows herunterladen“ gespeichert (#2879). Finder-Doppelklick, Systemfreigabe. Herausgeber laut System ungeprüft. Überschrift und erste Option überlagert, beide Schaltflächen leer [#3019](https://github.com/brianmayclone/anyos/issues/3019). Vor Treiberinstallation und Anmeldung abgebrochen. |
| 79 | M16 | Store, macOS 26.8.4.1 laut Katalog | ja | nein | ? | ? | LibreOffice bei vorhandener Linux-Fassung ausgewählt. 301 958 954 Bytes geladen, wie in der [Herstellerliste](https://download.documentfoundation.org/libreoffice/stable/26.8.4/mac/aarch64/LibreOffice_26.8.4_MacOS_aarch64.dmg.mirrorlist). Der Katalog erwartet 300 784 028 Bytes. Abbruch bei „Checking the download“ vor dem Hashvergleich [#3020](https://github.com/brianmayclone/anyos/issues/3020). |
| 80 | M10 | [FreeCAD 26.3.0 Apple Silicon](https://www.freecad.org/download/), Surf | ja | ja | ja | ja | Finder nennt The FreeCAD project association. Aus dem Appmenü ohne Netzwerk und Ton geöffnet. Neues Dokument → Part → Würfel. Nach V, F verdeckten Qt-Tastaturwarnungen die Ansicht [#3021](https://github.com/brianmayclone/anyos/issues/3021). Außerhalb geklickt, Cube80.FCStd gespeichert, Dokument geschlossen und über „Open Recent“ geöffnet. Würfel sichtbar. |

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

## Beobachtungen ab Versuch 21

Beim gleichzeitigen Kopieren von GIMP für macOS und Entpacken von
Inkscape kamen bei zwei Eingaben der calibre-Adresse in Firefox ESR nur
„http“ bzw. „httpx“ an. Der erste Versuch löste eine Suche aus. Dieselben
simulierten Tastendrücke in Surf und anschließendes Kopieren und Einfügen
in Firefox ESR ergaben die vollständige Adresse. Einfluss des Eingabehelfers
offen. Bei einem dritten Versuch nach dem Download kam die vollständige Adresse an [#2925](https://github.com/brianmayclone/anyos/issues/2925).

Die [separate Eingabeprobe](../tests/compat/firefox_address.py) auf
`5647ae911dbe` mit Firefox ESR 140.12.0esr und UID 1000 ergab offline
in zwei Läufen je dreimal dieselben 38 Bytes. Bei 50 ms Haltedauer betrug die Pause einmal
70 ms pro Zeichen und einmal 70 ms pro beteiligter Taste. Beim dritten
Durchgang mit 70 ms pro Zeichen entstanden zusätzlich Bildschirmbilder
nach dem vierten und achten Sendebefehl. Die Probe vergleicht den in
Notepad gespeicherten Text nach dem Abschalten. Die gleichzeitigen
Arbeiten in Finder und Store fehlen in diesem Versuch.

Am 1. Januar 2027 lief dieselbe Probe mit `--copy-load` auf derselben
Basis und Firefox-Version. Ein separates Shellskript kopierte im Gast
wiederholt 1 MiB mit `cp`. Zwischen Beginn und Ende der Tasteneingabe
enthielt das serielle Protokoll jeweils fünf, fünf und sechs vollständige
Kopiervorgänge mit Exit 0. Die gespeicherten drei Adressen und die letzte
Dateikopie stimmten bytegenau.

Mit `--store-load` kopierte Finder einen erzeugten Ordner von 512 MiB,
während der App Store die Debian-Ausgabe von Inkscape 1.2.2-2+b1
entpackte. Die gesamte Eingabe lag zwischen den Meldungen zum Entpacken
und Einrichten von Inkscape. In diesem Intervall protokollierte exFAT
329 verschiedene Finder-Ziele und 256 temporäre Inkscape-Dateien.
Vier Stichproben der Finder-Kopie stimmten bytegenau und gehörten UID 1000.
Auch die in Notepad gespeicherte Adresse enthielt alle 38 Zeichen.
Der LXE-Installationsprozess endete mit Status 0. Die Probe auf
`5647ae911dbe` verwendete ein frisch eingerichtetes Konto und simulierte
Tasten.

Mit [`--gimp DMG`](../tests/compat/firefox_gimp.py) öffnete Finder das
Originalabbild von GIMP 3.2.8 für ARM64. Während Firefox ESR die 38
simulierten Tasteneingaben erhielt, meldete exFAT Schreibvorgänge für
438 verschiedene Dateien im GIMP-Paket und 659 temporäre Dateien von
Inkscape. Nach dem Abschalten stimmten alle 38 Bytes der in Notepad
gespeicherten Adresse. Der Test wertet je Ziel den ersten bestätigten
Schreibvorgang während der Eingabe aus. Im Protokoll muss mindestens ein
solcher Eintrag zwischen zwei Einträgen des anderen Pakets liegen.
Ob der Store die Installation abschloss, blieb ungeprüft. Der Lauf
verwendete dieselbe Basis mit einem frisch eingerichteten Konto.
Die Wiederholung nach unvollständiger Einrichtung und der Vergleich
mit einer physischen Tastatur bleiben offen.

Beim parallelen Schreiben dauerte es vom Start des Activity Monitor bis
zum ersten Fenster rund 31 Sekunden. Im Gast wurden 4,3 von 5,9 GiB RAM
belegt. Die IO-Wartezeit des Hosts war gleichzeitig hoch. Aus diesem
Versuch lässt sich kein Zeitwert für ein unbelastetes System ableiten.

Auf dieser Platte gab es sieben Wartezeiten von 182 bis 204 ms bei
Kernelsperren, anschließend lief das System weiter [#2936](https://github.com/brianmayclone/anyos/issues/2936).
Beim Erststart von M06 verdeckte das GIMP-Startbild während der
Erweiterungsabfrage den R008-Dialog und Teile des Stores. Wechseln,
Kacheln und Maximieren halfen nicht. Nach rund sechs Minuten über das
Dock ausgeblendet, danach war das Ergebnis von R008 lesbar
[#2934](https://github.com/brianmayclone/anyos/issues/2934).
Nach rund achteinhalb Minuten öffnete GIMP trotz Ausblenden neue Fenster
über dem aktiven Programm [#2941](https://github.com/brianmayclone/anyos/issues/2941).
Beim PNG-Export ließ sich der separate Dialog über ein zweites
GIMP-Symbol im Dock zurückholen und mit Eingabe bestätigen.

## Stand nach 30 Versuchen

| Stufe | Ja | Nein | Ungeprüft |
| --- | ---: | ---: | ---: |
| Laden | 28 | 2 | 0 |
| Installieren | 17 | 9 | 4 |
| Start | 20 | 3 | 7 |
| Aufgabe | 16 | 3 | 11 |

Die 30 Versuche verteilen sich auf neun Windows-, sechs Linux-, sieben
Mac- und acht Android-Programme. Sechs Linux-Installationen endeten bei
ldconfig mit Status 1. Vier dieser Programme waren trotzdem benutzbar.
Bei drei Android-Apps scheiterte die Aufgabe an der fehlenden WebView.

Vor dem Herunterfahren nach rund 59 Minuten zeigte Activity Monitor
4,0 von 5,9 GiB RAM belegt. Disk Usage zeigte 27,3 von 39,9 GB frei.
Im Store waren keine Updates verfügbar. In Downloads blieben die drei
Testdateien dummy.pdf, dummy.7z und pattern.mp4. Die Prüfung der
ausgeschalteten Platte ergab keine Fehler.

Die Sicherung nach Versuch 30 war nach rund zwei Minuten abgeschlossen.
Bis zum ersten Schreibtischbild nach dem Neustart vergingen rund 15 Sekunden.
M07 über das Appmenü zeigte die importierte PDF samt Vorschau wieder.
Bei L06 führte der Start über das Appmenü mit Netzwerk und ohne Ton
zum internen Fehler. GTK brach wie bei L01 in gtkiconhelper.c:495 ab
[#2904](https://github.com/brianmayclone/anyos/issues/2904).
Bei L04 fehlten Symbole, die Anwendung blieb bedienbar.
Das Appmenü fand weder „sudoku“ noch „open sudoku“
[#2860](https://github.com/brianmayclone/anyos/issues/2860).
Der Store öffnete A19 erneut, das Symbol erschien im Dock.
Basic zeigte das erste Rätsel wieder als gelöst mit derselben Zeit.

## Stand nach 40 Versuchen

| Stufe | Ja | Nein | Ungeprüft |
| --- | ---: | ---: | ---: |
| Laden | 38 | 2 | 0 |
| Installieren | 20 | 14 | 6 |
| Start | 25 | 4 | 11 |
| Aufgabe | 20 | 4 | 16 |

Die 40 Versuche verteilen sich auf elf Windows-, neun Linux-, zehn Mac-
und zehn Android-Programme. Alle neun Linux-Installationen endeten bei
ldconfig mit Status 1. Das System wurde noch nicht aktualisiert.

- M12 ließ sich aus dem Finder mit der gespeicherten Datenbank öffnen.
  Die leere Datei aus A11 erschien auch in Surf und im Finder in Downloads.
- M11 öffnete sich bei einem Doppelklick auf das ZIP in M07. Ein einziger
  Start von calibre führte zu zwei Bibliothekseinträgen mit je 190906425 Bytes.
  Beide aus der Bibliothek entfernt, die früheren zwei Bücher blieben erhalten.
  Über „Öffnen mit“ ließ sich ohne Änderung der Vorgabe R011 auswählen.
  7-Zip zeigte bei mehreren Frameworks Fehler 0x80070001. Ob die fehlenden
  Links allein die spätere Ablehnung erklären, ist offen.
- Nach rund 26 Minuten waren 1,8 von 5,9 GiB RAM belegt und 25,5 von 39,9 GB
  frei. Keine Store-Updates. Bei der Auswahl im Dock öffnete sich versehentlich
  das Terminal. Es wurde ohne Eingabe geschlossen.

Nach der vierten Sicherung erschienen Schreibtisch und Dock nach rund
15 Sekunden. Die Prüfung beider ausgeschalteter Sicherungen war fehlerfrei.

- L09 und M03 stehen als Audacity und Audacity 4 mit eigenen Symbolen
  im Menü. Audacity 3.2.4 erzeugte eine sichtbare 30-Sekunden-Wellenform
  mit 440 Hz. Strg+S → OK beim Projekthinweis beendete das Programm mit
  Status 134 vor dem Dateidialog [#2959](https://github.com/brianmayclone/anyos/issues/2959).
  Die Aufgabe zählt als gescheitert. Ein Absturz eines Hilfsprozesses
  während der Erweiterungssuche ging dem Hauptfenster voraus.
- L19 erschien als 2048. Kein Spielbrett, GLib meldete fehlende GSettings-Schemata,
  danach Status 133. Das Dock-Symbol blieb [#2960](https://github.com/brianmayclone/anyos/issues/2960).
- L07 über Appmenü → Thunderbird → Cancel → Use Thunderbird without an
  email account. Im Kalender Home aktiviert und „Testkalender“ als
  ganztägigen Termin für den 30.12.2026 gespeichert. Doppelklick auf
  den Listeneintrag zeigte Titel, Datum und Kalender erneut.

## Stand nach 50 Versuchen

| Stufe | Ja | Nein | Ungeprüft |
| --- | ---: | ---: | ---: |
| Laden | 48 | 2 | 0 |
| Installieren | 24 | 18 | 8 |
| Start | 30 | 6 | 14 |
| Aufgabe | 22 | 5 | 23 |

14 Windows-, zwölf Linux-, elf Mac- und 13 Android-Programme.
Alle zwölf Linux-Installationen scheiterten bei der Paketpflege
[#2873](https://github.com/brianmayclone/anyos/issues/2873).
Drei Android-Apps scheiterten an der fehlenden WebView
[#2901](https://github.com/brianmayclone/anyos/issues/2901).
Joplin für macOS nahm die Notiz an, die Android-Version scheiterte
bereits beim Öffnen des Editors. Open Camera konnte ohne Kamera in der VM
keine Aufnahme liefern.

Nach rund 32 Minuten zeigte Disk Usage 23,3 von 39,9 GB frei und
Activity Monitor 1,6 von 5,9 GiB RAM belegt. Der Store bot keine Updates an.
Beim Aufruf des Monitors über das Dock öffnete sich erneut das Terminal.
Es wurde ohne Eingabe geschlossen, der Monitor über das Appmenü gestartet.
Das System fuhr geordnet herunter. Die Sicherungen für Stand 30 und 40
wurden komprimiert und anhand der ursprünglichen SHA-256-Werte vollständig
zurückgelesen. Der nächste Lauf verwendet dieselbe Platte.

Beim erneuten Start von L03 für R014 warnte Firefox ESR, Lesezeichen
und Verlauf seien wegen einer belegten Datei nicht verfügbar
[#2962](https://github.com/brianmayclone/anyos/issues/2962). Der Download
funktionierte. Ein Datenverlust oder eine konkrete Sperre ist nicht belegt.

Nach dem Herunterfahren wurde die komprimierte Sicherung für Stand 40
erneut geprüft. Die Sicherung für Stand 50 ergab beim vollständigen
Zurücklesen denselben SHA-256-Wert wie die 15 767 961 600 Byte große
Arbeitsplatte. Nach rund 14 Sekunden war der Schreibtisch wieder sichtbar.
Joplin für macOS zeigte beide Zeilen der Notiz aus Versuch 45.
PuTTY fehlte im Appmenü, in beiden Windows-Programmordnern und im
gemeinsamen Startmenü. Die Registrierung blieb ungeprüft.
Die ersten Starts von L13 bis L15 erfolgten nach diesem Neustart.

## Stand nach 60 Versuchen

| Stufe | Ja | Nein | Ungeprüft |
| --- | ---: | ---: | ---: |
| Laden | 57 | 3 | 0 |
| Installieren | 28 | 22 | 10 |
| Start | 34 | 9 | 17 |
| Aufgabe | 24 | 5 | 31 |

17 Windows-, 15 Linux-, zwölf Mac- und 16 Android-Programme.
Alle 15 Linux-Installationen endeten mit dem Fehler bei ldconfig
[#2873](https://github.com/brianmayclone/anyos/issues/2873).
Bei den beiden Ausgaben von Visual Studio Code war die erste Hürde
unterschiedlich. Unter Windows war der Lizenztext unlesbar, unter macOS
schlug der Start nach erfolgreicher Installation zweimal fehl.
Bei der Eingabe der GitHub-Adresse für paint.net gelangte das Ende der
Adresse in die Seitensuche. Nach erneutem Klick ins Adressfeld und
Sichtprüfung vor der Eingabetaste öffnete Surf die gewünschte Seite
[#2973](https://github.com/brianmayclone/anyos/issues/2973).

Nach rund 26 Minuten waren 21,2 von 39,9 GB auf der Systemplatte frei
und 1,5 von 5,9 GiB RAM belegt. Der Store bot keine Updates an.
Nach dem Herunterfahren meldete die Prüfung der Arbeitsplatte keine Fehler.

Die Sicherungen 50 und 60 wurden vollständig zurückgelesen und per SHA-256
geprüft. Der Schreibtisch erschien nach rund 13 Sekunden.
L10, L17 und L18 starteten wir erstmals nach dem Neustart. FileZilla
war der fünfte GTK-Abbruch bei einem Adwaita-Symbol. GParted verlangte
über pkexec höhere Rechte. Die Rechte blieben unverändert.

Eine Datei ließ sich mit drei Plattformen verwenden. Die Android-App
KeePassDX hatte eine leere Testdatenbank in Dokumente angelegt.
Die Linux-Version von KeePassXC speicherte darin eine leere Gruppe.
Beim Doppelklick im Finder erschienen zwei gleichnamige KeePassXC-Einträge
mit verschiedenen Symbolen. Der erste öffnete die Mac-Version, in der
„Probe 60“ wieder sichtbar war. Die Datei enthält keine Zugangsdaten.

## Stand nach 70 Versuchen

| Stufe | Ja | Nein | Ungeprüft |
| --- | ---: | ---: | ---: |
| Laden | 67 | 3 | 0 |
| Installieren | 34 | 26 | 10 |
| Start | 39 | 12 | 19 |
| Aufgabe | 28 | 5 | 37 |

18 Windows-, 17 Linux-, 15 Mac- und alle 20 Android-Programme.
Die Paketpflege scheiterte bei allen 17 Linux-Installationen
[#2873](https://github.com/brianmayclone/anyos/issues/2873).
Zwei Mac-Installationen meldeten Namenskonflikte mit vorhandenen
Programmen, Inkscape und Thunderbird. Firefox ESR lud das Thunderbird-
Paket für macOS, nachdem Surf bei Windows geblieben war.
Im LibreOffice Viewer für Android ließ sich dieselbe PDF-Datei aus
Downloads durchsuchen, die bereits in anderen Anwendungen geöffnet wurde.

Nach rund 29 Minuten waren 19,2 von 39,9 GB auf der Systemplatte frei.
Activity Monitor meldete 1,7 von 5,9 GiB RAM belegt. Der Store bot
keine Updates an. Die VM fuhr über das Systemmenü herunter.

Für Stand 70 wurde die ausgeschaltete Arbeitsplatte nach der Prüfung
schreibgeschützt. Die SHA-256-Prüfsumme blieb gleich. Vor dem Start
bestätigte `qemu-img compare` identische Inhalte mit dem neuen Overlay.
Die komprimierte Sicherung für Stand 60 blieb erhalten.
Der Schreibtisch erschien nach rund 16 Sekunden. Der erste Start von
L16 und L20 erfolgte nach diesem Neustart. Okular zeigte die Test-PDF.
Beim Doppelklick im Finder erschien die Programmauswahl. Der frühere
MuPDF viewer für Android öffnete dieselbe Seite erneut.

## Zwischenstand nach 76 Versuchen

| Stufe | Ja | Nein | Ungeprüft |
| --- | ---: | ---: | ---: |
| Laden | 73 | 3 | 0 |
| Installieren | 36 | 30 | 10 |
| Start | 44 | 12 | 20 |
| Aufgabe | 32 | 6 | 38 |

19 Windows-, 20 Linux-, 17 Mac- und 20 Android-Programme.
Bei allen 20 Linux-Programmen scheiterte die Paketpflege an
[#2873](https://github.com/brianmayclone/anyos/issues/2873).
Elf davon starteten dennoch, bei neun gelang die Aufgabe.
Die ersten Starts von Krita, Blender und Kdenlive wurden beim nächsten
Hochfahren auf 0.6.9436 geprüft. Die Aufgaben waren vor dem Ende des
Update-Downloads abgeschlossen.

Der Store zeigte keine App-Updates an. Das System wurde wegen des
knappen Platzes auf dem Host regulär heruntergefahren. Die Sicherungen
60 und 70 blieben bis zum bestätigten Update erhalten. Zu diesem Zeitpunkt fehlten R012 Drive for desktop und die
Mac-Versionen M10 FreeCAD, M14 darktable und M16 LibreOffice.

## Abschlusskontrolle nach Versuch 80

Der Schreibtisch erschien beim Start nach dem Update nach rund 13 Sekunden.
Nach rund 38 Minuten waren 10,7 von 39,9 GB frei und 2,0 von 5,9 GiB RAM
belegt. Der Store meldete keine Updates. In der Appsuche erschienen zwei
Kalendersymbole und beide Joplin-Versionen. PuTTY fehlte weiterhin.
Die PDF-Auswahl enthielt nun SumatraPDF. 7-Zip aus Versuch 2 berechnete
die Prüfsummen von Drive und FreeCAD. Beide Installationsdateien wurden
im Finder in den Papierkorb gelegt.

Während der FreeCAD-Installation meldete der Kernel einmal eine Wartezeit
von 181 ms an der VirtIO-Netzwerksperre (#2936). Der Gast lief weiter und
fuhr über das Systemmenü herunter. Die Ursache der Wartezeit ist offen.

Nach dem Herunterfahren blieb Stand 80 schreibgeschützt erhalten.
`qemu-img check` fand weder auf Stand 80 noch auf dem neuen Arbeitsabbild
Fehler. `qemu-img compare` bestätigte vor dem ersten Start identische
Inhalte. Die SHA-256-Prüfsummen aller vier Elternabbilder sind lokal
gesichert. Für eine Wiederherstellung wird die gesamte Kette benötigt.

Beim anschließenden Start verwendete QEMU `update10009.qcow2` als
Systemplatte und `stand80.qcow2` als schreibgeschützte Grundlage.
Auf 0.6.10009 öffnete das persönliche Erstkonto beide Dateien aus dem
Finder. FreeCAD zeigte nach Doppelklick auf `Cube80.FCStd` den Würfel.
Für `Nachtest.odt` erschien die Programmauswahl. Nach Auswahl von
LibreOffice Writer war „Nachtest Writer 10009“ lesbar.

## Stichprobe auf frischer Installation 0.6.10007

Am 30.12. erkannte der Installer die bisherige Installation. Der Versuch
endete vor der Lizenzbestätigung. Für die folgende Stichprobe diente eine
separate Kopie einer frischen ISO-Installation mit persönlichem Erstkonto
(UID 1000). Programme und Testdateien wurden neu angelegt. Den Erhalt vorhandener Daten prüft der
[Nachtest auf derselben Installation](#nachtest-auf-derselben-installation).

Alle zwölf Programme ließen sich laden, installieren, starten und für die
angegebene Aufgabe nutzen. Die beiden Windows-Installer kamen über Surf
und Finder, die übrigen Programme aus dem Store. Diese Stichprobe verändert
die 76 Erstwertungen auf 0.6.9436 nicht.

| ID | Version | Beobachtung |
| --- | --- | --- |
| L01 | Geany 1.38-1+b1 | Die erste Linux-Installation schloss den Aufbau des Bibliothekscaches ab (#2873). Ohne Internet und Ton zwei Zeilen gespeichert und nach erneutem Start gelesen. |
| L13 | Mousepad 0.5.10-2 | Der Store meldete einen fehlenden Starter [#2996](https://github.com/brianmayclone/anyos/issues/2996). Über das Appmenü dieselbe Datei um eine Zeile ergänzt und nach erneutem Start alle drei Zeilen gelesen. |
| L19 | GNOME 2048 3.38.2-3 | Pfeil nach oben verband zwei Zweien zu einer Vier. Punktestand 4. |
| L14 | GNOME Calculator 1:43.0.1-2 | 12 × 4 ergab 48. |
| R011 | 7-Zip 26.07 x64 | Systemfrage bestätigt. Im Appmenü gestartet und die SHA-256 des Installers mit der Herstellerangabe abgeglichen. |
| R050 | SumatraPDF 3.6.1 x64 | Beide Schaltflächen weiterhin nur etwa 16 × 4 Pixel (#2893). Die rechte installierte das Programm. Start über Appmenü und Lesen von dummy.pdf gelangen. |
| A01 | OpenCalc 3.2.0 | 12 × 4 ergab 48. |
| A02 | Fossify Calendar 1.12.2 | Ganztägigen Termin angelegt. Titel und Datum öffneten beide den 30.12.2026 mit Termin, die Zelle darunter den 06.01.2027 ohne Termin (#2897). |
| A05 | MuPDF viewer | Android-Version im Store gewählt. Dieselbe Seite wie in SumatraPDF war lesbar. |
| M12 | DB Browser for SQLite 3.13.1 | Beim ersten Öffnen stand NULL in der Zelle. Erneut rechts 37 eingegeben, Apply und Write Changes einzeln geprüft. Nach Schließen und Finder-Doppelklick zeigte der neu gestartete Prozess 37. |
| M05 | KeePassXC 2.8.0 | Bei schneller Eingabe nach Tab war das Bestätigungsfeld kürzer. Nach erneuter Eingabe mit Pause gelang das Anlegen der Testdatenbank. Nach Sperren und Entsperren war der Eintrag wieder sichtbar. |
| M02 | HandBrake 1.12.0 | Eigenes MPEG-4-Testmuster über Surf geladen, in H.264 umgewandelt und die Ausgabedatei erneut geöffnet. |

Die Kontrolle auf der ausgeschalteten Kopie bestätigte die drei Zeilen
(37 Bytes), den Wert 37 in `artikel.stueck` und einen erfolgreichen
SQLite-`quick_check`. Die H.264-Datei hatte 94 647 Bytes. Alle 45 Bilder
mit 320 × 180 Pixeln ließen sich dekodieren.

## Kontrollen

- M10, `FreeCAD_26.3-macOS15-arm64.dmg`, 605 994 537 Bytes, SHA-256 im installierten 7-Zip wie im [Herstellerrelease](https://github.com/FreeCAD/FreeCAD/releases/tag/26.3) `ae6e50eac61e826b7beb48502f612f7ab7b28c0306a79f4e6c9625f047dfbb42`.

- R012, `GoogleDriveSetup.exe`, 275 387 544 Bytes. SHA-256 in 7-Zip `4484fa4b9276ce9181783aa8c74ec26bcf80dfc9477aa29f60000b7a86cbc23a`. Kein unabhängiger Hashvergleich. Surf zeigte während der Übertragung 254,5 MB, danach wie der Finder 262,6 MB. Die Kodierung des früheren Einzelversuchs ist unbekannt.

- M13, `dbeaver-ce-26.3.1-macos-aarch64.dmg`, 132 136 544 Bytes. SHA-256 im installierten 7-Zip wie im [Herstellerrelease](https://github.com/dbeaver/dbeaver/releases/tag/26.3.1) `e05a8c547893919976edf3b0db167d7d977befbf9af9a352cdb24ba4721e5552`.
- R026, `LibreOffice_26.8.4_Win_x86-64.msi`, 376 360 960 Bytes. SHA-256 im installierten 7-Zip wie bei [The Document Foundation](https://download.documentfoundation.org/libreoffice/stable/26.8.4/win/x86_64/LibreOffice_26.8.4_Win_x86-64.msi.mirrorlist) `ee44cbdb322e78eb730ccc4f6a3363443f71918b8ac7970dd3297a44da4588db`.
- R043, `KeePass-2.62-Setup.exe`, 4 598 984 Bytes. SHA-256 im installierten 7-Zip wie auf der [Projektseite](https://sourceforge.net/projects/keepass/files/KeePass%202.x/2.62/KeePass-2.62-Setup.exe/download) `84cd9829fc4dbb04320db69d7bc78dbe29a70142c16b474d4acd7463dc45409e`.
- R018, `paint.net.5.2.1.install.x64.zip`, 90 504 314 Bytes. SHA-256 im installierten 7-Zip wie im [Herstellerrelease](https://github.com/paintdotnet/release/releases/tag/v5.2.1) `8ea8fd2b72cd658cfe1b1e4702cc462bb90121c48247724e836143c8bdb4dfbd`.

- R011, `7z2607-x64.exe`, 1662272 Bytes, SHA-256 wie im [Herstellerrelease](https://github.com/ip7z/7zip/releases/tag/26.07) `8e060d5a418d7f546bfe731676c8eccf7955f529f17b15a33bf4059200c37e49`.
- M01, `Firefox 162.0.2.dmg`, 168998104 Bytes, SHA-256 wie in [Mozillas Liste](https://archive.mozilla.org/pub/firefox/releases/162.0.2/SHA256SUMS) `dd0d2ce3505f8b7a603dc8ff6318b9cf22186659a3a7e3756b9df61795c944e0`.
- M02, `HandBrake-1.12.0.dmg`, 51164193 Bytes, SHA-256 in 7-Zip wie bei [HandBrake](https://github.com/HandBrake/HandBrake/releases/tag/1.12.0) `8d3de56b9a72146bb1804e53af56a97816509f98f478a520e8ea15499ed31309`. Der selbst erzeugte, drei Sekunden lange FFmpeg-Clip (`testsrc2`, MPEG-4) kam über einen lokalen Einmal-Download in Surf.
- M03, `audacity-macOS-4.0.2-universal.dmg`, 91997209 Bytes, SHA-256 in 7-Zip wie bei [Audacity](https://www.audacityteam.org/download/mac/) `73f1090b7dde6ff181c994af50dd927ea118cf9525b129133a2ae82e79a506a3`.
- R046, `Everything-1.4.1.1032.x64-Setup.exe`, 1998736 Bytes, SHA-256 in 7-Zip wie bei [voidtools](https://www.voidtools.com/Everything-1.4.1.1032.sha256) `c42efad041d4c0bb4d4ac97ae7cbe89f153ec1fe078772392e749c7f5d5282d3`.
- M04, `draw.io-universal-33.0.9.dmg`, 259514890 Bytes, SHA-256 in 7-Zip wie im [Herstellerrelease](https://github.com/jgraph/drawio-desktop/releases/tag/v33.0.9) `d237c37b027efe2102d8a7100f8d8004bffd8c150c3e9d08cd87564e43affc70`.
- R032, `WinDirStat-2.9.3-x64.msi`, 2486272 Bytes, SHA-256 in 7-Zip wie im [Herstellerrelease](https://github.com/windirstat/windirstat/releases/tag/release/v2.9.3) `96c4c4beb63c7c5ad6b1a206f96560d7a9a2b6063f3cd175a82f392977a9af5d`.
- M05, `KeePassXC-2.8.0-1-x86_64.dmg`, 49791713 Bytes, SHA-256 in 7-Zip wie im [Herstellerrelease](https://github.com/keepassxreboot/keepassxc/releases/tag/2.8.0) `28492c5535570020179150b2871b3c54abd032cbb8cdee2f1b3fa7c46cdba43e`.
- M06, `gimp-3.2.8-arm64.dmg`, 185827254 Bytes, SHA-256 in 7-Zip wie bei [GIMP](https://www.gimp.org/downloads/) `06404a375106b7613ba3a14c7d8d9a7cbe18b9b9e2b2050bb72f3162cbcfc395`.
- R003, `Firefox Setup 162.0.2.exe`, 97498784 Bytes, SHA-256 in 7-Zip wie bei [Mozilla](https://archive.mozilla.org/pub/firefox/releases/162.0.2/SHA256SUMS) `7515c7e2ca5e2fb24a602e28c4c781a603a05c8b456704697832afca17d543e4`.
- M07, `calibre-9.21.0.dmg`, 419078666 Bytes, SHA-256 in 7-Zip wie im [Herstellerrelease](https://github.com/kovidgoyal/calibre/releases/tag/v9.21.0) `43e5f3991a8800ad390463b479c3162334d1ccb895ae9276fe92d2f2b715c59e`.
- R008, `python-manager-26.5.msix`, 77775874 Bytes, SHA-256 in 7-Zip wie bei [Python](https://www.python.org/downloads/release/pymanager-265/) `d2c237955a362fe6176680f577d0e8bc11fca75d55cf7905da6bea2393139418`.
- R009, `npp.8.9.9.1.Installer.x64.exe`, 7048536 Bytes, SHA-256 in 7-Zip wie im [Herstellerrelease](https://github.com/notepad-plus-plus/notepad-plus-plus/releases/tag/v8.9.9.1) `ce3267f5c4e7e42f847e00f4b20234da6150647203033cdde34a69593efc3152`.
- M08, `Inkscape-1.4.4_arm64.dmg`, 156920591 Bytes, SHA-256 in 7-Zip `eacca94ab01e59467cdd5452a2867c3734450f9a4cfb3346956cc9b07f34f3f1`. Finder nennt Rene de Hessele. Kein unabhängiger Hashvergleich.
- R013, `Git-2.56.1.2-64-bit.exe`, 75244576 Bytes, SHA-256 in 7-Zip `4666c08263a3d9e2b2631cc27a4b4b4fac67ce9815470b8fe10219dc09bd8b1f`.
- M12, `DB.Browser.for.SQLite-v3.13.1.dmg`, 45618256 Bytes, SHA-256 in 7-Zip `a641cfbfcc2ce609f07de44a35134dab53485ecc18e6d9afa297b514d74bd75e`. Finder nennt Justin Clift.
- M11, `Cyberduck-9.7.0.46636.zip`, 190906425 Bytes, SHA-256 in 7-Zip wie bei [Cyberduck](https://cyberduck.io/download/) `d5b96898ebf50c742168805825f865c89b890bb3195dcec7e38c9e5538b3341d`.
- R015, `TreeSizeFreeSetup.exe`, 16267504 Bytes, SHA-256 in 7-Zip `d800f1765539194a088cd06b2b8a73c40c4a1001425f2a892f495a53db9da2de`.
- R014, `vlc-3.0.24-win32.exe`, 45183808 Bytes, SHA-256 in 7-Zip wie bei [VideoLAN](https://get.videolan.org/vlc/3.0.24/win32/vlc-3.0.24-win32.exe) `39928615829553bf71810119ea6ecd20cd2fa568e7ec5dfe2e48fd30819cf77a`.
- M09, `Joplin-3.7.27-arm64.DMG`, 212073622 Bytes, SHA-256 in 7-Zip `0691a898fe0e4642121136a147d58ac3269acc493cf332968726a88dc4cf16ee`.
- R027, `putty-64bit-0.85-installer.msi`, 3846144 Bytes, SHA-256 in 7-Zip wie in der [Projektliste](https://the.earth.li/~sgtatham/putty/0.85/sha256sums) `2213ebacf962b709411d654a40087508a694756bc4e41c5a1c24ad86596b2511`.
- Nach zehn Versuchen frühere Programme erneut starten, Dock, Appmenü,
  Symbole und Dateizuordnungen prüfen. Speicher, Platz, Startdauer und
  Abstürze erfassen. Über die Oberfläche herunterfahren und im ausgeschalteten
  Zustand sichern. Die letzten zwei Sicherungen behalten.

## Nachtest auf derselben Installation

Am 30.12.2026 nach Versuch 76 bot die Softwareaktualisierung in den
Einstellungen die öffentliche Version 0.6.10009 an. Das Appmenü fand auf
0.6.9436 weder PuTTY noch SumatraPDF. Auf dem Schreibtisch lag die
SumatraPDF-Verknüpfung. Nach der Systemfreigabe meldete der Updater
„Update installed“. Nach dem Neustart zeigten Kernel und Systeminfo
0.6.10009. Die Dokumente waren im selben persönlichen Konto sichtbar.
Die Erstwertungen und die Stichprobe auf 0.6.10007 bleiben getrennt.

### Linux vor und nach der nächsten Paketinstallation

- **Direkt nach dem Update** öffnete Blender über den Finder die alte
  Datei `Cube74.blend` mit dem Würfel auf X = 2. Der Store bot bei Geany,
  VLC und Firefox ESR „Open“ an, bei GIMP für Linux „Get“. Geany und
  Inkscape brachen weiterhin beim Laden von Adwaita-Symbolen ab (#2904).
- **Erste Paketpflege** über „Get“ bei L04 GIMP. Ohne Löschen der
  Linux-Umgebung liefen `ldconfig`, `gdk-pixbuf-query-loaders` und
  `update-mime-database` sowie der Paketprozess mit Status 0 durch.
  Der Store bestätigte die Installation (#2873).
- **Ohne weiteren Systemneustart** speicherte L01 Geany zwei Zeilen
  in `Nachtest.txt` (24 Bytes). Nach Beenden und erneutem Öffnen waren
  beide Zeilen sichtbar. L06 Inkscape speicherte ein rotes Rechteck in
  `Rechteck.svg` (1 390 Bytes). Welcher einzelne Schritt der Paketpflege
  ausschlaggebend war, ist offen.
- **L05 Writer** startete im abgesicherten Modus. Nach „Restart in Normal
  Mode“ und Schließen des Tagestipps war das Dokument auch über „Show
  Window“ im Dock nicht zu sehen. „Tile Windows“ machte es sichtbar
  (#3018). Writer speicherte `Nachtest.odt` (9 187 Bytes) und beendete
  sich mit Status 0. Nach Doppelklick im Finder und Auswahl von Writer war
  der eingegebene Text wieder da (#2917).
- **L08 Blender** aus dem Appmenü speicherte einen neuen Würfel auf
  X = 2 in `CubeNeu.blend`. Nach Strg+Q endete Blender mit Status 1.
  Über den Finder zeigte dieselbe Datei X = 2. Strg+Q ohne Bearbeitung
  ergab Status 0 (#3015).

- **L02 VLC** spielte den bereits vorhandenen Videoclip aus M02 sichtbar
  ab. Nach Strg+Q erschien kurz ein Hinweis auf den weiterlaufenden
  Prozess. Der Player endete mit Status 0.
- **L19 GNOME 2048** zeigte das Brett. Pfeil nach oben vereinte zwei
  Zweien zur Vier. Der Punktestand stieg auf vier (#2960).
- **L09 Audacity** stellte das 30-Sekunden-Projekt aus Versuch 36 wieder
  her. Strg+S und Bestätigung des Projekthinweises öffneten diesmal den
  Speicherdialog. Audacity bestätigte das Speichern von `Ton36.aup3`
  (5 701 632 Bytes, #2959).

Offen bleiben Verlauf in Firefox ESR, Symbole in GIMP und der getrennte
Offline-Start von Geany (#2903).

### SumatraPDF im bestehenden Konto

R050 erschien nach dem Update ohne Neuinstallation im Appmenü mit
eigenem Symbol. Nach dem Start ohne Netzwerk und Ton war „Dummy PDF file“
sichtbar. Nach dem Schließen öffnete der Doppelklick auf `dummy.pdf` im
Finder eine Programmauswahl. Auch dort war SumatraPDF verfügbar und zeigte
nach Auswahl den Text (#2298, #2906). Die linke Leiste war schwarz und die
Menüzeile unlesbar. Seiten- und Suchfeld waren schwarz, die Seitenzahl
blieb lesbar (#3022). Die Standardauswahl blieb unverändert.
Der Dateizugriff der Mac-Version von Firefox wurde dabei nicht geprüft.

### Weitere Vergleiche nach dem Update

| IDs | Prüfung |
| --- | --- |
| R027, R026 | Bei PuTTY und LibreOffice nach Finder-Doppelklick die Rechtefrage und den ersten Aktionsfehler getrennt erfassen. Für den ersten und jeden weiteren Start von `msiexec` jeweils Pfad, PE32 oder PE32+, Prozesskennung und ausführendes Konto festhalten, soweit belegt. Ein Klick auf „Ja“ allein belegt keinen Rechtewechsel (#2298, #2964, #2010, #7). |
| R003, R018, R043 | Firefox bis zum ersten Browserfenster prüfen. Bei paint.net und KeePass auf Rechtefrage, zweite Instanz und Fortschritt achten (#2866, #2889, #2972, #2882). |
| R013, R021 | Lizenztext auf Lesbarkeit prüfen und ohne Zustimmung abbrechen (#2880, #2886). |
| A02 | Fossify Calendar 1.12.2 mit dem vorhandenen „Testtermin“ und Sonntag zuerst. Nach dem Update öffneten sowohl der Titel als auch das Datum den 30.12.2026 mit Termin. Die Zelle darunter öffnete den 06.01.2027 ohne Termin (#2897). |
| A03, A06, A07 | Nach dem Update blieben alle drei Apps geöffnet. Wikipedia zeigte ein Bild von Berlin, AntennaPod die Bedienelemente einer anderen Folge (11KM). Anstelle von Artikel und Folgenbeschreibung erschien der Hinweis auf fehlende Webseiten in Android-Apps. Joplin meldete bei „New note“ einen Ladefehler mit demselben Hinweis. WebView bleibt offen (#2901). |
| M08, M19 | In Surf bei Thunderbird die macOS-Auswahl und den Dateityp prüfen. Nach Installation beide Mac-Programme und die jeweiligen Linux-Einträge aufrufen (#2978, #2952). |
| M06, M18 | Während des GIMP-Starts zu einer anderen Anwendung wechseln. Startbild und später erscheinende Fenster getrennt erfassen. In VS Code prüfen, ob der Editor auf Eingaben reagiert (#2934, #2941, #2969). |
| M13 | In DBeaver ohne Datenbankverbindung ein SQL-Skript schreiben, speichern und wieder öffnen (#2987). |
| M20 | In Zotero über File → New Item → Book einen lokalen Eintrag anlegen (#2977). Über die Werkzeugleiste Book und Journal Article getrennt versuchen (#2985). Jeweils einen eigenen Titel verwenden und nach Neustart einzeln suchen. |

## Nachtest am 1. Januar 2027

Entwicklungsstand nach 0.7.11207, normales Konto. Die Erstwertung oben bleibt.
Laden mit Surf, dann installieren, benutzen und über die Einstellungen entfernen.

| Nummer | Programm | Laden | Installieren | Start | Aufgabe | Entfernen | Beobachtung |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R046 | Everything 1.4.1.1032 x64 | ja | ja | ja | ja | ja | Lizenz angenommen. Ordner in den Optionen ergänzt und darin eine Datei gefunden. Das Setup wartete vorher eine Minute ([#3141](https://github.com/brianmayclone/anyos/issues/3141)), drei Auswahlpunkte fehlten ([#3142](https://github.com/brianmayclone/anyos/issues/3142)). Offen: flaches Suchfeld ([#2512](https://github.com/brianmayclone/anyos/issues/2512)), neue Dateien erscheinen nicht von selbst ([#3150](https://github.com/brianmayclone/anyos/issues/3150)), das Programm läuft nach dem Entfernen weiter ([#3151](https://github.com/brianmayclone/anyos/issues/3151)). |
| R027 | PuTTY 0.85 x64 MSI | ja | ja | ja | ja | ja | Telnet zu einem eigenen Testserver, SSH bis zur Rückfrage zum Schlüssel, ohne Anmeldung. [#2964](https://github.com/brianmayclone/anyos/issues/2964) tritt nicht mehr auf. |
| R043 | KeePass 2.61 | ja | ja | ja | ja | ? | Im Terminal geladen und still installiert, nicht mit Surf und Finder. .NET Framework 4.8 vorher im Terminal eingerichtet. Datenbank in Dokumente angelegt, gespeichert, geschlossen, mit Kennwort geöffnet und einen Benutzernamen kopiert ([#3202](https://github.com/brianmayclone/anyos/issues/3202)). |

## Wiederholen

Für einen neuen Durchgang eine eigene Serienkennung und eine eigenständige,
schreibgeschützte qcow2-Basis aus der ISO-Installation mit persönlichem
Erstkonto (UID 1000) verwenden. Der Anmeldebildschirm muss wie in 9436 nach
der Eingabetaste das Kennwortfeld dieses Kontos zeigen. Die lokale Datei
mit dem einzeiligen Testkennwort außerhalb von Git halten. Basis und
Anmeldedaten über die ganze Reihe unverändert lassen.

```sh
python3 "$TEAM" queue "Codex Programme" -- python3 tests/compat/everyday_guest.py \
  --base "$BASIS" --login-file "$LOKALE_DATEI" --series "$SERIE"
```

Der lokale Teamhelfer steht in `TEAM`. Der Auftrag startet eine VM und
gibt bei jedem Start den Pfad zur neuen Datei `steps` aus. Dort pro Zeile
eine Bedienaktion ergänzen. `shot name` erzeugt ein Bild, `click 200 300`
und `double 200 300` verwenden Bildschirmkoordinaten, `key ctrl-l` sendet
eine Tastenkombination. `url` mit einer HTTPS-Adresse oder `wxe 11` für
den Katalogeintrag R011 nur bei aktivem Browser verwenden. Nie blind über
Rückfragen hinwegklicken. Schritte, Protokolle und Bilder bleiben lokal.

Im Verzeichnis `build/everyday-80/$SERIE` liegt die Arbeitsplatte
`guest.qcow2`. Vor dem Herunterfahren nach zehn Versuchen die Zahl
`10` in die Datei `checkpoint` schreiben, danach entsprechend 20 bis 80.
Im Gast über das Systemmenü herunterfahren. Der Helfer prüft die
ausgeschaltete Platte, hält zwei Sicherungen vor und startet die
Arbeitsplatte erneut. Vor dem letzten Herunterfahren zusätzlich eine
leere Datei `finish` anlegen. Die Sicherungen benötigen die unveränderte
Basis. Für einen Wiederanlauf nach Unterbrechung dieselbe Kennung verwenden.

Der laufende Durchgang verwendet die lokale Vorfassung. Die wiederverwendbare
Fassung wurde mit Testplatten und simuliertem Anmeldedialog geprüft.

## Verbreitung

Abruf am 30.12.2026. Die Auswahl ist keine amtliche Top 20. Die Zahlen
ergänzen die bereits verteilten Testnummern. Sie messen weder eindeutige
aktive Nutzer noch eine gemeinsame Rangfolge über alle Plattformen.
Windows verwendet die [Chocolatey-Abrufzahlen](wxe/popular-programs.md).

- L steht für die Zahl der [Debian-Popcon](https://popcon.debian.org/)-Meldungen
  mit installiertem Paket, Spalte `inst` aus [by_inst.gz](https://popcon.debian.org/by_inst.gz).
  Die Teilnahme ist freiwillig. Für LibreOffice steht hier Writer.
- A zählt für den 14. bis 20.12.2026 die veröffentlichten APK-Abrufe aus
  [http02](https://fdroid.gitlab.io/metrics/http02.fdroid.net/2026-12-14.json),
  [http03](https://fdroid.gitlab.io/metrics/http03.fdroid.net/2026-12-14.json)
  und [http04](https://fdroid.gitlab.io/metrics/http04.fdroid.net/2026-12-14.json).
  Summe von `paths[path].hits` für `/repo/<Paket>_<Versionsnummer>.apk`
  einschließlich verschiedener Versionen und Aktualisierungen. Spiegelserver
  fehlen, siehe [F-Droid FAQ](https://f-droid.org/en/docs/FAQ_-_Client/).
- M verwendet die gemeldeten Installationen im
  [Homebrew-Cask-Jahresbericht](https://formulae.brew.sh/api/analytics/cask-install/365d.json)
  vom 30.12.2025 bis 30.12.2026. Direkte Downloads auf Herstellerseiten
  sind darin nicht enthalten.

| ID ohne Buchstaben | Debian-Paket | L | F-Droid-Paket | A | Homebrew Cask | M |
| --- | --- | ---: | --- | ---: | --- | ---: |
| 01 | geany | 6002 | com.darkempire78.opencalculator | 837 | firefox | 257485 |
| 02 | vlc | 45353 | org.fossify.calendar | 11262 | handbrake-app | 30605 |
| 03 | firefox-esr | 123803 | org.wikipedia | 6049 | audacity | 37475 |
| 04 | gimp | 61082 | org.videolan.vlc | 31571 | drawio | 92221 |
| 05 | libreoffice-writer | 122684 | com.artifex.mupdf.viewer.app | 3400 | keepassxc | 34287 |
| 06 | inkscape | 21854 | de.danoeh.antennapod | 10835 | gimp | 52222 |
| 07 | thunderbird | 29750 | net.cozic.joplin | 3806 | calibre | 66576 |
| 08 | blender | 6022 | app.organicmaps | 18322 | inkscape | 54915 |
| 09 | audacity | 15319 | org.mozilla.fennec_fdroid | 58495 | joplin | 10375 |
| 10 | filezilla | 9955 | org.schabi.newpipe | 26626 | freecad | 38297 |
| 11 | krita | 5903 | me.zhanghai.android.files | 9812 | cyberduck | 41308 |
| 12 | kdenlive | 6345 | net.thunderbird.android | 14119 | db-browser-for-sqlite | 46432 |
| 13 | mousepad | 35559 | com.kunzisoft.keepass.libre | 24509 | dbeaver-community | 156284 |
| 14 | gnome-calculator | 75200 | com.nextcloud.client | 9020 | darktable | 7158 |
| 15 | qalculate-gtk | 1450 | com.shatteredpixel.shatteredpixeldungeon | 2853 | krita | 10699 |
| 16 | okular | 37704 | net.sourceforge.opencamera | 16151 | libreoffice | 507283 |
| 17 | gparted | 24370 | org.documentfoundation.libreoffice | 9108 | obs | 70506 |
| 18 | keepassxc | 9551 | org.lichess.mobileV2 | 6009 | visual-studio-code | 633661 |
| 19 | gnome-2048 | 31852 | org.moire.opensudoku | 5205 | thunderbird | 24486 |
| 20 | transmission-gtk | 38768 | org.koreader.launcher.fdroid | 5210 | zotero | 29919 |
