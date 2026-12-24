# Externe Gerätetreiber für anyOS auf x86-64

**Status** Entwurf für die schrittweise Umstellung. Die folgende Bestandsaufnahme bezieht sich auf den Arbeitsbaum auf Basis von `36f395bde`. Der Entwurf ändert weder den Bootpfad noch die Privilegien. Geladene Kernelmodule laufen weiterhin in Ring 0, Anwendungen und die Grafikbibliotheken in Ring 3. Ring 1 ist zurückgestellt.

Ziel ist ein Kernel ohne fest einkompilierte Zuordnung von PCI-Kennungen zu Produkt-Treibern. Jedes Treiberpaket liefert seine Regeln selbst. Ein neues kompatibles Gerät soll sich durch Installation eines Pakets und erneute Geräteprüfung bedienen lassen, ohne den Kernel neu zu übersetzen. Der Kernel lädt nur die für vorhandene Geräte benötigten Module und deren Abhängigkeiten.

**Erste Freigabe** Ein optionaler externer AC’97-Treiber soll in QEMU Ton ausgeben. Derselbe Kernel soll ohne Paket bis zum Desktop starten. Erst nach dieser Prüfung folgen Netzwerk und Grafik. Der Startdatenträger kommt zuletzt.

## Optionale PCI-Treiber im Gerätemanager

Bei einem PCI-Gerät mit fehlendem oder fehlgeschlagenem Treiber öffnet das
Downloadsymbol die Ordnerauswahl. Wähle das Paketverzeichnis mit
`Info.conf` und der darin genannten `.kdrv`-Datei. Die Anwendung prüft
die PCI-Regel, das Dateiformat und die ABI. Installation und Entfernung
benötigen ein Administratorkonto mit UID 0. Der Kernel versucht die
Aktivierung für alle passenden, bisher freien Geräte. Über den Papierkorb lässt sich ein
so installiertes Paket wieder deinstallieren. Integrierte Treiber bleiben
erhalten. Das Auswurfsymbol an einem lokalen Wechsellaufwerk betrifft alle
seine Volumes und verwendet den regulären Auswurf des Kernels.

### Sofortige Aktivierung

