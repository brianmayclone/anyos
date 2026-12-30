# Einmalige i915-Wahl auf x86-64 (#2555)

Der Geräte-Manager bietet den Test nur bei genau einer Intel-Anzeigefunktion
mit Kennung 8086:9B41 und Funktion 0 an. Das ist die Grenze dieser Probe.
Sie liefert keine Aussage über reale Karten. Die Auswahl im UEFI-Menü
bleibt unabhängig davon verfügbar.

## Ablauf

1. Unter Grafikkarten das Gerät auswählen und „Intel-Treiber einmal testen“ bestätigen.
   Bleibt der Bildschirm dunkel, schalten Sie das Gerät aus und wieder ein.
   Danach gilt wieder die normale Treiberauswahl.
2. Vor dem Neustart kann man den Test an der Karte oder in der Gruppe
   „Grafikkarten“ absagen. Die Absage gilt nur für die angezeigte Vormerkung.
3. Beim Start hat die ausdrückliche Auswahl im Bootmenü Vorrang.
   Auf einem dauerhaften System muss die Vormerkung vor dem Versuch
   vollständig gelöscht und die Löschung bestätigt sein. Ein Besuch,
   eine andere Grafikwahl oder ein geändertes Modul verwirft den Versuch.
   Setup und temporäre Systeme ändern die Vormerkung nicht.
4. „Läuft, nur für diesen Start“ steht am Gerät, wenn der Desktop über i915
   läuft. Sonst steht dort „Nicht aktiv“, und das Systemprotokoll
   nennt den Grund. Bis 0.6.8798 stand in beiden Fällen „Test für diesen Start“.
   Beim folgenden Neustart gilt wieder die normale Wahl.

Mit `driverctl i915-status` die Adresse und gegebenenfalls die Nummer prüfen.
`driverctl i915-test BUS SLOT FUNCTION` plant den Versuch,
`driverctl i915-cancel BUS SLOT FUNCTION NUMBER` sagt ihn ab.
Die Argumente sind dezimal. Für beide Änderungen gilt die bestehende
Administratorfreigabe. Bei einem Schreibfehler den Status vor dem Neustart
erneut prüfen. Scheitert auch die Rücknahme, kann die Wahl erhalten bleiben.

## Dauerhaft benutzen

Zeigt i915 nach dem Einmaltest den Desktop, bietet dieselbe Schaltfläche
„Intel-Treiber dauerhaft benutzen“ an (`driverctl i915-always on`). In
anderen Starts geht das nicht. So hat genau diese Karte mit genau diesem
Modul wenigstens einmal ein Bild gezeigt.

- Jeder Versuch steht auf der Platte, bevor das Modul geladen wird. Lässt sich
  das nicht sichern, startet i915 nicht.
- Als gelungen gilt ein Start 60 s nach einer Anmeldung am Bildschirm, wenn i915
  den Desktop zeigt und die Karte nicht ausgefallen ist. Nach der Anmeldung
  genügt auch ein geordnetes Herunterfahren. Eine Anmeldung über SSH, FTP oder RDP
  zählt nicht. Fernsteuerung über VNC kann der Kernel davon nicht unterscheiden.
- Sonst schaltet der nächste Start i915 ab und nimmt das Bild der Firmware. Das gilt
  auch, wenn jemand am Anmeldebildschirm ausschaltet, ohne sich anzumelden.
- Eine andere Karte oder ein anderes Modul, etwa nach einem Update, schaltet
  ebenfalls ab. Danach sind Einmaltest und Einschalten zu wiederholen.
- „Without added drivers“ und jede Grafikwahl im Startmenü gehen vor und ändern
  die Einstellung nicht.
- Stürzt der Computer erst später ab, bleibt i915 eingeschaltet.

Ausschalten: dieselbe Schaltfläche oder `driverctl i915-always off`.
`driverctl i915-always status` nennt den Stand und den Grund einer Abschaltung.

Der [Regeltest](../drivers/graphics_lasting.rs) läuft auf dem Entwicklungsrechner.
Am 29.12.2026 lief dies am Modell `8086:9B41` in einer VM, je Fehlerfall auf einer
eigenen Kopie der Platte:

| Fall | Nachgestellt durch | Nächster Start |
| --- | --- | --- |
| Absturz | VM beendet, während i915 lud | Bild der Firmware, Grund genannt |
| Hänger | Karte antwortet nicht mehr, nach 25 s ausgeschaltet | ebenso |
| Dunkler Schirm | niemand meldet sich an, VM am Anmeldebild hart beendet | ebenso |
| Kein Bild über i915 | kein Bildschirm am Modell, trotzdem angemeldet | ebenso |
| „Without added drivers“ | Wahl im Startmenü | Einstellung unverändert |
| Gelungener Start | 60 s nach der Anmeldung, einmal kurz und geordnet beendet | wieder i915 |
| Ausgeschaltet | `driverctl i915-always off` | Bild der Firmware |

Auf einem echten Gerät ist das Dauerhafte noch nicht gelaufen.

## Erster Lauf auf einem echten Gerät

Am 29.12.2026 startete i915 auf einem ThinkPad P15s Gen 1 (`8086:9B41`)
mit der veröffentlichten Version 0.6.8798 über die Wahl im Geräte-Manager.
Das Protokoll nannte nach 0,8 s den Desktop mit 1920 × 1080 und 9 Größen,
nach 2,5 s die geprüfte Kopie durch die Karte und nach 428 s insgesamt
4096 Kopien mit 8657 MiB. `i915/kbl_dmc_ver1_04.bin` fehlte, deshalb blieb
die Energieverwaltung zur Laufzeit aus. Nicht geprüft: 3D, Helligkeit,
zweiter Bildschirm, Ruhezustand und Dauerbetrieb.

Der Geräte-Manager nannte trotzdem „Intel firmware display“ als Treiber
und zeigte die Diagnose der eingebauten 2D-Beschleunigung. Danach wurde
beides korrigiert.

Am Modell `8086:9B41` in einer VM (0.6.8916 mit diesen Änderungen) nannten
Geräteliste und Geräte-Manager nach dem einmaligen Test „Intel graphics
driver (i915)“. Mit der [mitgelieferten Datei](../../drivers/gpu/intel/linux/firmware.sha256)
meldete i915 „Finished loading DMC firmware“ (v1.4). Ohne sie lief der
Desktop im vorherigen Durchgang ebenso. Ob sie am echten Gerät Strom spart,
ist nicht gemessen.

## Modellprüfung auf dem Entwicklungsrechner

[Die fünf Tests](../drivers/graphics_trial.rs) prüfen die eindeutige Auswahl,
das Löschen vor dem Versuch, den Vorrang der Startoptionen, die Bindung an
Adresse, Revision, beide Geräte- und Subsystemkennungen sowie die Moduldatei
und die Absage nach einem Gerätewechsel. Eine alte Absage darf eine neue
Vormerkung für dieselbe Adresse nicht löschen. Der Test ersetzt den
Speicherzugriff durch Rückgabewerte. Er prüft keine Stromunterbrechung.

## Erster Gastlauf mit zwei Modellen

Die x86-64-VM verwendete die gemeinsame Basis `22acbee0c433` und einen
privaten Kernel, Geräte-Manager und driverctl aus dem Prüfstand 0.6.8101.
Das [Intel-Grafikmodell](../drivers/intel_gpu.py) lief ohne angeschlossenen
Monitor. Die Ausgabe des Desktops blieb auf der virtuellen VGA-Karte.

| PCI-Adresse | Modell | Beobachtung |
| --- | --- | --- |
| `01:00.0` | Intel UHD Graphics `8086:9B41`, Revision 02, Subsystem `17AA:22B1` | `driverctl i915-status` meldete `i915 available 1 0 0`. |
| `02:00.0` | Intel AX201 `8086:02F0`, Subsystem `8086:0074` | Der Geräte-Manager führte das WLAN-Modell unter Netzwerkadapter auf. |

Das Angebot belegt weder den Modulstart noch die Bildausgabe über i915.
Das AX201-Modell dient allein der Bedienprüfung. Es gab keinen Funkversuch.

## Vormerkung und zwei Neustarts

Drei Kaltstarts derselben privaten Überlagerung mit dem genannten
Gerätepaar und Kernel 0.6.8101. Der Aufruf erfolgte als Administrator.

1. `driverctl i915-test 1 0 0` legte eine Vormerkung an. Nach ihrer Absage
   und erneuter Planung wies driverctl die alte Nummer mit Status 1 ab.
   Die neue Nummer blieb unverändert vorgemerkt.
2. Beim Neustart meldete exFAT für `i915-once` vor der lokalen Auswahl
   0 Byte und eine bestätigte Speicherung. i915 1.6.0 initialisierte
   `01:00.0`, der Modulstart lieferte 0 und driverctl meldete `selected`.
   Ohne DMC-Firmware blieb die Energieverwaltung zur Laufzeit aus.
   Ohne Monitor am Modell lieferte i915 kein Desktopbild. Bochs/QEMU VGA
   übernahm die Ausgabe.
