# Einmalige i915-Wahl auf x86-64 (#2555)

Der Geräte-Manager bietet den Test nur bei genau einer Intel-Anzeigefunktion
mit Kennung 8086:9B41 und Funktion 0 an. Das ist die Grenze dieser Probe.
Sie liefert keine Aussage über reale Karten. Die Auswahl im UEFI-Menü
bleibt unabhängig davon verfügbar.

## Ablauf

1. Unter Grafikkarten das Gerät auswählen und „Intel-Treiber einmal testen“ bestätigen.
   Bleibt der Bildschirm beim Versuch dunkel, erneut starten.
2. Vor dem Neustart kann man den Test an der Karte oder in der Gruppe
   „Grafikkarten“ absagen. Die Absage gilt nur für die angezeigte Vormerkung.
3. Beim Start hat die ausdrückliche Auswahl im Bootmenü Vorrang.
   Auf einem dauerhaften System muss die Vormerkung vor dem Versuch
   vollständig gelöscht und die Löschung bestätigt sein. Ein Besuch,
   eine andere Grafikwahl oder ein geändertes Modul verwirft den Versuch.
   Setup und temporäre Systeme ändern die Vormerkung nicht.
4. „Test für diesen Start“ bedeutet nur, dass der Treiber ausgewählt
   wurde. Das Modul kann danach noch beim Laden oder beim Start scheitern.
   Beim folgenden Neustart gilt wieder die normale Wahl.

Mit `driverctl i915-status` die Adresse und gegebenenfalls die Nummer prüfen.
`driverctl i915-test BUS SLOT FUNCTION` plant den Versuch,
`driverctl i915-cancel BUS SLOT FUNCTION NUMBER` sagt ihn ab.
Die Argumente sind dezimal. Für beide Änderungen gilt die bestehende
Administratorfreigabe. Bei einem Schreibfehler den Status vor dem Neustart
erneut prüfen. Scheitert auch die Rücknahme, kann die Wahl erhalten bleiben.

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
