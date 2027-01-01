# 200 Windows-Programme im Browser- und Installationstest

[Prüfreihe #2863](https://github.com/brianmayclone/anyos/issues/2863) · [Downloads im Finder #2412](https://github.com/brianmayclone/anyos/issues/2412) · [Kompatibilitätsübersicht](../app-compatibility.md#windows-apps)

## Stand am 01.01.2027

200 Produkte ausgewählt. Einzelversuche für 22 Produkte (R001–017, R021, R027, R032, R038 und R050),
davon 20 mit persönlichem Erstkonto. root dient nur der Diagnose. Die
40 zusätzlichen Firefox-Prüfungen sind offen. Die [gemeinsame Alltagsreihe](../everyday-80.md)
zählt getrennt und verwendet eine einzige fortlaufende Installation.

| ID | Konto | Browser | Version, Bit und Paket | Laden | Installieren | Starten | Benutzen | Entfernen | Beobachtung |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| R001 | root | Surf | Acrobat Reader, vor Paketauswahl | nein | ? | ? | ? | ? | Stopp vor „Acrobat Reader herunterladen“. Bereits der Klick bestätigt die Geschäftsbedingungen. Keine technische Wertung. |
| R002 | admin | Surf | Chrome | nein | ? | ? | ? | ? | Auch mit persönlichem Konto kein Download nach Klick [#2867](https://github.com/brianmayclone/anyos/issues/2867). |
| R002 | root | Surf | Chrome, vor Paketauswahl | nein | ? | ? | ? | ? | Hinweis auf nicht unterstütztes System. Zweimal „Download Chrome“ ohne sichtbare Reaktion oder Datei [#2867](https://github.com/brianmayclone/anyos/issues/2867). |
| R003 | root | Surf | Firefox 162.0.2 de x64 EXE, PE32-Lader | ja | nein | ? | ? | ? | Automatischer Download unterbrochen. Über andere Betriebssysteme → Windows 64-bit → Deutsch erfolgreich. Finder-Doppelklick zweimal ohne Fenster, Exit 0 nach Meldung zu `_EH_prolog` [#2866](https://github.com/brianmayclone/anyos/issues/2866). Ursache offen. |
| R004 | admin | Surf | Edge für Windows | nein | ? | ? | ? | ? | Bereits das Herunterladen bestätigt die Software-Lizenzbedingungen. Davor gestoppt. |
| R005 | admin | Surf | Zoom Workplace, vor Paketauswahl | nein | ? | ? | ? | ? | Leerer Inhaltsbereich zwischen Kopf und Fuß, auch nach Klick auf „Client“ [#2869](https://github.com/brianmayclone/anyos/issues/2869). |
| R006 | admin | Surf | Teams, vor Paketauswahl | nein | ? | ? | ? | ? | Nach Ablehnen optionaler Cookies beginnt die Seite mit den Funktionen. Windows-Download oberhalb fehlt [#2872](https://github.com/brianmayclone/anyos/issues/2872). |
| R007 | admin | Surf | TeamViewer_Setup_x64.exe, PE32-Lader | ja | ? | ? | ? | ? | 84345072 Bytes, Versionsnummer nicht angezeigt. Finder öffnet das Setup. Vor „Accept – next“ gestoppt und Datei entfernt. |
| R008 | admin | Surf | Python Install Manager 26.5 MSIX | ja | nein | ? | ? | ? | python-manager-26.5.msix, 77775874 Bytes. Finder öffnet das Installationsfenster. anyOS vertraut keiner Paketsignatur [#2875](https://github.com/brianmayclone/anyos/issues/2875). |
| R009 | admin | Surf | Notepad++ 8.9.9.1 x64 EXE | ja | ja | ja | ja | ? | „Optionen verwalten“ reagiert nicht [#2876](https://github.com/brianmayclone/anyos/issues/2876). Im vollständigen Vergleichslauf über die [Projektseite](https://github.com/notepad-plus-plus/notepad-plus-plus/releases/tag/v8.9.9.1) geladen, Installation aus Finder, Start im Appmenü, zwei Zeilen gespeichert und nach Neustart wieder geöffnet. 32 Bytes identisch. |
| R010 | admin | Surf | Microsoft 365 | nein | ? | ? | ? | ? | Desktop-Apps erfordern die Anmeldung. Office-Test vor Anmeldung beendet. |
| R010 | root | Surf | Microsoft 365, vor Paketauswahl | nein | ? | ? | ? | ? | Die Seite für Desktop-Apps verlangt eine Anmeldung. Externe Voraussetzung. Der separat geladene Office Deployment Tool Installer zählt nicht als Suite. |
| R011 | admin | Surf | 7-Zip 26.07 x64 EXE | ja | ja | ja | ? | ? | Aus Finder installiert, über Appmenü vor und nach Neustart geöffnet. Downloads sichtbar. Kein Archivtest. |
| R011 | root | Surf | 7-Zip 26.07 x86 EXE | ja | ja | ja | nein | ? | Im Finder installiert, im Appmenü auch nach Neustart gestartet. Downloads sichtbar. CRC SHA → SHA-256 scheitert in 7zG an [#2858](https://github.com/brianmayclone/anyos/issues/2858). |
| R012 | admin | Surf | GoogleDriveSetup.exe | nein | ? | ? | ? | ? | Über die Windows-Hilfe zweimal 266881398 Bytes empfangen, Entpacken in Surf zweimal gescheitert [#2879](https://github.com/brianmayclone/anyos/issues/2879). |
| R013 | admin | Surf | Git 2.56.1.2 x64 EXE | ja | ? | ? | ? | ? | 75244576 Bytes wie veröffentlicht. Setup zeigt leeren Infobereich, Abbruch [#2880](https://github.com/brianmayclone/anyos/issues/2880). |
| R014 | admin | Surf | VLC | nein | ? | ? | ? | ? | Zweimal kein sicherer Verbindungsaufbau zur Herstellerseite [#2881](https://github.com/brianmayclone/anyos/issues/2881). |
| R015 | admin | Surf | TreeSize Free 4.8.1 EXE | ja | ? | ? | ? | ? | 16267504 Bytes. Nur für mich → English → vor Lizenz gestoppt. |
| R016 | admin | Surf | Foxit PDF Reader | nein | ? | ? | ? | ? | Nach Cookie-Ablehnung und erneut nach Zurück erscheint statt der Downloadseite eine leere Facebook-Seite [#2887](https://github.com/brianmayclone/anyos/issues/2887). |
| R017 | admin | Surf | CutePDF Writer 4.0, PE32 EXE | ja | nein | ? | ? | ? | CuteWriter.exe, 7813952 Bytes. ShellExecuteEx verweigert Zugriff mit Code 5 [#2882](https://github.com/brianmayclone/anyos/issues/2882). |
| R021 | admin | Surf | VS Code User x64 1.151.1 | ja | ? | ? | ? | ? | 261851472 Bytes. Lizenzdialog zeigt RTF-Quelltext [#2886](https://github.com/brianmayclone/anyos/issues/2886). |
| R027 | admin | Surf | PuTTY 0.85 x64 MSI | ja | ja | ja | ? | ja | 0.7.10701. Download über den direkten Herstellerlink. Der Test klickte zu früh auf „Port“. Mit dem Standardtempo speicherte PuTTY beide Profile vollständig (#3189). Nach der Deinstallation zeigte die geöffnete App-Liste drei veraltete Einträge. |
| R032 | admin | Surf | WinDirStat 2.9.3 x64 MSI | ja | nein | ? | ? | ? | 0.7.10701. Nach der Systemfreigabe scheiterte die Installation mit Status 1603. Kein Treffer im Appmenü (#2511). |
| R038 | admin | Surf | gVim 9.2.1600 x64, PE32-Setup | ja | ? | ? | ? | ? | 0.7.10701, im Finder geöffnet. Englisch gewählt, am Lizenzdialog abgebrochen. ZIP separat geprüft. |
| R050 | admin | Surf | SumatraPDF 3.6.1 x64 EXE | ja | ja | ja | ja | ja | 0.7.10701. Beim zweiten Start war die PDF wieder offen. Nach dem Entfernen blieben der Programmordner und eine temporäre Batchdatei. |

**R027 auf 0.7.10701.** Die Downloadseite ließ sich in Surf auch nach
zwei Wiederholungen nicht öffnen. Auf dem Host brach die Verbindung
ebenfalls ab. Der direkte Download von `the.earth.li` in Surf gelang
(3 846 144 Bytes, SHA-256
`2213ebacf962b709411d654a40087508a694756bc4e41c5a1c24ad86596b2511`).
Nach der Installation aus dem Finder startete PuTTY zweimal über das
Appmenü. Beim zweiten Start war das Hostfeld leer und der Port stand
auf 22. Nach „Load“ zeigte „Probe27“ den Port 2227 und `example.invali`.
Schon das Bild nach dem Speichern zeigt diesen verkürzten Namen.
Die Eingabefolge enthielt `example.invalid`. Der Netzwerkzugriff
für PuTTY war ausgeschaltet.

Nach dem Entfernen über die Einstellungen fand die Suche nach „putty“
keine App mehr. In der geöffneten Liste standen weiterhin Pageant, PSFTP
und PuTTYgen. Nach dem Herunterfahren fehlten für alle vier Programme
jeweils die EXE, der Starter und die Windows-Startmenüverknüpfung.
Die [Korrektur der App-Liste](https://github.com/brianmayclone/anyos/issues/3086)
kam erst nach diesem Release.

Auf einer zweiten frischen Installation stand der Cursor nach „Ende“
direkt hinter dem letzten `i`. Die Registrierung enthielt für „Probe27“
den Wert `example.invali` und für „Kurz27“ den vollständigen Namen
`lab.test`, jeweils mit Port 2227.

Bei vier weiteren Starts auf derselben Testinstallation gab der Test
`example.invalid` mit 70 ms Pause pro Taste ein. Beim Klick auf „Port“
nach der üblichen Schrittpause von 200 ms zeigte das Bild `example.invali`
im Hostfeld und `22d` im Portfeld. Mit und ohne anschließende Änderung
des Ports auf 2227 fehlte das `d` im gespeicherten Hostnamen. Wartete
der Test vor dem Klick zwei Sekunden länger, enthielten beide Profile
den vollständigen Namen. Die Registrierung bestätigte in beiden
Varianten die Ports 22 und 2227.

Ein Vergleich mit drei Starts auf derselben Testplatte klärte die
[Reihenfolge der Eingaben](https://github.com/brianmayclone/anyos/issues/3189).
Bei 70 ms meldete QEMU den Druck auf die linke Maustaste vor dem letzten
`d`. Im Portfeld stand wieder `22d`. Der Test verwendet jetzt das
Standardtempo des Gasts (hier 105 ms pro Taste). In beiden Kontrollläufen
meldete QEMU Druck und Freigabe des `d` vor dem Mausklick. Ohne zusätzliche
Pause speicherte PuTTY `example.invalid` mit Port 22 und mit Port 2227.
Die Prüfung der Registrierung nach dem Herunterfahren bestätigte beide
Wertepaare. Die Tabelle lässt „Benutzen“ offen, weil diese beiden Profile
noch nicht wieder über „Load“ geladen wurden.

**R032 auf 0.7.10701.** Surf lud das x64-Paket von der Herstellerseite
(2 486 272 Bytes, SHA-256
`96c4c4beb63c7c5ad6b1a206f96560d7a9a2b6063f3cd175a82f392977a9af5d`).
Nach dem Doppelklick im Finder und der Freigabe meldete Windows Installer
„The installation could not be completed“. Beide 64-Bit-MSI-Prozesse endeten
mit Status 1603. Unmittelbar vor dem Abbruch meldete `AppSearch`
Status 50. Die Ursache ist offen. Die Suche nach „windir“ blieb leer.
Auf der gestoppten Platte fehlte der Ordner `WinDirStat` unter
`Program Files` und `Program Files (x86)`. Beim früheren
[Alltagstest](../everyday-10009.md) auf 0.6.10009 endete dasselbe Paket im 32-Bit-Installer
mit Status 1620 ([#2511](https://github.com/brianmayclone/anyos/issues/2511)).

**R050 auf 0.7.10701.** Surf lud den Installer von der Herstellerseite
(11 075 960 Bytes, SHA-256
`1eee71cccd2ea6e94d5bcea54ee2f759844da3e1a0ee2f6045035b1d17b94381`).
Nach der Installation aus dem Finder öffnete das Programm die
[Testdatei des W3C](https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf)
aus Downloads. Nach Schließen und erneutem Start über das Appmenü war
„Dummy PDF file“ schon vor Strg+O sichtbar. Auch die erneute Auswahl
derselben Datei gelang. Beide Programmstarts endeten mit Status 0.
Seiten- und Suchfeld blieben schwarz ([#3022](https://github.com/brianmayclone/anyos/issues/3022)).

Nach der Deinstallation über die Einstellungen fand die App-Suche
keinen Treffer. Auf der ausgeschalteten Platte fehlten beide Starter,
die EXE und die drei geprüften DLLs. Der Programmordner und
`sumatra-self-del.bat` (123 Bytes) blieben zurück. Das Skript endete
mit Status 1. Der [Nachtest mit neuerer WXE](README.md#removing-sumatrapdf-from-settings)
zählt getrennt.

R038, [offizielle Ausgabe 9.2.1600](https://github.com/vim/vim-win32-installer/releases/tag/v9.2.1600).
Surf hat die beiden Dateien über die direkten Projektlinks geladen. Nach dem Herunterfahren
stimmten beide SHA-256-Werte mit den Angaben im Release überein.

- `gvim_9.2.1600_x64.exe`, 12496901 Bytes, `bfa73edca70b375719b1d716b02568c262cf7f56e02d467a4a0a70e2de64940f`
- `gvim_9.2.1600_x64.zip`, 21819165 Bytes, `0e478f35349cf40d55eda9f5e44722aab89af6dc65b99ec796ed343ab8337bd9`

**Portable Ausgabe** im selben Konto mit 7-Zip 26.07 x64 aus dem Finder entpackt.
Beide Starts von `vim/vim92/gvim.exe` zeigten nur zwei Zeilen
([#3131](https://github.com/brianmayclone/anyos/issues/3131)).
Nach dem Maximieren zwei Zeilen in Dokumente gespeichert, gVim beendet,
erneut geöffnet, die zweite Zeile ergänzt und die Datei neu geladen.
Beide Prozesse endeten mit Status 0. Alle 35 Bytes einschließlich beider
CRLF-Zeilenenden stimmten auf der ausgeschalteten Platte.

**Nachtest mit geändertem WXE** auf einer Kopie desselben Kontos.
Bei beiden Starts der unveränderten portablen Ausgabe zeigte
`:set lines? columns?` vor dem Maximieren 25 Zeilen und 80 Spalten
bei 1024 × 768. Beide Zeilen von `VimProbe.txt` waren beim Öffnen sichtbar.
Beide Prozesse endeten mit Status 0. Die Datei blieb bytegleich.
Das Setup wurde dabei nicht erneut ausgeführt.

R003, `Firefox Setup 162.0.2.exe`, 97498784 Bytes, Finder 92,9 MB.
[Mozilla-Sollwert](https://archive.mozilla.org/pub/firefox/releases/162.0.2/SHA256SUMS)
`7515c7e2ca5e2fb24a602e28c4c781a603a05c8b456704697832afca17d543e4`.
Die Prüfsumme im Gast ist offen.

R009, `npp.8.9.9.1.Installer.x64.exe`, 7048536 Bytes, SHA-256 im Vergleichslauf bestätigt
`ce3267f5c4e7e42f847e00f4b20234da6150647203033cdde34a69593efc3152`.

R011 x64, `7z2607-x64.exe`, 1662272 Bytes, SHA-256 bestätigt
`8e060d5a418d7f546bfe731676c8eccf7955f529f17b15a33bf4059200c37e49`.
Für R013 und R015 liegen keine im Gast verglichenen Hashes vor.

Die admin-Beobachtungen für R027, R032, R038 und R050 stammen von 0.7.10701. Die übrigen admin-Beobachtungen stammen aus der Installation von 0.6.9436 (`84c2e0fd67`), VGA, persönliche Erstkontoplatte mit wegwerfbarem Overlay.

Die root-Beobachtungen stammen vom 30.12., 9436-LXE,
VGA, root. Das Manifest nennt `5e8414f8ff`. Surf, Finder und WXE stimmen
mit dem Release 0.6.9436 überein. Für R011 stimmt die Datei mit dem
[Herstellerrelease](https://github.com/ip7z/7zip/releases/tag/26.07)
überein, unabhängig vom Fehler im installierten Programm.
`7z2607.exe`, 1363342 Bytes, SHA-256
`7c6d5ef34280b52054b140a7879556bb355e409ca78614f5f93069b2bfe73506`.

**Separater Nachtest zu R011, 7-Zip 26.07 x86 (EXE)** auf einem frischen
persönlichen Konto unter 0.7.10701. Surf lud `7z2607.exe` von der
Herstellerseite. Im Finder gestartet und unter `Program Files (x86)`
installiert. Beim Start über das Appmenü wurden Internet und Audio für
den File Manager ausgeschaltet.

In Downloads packte „Add“ die Installationsdatei als `7z2607.7z`
(1 346 598 Bytes). „Test“ meldete keine Fehler. „Extract“ schrieb die
Datei in den Unterordner `7z2607`. „CRC SHA → SHA-256“ zeigte dort die
oben angegebene Prüfsumme der x86-Ausgabe. Setup, File Manager und die
drei Hilfsprozesse liefen als PE32 und endeten mit Status 0. Nach dem
Herunterfahren waren Original, entpackte Datei und der mit libarchive
gelesene einzige Archiveintrag bytegleich (je 1 363 342 Bytes).
Die ursprünglichen Wertungen für R011 bleiben erhalten. Die MSI-Ausgabe
und das Entfernen wurden in diesem Lauf nicht geprüft.

**Separater Nachtest zu R011, 7-Zip 26.07 x86 (MSI)** auf einer weiteren
frischen Kopie mit persönlichem Konto unter 0.7.10701. Surf lud
`7z2607.msi` von der Herstellerseite. Nach dem Doppelklick im Finder und
der Freigabe meldete Windows Installer „7-Zip 26.07 is installed“.
Der File Manager startete über das Appmenü aus `Program Files (x86)`.

„Add“ packte die MSI in `7z2607.7z` (1 517 952 Bytes). „Test“ meldete
keine Fehler. Nach „Extract“ zeigte „CRC SHA → SHA-256“ für die Kopie
im Unterordner `7z2607` die [veröffentlichte Prüfsumme](https://github.com/ip7z/7zip/releases/tag/26.07)
`003ecddbc16b91045c670c18fd1f1653b9f4e53d9b5eebb10e4c25f41aae8986`.
Beide Installerprozesse, File Manager und drei Hilfsprozesse liefen als
PE32 und endeten mit Status 0. Nach dem Herunterfahren stimmten Original,
entpackte Kopie und der mit libarchive gelesene einzige Archiveintrag
in allen 1 574 912 Bytes überein. Die Installation über eine vorhandene
x64-Ausgabe und das Entfernen wurden hier nicht geprüft.

**Separater Nachtest zu R003** mit lokalem WXE aus `466a1804ef`.
Im Vergleichslauf zu [#2866](https://github.com/brianmayclone/anyos/issues/2866)
öffnete sich das innere Setup bis zur Zusammenfassung. Die Installation
blieb danach bei `SHGetPropertyStoreFromParsingName` stehen.

**Separater Nachtest zu R011** auf 9436-LXE mit root und der lokalen
WXE-Korrektur `f5a2fd7c0f16` für [#2858](https://github.com/brianmayclone/anyos/issues/2858).
7zG zeigte für dieselbe x86-Datei die richtige SHA-256 an und endete
erfolgreich. Die Tabelle zählt weiterhin den ursprünglichen Release-Lauf.

## Durchführung pro Release

`?` bedeutet ungeprüft. Ohne Ergebniszeile sind alle fünf Schritte ungeprüft.
Eine Zeile pro ID, Konto und Browser dokumentiert den Referenzversuch.
„admin“ ist das persönliche Erstkonto mit Administratorrolle, „standard“
ein eingeschränktes Testkonto. Bei einer externen Voraussetzung steht
„nein“ für den nicht erreichten Download, ohne Aussage über WXE.
Bei jedem neuen Systemstand die alten Ergebnisse in der Versionsgeschichte
belassen und die aktuelle Tabelle neu beginnen. Keine Teilerfolge verschiedener
Versionen oder Konten zusammenfügen.

1. Im frischen Snapshot die Herstellerseite in Surf öffnen, ab ID 005 jede
   fünfte zusätzlich in Firefox unter LXE. Auf der Seite herunterladen.
   Datei in Downloads, Größe und verfügbare Herstellerprüfsummen oder Signatur prüfen.
2. Im Finder doppelklicken. Nur eine abgeschlossene Installation zählt.
   Keine Kopie nach C, keine Konsole, keine stillen Schalter. Zusatzangebote abwählen.
   Bei Schutzsoftware oder Kernel-Treibern am Setup stoppen. Keine Anmeldung,
   Käufe, persönlichen Daten, Captchas oder externen Verbindungen über Fernwartung.
3. Über Appmenü oder Schreibtisch starten und Fenster kontrollieren.
4. Eine konkrete Aufgabe dokumentieren, etwa ein Bild zuschneiden, speichern
   und erneut öffnen. Schließen und nochmals starten. Für ein Ja müssen
   Aufgabe und zweiter Start sichtbar funktionieren.
5. Deinstallieren, Menü und Dateien kontrollieren, Setup löschen und Snapshot
   verwerfen. Ein verworfener Snapshot ist kein Deinstallationsbeleg.

Das [Prüfskript](../../tests/compat/windows_programs.py) prüft den Katalog und
zählt je Konto und Browser. Für einen interaktiven Durchgang die zweite Zeile
über die VM-Warteschlange mit einer schreibgeschützten Release-Basis ausführen.
Setze `RELEASE_BASE` auf das Verzeichnis mit dem geprüften Manifest und der
zugehörigen Platte. Standard ist das eingerichtete Testkonto. Für die frühere Platte `--account root` ergänzen.

```sh
python3 tests/compat/windows_programs.py --limit 20
python3 tests/compat/windows_programs.py --base "$RELEASE_BASE" --run 1
```

Der Lauf gibt den Pfad zur privaten Datei `steps` aus. Pro Zeile eine Aktion
anhängen. Mit `shot desktop2` das Bild prüfen, den gewünschten Browser per
`click X Y` öffnen und erst dann `site` ausführen. Für `--browser Firefox`
gegebenenfalls vorher Firefox im App Store installieren. Weitere Befehle sind
`double X Y`, `right X Y`, `move X Y`, `up X Y`, `down X Y`, `text TEXT`,
`key ret`, `wait SEKUNDEN`, `shot NAME` und `end`. Die Bilder neben dem
Protokoll ansehen. Nach 20 Minuten endet der Gast automatisch. Das Skript
vergibt keine automatischen Erfolgsmarken.

## Auswahl und Reihenfolge

Es gibt keine amtliche Nutzungsrangliste. Die Stichprobe nutzt die kumulierten
[Abrufe im Chocolatey-Verzeichnis](https://community.chocolatey.org/packages?sortOrder=package-download-count&page=1&prerelease=False&moderatorQueue=False&moderationStatus=all-statuses)
vom 30.12.2026. Updates und automatisierte Installationen zählen mit.
Die Auswahl bevorzugt verbreitete Desktop-Programme verschiedener Bereiche,
lässt etwa Laufzeitbibliotheken und reine Kommandozeilenwerkzeuge aus und ergänzt
unter anderem Lernen, CAD und Finanzen aus späteren Ergebnisseiten.
Sortiert wird absteigend nach den Abrufen **eines** genannten Pakets je Produkt.
Die ID bleibt für spätere Runden fest. Bei umbenannten Produkten wie Horizon
oder RingCentral dient das frühere Paket als Näherung.

Bit und Setup sind geplante Varianten nach Herstellerseiten und
[WinGet-Manifesten](https://github.com/microsoft/winget-pkgs/tree/master/manifests).
EXE bezeichnet ein noch nicht näher bestimmtes Setup. Das tatsächliche
Browserangebot kann abweichen. „frei“ umfasst auch kostenlose private Nutzung,
„Test“ eine Testversion und „Konto“ einen für die vorgesehene Nutzung nötigen
Zugang. Diese Angaben sind vorläufig, bis die konkrete Variante geprüft wurde.
Die Paket-IDs dienen nur als Quelle für Abrufzahlen.

| ID | Produkt | Hersteller | Offizielle Seite | Bit | Setup | Zugang | Chocolatey-Paket | Abrufe |
| --- | --- | --- | --- | --- | --- | --- | --- | ---: |
| 001 | Acrobat Reader | Adobe | https://get.adobe.com/reader/ | 64 | Web-EXE | frei | adobereader | 695104414 |
| 002 | Chrome | Google | https://www.google.com/chrome/ | 64 | Web-EXE | frei | GoogleChrome | 394604406 |
| 003 | Firefox | Mozilla | https://www.firefox.com/ | 64 | Web-EXE | frei | Firefox | 111816857 |
| 004 | Edge | Microsoft | https://www.microsoft.com/edge/download | 64 | Web-EXE | frei | microsoft-edge | 102809098 |
| 005 | Zoom Workplace | Zoom | https://zoom.us/download | 64 | EXE | frei | zoom | 64768238 |
| 006 | Teams | Microsoft | https://www.microsoft.com/microsoft-teams/download-app | 64 | MSIX-Lader | Konto | microsoft-teams.install | 52476155 |
| 007 | TeamViewer Remote | TeamViewer | https://www.teamviewer.com/en/download/windows/ | 64 | NSIS | frei | teamviewer | 50636602 |
| 008 | Python (IDLE) | Python Software Foundation | https://www.python.org/downloads/windows/ | 64 | MSIX | frei | python3 | 49117259 |
| 009 | Notepad++ | Notepad++ Team | https://notepad-plus-plus.org/downloads/ | 32/64 | NSIS | frei | notepadplusplus.install | 48368140 |
| 010 | Microsoft 365 Apps | Microsoft | https://m365.cloud.microsoft/de-de/apps | 64 | Click-to-Run | Konto | Office365Business | 46441629 |
| 011 | 7-Zip | Igor Pavlov | https://www.7-zip.org/download.html | 32/64 | EXE, MSI | frei | 7zip.install | 45887898 |
| 012 | Drive for desktop | Google | https://www.google.com/drive/download/ | 64 | EXE | Konto | googledrive | 27153392 |
| 013 | Git for Windows (Git GUI) | Git for Windows | https://git-scm.com/install/windows | 64 | Inno | frei | git.install | 25198846 |
| 014 | VLC | VideoLAN | https://www.videolan.org/vlc/download-windows.html | 32/64 | NSIS | frei | vlc | 22558095 |
| 015 | TreeSize Free | JAM Software | https://www.jam-software.com/treesize_free | 64 | Inno | frei | treesizefree | 15309917 |
| 016 | PDF Reader | Foxit | https://www.foxit.com/pdf-reader/ | 64 | EXE | frei | FoxitReader | 14206968 |
| 017 | CutePDF Writer | Acro Software | https://www.cutepdf.com/Products/CutePDF/writer.asp | 64 | EXE | frei | CutePDF | 12151891 |
| 018 | paint.net | dotPDN | https://www.getpaint.net/download.html | 64 | ZIP + EXE | frei | paint.net | 11736658 |
| 019 | WinRAR | win.rar GmbH | https://www.win-rar.com/download.html | 64 | EXE | Test | winrar | 11721218 |
| 020 | Malwarebytes | Malwarebytes | https://www.malwarebytes.com/mwb-download | 64 | Web-EXE | frei | malwarebytes | 10660813 |
| 021 | Visual Studio Code | Microsoft | https://code.visualstudio.com/Download | 64 | Inno | frei | vscode.install | 10548829 |
| 022 | Slack | Salesforce | https://slack.com/downloads/windows | 64 | EXE | Konto | slack | 9919229 |
| 023 | Windows Terminal | Microsoft | https://github.com/microsoft/terminal/releases | 64 | MSIX | frei | microsoft-windows-terminal | 9788397 |
| 024 | Dropbox | Dropbox | https://www.dropbox.com/install | 64 | Web-EXE | Konto | dropbox | 9644893 |
| 025 | CCleaner | Gen Digital | https://www.ccleaner.com/ccleaner/download | 64 | EXE | frei | ccleaner | 9006526 |
| 026 | LibreOffice | The Document Foundation | https://www.libreoffice.org/download/download-libreoffice/ | 64 | MSI | frei | libreoffice-fresh | 7476376 |
| 027 | PuTTY | Simon Tatham | https://www.chiark.greenend.org.uk/~sgtatham/putty/latest.html | 32/64 | MSI | frei | putty.install | 6916834 |
| 028 | Wireshark | Wireshark Foundation | https://www.wireshark.org/download.html | 64 | NSIS | frei | wireshark | 6665362 |
| 029 | SQL Server Management Studio | Microsoft | https://learn.microsoft.com/ssms/install/install | 64 | Burn | frei | sql-server-management-studio | 6508061 |
| 030 | OneDrive | Microsoft | https://www.microsoft.com/microsoft-365/onedrive/download | 64 | EXE | Konto | onedrive | 6446670 |
| 031 | FileZilla Client | FileZilla Project | https://filezilla-project.org/download.php?type=client | 64 | NSIS | frei | filezilla | 6432279 |
| 032 | WinDirStat | WinDirStat Team | https://windirstat.net/download.html | 64 | MSI | frei | windirstat | 5583918 |
| 033 | WinSCP | Martin Prikryl | https://winscp.net/eng/download.php | 32 | Inno | frei | winscp.install | 5581162 |
| 034 | Spotify | Spotify | https://www.spotify.com/download/windows/ | 64 | Web-EXE | Konto | spotify | 5492603 |
| 035 | GIMP | GIMP Team | https://www.gimp.org/downloads/ | 64 | Inno | frei | gimp | 5378263 |
| 036 | Thunderbird | MZLA Technologies | https://www.thunderbird.net/ | 64 | NSIS | frei | thunderbird | 5215803 |
| 037 | K-Lite Codec Pack Full (MPC-HC) | Codec Guide | https://codecguide.com/download_k-lite_codec_pack_full.htm | 32/64 | Inno | frei | k-litecodecpackfull | 5048349 |
| 038 | gVim | Vim Project | https://www.vim.org/download.php | 64 | NSIS | frei | vim | 4991872 |
| 039 | Brave | Brave Software | https://brave.com/download/ | 64 | Web-EXE | frei | brave | 4990552 |
| 040 | PDFCreator | pdfforge | https://www.pdfforge.org/pdfcreator/download | 64 | EXE | frei | PDFCreator | 4495037 |
| 041 | Workspace | Citrix | https://www.citrix.com/downloads/workspace-app/ | 64 | EXE | Konto | citrix-workspace | 4410222 |
| 042 | PDF24 Creator | geek software | https://tools.pdf24.org/en/creator | 64 | Inno | frei | pdf24 | 4385746 |
| 043 | KeePass | Dominik Reichl | https://keepass.info/download.html | 32/64 | Inno | frei | keepass | 4230089 |
| 044 | Greenshot | Greenshot Team | https://getgreenshot.org/downloads/ | 32 | Inno | frei | greenshot | 4146947 |
| 045 | PowerToys | Microsoft | https://github.com/microsoft/PowerToys/releases | 64 | Burn | frei | powertoys | 4019632 |
| 046 | Everything | voidtools | https://www.voidtools.com/downloads/ | 64 | NSIS | frei | Everything | 3970319 |
| 047 | CMake GUI | Kitware | https://cmake.org/download/ | 64 | MSI | frei | cmake.install | 3765962 |
| 048 | Signal Desktop | Signal Messenger | https://signal.org/download/ | 64 | NSIS | Konto | signal | 3434852 |
| 049 | Webex Meetings | Cisco | https://www.webex.com/downloads.html | 64 | MSI | frei | webex-meetings | 3191721 |
| 050 | SumatraPDF | Krzysztof Kowalczyk | https://www.sumatrapdfreader.org/download-free-pdf-viewer | 64 | EXE | frei | sumatrapdf.install | 2982125 |
| 051 | Google Earth Pro | Google | https://www.google.com/earth/about/versions/ | 32/64 | EXE | frei | googleearthpro | 2961648 |
| 052 | iTunes | Apple | https://www.apple.com/itunes/ | 32/64 | EXE | frei | iTunes | 2899259 |
| 053 | IrfanView | Irfan Skiljan | https://www.irfanview.com/ | 32/64 | EXE | frei | IrfanView | 2874724 |
| 054 | WPS Office | Kingsoft | https://www.wps.com/office/windows/ | 32 | EXE | frei | wps-office-free | 2815644 |
| 055 | Inkscape | Inkscape | https://inkscape.org/release/ | 64 | NSIS/MSI | frei | InkScape | 2814999 |
| 056 | Audacity | Audacity Team | https://www.audacityteam.org/download/windows/ | 64 | MSI | frei | audacity | 2791170 |
| 057 | Postman | Postman | https://www.postman.com/downloads/ | 64 | EXE | frei | postman | 2722536 |
| 058 | WizTree | Antibody Software | https://diskanalyzer.com/download | 32/64 | Inno | frei | wiztree | 2634725 |
| 059 | OpenVPN Connect | OpenVPN | https://openvpn.net/client/ | 32/64 | MSI | frei | openvpn-connect | 2489214 |
| 060 | Power BI Desktop | Microsoft | https://www.microsoft.com/en-us/download/details.aspx?id=58494 | 64 | Burn | frei | PowerBI | 2369906 |
| 061 | VirtualBox | Oracle | https://www.virtualbox.org/wiki/Downloads | 64 | EXE | frei | virtualbox | 2338630 |
| 062 | Bitwarden | Bitwarden | https://bitwarden.com/download/ | 64 | NSIS | Konto | bitwarden | 2299276 |
| 063 | Anaconda Distribution | Anaconda | https://www.anaconda.com/download | 64 | NSIS | frei | anaconda3 | 2287738 |
| 064 | Twingate | Twingate | https://www.twingate.com/download | 64 | EXE | Konto | twingate | 2279161 |
| 065 | Docker Desktop | Docker | https://www.docker.com/products/docker-desktop/ | 64 | EXE | frei | docker-desktop | 2259248 |
| 066 | Google Workspace Sync for Microsoft Outlook | Google | https://tools.google.com/dlpage/gssmo | 32/64 | MSI | Konto | gsuite-sync-outlook | 2214553 |
| 067 | CrystalDiskInfo | Crystal Dew World | https://crystalmark.info/en/software/crystaldiskinfo/ | 32/64 | Inno | frei | crystaldiskinfo | 2143302 |
| 068 | GoTo Meeting | GoTo | https://www.goto.com/download | 64 | EXE | Konto | gotomeeting | 2102607 |
| 069 | OneNote | Microsoft | https://www.onenote.com/download | 32/64 | EXE | Konto | onenote | 2030914 |
| 070 | Sonos Controller | Sonos | https://support.sonos.com/downloads | 32 | EXE | Konto | sonos-controller | 2018723 |
| 071 | AnyDesk | AnyDesk Software | https://anydesk.com/en/downloads/windows | 64 | EXE | frei | anydesk | 1895574 |
| 072 | Azure Storage Explorer | Microsoft | https://azure.microsoft.com/en-us/products/storage/storage-explorer/ | 64 | Inno | frei | microsoftazurestorageexplorer | 1878804 |
| 073 | Opera | Opera Software | https://www.opera.com/download | 32/64 | EXE | frei | Opera | 1861285 |
| 074 | OBS Studio | OBS Project | https://obsproject.com/download | 64 | NSIS | frei | obs-studio.install | 1840666 |
| 075 | qBittorrent | qBittorrent Project | https://www.qbittorrent.org/download | 64 | NSIS | frei | qbittorrent | 1611611 |
| 076 | PDFsam Basic | Sober Lemur | https://pdfsam.org/download-pdfsam-basic/ | 64 | MSI | frei | pdfsam.install | 1598627 |
| 077 | RingCentral | RingCentral | https://www.ringcentral.com/download.html | 64 | EXE | Konto | ringcentral-classic | 1579832 |
| 078 | calibre | Kovid Goyal | https://calibre-ebook.com/download_windows | 64 | MSI | frei | calibre | 1514710 |
| 079 | Speccy | Piriform | https://www.ccleaner.com/speccy/download | 32/64 | NSIS | frei | speccy | 1418312 |
| 080 | DBeaver Community | DBeaver | https://dbeaver.io/download/ | 64 | EXE | frei | dbeaver | 1416856 |
| 081 | Nextcloud Desktop | Nextcloud | https://nextcloud.com/install/ | 64 | MSI | Konto | nextcloud-client | 1381546 |
| 082 | Blender | Blender Foundation | https://www.blender.org/download/ | 64 | MSI | frei | blender | 1365833 |
| 083 | PDF-XChange Editor | PDF-XChange | https://www.pdf-xchange.com/product/pdf-xchange-editor | 32/64 | MSI | frei | PDFXchangeEditor | 1323996 |
| 084 | eID Viewer | Belgian Government | https://eid.belgium.be/en/eid-viewer | 32 | MSI | frei | eid-belgium-viewer | 1317382 |
| 085 | System Update | Lenovo | https://support.lenovo.com/us/en/downloads/ds012808 | 32 | Inno | frei | lenovo-thinkvantage-system-update | 1280393 |
| 086 | TightVNC Viewer | GlavSoft | https://www.tightvnc.com/download.php | 32/64 | MSI | frei | tightvnc | 1280089 |
| 087 | Egnyte Desktop App | Egnyte | https://www.egnyte.com/file-access/desktop-access | 64 | MSI | Konto | egnyte-desktop-app | 1262214 |
| 088 | Jabra Direct | GN Audio | https://www.jabra.com/software-and-services/jabra-direct | 64 | Burn | frei | jabra-direct | 1242241 |
| 089 | 1Password | AgileBits | https://1password.com/downloads/windows | 64 | MSIX/MSI | Konto | 1password | 1233249 |
| 090 | WinMerge | Thingamahoochie Software | https://winmerge.org/downloads/ | 32/64 | Inno | frei | winmerge | 1230272 |
| 091 | Tor Browser | Tor Project | https://www.torproject.org/download/ | 32/64 | NSIS | frei | tor-browser | 1202594 |
| 092 | Discord | Discord | https://discord.com/download | 64 | Squirrel | Konto | discord.install | 1176887 |
| 093 | TortoiseGit | TortoiseGit | https://tortoisegit.org/download/ | 32/64 | MSI | frei | TortoiseGit | 1118883 |
| 094 | ZeroTier One | ZeroTier | https://www.zerotier.com/download/ | 32 | MSI | frei | zerotier-one | 1116317 |
| 095 | OpenOffice | Apache Software Foundation | https://www.openoffice.org/download/ | 32 | NSIS | frei | OpenOffice | 1066058 |
| 096 | Telegram Desktop | Telegram | https://desktop.telegram.org/ | 32/64 | Inno | Konto | telegram.install | 1057989 |
| 097 | draw.io Desktop | JGraph | https://github.com/jgraph/drawio-desktop/releases/latest | 64 | NSIS/MSI | frei | drawio | 1024564 |
| 098 | ImageGlass | Duong Dieu Phap | https://imageglass.org/download | 64 | MSIX | frei | imageglass | 1002578 |
| 099 | Rocket.Chat | Rocket.Chat | https://www.rocket.chat/download-apps | 32/64 | NSIS | Konto | rocketchat | 979726 |
| 100 | RealVNC Viewer | RealVNC | https://www.realvnc.com/en/connect/download/viewer/ | 32/64 | EXE | Konto | vnc-viewer | 958113 |
| 101 | CDBurnerXP | Canneverbe | https://cdburnerxp.se/en/download | 32/64 | Inno | frei | cdburnerxp | 949759 |
| 102 | Samsung Magician | Samsung | https://www.samsung.com/in/memory-storage/magician/ | 64 | EXE | frei | samsung-magician | 946413 |
| 103 | pgAdmin 4 | pgAdmin Development Team | https://www.pgadmin.org/download/pgadmin-4-windows/ | 64 | Inno | frei | pgadmin4 | 935786 |
| 104 | WireGuard | WireGuard | https://www.wireguard.com/install/ | 32/64 | MSI | frei | wireguard | 931516 |
| 105 | FortiClient VPN | Fortinet | https://www.fortinet.com/support/product-downloads | 64 | EXE | frei | forticlientvpn | 926027 |
| 106 | Total Commander | Ghisler Software | https://www.ghisler.com/download.htm | 32/64 | EXE | Test | TotalCommander | 925626 |
| 107 | KeePassXC | KeePassXC Team | https://keepassxc.org/download/ | 64 | MSI | frei | keepassxc | 915062 |
| 108 | Inno Setup | Jordan Russell | https://jrsoftware.org/isdl.php | 32 | Inno | frei | InnoSetup | 914901 |
| 109 | Evernote | Evernote | https://evernote.com/download | 32/64 | NSIS | Konto | evernote | 914591 |
| 110 | File Converter | Adrien Allard | https://file-converter.io/ | 64 | MSI | frei | file-converter | 912793 |
| 111 | Horizon Client | Omnissa | https://customerconnect.omnissa.com/downloads/info/slug/desktop_end_user_computing/omnissa_horizon_clients/8 | 64 | Burn | Konto | vmware-horizon-client | 905345 |
| 112 | GitHub Desktop | GitHub | https://desktop.github.com/download/ | 64 | Squirrel | frei | github-desktop | 896229 |
| 113 | Open-Shell Menu | Open-Shell Team | https://open-shell.github.io/Open-Shell-Menu/ | 32/64 | EXE | frei | open-shell | 861199 |
| 114 | IntelliJ IDEA | JetBrains | https://www.jetbrains.com/idea/download/ | 64 | NSIS | frei | intellijidea-community | 852363 |
| 115 | NSIS | Nullsoft and Contributors | https://nsis.sourceforge.io/Download | 32 | NSIS | frei | nsis | 852346 |
| 116 | NetBeans | Apache Software Foundation | https://netbeans.apache.org/front/main/download/ | 64 | EXE | frei | NetBeans | 849689 |
| 117 | XnView Classic | XnSoft | https://www.xnview.com/en/xnview/ | 32 | Inno | frei | XnView | 836831 |
| 118 | ConEmu | Maximus5 | https://conemu.github.io/en/Downloads.html | 32/64 | EXE | frei | ConEmu | 832731 |
| 119 | TortoiseSVN | TortoiseSVN | https://tortoisesvn.net/downloads.html | 32/64 | MSI | frei | tortoisesvn | 828981 |
| 120 | Avast Free Antivirus | Avast | https://www.avast.com/free-antivirus-download | 32/64 | EXE | frei | avastfreeantivirus | 822473 |
| 121 | CPU-Z | CPUID | https://www.cpuid.com/softwares/cpu-z.html | 32/64 | Inno | frei | cpu-z.install | 802700 |
| 122 | ClickShare | Barco | https://www.barco.com/en/clickshare/app | 64 | EXE | frei | clickshare-desktop | 802525 |
| 123 | Doxygen (Doxywizard) | Dimitri van Heesch | https://www.doxygen.nl/download.html | 64 | Inno | frei | doxygen.install | 798849 |
| 124 | Steam | Valve | https://store.steampowered.com/about/ | 64 | NSIS | Konto | steam | 790516 |
| 125 | DWG TrueView | Autodesk | https://www.autodesk.com/products/dwg-trueview/overview | 64 | EXE | frei | dwgtrueview | 759915 |
| 126 | LockHunter | Crystal Rich | https://lockhunter.com/download.htm | 32/64 | EXE | frei | lockhunter | 750535 |
| 127 | MySQL Workbench | Oracle | https://dev.mysql.com/downloads/workbench/ | 64 | MSI | frei | mysql.workbench | 748846 |
| 128 | Asana | Asana | https://asana.com/download | 64 | EXE | Konto | asana | 739522 |
| 129 | Box Drive | Box | https://www.box.com/resources/downloads | 64 | MSI | Konto | box-drive | 727562 |
| 130 | Double Commander | Double Commander Team | https://doublecmd.sourceforge.io/ | 32/64 | EXE | frei | doublecmd | 725259 |
| 131 | RStudio Desktop | Posit | https://posit.co/download/rstudio-desktop/ | 64 | EXE | frei | R.Studio | 717681 |
| 132 | NAPS2 | NAPS2 contributors | https://www.naps2.com/download | 64 | Inno/MSI | frei | naps2 | 712802 |
| 133 | Revo Uninstaller Free | VS Revo Group | https://www.revouninstaller.com/products/revo-uninstaller-free/ | 32 | Inno | frei | revo-uninstaller | 712250 |
| 134 | Agent Ransack | Mythicsoft | https://www.mythicsoft.com/agentransack/download/ | 32/64 | EXE | frei | agentransack | 705148 |
| 135 | AIMP | AIMP DevTeam | https://www.aimp.ru/?do=download | 32/64 | EXE | frei | aimp | 697358 |
| 136 | Sublime Text | Sublime HQ | https://www.sublimetext.com/download | 64 | Inno | Test | SublimeText3 | 689481 |
| 137 | HWiNFO | REALiX | https://www.hwinfo.com/download/ | 64 | EXE | frei | hwinfo.install | 682100 |
| 138 | R for Windows (RGui) | R Foundation | https://cran.r-project.org/bin/windows/base/ | 64 | Inno | frei | R.Project | 678544 |
| 139 | SoapUI Open Source | SmartBear | https://www.soapui.org/downloads/soapui/ | 64 | EXE | frei | soapui | 677943 |
| 140 | Tailscale | Tailscale | https://tailscale.com/download/windows | 64 | EXE | Konto | tailscale | 659867 |
| 141 | PyCharm | JetBrains | https://www.jetbrains.com/pycharm/download/ | 64 | NSIS | frei | PyCharm-community | 640315 |
| 142 | NetLogo | Northwestern University | https://www.netlogo.org/download/ | 64 | MSI | frei | NetLogo | 639978 |
| 143 | QGIS | QGIS.org | https://qgis.org/download/ | 64 | MSI | frei | QGIS | 607133 |
| 144 | Sourcetree | Atlassian | https://www.sourcetreeapp.com/ | 32/64 | EXE/MSI | Konto | SourceTree | 605482 |
| 145 | GSmartControl | GSmartControl contributors | https://gsmartcontrol.shaduri.dev/downloads | 64 | EXE | frei | gsmartcontrol | 602095 |
| 146 | PeaZip | Giorgio Tani | https://peazip.github.io/peazip-64bit.html | 32/64 | Inno | frei | peazip.install | 595882 |
| 147 | Beyond Compare | Scooter Software | https://www.scootersoftware.com/download | 64 | EXE | Test | beyondcompare | 587150 |
| 148 | Cppcheck GUI | Cppcheck Team | https://cppcheck.sourceforge.io/ | 64 | MSI | frei | cppcheck | 573538 |
| 149 | Scratch | Scratch Foundation | https://scratch.mit.edu/download | 64 | EXE | frei | scratch | 564376 |
| 150 | MobaXterm Home | Mobatek | https://mobaxterm.mobatek.net/download-home-edition.html | 32 | ZIP/MSI | frei | MobaXTerm | 563117 |
| 151 | ShareX | ShareX Team | https://getsharex.com/downloads | 64 | Inno | frei | sharex | 552736 |
| 152 | HeidiSQL | Ansgar Becker | https://www.heidisql.com/download.php | 64 | Inno | frei | HeidiSQL | 540206 |
| 153 | UltraVNC Viewer | UltraVNC Team | https://uvnc.com/downloads/ultravnc.html | 32/64 | EXE | frei | ultravnc | 521611 |
| 154 | MuseScore Studio | Muse Group | https://musescore.org/en/download | 64 | MSI | frei | musescore | 519409 |
| 155 | HandBrake | HandBrake Team | https://handbrake.fr/downloads.php | 64 | NSIS | frei | handbrake.install | 517754 |
| 156 | MiKTeX Console | MiKTeX Project | https://miktex.org/download | 64 | EXE | frei | miktex.install | 514949 |
| 157 | NanaZip | M2-Team | https://github.com/M2Team/NanaZip/releases | 64 | MSIX | frei | nanazip | 513782 |
| 158 | Vivaldi | Vivaldi Technologies | https://vivaldi.com/download/ | 32/64 | EXE | frei | Vivaldi | 509524 |
| 159 | Eclipse IDE | Eclipse Foundation | https://www.eclipse.org/downloads/ | 64 | EXE | frei | eclipse | 500992 |
| 160 | Arduino IDE | Arduino | https://www.arduino.cc/en/software/ | 64 | NSIS/MSI | frei | arduino | 500607 |
| 161 | Weasis | Weasis Team | https://weasis.org/en/getting-started/download-dicom-viewer/ | 64 | MSI | frei | weasis | 493401 |
| 162 | Android Studio | Google | https://developer.android.com/studio | 64 | NSIS | frei | AndroidStudio | 492571 |
| 163 | Grammarly for Windows | Grammarly | https://www.grammarly.com/desktop/windows | 64 | EXE | Konto | grammarly-for-windows | 484273 |
| 164 | Notion | Notion Labs | https://www.notion.com/desktop | 64 | NSIS | Konto | notion | 481191 |
| 165 | balenaEtcher | balena | https://etcher.balena.io/ | 64 | EXE | frei | etcher | 478766 |
| 166 | Gpg4win | Gpg4win Initiative | https://www.gpg4win.org/download.html | 64 | NSIS | frei | Gpg4win | 478657 |
| 167 | LibreWolf | LibreWolf Community | https://librewolf.net/installation/windows/ | 64 | EXE | frei | librewolf | 476083 |
| 168 | Ditto | Scott Brogden | https://ditto-cp.sourceforge.io/ | 32/64 | EXE | frei | ditto | 459219 |
| 169 | ownCloud Desktop | ownCloud | https://owncloud.com/desktop-app/ | 64 | MSI | Konto | owncloud-client | 442940 |
| 170 | Snagit | TechSmith | https://www.techsmith.com/snagit/download/ | 64 | EXE | Test | snagit | 442097 |
| 171 | Git Extensions | Git Extensions Team | https://gitextensions.github.io/ | 64 | MSI | frei | gitextensions | 439135 |
| 172 | Zotero | Corporation for Digital Scholarship | https://www.zotero.org/download/ | 64 | EXE | frei | zotero | 423691 |
| 173 | Lunacy | Icons8 | https://icons8.com/lunacy | 64 | EXE | frei | lunacy | 421323 |
| 174 | foobar2000 | Peter Pawlowski | https://www.foobar2000.org/download | 32/64 | NSIS | frei | foobar2000 | 419269 |
| 175 | Cyberduck | iterate | https://cyberduck.io/download/ | 64 | EXE | frei | cyberduck | 417824 |
| 176 | Shotcut | Meltytech | https://shotcut.org/download/ | 64 | Inno | frei | Shotcut | 408366 |
| 177 | OpenShot | OpenShot Studios | https://www.openshot.org/download/ | 32/64 | Inno | frei | OpenShot | 406553 |
| 178 | FreeCommander XE | Marek Jasinski | https://freecommander.com/en/downloads/ | 32 | ZIP/EXE | frei | freecommander | 402575 |
| 179 | VSCodium | VSCodium Team | https://vscodium.com/ | 64 | Inno | frei | vscodium.install | 398101 |
| 180 | PSPad | Jan Fiala | https://www.pspad.com/en/download.php | 32/64 | EXE | frei | pspad | 397815 |
| 181 | Lightshot | Skillbrains | https://app.prntscr.com/en/download.html | 32 | EXE | frei | lightshot.install | 397325 |
| 182 | GeForce NOW | NVIDIA | https://www.nvidia.com/en-us/geforce-now/download/ | 64 | EXE | Konto | nvidia-geforce-now | 396944 |
| 183 | RustDesk | RustDesk Team | https://rustdesk.com/ | 64 | EXE | frei | rustdesk.install | 390075 |
| 184 | Screenpresso | Learnpulse | https://www.screenpresso.com/download/ | 64 | EXE | frei | screenpresso | 388083 |
| 185 | MKVToolNix GUI | Moritz Bunkus | https://mkvtoolnix.download/downloads.html | 64 | NSIS | frei | mkvtoolnix | 364168 |
| 186 | GeoGebra Classic | GeoGebra | https://www.geogebra.org/download | 64 | EXE | frei | geogebra-classic.install | 363353 |
| 187 | Epic Games Launcher | Epic Games | https://store.epicgames.com/en-US/download | 64 | MSI | Konto | epicgameslauncher | 360699 |
| 188 | Obsidian | Dynalist | https://obsidian.md/download | 64 | NSIS | frei | obsidian | 353990 |
| 189 | Krita | KDE | https://krita.org/en/download/ | 64 | NSIS | frei | krita | 341781 |
| 190 | WeChat | Tencent | https://www.wechat.com/ | 64 | EXE | Konto | wechat | 338047 |
| 191 | mRemoteNG | mRemoteNG Team | https://mremoteng.org/downloads | 64 | MSI | frei | mRemoteNG | 336457 |
| 192 | BleachBit | Andrew Ziem | https://www.bleachbit.org/download/windows | 64 | NSIS | frei | bleachbit | 331956 |
| 193 | HWMonitor | CPUID | https://www.cpuid.com/softwares/hwmonitor.html | 32/64 | EXE | frei | hwmonitor | 317647 |
| 194 | Mp3tag | Florian Heidenreich | https://www.mp3tag.de/en/download.html | 32/64 | NSIS | frei | mp3tag | 304896 |
| 195 | FreeCAD | FreeCAD Project | https://www.freecad.org/download/ | 64 | EXE | frei | freecad | 303558 |
| 196 | ONLYOFFICE Desktop Editors | Ascensio System | https://www.onlyoffice.com/download-desktop | 64 | EXE | frei | onlyoffice | 290466 |
| 197 | Anki | Ankitects | https://apps.ankiweb.net/ | 64 | EXE | frei | anki | 151942 |
| 198 | KiCad | KiCad Team | https://www.kicad.org/download/windows/ | 64 | EXE | frei | kicad | 134349 |
| 199 | GnuCash | GnuCash Team | https://www.gnucash.org/download.phtml | 32 | Inno | frei | gnucash | 71945 |
| 200 | KMyMoney | KDE | https://kmymoney.org/windows.html | 64 | EXE | frei | kmymoney | 71195 |