3. Der nächste Start erreichte den Desktop auf VGA ohne erneuten lokalen
   Versuch. Die Abfrage ergab wieder `available`.

Die Überlagerung verwendete den QEMU-Schreibcache der Kompatibilitätstests.
Der Lauf belegt das Verhalten über Gastneustarts. Das Verhalten bei
Stromausfall auf dem Host wurde nicht geprüft.

## Kernelvarianten

Die Gastprobe und KUnit liefen ohne Fernhilfe. KUnit meldete 3907 Prüfungen
in den Modultests und 670 in der Integration ohne Fehler. Ein getrennter
Kernelbau mit `ANYOS_DRIVER_ASSISTANCE=ON` und `ANYOS_VISIT_DRIVERS=OFF`
gelang ebenfalls. Einen aktiven Besuch prüfte nur das Entscheidungsmodell
auf dem Entwicklungsrechner.

## Gemeinsame Aktualisierung mit NVMe (#2551, #2555)

Auf der Gastbasis `22acbee0c433` mit Kernel und Geräte-Manager 0.6.8196
aus `1259bb8ddf` blieb die Vormerkung für das Intel-Modell `8086:9B41`
an `01:00.0` nach dem Aktualisieren bestehen. Im selben Fenster zeigte
die Suche nach „NVMe 0“ für die QEMU-Systemplatte (`1B36:0010` an
`00:03.0`) zuerst und nach drei Aktualisierungen mit je 12 Sekunden
Pause den festen Modellwert 49,9 °C. Nach dem Wechsel zurück zu
„Intel UHD Graphics“ stand die Vormerkung weiterhin auf „Geplant“.
Nach Absage und erneuter Aktualisierung meldete driverctl wieder
`available`. Die Datei wechselte von 56 auf 0 Byte. Die Prüfung
betrifft die Anzeige und die Auswahl im Gast bei 1024 × 768, Deutsch,
hell, 100 %. Sie belegt keine Temperaturänderung und keinen i915-Start.

## Gerätewechsel im Anzeigemodell

Eine separate Hostprobe prüfte die Auswahl und die Namensanzeige aus
`graphics.rs` mit einer nachgebildeten Geräteliste. An `01:00.0` erhielt
die Grafikkarte `8086:9B41` den Testeintrag. Bei `8086:191B` oder
`1002:9B41` an derselben Adresse, anderer Klasse oder anderer Adresse
blieb der Eintrag am Gerät aus. Über die Gruppe blieb die Absage mit
„Intel i915 · PCI 01:00.0“ auch bei leerer Liste wählbar. Die Probe
führte weder eine Absage im Kernel noch einen physischen Wechsel aus.

## Vorprobe des Dialogs mit Geräte-Manager 0.6.8197

Auf der Basis `22acbee0c433` mit Kernel 0.6.8196 und den Modellen
für Intel-Grafik und AX201 schlug die Gastprüfung bei 100 % fehl.
Nach dem Vormerken meldete der Kernel im hellen Durchgang einen
`SPIN TIMEOUT` bei `network::PRIMARY_WIFI` (175 ms), im dunklen bei
`network::NET` (181 ms). Beide Male war driverctl mit Status 0 beendet.
Die Absage gelang jeweils, die Datei wechselte von 56 auf 0 Byte und
driverctl meldete wieder `available`. Die Ursache der Wartezeiten ist offen.

Mit der zusätzlichen Geräteprüfung in der Anzeige und demselben Kernel
traten beide Zeitüberschreitungen bei `network::PRIMARY_WIFI` (179 und
175 ms) bereits vor dem ersten Start von driverctl auf. Bei 1024 × 768
und 100 % zeigte der deutsche Dialog in beiden Farbschemata „Intel UHD
Graphics“ und den vollständigen zweizeiligen Hinweis. Beide Vormerkungen
und Absagen gelangen (je 56 auf 0 Byte). Auch dieser Gastlauf scheiterte
an der Prüfung des Kernelprotokolls.

Im Kontrolllauf mit denselben Modellen wurden die Dialoge in beiden
Farbschemata abgebrochen. Nach dem Wechsel zur Grafikgruppe wurde für
den nächsten Dialog erneut die Karte gewählt, da ohne Vormerkung keine
Gruppenabsage angeboten wird. Beide Statusabfragen ergaben `available`.
Das Protokoll enthielt weder Schreibmeldungen für `i915-once` noch
Zeitüberschreitungen der Sperren.