Bei einem neuen x86-64-Kernel mit passendem Gerätemanager und
`sysupdate` können freigegebene PCI-Zeichengeräte sofort starten.
Das ursprüngliche Installationsmedium 0.4.2786 aktiviert Treiber erst
beim Neustart. Das [erste öffentliche Paketset](https://github.com/brianmayclone/anyos/releases/tag/drivers-v0.4.2786)
bleibt unverändert.

Der Kernel benötigt `CAP_DEVICE` und UID 0. Er öffnet ausschließlich das
installierte Paket zur PCI-ID, prüft selbst den signierten Katalog und
den Inhalt beider Dateien oder gleicht bei lokaler Installation beide
Prüfsummen mit der Systemfreigabe ab. Die Prüfung und die Ausführung
verwenden dieselben eingelesenen Bytes. Der Kernel reserviert die
PCI-Funktion vor dem Start, aktualisiert HAL und DevFS und führt keine
erneute Suche über alle Treiberpakete aus.

Für die Sofortaktivierung kennzeichnet der Entwickler in `Info.conf`
mit `live=1` einen geprüften, im laufenden Betrieb initialisierbaren
Zeichengerätetreiber. Er muss KDRV 2 mit ABI 2 verwenden, genau eine
PCI-ID angeben und darf bei abgelehnter Initialisierung keine aktiven
Interrupts, DMA-Transfers oder Rückrufe zurücklassen. Ohne Kennzeichnung
oder bei `live=0` bleibt die Bootprüfung zuständig. Für einen mit 0.4.2786
versionierten Testkernel sind ausschließlich die drei bereits signierten
PCI-16550A-Treibertypen auch ohne das neue Feld zugelassen. Neuere
Pakete enthalten die Kennzeichnung.

Der Kernel ersetzt keine vorhandene Bindung. Nach einer Deinstallation
bleibt ein aktiver Treiber bis zum Neustart im Speicher. Integrierte
Treiber, Geräte mit verzögerter nativer Initialisierung, Controller für
Speicher und Netzwerke sowie Grafikkarten benötigen weiterhin ihren
eigenen Initialisierungsablauf. Ein Live-Wechsel dieser Geräteklassen
setzt eine koordinierte Übergabe ihrer Ressourcen voraus.

### Selbst entwickelte Treiber

Treiber aus anyOS Studio oder von der Befehlszeile (`anyos_module.h`) laufen
zuerst im Testsystem (`avm driver`). Danach lassen sie sich auf dem eigenen
Computer installieren, in anyOS Studio mit „Erstellen > Treiber auf diesem
Computer …“ oder im Terminal:

```
driverctl install build/meintreiber.mod
driverctl list
driverctl log meintreiber
driverctl remove meintreiber
```

Jede Installation und jedes Entfernen bestätigt ein Administrator mit seinem
Passwort, auch wenn er selbst angemeldet ist. Die Frage nennt den Treiber und
gilt nur für diese eine Änderung. Stellen kann sie nur
`/System/bin/driverctl`. Nur root selbst wird nicht gefragt.
Der Treiber startet ab dem nächsten Systemstart, nach allen Treibern von anyOS.

- Er läuft nur auf dem Stand von anyOS, für den er erstellt wurde. Bei lokal
  geänderten Kernelquellen zählt auch deren Prüfsumme. Nach einem Update muss
  er neu erstellt und installiert werden.
- `ak_pci_at` zeigt ihm keine Geräte, die anyOS bereits benutzt. Festplatten-
  und USB-Controller, Grafikkarten, Brücken und die Anschlüsse des Touchpads
  bleiben immer verborgen. Das schützt vor Versehen, nicht vor Absicht: Ein
  Treiber hat vollen Zugriff auf den Computer.
- Namen vorhandener Treiber werden abgelehnt.
- Ein neuer Treiber startet auf Probe. Die Probe endet 60 Sekunden nach der
  Anmeldung, ohne Anmeldung nach 10 Minuten, oder mit einem ordentlichen
  Ausschalten. Stürzt der Computer vorher ab oder geht der Strom weg, startet
  er beim nächsten Mal ohne die Treiber auf Probe. Sie bleiben gesperrt, bis
  sie erneut installiert werden.
- Der Absturzbildschirm und das Kernelprotokoll nennen den Treiber und die
  Stelle darin, wenn der Fehler in seinem Code auftrat.
- Meldet er beim Start einen Fehler, wird er ebenfalls gesperrt. `driverctl
  list` und anyOS Studio nennen den Grund.
- Im Textmodus des Startmenüs und bei der Installation von anyOS wird kein
  selbst entwickelter Treiber geladen.
- Was er mit `ak_log` ausgibt, zeigen `driverctl log` und die Liste in anyOS Studio,
  solange der Computer läuft. Aufgehoben werden die letzten 64 KiB aller
  selbst entwickelten Treiber zusammen.
- Ohne `ak_power` verhindert er, dass der Computer schläft. Die Liste zeigt das.

Die Dateien liegen in `/System/Drivers/dev`, nur der Kernel schreibt dort.
Der Ablauf steht in `drivers/module/trial.rs` und
`kernel/src/drivers/module/own.rs`, geprüft von `tests/drivers/own_boot.py`.

### Paketfreigabe für ein Systemabbild

Nur vorab geprüfte Pakete dürfen über den Gerätemanager installiert werden.
Der Image-Verantwortliche hinterlegt dafür in
`/System/Drivers/approved.sha256` je Paket eine Zeile aus den direkt
aneinandergehängten SHA-256-Prüfsummen von `Info.conf` und der
Treiberdatei in dieser Reihenfolge, als 128 kleine Hexziffern. Die Liste
muss aus einer vertrauenswürdigen Quelle stammen. Sie ist eine Prüfung
im Gerätemanager und keine allgemeine Signaturprüfung des Kernelladers.
Fehlt sie, bleibt die lokale Ordnerinstallation gesperrt. Das Standardabbild enthält
keine Freigabe für den Beispieltreiber.

Der [VM-Test](../tests/drivers/manager.py) baut den PCI-Beispieltreiber
und legt seine Freigabe nur auf einer privaten Testplatte ab. Er prüft
die Ablehnung eines veränderten Manifests, die Zuordnung an zwei
PCI-Geräte nach einem Neustart und die Entfernung nach einem weiteren
Neustart.

### Online-Suche und Einzelpakete

Wähle ein PCI-Gerät mit fehlendem oder fehlgeschlagenem Treiber und
klicke auf die Weltkugel. Der Gerätemanager startet `sysupdate` im
Hintergrund. Die Suche lädt den Katalog und dessen Signatur. Der Abgleich
der Hardware-IDs erfolgt lokal. Erst nach Bestätigung lädt das System das
gewählte Paket. Der Download ist anhand seines Hashwerts einem Paket
zuordenbar. Der Gerätemanager zeigt die neue Bindung nach der Installation
an oder erklärt, ob für die Aktivierung ein Neustart erforderlich ist.
Entferne ein bereits installiertes optionales Paket über den Papierkorb,
bevor du ein anderes für dieselbe PCI-ID installierst.

Die Suche unterscheidet einen fehlenden Katalog für diesen Systembuild von
einem signierten Katalog ohne Treffer. Für Entwicklungsabbilder kann die
Veröffentlichung fehlen. USB-, Bluetooth- und andere integrierte Treiber
werden weiterhin mit dem System ausgeliefert. Die Online-Suche umfasst
zunächst optionale PCI-Module für x86-64 mit KDRV 2 und ABI 2.

### Treiberkatalog veröffentlichen

Die Paketquellen können in einem eigenen Repository mit eigenen Tests und
Reviews gepflegt werden. Eine Veröffentlichung enthält nur geprüfte
Treiber. Das Beispiel `pci_identity` dient ausschließlich dem VM-Test.
Der Katalog ist an die exakte dreiteilige Versionsnummer des gebauten
`sysupdate` gebunden. Ein Paket besteht aus `Info.conf` gefolgt von der
KDRV-Datei. Der signierte Index enthält PCI-ID, SHA-256, Gesamtgröße und
Länge der Konfiguration. Unterstützt werden ein exaktes `match=VVVV:DDDD`
je Paket, höchstens 16 KiB Konfiguration und insgesamt 4 MiB je Paket.

```sh
bash scripts/driver-release.sh build "$VERSION" "$OUTPUT"
bash scripts/driver-release.sh check "$VERSION" "$OUTPUT"
# Erst nach Codeprüfung und erfolgreichen Tests auf dem Zielrelease
bash scripts/driver-release.sh sign "$VERSION" "$OUTPUT"
```

Der [Release-Build](../scripts/driver-release.sh) nimmt ausschließlich die
explizit ausgewählten Pakete auf. Er baut den Katalog vor der Signatur
erneut und verlangt eine bytegenaue Übereinstimmung. Der Signierdienst
verwendet den verschlüsselten lokalen Release-Schlüssel. In den
Veröffentlichungsordner gelangen nur Katalog, Signatur und Treiberpakete.

Die ersten drei Pakete unterstützen [virtuelle PCI-16550A-Adapter](../drivers/serial/pci16550/README.md)
mit den IDs `1b36:0002`, `1b36:0003` und `1b36:0004`. Der Test überträgt
Binärdaten in beide Richtungen auf allen sieben Anschlüssen. Physische
PCI-Karten mit anderen Kennungen bleiben bis zur Hardwareprüfung ausgenommen.

Der Signierdienst muss einen der im Systemupdate hinterlegten
RSA-3072-Schlüssel verwenden. Private Schlüssel bleiben außerhalb des
Repositories und der Paketdateien. Veröffentliche den vollständigen
Ausgabeordner als einzelne Assets unter dem GitHub-Tag
`drivers-v<VERSION>` in `brianmayclone/anyos`. Markiere diesen Release als
Vorabversion, damit die Systemaktualisierung weiterhin den regulären
Release findet. Veröffentliche pro Build einen unveränderlichen Katalog.
Für einen neuen Satz einen neuen Systembuild verwenden. Der Client führt
keinen eigenen Zähler für frühere Kataloge desselben Builds.

Ein separates Auslieferungsrepository erfordert eine neue feste
`REPO`-Adresse in [driver_update.rs](../bin/sysupdate/src/driver_update.rs)
und ein reguläres Systemupdate für die Umstellung. Auch dort gelten
dieselben Vertrauensanker. Die Katalogdatei kann keine Downloadadresse,
Installationspfade oder Skripte vorgeben.

Der [Integrationstest](../tests/drivers/updates.py) ersetzt einen
öffentlichen Schlüssel ausschließlich in seiner privaten VM-Kopie durch
einen temporären Testschlüssel. Er prüft fehlende Geräte, leere Kataloge,
fehlerhafte Signaturen, eine geänderte Auswahl sowie gekürzte und veränderte
Pakete. Zwei weitere Testpakete haben eine gültige Katalogsignatur, aber
eine unpassende Treiber-ABI oder PCI-Regel. Nach diesen Ablehnungen prüft
der Test die Installation eines passenden Pakets, die Bindung an zwei
PCI-Geräte nach dem Neustart und die Entfernung.

```sh
python3 tests/drivers/updates.py --version "$VERSION" --output build/driver-test
```

## Was bereits vorhanden ist

| Bereich | Befund im Quellcode | Konsequenz für die Migration |
|---|---|---|
| PCI | [`pci.rs`](../kernel/src/drivers/pci.rs) erfasst Bus, Gerät, Funktion, Kennungen, Klasse, Unterklasse, Programmierschnittstelle, Revision, Interrupts und BARs. [`pci_drivers.rs`](../kernel/src/drivers/pci_drivers.rs) enthält Regeln für Hersteller und Geräte sowie Klassenregeln. Mehrere Klassenregeln verzweigen weiter nach Hersteller. | Die Geräteerfassung bleibt erhalten. Auch die verschachtelten Entscheidungen für Ethernet, WLAN und Grafik müssen in die Pakete umziehen. |
| Frühe Initialisierung | [`platform.rs`](../kernel/src/boot/x86/platform.rs) initialisiert unter anderem ATA, ATAPI, SMBus, Thermik und E1000 vor der HAL-Suche. [`e1000::init`](../drivers/network/e1000/mod.rs) sucht selbst nach drei PCI-IDs. Das spätere `probe` liefert nur die HAL-Hülle. | Für jede PCI-Funktion darf genau ein Weg die Initialisierung ausführen. |
| HAL | [`probe_and_bind_all`](../kernel/src/drivers/hal.rs) wählt einen Eintrag. Nach einem Fehler aus `driver.init()` meldet die Funktion das Gerät trotzdem an. Lese-, Schreib- und Steueroperationen rufen Treiber unter der globalen HAL-Sperre auf. | Nur erfolgreiche Instanzen veröffentlichen. Lange Treiberoperationen aus der globalen Sperre nehmen. |
| Externe Pakete | [`kdrv.rs`](../kernel/src/drivers/kdrv.rs) liest `Info.conf` aus `/System/Drivers/<Kategorie>/*.ddv`. Es erkennt `match` und `match_class`, unterstützt KDRV v1 und v2 und bindet pro PCI-Funktion die erste erfolgreiche Instanz. | Der [Testtreiber](../examples/drivers/pci_identity/README.md) erkennt zwei gleichartige Geräte mit getrenntem Zustand. Bei gleicher Priorität entscheidet die Reihenfolge der Kategorien, dann der Paketpfad. |
| Bootreihenfolge | [`boot/x86/mod.rs`](../kernel/src/boot/x86/mod.rs) bindet eingebaute Treiber. Erst nach Erkennung der Partitionen, Mount und Start der asynchronen E/A ruft [`storage.rs`](../kernel/src/boot/x86/storage.rs) die externe Suche auf. `net::init()` liegt bereits davor. | Ein Treiber für das Root-Laufwerk muss vor dem ersten Plattenzugriff des Kernels im Speicher liegen. Das Netzwerk braucht eine Benachrichtigung für spät verfügbare Karten. |
| Build | Das [PCI-Beispiel](../examples/drivers/pci_identity/build.sh) baut ein externes Paket auf dem Host und unter LXE. [`add_driver`](../cmake/UserPrograms.cmake) ist weiterhin für das alte Format ausgelegt. | Für produktive Pakete bleibt die CMake-Integration mit inkrementellen Tests offen. |
| Grafik | [`libgpu`](../libs/libgpu/src/lib.rs) lädt über die GPU-Abfrage die Benutzerbibliotheken [`virgl.drv` und `svga3d.drv`](../drivers/gpu). [`GpuDriver`](../kernel/src/drivers/gpu/mod.rs) steuert das Gerät im Kernel. | Beide Schnittstellen getrennt versionieren. Die PCI-Bindung gehört zum Kernelmodul. Firmware unter `/System/Drivers/wifi` ist wiederum ein eigener Paketbestandteil. |

## Aktueller Stand der Geräteauswahl
Neue Gerätetreiber liegen nach Bus oder Geräteklasse geordnet unter [drivers/](../drivers/README.md). Die [USB-Treiber](../drivers/usb/mod.rs) werden beim Kernelbau eingebunden, damit auch beim frühen Start Tastaturen und Datenträger verfügbar sind. Externe KDRV-Pakete lädt der Kernel erst nach Zugriff auf das Dateisystem.

Beim Start liest der Kernel die lokalen `.ddv`-Pakete einmal ein. Für jede freie PCI-Funktion prüft er zuerst Hersteller und Gerät (`match=VVVV:DDDD`), danach Klasse, Unterklasse und Programmierschnittstelle (`match_class=CC:SS:PP`), zuletzt die allgemeine Klasse (`match_class=CC:SS`). Bei einer Ablehnung kommt der nächste Kandidat zum Zug. Ein fehlgeschlagener externer Treiber entfernt eine bisher unbekannte Gerätekennung nicht mehr aus der Liste. Die Liste enthält nur Kennungen ohne passenden Eintrag in der eingebauten PCI-Tabelle. Sie dient als Hinweis und kann auch bei defekten eingebauten Treibern leer sein.

**Einstellungen → Geräte** zeigt die fehlenden PCI-Kennungen und die USB-Schnittstellen. Der USB-Bereich aktualisiert sich beim Anstecken und Entfernen, ohne die Eingaben im Druckerformular zu ersetzen. Der [Klassentreiber](../drivers/usb/class.rs) ordnet jede Standardschnittstelle einzeln zu. Eine Anzeige wie UAS oder USB-Video beschreibt den Gerätetyp. Ob der Transport unterstützt wird, hängt vom jeweiligen Treiber ab.

Der [xHCI-Test](../tests/drivers/xhci.py) prüft Tastatur, Maus, Tablet und zwei nacheinander angeschlossene leere USB-Datenträger am selben Port. Er prüft keine offenen Dateien, Schreibvorgänge beim Abziehen oder SATA- und NVMe-Wechsel. Die [Energieverwaltung](../tests/power/README.md) beschreibt die unterstützten ACPI-Methoden.

## Geplanter Ausbau des Paketkatalogs

Ein Paket besteht weiterhin aus einem Verzeichnis mit `Info.conf`, einem KDRV-Abbild und optionaler Firmware. Das Manifest ist die einzige Quelle für Gerätezuordnungen. Für `schema=2` sind `arch=x86_64` und die Aufruf-ABI erforderlich. Der Loader unterstützt `abi=1.0` und `abi=2.0`. Bei einem Widerspruch zum Binärkopf überspringt er das Paket vor der Speicherzuordnung und versucht den nächsten Kandidaten. Ältere Manifeste ohne Versionsangaben verwenden weiterhin die ABI aus dem Binärkopf. Das Feld `id` ist für den Paketindex vorgesehen.

```ini
schema=2
id=anyos.audio.ac97
type=audio
arch=x86_64
abi=2.0
exec=ac97
match=8086:2415
```

Die Kennung wurde hier mit `query-pci` in QEMU 10.2.1 auf `q35` mit `-device AC97,audiodev=audio0 -audiodev none,id=audio0` geprüft. Die heutige Klassenregel `04:01` umfasst weitere Audiocontroller. Sie entfällt für den Piloten. Jede weitere Regel ist eine Alternative. Innerhalb einer Regel gelten alle Bedingungen gemeinsam. Für den Umzug der heutigen Verzweigungen kommen Felder für Hersteller plus Klasse, Programmierschnittstelle, Revisionsbereich und bei Bedarf Subsystem hinzu. Subsystem-IDs müssen dafür im passenden PCI-Header ausgelesen werden. Ein Busteilnehmer ohne diese Angaben erfüllt eine entsprechende Regel nicht.

1. Beim Erzeugen des Images und bei Paketänderungen prüft ein gemeinsamer Parser die Manifeste. Er erstellt einen austauschbaren Index aus Paket-ID, Version, Regeln, Abhängigkeiten, Dateinamen und Prüfsummen. Eine fehlende oder veraltete Indexdatei lässt sich aus den installierten, zugelassenen Paketen neu erstellen. Der Kernel enthält keine Kopie dieses Produktkatalogs.
2. Beim Start, bei einem neuen Gerät oder bei der Installation eines Pakets erstellt der Kernel eine Kandidatenliste. Er vergleicht exakte Geräte- und Subsystemtreffer vor exakten Gerätetreffern, danach Hersteller mit Klasse und zuletzt generische Klassen. Innerhalb einer Stufe zählen zusätzliche passende Bedingungen, dann eine explizite Systempräferenz. Bei verbleibendem Gleichstand protokolliert der Kernel beide Kandidaten und lässt die Funktion frei. Ein benötigtes Bootgerät löst in diesem Fall die Wiederherstellung aus.
3. Der Kernel löst Abhängigkeiten vor dem Laden auf, erkennt fehlende Pakete und Zyklen und lädt jede Modulversion höchstens einmal. Er prüft Abbild und Manifest zusammen gegen die freigegebene Paketgeneration. Ein Hash allein belegt nur die Übereinstimmung. Für produktive Ring-0-Pakete ist eine vom System verwaltete Vertrauensquelle erforderlich. Die Entscheidung erfolgt vor dem ersten Aufruf des Moduls.
4. Eine neue Indexgeneration stößt die Prüfung bisher freier Funktionen an. Ein bereits gebundenes Gerät behält seine Instanz. Ein Paketwechsel für aktive Geräte wird zunächst beim nächsten Start wirksam. Der Geräteindex wird im Betrieb aus Erkennung und Paketdaten aufgebaut. Eine Festplatte mit aktualisierten Paketen kann deshalb denselben unveränderten Kernel weiterverwenden.

## Laden und Binden

### KDRV und Treiber-ABI

Das bestehende [Kernel-Target](../x86_64-anyos.json) verwendet standardmäßig statische Adressierung. KDRV v1 setzt die richtige Ladeadresse bereits beim Linken voraus. Der Loader verwirft Exportzeiger, die außerhalb des geladenen Moduls liegen.

Das [PCI-Beispiel mit KDRV v2](../examples/drivers/pci_identity/README.md) verwendet positionsunabhängigen x86-64-Code mit deaktivierter Red Zone und denselben Registerkonventionen wie der Kernel. [`anyelf kdrv --relative-exports`](../buildsystem/anyelf/src/convert.c) prüft die sechs verschiebbaren Exportzeiger. Mit `--abi 2` erzeugt der Konverter eine Datei mit der erweiterten [Aufruf-ABI](../kernel/src/drivers/kdrv/abi.rs). Sie verlangt Format 2. Die Tabelle enthält den bisherigen Präfix mit Versionswert 2, gefolgt von Tabellengröße, Nebenversion, Funktionsmerkmalen, monotoner Uhr und der Zuweisung einer genullten DMA32-Seite. Der Aufrufer gibt sie nach Ende der Gerätenutzung über `free_frame` zurück. Diese Schnittstelle stellt keine IOMMU-Isolation bereit. Ohne Versionsoption erzeugt anyelf weiterhin ABI 1. Das alte Dateiformat bleibt lesbar, solange anyrc und der ältere Python-Konverter es erzeugen. Der zweite Konverter [`to_kdrv`](../libs/anyrc/src/linker/anyos.rs) braucht denselben Formatvertrag oder eine ausdrückliche Fehlermeldung für v2.

Der [Loader](../kernel/src/drivers/kdrv/image.rs) prüft Format, ABI, Dateilänge, Ausrichtung, Exporttabelle und Zielbereiche. Die Architekturprüfung erfolgt beim Konvertieren auf dem Build-Rechner. Der Loader befüllt die Seiten vor dem Einblenden, nullt die BSS-Seiten und gibt Modulrahmen und Adressbereich bei einem Fehler zurück. Der [Gasttest](../tests/drivers/run.py) lädt dasselbe Modul an zwei Adressen und prüft das Lesen über DevFS. Eine allgemeine Kontrolle der vom Treiber selbst beanspruchten Ressourcen steht aus.

Die Laufzeitschnittstelle verwendet `extern "C"`, feste Integerbreiten, explizite Längen und undurchsichtige Handles. Rust-Traits wie `GpuDriver`, `NetworkDriver` und `AudioDriver` bleiben hinter Adaptern auf Kernelseite. Für neue unabhängige Tabellen sind Hauptversion, Nebenversion, Länge und Funktionsmerkmale vorgesehen. Abweichende Hauptversionen oder fehlende Pflichtfunktionen verhindern die Bindung. Neue optionale Felder werden am Ende angefügt und nur nach Längenprüfung verwendet. KDRV v1 erhält keine stillschweigende Umdeutung als v2.

### Eine Instanz pro Gerätefunktion

```text
frei → reserviert → geprüft → gestartet → veröffentlicht → stillgelegt → frei
```

- Die Registrierung reserviert Segment, Bus, Gerät und Funktion zusammen mit einer Generation. Der heutige Scanner liefert Bus, Gerät und Funktion für Segment 0. Gleichzeitig eintreffende Prüfaufträge werden zusammengefasst. PCI-Konfigurationszugriffe über das gemeinsame Adress- und Datenportpaar müssen für parallele Aufrufer serialisiert werden.
- `probe` prüft die Eignung ohne dauerhafte Änderung. `start` erzeugt einen Instanzkontext. Jede Operation erhält ihn zurück. Erst nach Erfolg werden Fachschnittstelle und HAL-Gerätepfad gemeinsam sichtbar. Danach folgt genau ein Ereignis `EVT_DEVICE_ATTACHED`. Der Pfad wird unter der Registrierungssperre eindeutig vergeben.
- Ein abgelehnter Kandidat gibt die nächste passende Regel frei. Fehlende Firmware führt zu einer gezielten Wiederholung nach ihrer Bereitstellung. Bei Fehlern nach Beginn der Initialisierung folgen `quiesce` und `stop`. Erst nach bestätigtem Rücksetzen darf ein anderer Treiber das Gerät übernehmen. Andernfalls bleibt es gesperrt und die Diagnose nennt Gerät, Paket, Phase und Fehler.
- Der Kernel verwaltet pro Instanz BAR-Bereiche, Portbereiche, DMA-Puffer und Interruptregistrierungen. Dafür erhalten [IRQ](../kernel/src/arch/x86/irq.rs) und [MSI](../kernel/src/drivers/pci_msi.rs) einzeln entfernbare Registrierungen. Ein gemeinsamer MMIO-Allocator berücksichtigt die festen Fenster der Übergangszeit, darunter [xHCI](../drivers/usb/xhci.rs). Die Schnittstelle unterscheidet CPU-Adresse und DMA-Adresse und berücksichtigt 32-Bit-Geräte auch bei viel RAM.
- Die Registrierung hält Sperren nur für Zustandswechsel und das Erwerben einer Referenz. Aufrufe von Modulen, Dateizugriffe und Warten auf Hardware erfolgen außerhalb. Beim Entfernen zuerst neue Aufträge sperren, laufende E/A abschließen oder abbrechen, DMA stoppen und Interrupts synchronisieren. Erst nach Ablauf aller Referenzen dürfen Instanzdaten freigegeben werden. In der ersten Ausbaustufe bleibt erfolgreich geladener Modulcode bis zum Neustart im Speicher.

**Grenze der Stabilitätsgewinne** Die Umstellung verhindert Doppelbindungen und erlaubt eine kontrollierte Rücknahme fehlgeschlagener Initialisierungen. Ein fehlerhaftes Modul in Ring 0 kann weiterhin das ganze System beeinträchtigen. Ein Timeout allein beendet keinen hängenden Kernel-Callback. Bei unklarer Geräteaktivität bleiben die betroffenen Ressourcen reserviert. Für schwere Fehler braucht es einen Neustart mit der zuletzt funktionierenden Paketgeneration.

## Start ohne Abhängigkeit vom Root-Dateisystem

Im Kernel bleiben zunächst CPU-Initialisierung, Speicherverwaltung, Timer, Interruptvermittlung, Scheduler, PCI-Erfassung, Modulverwaltung, serielle Diagnose und eine einfache Ausgabe auf dem Firmware-Framebuffer. Der erste Umbau behält den vorhandenen Partitions- und Dateisystemcode. Produkt-Treiber für Massenspeicher bleiben übergangsweise eingebaut, bis der folgende Startweg mit einer Rückfalloption funktioniert.

1. **Startarchiv erzeugen.** Der Imagebau legt für das gewählte Systemprofil die benötigten `.ddv`-Pakete mit Abhängigkeiten, Firmware und Manifesten in ein separates `bootdrv.bin`. Ein universelles Installationsimage enthält mehrere mögliche Controller. Nur passende Treiber werden gestartet. Der Inhalt wird aus denselben Paketen wie der spätere Systemkatalog abgeleitet.
2. **Beide Bootloader erweitern.** [UEFI](../bootloader/uefi/src/main.rs) liest das Archiv vom selben Volume wie den Kernel vor `ExitBootServices`. [BIOS Stage 2](../bootloader/stage2/stage2.asm) liest es über den vorhandenen exFAT-Weg. Für das CD-Abbild braucht der separate Sektorpfad eine eigene Lage- und Längenangabe. [`mkimage`](../buildsystem/mkimage/src/) muss Größe der EFI-Systempartition, BIOS-Einzel- und Doppelpartition sowie ISO mit dem zusätzlichen Archiv berechnen.
3. **Speicherübergabe versionieren.** [`BootInfo`](../kernel/src/boot_info.rs) erhält eine gekennzeichnete Erweiterung mit Länge, physischer Basis, Archivgröße und Generation. Beide Loader setzen die Felder explizit. Der Kernel erkennt alte Loader ohne Erweiterung. Den Bereich außerhalb von Kernel einschließlich BSS, Start-Stack und Seitentabellen wählen und vor Freigabe der nutzbaren RAM-Bereiche reservieren. Tests prüfen dieselben Offsets in Assembler und Rust.
4. **Früh binden.** Nach Scheduler- und IRQ-Initialisierung, vor `detect_and_register_root_partition`, liest dieselbe Geräteverwaltung nur den Speicherkatalog. Der Kernel wählt die Root-Partition über eine überprüfbare Laufwerks- und Partitionskennung aus dem Bootprofil. Die Reihenfolge abgeschlossener Treiberstarts darf dieses Ziel nicht ändern. Der Controller für Root und aktive Swap-Bereiche bleibt für die Dauer der Verwendung gebunden.
5. **Nach dem Mount ergänzen.** Der Systemkatalog ergänzt die noch freien Geräte. Gleichnamige geladene Module werden anhand von ID und Generation erkannt. Erst wenn keine Instanz mehr Daten aus dem Startarchiv verwendet, wird sein Speicher freigegeben.
6. **Wiederherstellung testen.** Kernel und Archiv bilden je Generation eine Einheit. Updates installieren zunächst eine zweite Generation. Erst ein erfolgreicher Start bis zum Root-Mount und zum vorgesehenen Systemdienst bestätigt sie. Fehlt das Archiv oder der notwendige Treiber, bietet der Bootloader beim Wiederanlauf die bisherige funktionierende Kombination an. Optionale Pakete dürfen ausbleiben. Bei uneindeutiger Root-Auswahl bleiben Datenträger unverändert und die serielle Konsole meldet die Ursache.

## Reihenfolge und Abnahme

| Schritt | Änderung | Nachweis vor dem nächsten Schritt |
|---|---|---|
| 1. Erkennung | Bestehende Regeln inklusive Herstellerverzweigungen durch Tests erfassen. Den neuen Matcher zunächst ohne Hardwarezugriff parallel vergleichen. Eingebaute Treiber nur für die Übergangszeit als Kandidaten führen. | Alte und neue Auswahl auf protokollierten PCI-Inventaren vergleichen. Abweichungen einzeln begründen. Doppelte Manifeste, gleiche Geräte an zwei Adressen, konkurrierende Rescans, fehlende Firmware und Versionsfehler prüfen. |
| 2. Modulpipeline | Paket unter `drivers/audio/ac97` aufbauen, `add_driver` aktivieren. Manifest und Binärdatei als Build-Ausgaben erfassen. Das Testimage enthält genau eine ausführbare Implementierung für AC’97. | Im sauberen und inkrementellen Build Manifest ändern oder Paket entfernen. Den Index prüfen und belegen, dass die Kerneldatei identisch bleibt. Fehler an jedem Reservierungsschritt injizieren und danach freie Ressourcen zählen. |
| 3. Audio | [AC’97](../kernel/src/drivers/audio/ac97.rs) auf Instanzkontext, zugeteilte Portbereiche, DMA und IRQ umstellen. Den [Audio-Dienst](../kernel/src/drivers/audio/mod.rs) über einen Adapter anbinden. | QEMU mit und ohne Paket und mit zwei Controllern starten. PCM aus dem Gast in eine WAV-Datei ausgeben und Signal, Dauer und Abschlussinterrupt prüfen. Ausfall der zweiten Instanz darf die erste nicht unterbrechen. |
| 4. Netzwerk | [`network::register`](../kernel/src/drivers/network/mod.rs) ersetzt heute die primäre Karte. Gerätebestand und Auswahl der primären Karte trennen. E1000 und VirtIO-Net auf einheitliche Bindung und geordnete [RX-Übergabe](../kernel/src/net/primary_rx.rs) umstellen. WLAN nach Firmware-Verfügbarkeit prüfen. | Späte Erstregistrierung startet die Netzwerkdienste genau einmal. [Downloadtests](../tests/network/README.md) für beide Modelle mit Bytevergleich und null neuen TCP-Lücken wiederholen. Zweite Karte hinzufügen, ohne die erste zu deaktivieren. |
| 5. Grafik | Die 2D- und 3D-Gerätefunktionen des Kernels hinter dem vorhandenen Grafikvertrag anbieten. Boot-Framebuffer bis zur bestätigten Modusübernahme erhalten. [`Device2d`](../libs/libgpu/src/device.rs) entscheidet weiter anhand der Fähigkeiten und des Pixeltests. | Fehlendes Modul, fehlende `.drv`, abgebrochener Moduswechsel, CPU-Ausgabe und [VirGL](../tests/graphics/virgl.md) prüfen. Compositor und zwei GL-Prozesse parallel starten und unabhängig beenden. Pixelabweichung, Bildzeiten und CPU-Zeit messen. |
| 6. Weitere Busse | USB-Hostcontroller über PCI binden. Die [Auswahl der USB-Klassentreiber](../drivers/usb/mod.rs) auf Interface-Regeln pro Paket umstellen. Sensoren, SMBus, Eingabe, Virtualisierungsgeräte und weitere optionale Treiber folgen. | An- und Abstecken sowie Fehlstarts bei laufender E/A prüfen. Für USB-Boot auch Hostcontroller, Hub und Massenspeicher ins Startarchiv aufnehmen. |
| 7. Startlaufwerk | [`StorageBackend`](../kernel/src/drivers/storage/mod.rs) und direkte Zugriffe auf AHCI/ATA in der Root-Erkennung durch Operationen je Laufwerk ersetzen. Kapazität, Lesen, Schreiben, Flush und Fehlerstatus durchreichen. Zuerst eine zweite Platte, danach das Startlaufwerk über das Archiv betreiben. | AHCI, NVMe, IDE und unterstützte SCSI-Konfigurationen unter UEFI und BIOS prüfen. Zwei Platten in umgekehrter Reihenfolge, Archivfehler, Neustart nach Schreiblast, [Swap-Wiederherstellung und LXE-Selbstbau](../tests/compat/README.md) einschließen. |
| 8. Abschluss | `PCI_DRIVER_TABLE`, produktbezogene Sonderaufrufe und überflüssige eingebaute Module entfernen. Für jeden verbleibenden Treiber im Kernel die unverzichtbare frühe Funktion dokumentieren. | Ein Testpaket für eine neue Gerätekennung auf unverändertem Kernel installieren. Beim Rescan muss genau die passende Funktion aktiv werden. Ohne passende Hardware darf kein Modulcode geladen werden. |

Jeder Schritt vergleicht dasselbe VM-Profil mit der bisherigen Version. Zu protokollieren sind Paketgeneration, PCI-Adresse, gewinnende Regel, Startzeit bis Root und Desktop, belegte Seiten, Interrupts, DMA-Puffer und Fehlergrund. Die Prüfung umfasst Ein- und Mehrkernbetrieb sowie die vorhandenen [64-CPU- und NUMA-Tests](../tests/smp64.py). Aussagen über physische Geräte erfordern einen separaten Lauf auf der jeweiligen Hardware.
