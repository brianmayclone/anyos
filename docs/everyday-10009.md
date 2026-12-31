# Nachtests auf der bestehenden Installation mit 0.6.10009

Die [Erstwertung](everyday-80.md) bleibt erhalten. Die Auswahl umfasst 31 fehlgeschlagene und elf ungeprüfte Installationen sowie zwölf gescheiterte Starts. Neun Programme gehören zu beiden Gruppen. Ein Fragezeichen bedeutet ungeprüft, ein Strich eine Stufe außerhalb der Auswahl. Die Version bezeichnet den geprüften Stand oder, bei offenen Fällen, die bisherige Fassung.

## Reihenfolge und Belege

Erst die Installation prüfen, dann gescheiterte Starts. Bereits auf dieser
Platte dokumentierte Nachtests auf 0.6.10009 zählen einmal. Die Prüfergebnisse
stehen jeweils in der Zeile der ursprünglichen ID. „Open“ belegt einen
vorhandenen Eintrag. Nur ein tatsächlich ausgeführter Paketvorgang kann
eine erneute Installation bestätigen. Keine Linux-Basis zurücksetzen.

## Erste Fehler je Gruppe

- 20 Installationen L01–L20 brachen bei der Linux-Paketpflege ab (#2873).
- Bei fünf Installationen endete der Versuch vor einer Lizenzannahme
  (R009, R014, R015, R019, R046). Das ist kein technischer Defekt.
- Vier GTK-Starts scheiterten beim Laden von Symbolen (#2904, L01, L06,
  L10, L15). Zwei Anwendungen meldeten fehlende GSettings-Schemata
  (#2960, L14, L19).
- Zwei Mac-Installationen trafen auf gleichnamige Linux-Programme
  (#2952, M08, M19). Zwei Linux-Programme erreichten ohne Internetrecht
  das Fenster nicht (#2903, L01 und L20). L01 hat je nach Berechtigung
  unterschiedliche Fehler gezeigt.
- Die Windows-MSI-Fälle bleiben unter #2511, #2964 und #7 getrennt.
  Eine gemeinsame Ursache ist nicht nachgewiesen.

## Einordnung der Nachtests

Bei den 42 Installationen auf der Alltagsplatte stehen fünf Abschlüsse
sechs erneuten Fehlern gegenüber. Die 31 offenen Fälle verteilen sich so:

- 19 Linux-Programme waren schon vorhanden oder im Store gesperrt.
  Der Paketvorgang für L04 wurde auf dieser Platte tatsächlich ausgeführt.
  Die separate Prüfung auf einer frischen Kopie steht unten.
- Acht Windows-Fälle bleiben vor der Lizenzannahme oder am Informationsdialog
  stehen. Bei R013, R021 und R043 ist der Dialog jetzt lesbar erreichbar.
  Für R009, R014, R015, R019 und R046 steht der Nachtest noch aus.
- Drei Herstellerseiten ergaben keinen Download (R002, R005, R031).
  Die beobachteten Hindernisse unterscheiden sich.
- R012 bleibt wegen Treiber und Anmeldung auf den Setup-Dialog begrenzt.

Unter den sechs erneuten Fehlern ist keine gemeinsame Ursache gesichert.
R026 und R032 enden beide im Windows Installer, aber an unterschiedlichen
Stellen. Für R008, R018, M11 und M16 stehen die Einzelbefunde in der Tabelle.
Ein sichtbares Hauptfenster zählt als Start. Ein Fehler eines Hilfsprozesses
bleibt dabei vermerkt und die Nutzbarkeit ist gesondert zu prüfen.

## Installationsstand auf der aktualisierten Platte

Die Suche nach einem erneuten Installationsweg begann im Store unter
„Installed“. Dort erschienen 106 Einträge. L13 Mousepad bot „Details“
und meldete dort „Installed“ ohne verfügbaren Desktop-Starter (#2996).
L17 GParted war als nicht unterstützt gekennzeichnet (#2974). Ein Eintrag
mit „Open“ kann bei mehreren Ausgaben auch zur anderen Plattform gehören.
Die vorhandenen Programme bleiben für die weiteren Vergleiche erhalten.

R027 wurde über Surf erneut von der Herstellerseite geladen. Die Datei
(3 846 144 Bytes) hat dieselbe SHA-256 wie in Versuch 48. Nach Doppelklick
auf die MSI-Datei im Finder erschien die Systemfrage. Nach der Freigabe
meldete der Installer den Abschluss. Beide Instanzen von
`SysWOW64/msiexec.exe` (PE32, T19632 und T19636) endeten mit Status 0.
Der Hilfsprozess `wxeui` (T19643) endete mit Status 1. Das Protokoll
bestätigt den dauerhaften Schreibvorgang für `putty.exe` (1 341 080 Bytes).
Die effektive Benutzerkennung der Installer wurde nicht ermittelt.

## Wiederholte Starts

Von zwölf Programmen erreichten elf ein sichtbares Hauptfenster.
Bei GParted endete `pkexec` mit Status 127, der Starter mit Status 1 (#2974). Bei VS Code
trat trotz sichtbarer Startseite ein Fehler in mehreren Prozessen auf
(#2969). Bei Zotero funktionierte das Dateimenü, die Werkzeugleiste
zeigte keine weiteren Einträge (#2985).

## Vergleich mit der Erstwertung

| ID | Programm | Version | Installation | Start | Befund |
| --- | --- | --- | --- | --- | --- |
| L01 | Geany | 1.38-1+b1 | ? | ja | Store „Open“. Vor L04 GTK-Abbruch, danach zwei Zeilen gespeichert und erneut geöffnet (#2904). Offline-Start über das Appmenü gelungen (#2903). |
| L02 | VLC | 3.0.23-0+deb12u1 | ? | – | Store „Open“. Clip nach Paketpflege sichtbar abgespielt. |
| L03 | Firefox ESR | 140.12.0esr-1~deb12u1 | ? | – | Store „Open“. Neue VideoLAN-Seite als Lesezeichen gespeichert. Nach Kaltstart dieselbe URL in Lesezeichenleiste und Verlauf, keine Warnung (#2962). |
| L04 | GIMP | 2.10.34-1+deb12u10 | ja | – | Store „Get“ auf dem Bestand. Paketprozess, ldconfig, Bildlader und MIME-Datenbank mit Status 0 (#2873). |
| L05 | LibreOffice | 7.4.7-1+deb12u14 | ? | ja | Nach L04 vorhandenes Profil im normalen Modus gestartet, über „Tile Windows“ sichtbar, ODT gespeichert und erneut geöffnet (#2917, #3018). |
| L06 | Inkscape | 1.2.2-2+b1 | ? | ja | Vor L04 GTK-Abbruch, danach Rechteck als SVG gespeichert (#2904). |
| L07 | Thunderbird | 1:140.12.0esr-1~deb12u1 | ? | – | Offen. |
| L08 | Blender | 3.4.1+dfsg-2+b1 | ? | – | Offen. |
| L09 | Audacity | 3.2.4+dfsg-1 | ? | – | Offen. |
| L10 | FileZilla | 3.63.0-1+deb12u3 | ? | ja | Willkommensdialog und Hauptfenster, kein Serverkontakt veranlasst. Status 0 (#2904). |
| L11 | Krita | 1:5.1.5+dfsg-2+deb12u1 | ? | – | Offen. |
| L12 | Kdenlive | 22.12.3-2+deb12u2 | ? | – | Offen. |
| L13 | Mousepad | 0.5.10-2 | ? | – | „Installed“ ohne Starter (#2996). |
| L14 | GNOME Calculator | 1:43.0.1-2 | ? | ja | Zweiter von drei gleichnamigen Calculator-Treffern. GNOME Calculator zeigt 75 − 33 = 42, Status 0 (#2960). |
| L15 | Qalculate! | 4.5.1-1 | ? | ja | Qalculate! zeigt 75 − 33 = 42, Status 0 (#2904). |
| L16 | Okular | 4:22.12.3-1+deb12u1 | ? | – | Offen. |
| L17 | GParted (nur Anzeige) | 1.3.1-1 | ? | nein | Alter Menüeintrag trotz Store-Sperre. Kein Fenster. pkexec verlangt setuid root, Status 127 (#2974). Keine Rechteänderung. |
| L18 | KeePassXC | 2.7.4+dfsg.1-2 | ? | – | Offen. |
| L19 | GNOME 2048 | 3.38.2-3 | ? | ja | Nach L04 zwei Zweien zu einer Vier verbunden (#2960). |
| L20 | Transmission (nur Oberfläche) | 3.00-2.1+deb12u1 | ? | ja | GTK-Fenster und Hinweis zur Dateifreigabe erreicht. Abgebrochen, keine Übertragung. Status 0 (#2903). |
| M08 | Inkscape | Inkscape 1.4.4 Apple Silicon | ja | – | Surf, SHA-256 unverändert. Finder bietet „Inkscape (Mac)“ an. Nach Systemfreigabe „Installed“, Status 0. „Inkscape“ und „Inkscape (Mac)“ getrennt im Appmenü (#2952). |
| M11 | Cyberduck | Cyberduck 9.7.0 | nein | – | Gleiches ZIP in 7-Zip, neun Fehler beim Entpacken, darunter symbolische Links. Finder verweigert das unvollständige Paket (#2958). Originalsignatur damit ungeklärt. |
| M16 | LibreOffice | Store, macOS 26.8.4.1 laut Katalog | nein | – | Erneuter Store-Versuch auf unveränderter 10009. 301958954 Bytes, Abbruch beim Prüfen des Downloads (#3020). Neuer Katalog auf dieser Platte noch nicht vorhanden. |
| M17 | OBS Studio | Store, OBS Studio 33.0.3 Apple Silicon | – | ja | Normal Mode → Continue → Hauptfenster und Einrichtungsassistent. Abgebrochen, regulär geschlossen, Status 0. Audio blieb gesperrt. Keine Aufnahme (#2979). |
| M18 | VS Code | VS Code 1.151.1 Apple Silicon | – | ja | Nach zunächst dunklem Fenster erschienen Menü und Startseite. Das Protokoll enthält fünf SIGSEGV bei mxe-host. Beim ersten meldete der Gast 162 MiB freien Speicher, bei den vier späteren jeweils 0 MiB. Ursache offen. Bearbeitung im späteren Nachtest (#2969, #3052). |
| M19 | Thunderbird | Thunderbird 162.0 Universal | ja | – | Surf behält „macOS“ bei und liefert die DMG (#2978). Finder → Systemfreigabe → „Installed“, Status 0. Zwei Einträge „Thunderbird“ und zusätzlich „Thunderbird (Mac)“ im Appmenü (#2952). Die beiden gleichnamigen Einträge nennen keine Plattform (#3028). |
| M20 | Zotero | Zotero 11.0 Universal | – | ja | „File → New Item → Book“ speichert „Buch M20 Datei“. Nach Kaltstart genau dieser eine Eintrag, Typ Book. „Quit Zotero“ endet mit Status 0 (#2977). Über die Werkzeugleiste erzeugten „Book“ und „Journal Article“ keinen sichtbaren Eintrag (#2985). |
| R002 | Chrome | Chrome | ? | – | Surf, kein Download nach Klick. „Andere Plattformen“ zeigt zweimal „Default label“, die erste Liste enthält nur eine Leerzeile (#2867). |
| R003 | Firefox | Firefox 162.0.2 Windows x64, Deutsch | ja | – | Surf, SHA-256 unverändert. Finder → Standardinstallation abgeschlossen, automatischen Start abgewählt. Beide Setup-Prozesse Status 0, Schreibtischsymbol sichtbar (#2866). regsvr32 endet mit 3, default-browser-agent mit 2147549183. Start separat unter [Alltagsaufgaben](#nachtests-der-alltagsaufgaben) (#2889). |
| R005 | Zoom Workplace | Zoom Workplace | ? | – | Surf zeigt nach „Client“ in der Fußzeile weiterhin keine Paketauswahl (#2869). Kein Download. |
| R008 | Python (IDLE) | Python Install Manager 26.5 MSIX | nein | – | Surf, SHA-256 wie bei Python. Nach Finder-Doppelklick meldet anyOS eine nicht lesbare Paketsignatur. appxdeploy endet erneut mit 0x8009200D (#2875). |
| R009 | Notepad++ | Notepad++ 8.9.9.1 x64 | ? | – | Offen. |
| R012 | Drive for desktop | DriveFS 135.0.1.0 PE32+ | ? | – | Bereits auf 10009 bis zum Setup geprüft (#3019). Wegen Treiber und Anmeldung bleibt die Installation ungeprüft. |
| R013 | Git for Windows (Git GUI) | Git for Windows 2.56.1.2 x64 | ? | – | SHA-256 unverändert. Finder → lesbare GPL v2 mit Präambel statt leerem Informationsfeld. Keine Ladewarnung mehr (#2880). Rechts oben schwarzes Rechteck, Projektadresse unten angeschnitten (#3029). Vor Fortsetzung abgebrochen. |
| R014 | VLC | VLC für Windows | ? | – | Offen. |
| R015 | TreeSize Free | TreeSize Free 4.8.1 | ? | – | Offen. |
| R018 | paint.net | paint.net 5.2.1 x64 | nein | – | Gleiche ZIP-Prüfsumme, über 7-Zip entpackt. Finder → „Cannot secure output file“. Ein PE32+-Prozess, Status 1. Keine Rechtefrage (#2972). |
| R019 | WinRAR | WinRAR 7.30 x64 deutsch | ? | – | Offen. |
| R021 | Visual Studio Code | VS Code User x64 1.151.1 | ? | – | Surf, 261851472 Bytes. Finder → PE32-Setup. Lizenztext mit Absätzen und Überschriften statt RTF-Steuerzeichen (#2886). Ohne Zustimmung abgebrochen. |
| R026 | LibreOffice | LibreOffice 26.8.4.1 x64 MSI | nein | – | Surf, SHA-256 unverändert. Finder → Systemfreigabe. Zuerst SetupInitialization (50), dann Abbruch bei Shellextensionsdll5 (1633). Beide SysWOW64-msiexec (PE32) enden mit 1603 (#7). |
| R027 | PuTTY | 0.85 x64 MSI | ja | – | Vorher kein Menütreffer. Nach Systemfreigabe aus dem Finder installiert. PuTTY und PuTTYgen im Appmenü (#2964). |
| R031 | FileZilla Client | FileZilla Client 3.72.1 x64 | ? | – | Surf → „Show additional download options“. Anbieter lehnt automatisierten Zugriff mit HTTP 403 ab. Kein weiterer Versuch. |
| R032 | WinDirStat | WinDirStat 2.9.3 x64 MSI | nein | – | Surf, SHA-256 unverändert. Finder → Systemfreigabe → zweimal msiexec PE32, erster Aktionsfehler FindRelatedProducts (50). Paketplan abgewiesen, beide Prozesse enden mit 1620, kein Menüeintrag (#2511). |
| R043 | KeePass | KeePass 2.62 | ? | – | SHA-256 unverändert. Finder → Systemfreigabe → Sprachwahl. Kein ShellExecuteEx-Fehler 5 mehr (#2882). Am GPL-Dialog abgebrochen. |
| R046 | Everything | Everything 1.4.1.1032 x64 | ? | – | Offen. |


## Nachtests der Alltagsaufgaben

**M13 · DBeaver Community 26.3.1 für Apple Silicon**
Auf 0.6.9436 öffnete sich der Editor, das Skript blieb leer (#2987).
Nach dem Update auf 0.6.10009 scheiterten beide Starts aus dem Appmenü
bereits vor dem Hauptfenster. Beide Male meldete Temurin 25.0.5.1+2
einen Speicherzugriffsfehler in `libjvm.dylib`, zuerst in
`SymbolTable::do_lookup`, danach in `NativeMovConstReg::set_data` (#3043).
Die Ursache ist offen. Eingabe, Speichern und Wiederöffnen blieben
ungeprüft. M13 gehörte wegen des erfolgreichen Erststarts nicht zu den
zwölf Startnachtests.

**M08 und L06 · Inkscape für Mac und Linux**
Nach dem Kaltstart mit 0.6.10009 öffnete „Inkscape (Mac)“ die Mac-Ausgabe
1.4.4 für Apple Silicon und „Inkscape“ die Linux-Ausgabe 1.2.2-2+b1 (#2952).
Auf dem Mac-Pfad führte „Time to Draw“ → „Browse for other files…“ →
„Open“ zweimal zum Absturz, bevor eine Datei ausgewählt wurde. Beide Prozesse
meldeten einen Seitenfehler an derselben Stelle (#3047). Die Ursache
ist offen. Unter Linux öffnete sich die vorhandene Datei `Rechteck.svg`
aus der Liste der letzten Dateien. Das rote Rechteck war sichtbar.
Nach Strg+Q endete Inkscape mit Status 0.

**R027 · PuTTY 0.85 x64**
Nach der erfolgreichen MSI-Installation auf 0.6.10009 (#2964) startete
PuTTY zweimal aus dem Appmenü. Internet und Audio waren ausgeschaltet.
Im ersten Lauf speicherte ich das SSH-Profil `Probe27` für
`example.invalid` mit Port 2227 und schloss das Fenster über „Cancel“.
Beim zweiten Start war der Hostname leer und der Port stand auf 22.
„Load“ stellte Hostname und Port 2227 wieder her. Eine Verbindung wurde
nicht aufgebaut. Der Nachweis gilt für den Neustart der Anwendung.

**R003 · Firefox 162.0.2 für Windows x64, Deutsch**
Auf 0.6.10009 startete ich Firefox zweimal über die Verknüpfung auf dem
Schreibtisch, ohne Internetzugriff. WXE lud beide Male `xul.dll`.
Beide Prozesse endeten mit Status 1, bevor ein Browserfenster erschien.
Die frühere Meldung „Couldn't load XPCOM“ war nicht zu sehen (#2889).
Die Ursache bleibt offen. Eine lokale Seite konnte ich nicht prüfen.

**M19 · Thunderbird 162.0 für Mac**
Auf 0.6.10009 startete der dritte Treffer „Thunderbird (Mac)“ die über
Finder installierte Ausgabe (#2952). Die ersten beiden Treffer hießen
weiterhin beide „Thunderbird“ (#3028). Ohne Internet und Audio erschien
„Add your email address“. Ich beendete das Programm über „Quit Thunderbird“
ohne Eingabe einer Adresse. Der Hauptprozess endete mit Status 0.
Kontoeinrichtung, Versand und Empfang bleiben ungeprüft.

**L08 · Blender 3.4.1 für Linux**
Auf 0.6.10009 startete ich Blender zweimal über das Appmenü im selben
Systemlauf. Beide Aufrufe hatten nur den Programmnamen als Argument.
Beim ersten Start öffnete ich `CubeNeu.blend` aus „Recent Files“.
Der Würfel stand auf X = 2. Strg+Q ergab Status 0. Beim zweiten Start
schloss ich den Startbildschirm mit Esc. Der Standardwürfel stand auf
X = 0. Strg+Q ergab Status 1. In beiden Fällen blieb die Szene unverändert
und Blender meldete „Blender quit“. Der Startweg allein erklärt den
Unterschied nicht. Die Ursache bleibt offen (#3015).

**R011 · 7-Zip 26.07 x64 (EXE)**
Auf 0.6.10009 packte der über das Appmenü gestartete File Manager
`pattern.mp4` in Downloads als `pattern.7z` (141 676 Bytes). Nach dem
Öffnen des Archivs meldete „Test“ keine Fehler. „Extract“ entpackte den
Clip in den Unterordner `pattern`. Nach dem Herunterfahren ergab die
Rücklesung der beiden Dateien von der Platte identische 149 095 Bytes
(SHA-256 `420141ed4a3cf29aa6f06c44f72cd71c7cac02fcb05496c3264422721f34cc5e`).
Der Durchgang prüfte ausschließlich die x64-Ausgabe.

**L13 · Mousepad 0.5.10-2 für Linux**
Auf 0.6.9436 brach der Editor beim Speichern ab (#2904). Nach Update auf
0.6.10009 und Paketpflege startete ich Mousepad über das Appmenü.
Strg+S öffnete den Speicherdialog. Ich speicherte zwei Zeilen unter
`Documents/MousepadL13.txt` und schloss den Editor. Nach erneutem Start
zeigte Strg+O die Datei unter „Recent“. Beide Zeilen waren beim Öffnen
wieder sichtbar. Beide Prozesse endeten mit Status 0. Nach dem Herunterfahren
stimmten alle 24 Bytes mit der Eingabe überein. Der damalige Store-Fehler
(#2996) wurde getrennt geprüft.

**L09 · Audacity 3.2.4 für Linux**
Nach dem Absturz beim Speichern auf 0.6.9436 ließ sich das Projekt auf
0.6.10009 wiederherstellen und speichern (#2959). Nach einem Kaltstart
öffnete ich `Ton36.aup3` über „File“ → „Recent Files“. Die Monospur war
sichtbar. Strg+A markierte 0 bis 30,000 Sekunden bei 44 100 Hz. Strg+Q
beendete Audacity mit Status 0. Nach dem Herunterfahren bestand eine
Kopie der Projektdatei (5 701 632 Bytes) die SQLite-Prüfung `quick_check`.
Sechs Blöcke enthielten insgesamt 5 292 000 Bytes Audiodaten. Die
Wiedergabe wurde in diesem Lauf nicht geprüft.

**A10 · NewPipe 0.29.1 für Android**
Auf 0.6.10009 änderte ich unter „Settings“ → „Video and audio“ die
Standardauflösung von 720p60 auf 1080p. Nach dem Schließen und erneutem
Start über das Appmenü zeigte NewPipe weiterhin 1080p. Anschließend
stellte ich 720p60 wieder ein. Beide Fenster schlossen mit Status 0.
Der Test belegt nur das Speichern der Einstellung. Kanalgruppen und
Wiedergabe wurden in diesem Durchgang nicht geprüft.

**L04 · GIMP 2.10.34 für Linux**
Nach dem Update auf 0.6.10009 und der Paketpflege zeigte der Werkzeugkasten
wieder Symbole für Pinsel, Radierer und Rechteckauswahl. Auf 0.6.9436 waren dort
Platzhalter mit roten Kreuzen zu sehen (#2904). Im neuen Protokoll fand
sich keine GdkPixbuf-Meldung. Über Strg+1 öffnete ich `Punkte.xcf`
(1920 × 1080 Pixel). Der sichtbare Ausschnitt mit allen sieben Punkten
(582 × 348 Pixel ohne Rand) stimmte im RGB-Vergleich mit dem Bildschirmfoto
vor dem Update überein. Strg+Q beendete GIMP mit Status 0.

**L01 · Geany 1.38 ohne Internetzugriff**
Auf der aktualisierten Platte mit 0.6.10009 schaltete ich in den
App-Einstellungen für Geany „Internet & Network“ aus. Audio war bereits
ausgeschaltet. Nach erneuter Kontrolle der Schalter startete Geany über
das Appmenü und öffnete die letzte Datei `Nachtest.txt`. Über Strg+O
öffnete ich zusätzlich `MousepadL13.txt`. Beide Zeilen aus L13 waren
sichtbar. Geany endete mit Status 0. Anschließend stellte ich die
ursprüngliche Netzwerkeinstellung wieder her und prüfte beide Schalter.
Der Startfehler von 0.6.9436 trat nicht mehr auf (#2903).

**M01 und A05 · PDF über den Finder**
Auf 0.6.10009 öffnete ein Doppelklick auf `dummy.pdf` in Downloads die
Programmauswahl. Ich wählte Firefox für Mac 162.0.2 ohne Änderung der
Standardauswahl. Der Dateipfad erschien in der Adressleiste. MXE meldete
verweigerten Lesezugriff auf genau diese Datei (#2906). Hinter dem
Willkommensdialog war „Seiten-Ladefehler“ zu sehen. Ich beendete Firefox
ohne „Weiter“ zu bestätigen. Beim zweiten Doppelklick öffnete ich dieselbe
Datei mit MuPDF viewer 1.28.5a für Android. Seite 1 von 1 zeigte
„Dummy PDF file“. Die frühere Erstwertung bleibt unverändert.

**M17 · OBS Studio 33.0.3 für Apple Silicon**
Auf 0.6.10009 legte ich „Szene M17“ mit der Quelle „Color“ an.
„Select color“ öffnete in den Eigenschaften ein Fenster mit nur
220 × 60 Pixeln Inhalt. Über „Cancel“ und „OK“ blieb nur ein schmaler
Streifen sichtbar, keine benutzbare Farbauswahl (#3049). Nach „Quit OBS“
und erneutem Start war die Szene mit der grauen Fläche wieder sichtbar.
Die Farbauswahl über die Werkzeugleiste zeigte denselben Fehler.
Beide Hauptprozesse endeten mit Status 0. Nach dem Herunterfahren
bestätigte die Szenendatei „Color“ als Quelle von „Szene M17“.
Keine Aufnahme und kein Streaming.

**L10 · FileZilla 3.63.0 für Linux**
Auf 0.6.10009 öffnete ich über „Local site“ den Ordner Downloads und
per Doppelklick den von 7-Zip für Windows angelegten Unterordner
`pattern` (R011). FileZilla zeigte `pattern.mp4` mit 149 095 Bytes an.
Nach Strg+Q und erneutem Start über das Appmenü erschien derselbe Ordner
mit derselben Dateigröße. Beide Hauptprozesse endeten mit Status 0.
Die Warteschlange blieb leer. Es wurde keine Serververbindung getestet.

**M18 · Visual Studio Code 1.151.1 für Apple Silicon**
Nach einem Kaltstart mit 0.6.10009 öffnete ich „New Untitled Text File“
und gab zwei Zeilen ein. Nach „File“ → „Save“ blieb der Editor zunächst
bei „Untitled-1“. Ich rief Strg+S erneut auf. Erst während des zweiten
Versuchs erschien die erste Datei `M18Code.txt` mit beiden Zeilen.
Nach Strg+W und Strg+O wählte ich „Open in Restricted Mode“.
Der Dateiname erschien, der Text blieb aus und anyOS meldete einen
Programmfehler. Der Hauptprozess meldete bei `mach_make_memory_entry_64`
Fehler 5 (#3052). Die Ursache ist offen. Nach dem Herunterfahren
stimmten alle 20 Bytes der ersten Datei mit der Eingabe überein.
Für den zweiten Dateinamen ist kein Speichern belegt.

## Auswertung

`python3 tests/compat/everyday_retests.py` prüft die Auswahl anhand
der 80 Erstversuche und zählt Installation und Start getrennt.

## Linux-Neuinstallationen auf einer separaten Kopie

Für diese Gegenprobe dient eine frische ISO-Installation von 0.6.10009
mit persönlichem Erstkonto ohne Linux-Basis. Jedes Programm wird einzeln
im Store gesucht. Die Paketpflege muss erfolgreich enden, bevor ein „ja“
zählt. Bei gesperrtem Installationsknopf bleibt die Paketpflege ungeprüft.
Die Ergebnisse der aktualisierten Alltagsplatte oben bleiben davon getrennt.

Der Store bestätigte **19 Installationen**. Alle 19 Paketprozesse,
20 Aufrufe von `ldconfig` (zwei bei Geany) und je 19 Aufrufe für
Bildlader und MIME-Datenbank endeten mit Status 0. Der frühere Abbruch
bei der Paketpflege (#2873) trat dabei nicht auf. Bei GParted fehlte die
Installationsmöglichkeit. Mousepad wurde installiert, ließ sich aber im
Store nicht öffnen. Programmstarts wurden in dieser Gegenprobe nicht geprüft.

| Linux-ID | Programm | Paketversion | Installation | Beleg |
| --- | --- | --- | --- | --- |
| L01 | Geany | 1.38-1+b1 | ja | Store → „Open“. |
| L02 | VLC | 3.0.23-0+deb12u1 | ja | Store → „Open“. |
| L03 | Firefox ESR | 140.12.0esr-1~deb12u1 | ja | Store → „Open“. |
| L04 | GIMP | 2.10.34-1+deb12u10 | ja | Store → „Open“. |
| L05 | LibreOffice | Writer 4:7.4.7-1+deb12u14 | ja | Store → „Open“. |
| L06 | Inkscape | 1.2.2-2+b1 | ja | Store → „Open“. |
| L07 | Thunderbird | 1:140.12.0esr-1~deb12u1 | ja | Store → „Open“. |
| L08 | Blender | 3.4.1+dfsg-2+b1 | ja | Store → „Open“. |
| L09 | Audacity | 3.2.4+dfsg-1 | ja | Store → „Open“. |
| L10 | FileZilla | 3.63.0-1+deb12u3 | ja | Store → „Open“. |
| L11 | Krita | 1:5.1.5+dfsg-2+deb12u1 | ja | Store → „Open“. |
| L12 | Kdenlive | 22.12.3-2+deb12u2 | ja | Store → „Open“. |
| L13 | Mousepad | 0.5.10-2 | ja | Der Store meldet „Installed“, bietet aber keinen Starter an (#2996). |
| L14 | GNOME Calculator | 1:43.0.1-2 | ja | Store → „Open“. |
| L15 | Qalculate! | 4.5.1-1 | ja | Store → „Open“. |
| L16 | Okular | 4:22.12.3-1+deb12u1 | ja | Store → „Open“. |
| L17 | GParted (nur Anzeige) | 1.3.1-1 laut Store | ? | „Not supported yet“. Kein Installationsknopf, keine Paketpflege für GParted (#2974). |
| L18 | KeePassXC | 2.7.4+dfsg.1-2 | ja | Store → „Open“. |
| L19 | GNOME 2048 | 3.38.2-3 | ja | Store → „Open“. |
| L20 | Transmission (nur Oberfläche) | 3.00-2.1+deb12u1 | ja | Store → „Open“. |