Ein zweiter Kontrolllauf wiederholte den Filterwechsel zu „NVMe 0“ und
zurück mit dem Geräte-Manager 0.6.8197 und demselben Kernel. Ohne
Vormerkung zeigte der Sensor zuerst und nach drei Aktualisierungen im
Abstand von je 12 Sekunden jeweils 49,9 °C. Die Grafikansicht bot den
Test weiter an. Auch hier gab es keine Schreibmeldung für `i915-once`
und keine Zeitüberschreitung. Die beiden Kontrollläufe klären die
Ursache der früheren Meldungen nicht.

Bei 1440 × 960 über VirtIO blieben Gerätename, beide Hinweiszeilen und
Schaltflächen im hellen und dunklen Modus bei 150 und 200 % sichtbar.
Alle vier Vormerkungen und Absagen gelangen. Nach jeder Absage meldete
driverctl `available`. Die Gastdiagnose schlug erneut fehl. Nach dem
Wechsel auf 200 % hell und vor dem erneuten Öffnen des Geräte-Managers
meldete der Kernel einmal 214 ms Wartezeit auf `network::PRIMARY_WIFI`.

### Kontrolllauf bei 150 und 200 % ohne Vormerkung (#2563)

Mit demselben Kernel 0.6.8196 und Geräte-Manager 0.6.8197 wurden die
Dialoge bei 1440 × 960 in der Reihenfolge 150 % hell, 150 % dunkel,
200 % dunkel und 200 % hell abgebrochen. Alle vier Statusabfragen
meldeten `available`. Im seriellen Protokoll fehlten Schreibmeldungen
für `i915-once`. Im zweiten Durchgang meldete der Kernel nach dem
Öffnen des Geräte-Managers und vor der Statusabfrage einen
`SPIN TIMEOUT` bei `network::PRIMARY_WIFI` (202 ms). Die Gastprüfung
schlug damit auch ohne Vormerkung fehl. Die beiden erfolgreichen
Kontrollläufe bei 100 % lassen sich nicht auf alle Skalierungen
übertragen. Ein Einfluss der Skalierung ist damit nicht nachgewiesen.

### Vergleich mit dem Release-Kernel bei 100 % (#2563)

Am 29.12.2026 starteten vier Gäste nacheinander auf der Basis
`22acbee0c433` mit jeweils eigener Überlagerung, vier vCPUs, 4096 MiB,
SATA, VGA und den PCI-Modellen 8086:9B41 und 8086:02F0. Nur der Kernel
wechselte zwischen dem unveränderten Release 0.6.7867 und 0.6.8196
aus `1259bb8ddf`. Geräte-Manager 0.6.8197 und driverctl 0.6.8196
blieben gleich. Das ist kein Test eines vollständigen älteren Systems.

Bei 1024 × 768 lief der deutsche Geräte-Manager erst hell, dann dunkel.
Nach dem Gerätewechsel und der Aktualisierung der Grafikansicht folgten
der Filter `ax201`, drei Aktualisierungen mit jeweils zwölf Sekunden Pause
und die Rückkehr über `intel uhd` mit erneuter Aktualisierung. Es gab
keine Vormerkung. Die anschließende Leseprobe `driverctl i915-status`
ergab auf 0.6.7867 jeweils −22, weil dort die Einmalwahl fehlt.
Auf 0.6.8196 meldete sie jeweils `available` für 01:00.0.

Die Queue erlaubte sieben Plätze. Die Belegung schließt den eigenen
Lauf ein und beruht auf je 13 Stichproben der Dateisperren. QEMU und
alle vier vCPU-Threads liefen bei der Prioritätsprüfung mit nice 0.
Die Werte je vCPU sind die Differenzen des zweiten Zählers in
`/proc/PID/task/TID/schedstat` zwischen erster und letzter Probe in ms.
Die Zuordnung erfolgte über QMP und die LAPIC-IDs im Gast.

| Start (MEZ) | Kernel | Plätze belegt | vCPU 0 | vCPU 1 | vCPU 2 | vCPU 3 | SPIN TIMEOUT |
|---|---|---|---:|---:|---:|---:|---:|
| 00:04:25 | 0.6.7867 | 6–7 | 1729,99 | 807,69 | 698,40 | 622,07 | 0 |
| 00:07:18 | 0.6.8196 | 6–7 | 679,30 | 279,14 | 332,75 | 232,41 | 0 |
| 00:10:11 | 0.6.7867 | 7 | 27,37 | 5,44 | 5,55 | 5,10 | 0 |
| 00:13:04 | 0.6.8196 | 6–7 | 437,53 | 251,03 | 280,53 | 106,60 | 0 |

Alle vier Gastprüfungen bestanden. Die Host-Wartezeiten summieren sich
über den jeweiligen Lauf. Ohne Timeout fehlt ein Zeitpunkt zum Abgleich
mit dem Thread des Sperreninhabers. Die Ursache bleibt offen.
Der frühere Versuch mit drei geplanten Plätzen ist ausgeschlossen.
Seine Prüfung las den Rückfallwert der Queue. Ob sich die wirksame
Grenze im Lauf änderte, ist unbekannt.

## Geräte-Manager 0.6.8101

In derselben Modellkonfiguration bei 1024 × 768 und 100 % zeigte der
deutsche Geräte-Manager den Test unter dem Gerätestatus. Beim Wechsel
von AX201 zur Intel-Grafik erschienen am selben Platz die jeweilige
Schaltfläche und der passende Dialog. Der WLAN-Dialog wurde abgebrochen.
Im hellen und im dunklen Modus ließ sich der Grafiktest vormerken und
wieder absagen. Die Absage erfolgte einmal über die Gruppe Grafikkarten
und einmal über die Karte selbst. Beide Male wechselte die Dateigröße
von 56 auf 0 Byte und driverctl meldete wieder `available`.

Bei 1440 × 960 über die virtuelle VirtIO-Anzeige gelangen Planung und
Absage auch bei 150 und 200 % in beiden Farbschemata. Die neue Zeile und
beide Dialoge blieben lesbar. Bei 200 % kürzte das Suchfeld seinen
Platzhalter. Jede der vier Absagen hinterließ 0 Byte und den Status
`available`.

## Fehlendes Modul und Vorrang des UEFI-Menüs

Vier weitere Kaltstarts einer eigenen Überlagerung mit dem gleichen
Kernel 0.6.8101 und Intel-Modell ohne Monitor:

1. Nach der Vormerkung wurde nur im Gast `i915.mod` umbenannt.
2. Beim folgenden Start wurde die Vormerkung auf 0 Byte geleert. Der
   Desktop lief auf Bochs/QEMU VGA, die Abfrage ergab `unavailable`.
   Eine neue Anforderung scheiterte mit Fehler −19. Mit dem ursprünglichen
   Dateinamen war der Versuch wieder verfügbar und wurde neu vorgemerkt.
3. Der Eintrag „No graphics acceleration“ setzte `gpu=off`. VGA übernahm
   die Anzeige ohne lokalen i915-Versuch.
4. Beim nächsten normalen Start blieb es bei VGA. Es gab keinen
   nachgeholten Versuch und die Abfrage ergab `available`.

Für den Start mit `gpu=off` enthält das Protokoll keine Größenangabe zur
Vormerkung. Der Nachweis stützt sich hier auf den folgenden Normalstart.

## 3D auf dem P15s Gen 1 (#1966)

1. Vor dem Versuch die PCI-Kennung `8086:9B41` und den tatsächlich gestarteten
   i915-Treiber prüfen. Die erfolgreiche 2D-Kopie bleibt Voraussetzung.
2. Den Lab-Root mit `tests/lab/linux_root.py` erneuern. Zuerst im Modell die
   Auftragseinreichung prüfen. Für den P15s bei `graphics.py` oder
   `direct.py --programs build/lab-root` die Option `--i915-chip 9B41`
   ergänzen. Das Protokoll muss vor dem Renderer die Zeile
   `GLES device: /dev/dri/renderD128 i915 8086:9B41` enthalten.
   Der [Lab-Test](../../docs/hardware-lab.md)
   erwartet auf Hardware einen Intel-Renderer, fehlerfreie GL-Aufrufe und
   alle 4032 Prüfwerte aus dem 64 × 64 großen Bild. Ein Softwarelauf allein
   kann nur das Prüfprogramm bestätigen.
3. Am P15s den einmaligen Start mit Rückfall beibehalten. Im Linux-Gastprogramm
   über Mesa und den Renderknoten zeichnen und zurücklesen. Bei Hänger,
   Grafikfehler oder fehlender Rückgabe der Karte abbrechen. Erst nach
   bestätigter Rücklese ein Fenster mit DRI3 und Present prüfen. Für native
   Anwendungen bleibt der Anschluss an den Grafikdienst ein eigener Schritt.
