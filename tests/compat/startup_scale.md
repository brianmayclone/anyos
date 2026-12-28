# Skalierung vor der Anmeldung (#2565)

Bei Monitorwert 0 und globalen 200 % hing die sichtbare Skalierung von
der Startreihenfolge ab. Mit rechtzeitigem `confd` erschienen Anmeldung
und Desktop mit 100 %, mit verzögertem `confd` mit 200 %. Ein expliziter
Monitorwert von 100 blieb in beiden Fällen wirksam.

## Versuchsaufbau

Offline-Gast anyOS 0.6.7900 auf `22acbee0c433`, Compositor `938075a8f41e`,
zwei virtuelle CPUs, ein Monitor mit 1024 × 768 Pixeln und unveränderter
EDID. Für jede Reihe wurde eine eigene Testplatte vorbereitet. Der Start
zum Einrichten zählt nicht mit.

1. Mit `DisplaydClient::set_output_config` den Monitorwert setzen und ihn
   über `get_output_config` zurücklesen. Für den Vergleich mit globalen
   200 % anschließend die globale Skalierung auf 200 % stellen und
   `sync` ausführen.
2. Dieselbe Platte wiederholt starten. In den verzögerten Reihen wartet
   die Testfassung von `confd` am Anfang von `main` 1.200 ms.
3. Im Startprotokoll die erste Skalierung, den Start von `confd`, die
   Anwendung des Layouts und das einmalige Nachlesen vor der Anmeldung
   zeitlich zuordnen. Die Bilder von Anmeldung und Desktop mit Referenzen
   für beide Skalierungen vergleichen. Zusätzlich die logische Größe im
   Dock prüfen. 1024 × 768 entspricht 100 %, 512 × 384 entspricht 200 %.

## Global 200 %, 2 GiB RAM

| Start von `confd` | Monitorwert | Erste Meldung | Anmeldung und Desktop | Starts |
| --- | ---: | ---: | ---: | ---: |
| Rechtzeitig | 0 | 200 % | 100 % | 3/3 |
| Verzögert | 0 | 100 % | 200 % | 3/3 |
| Rechtzeitig | 100 | 200 % | 100 % | 3/3 |
| Verzögert | 100 | 100 % | 100 % | 1/1 |

Bei rechtzeitigem Start las der Compositor den globalen Wert vor dem
Layout. Für den Monitorwert 0 wählte `displayd` anhand der Pixeldichte
100 %. Der explizite Wert 100 führte zum gleichen Bild.

Bei verzögertem Start setzte `displayd` das Layout bereits vor dem ersten
Leseversuch des Compositors. Sobald `init` die Bereitschaft von `confd`
meldete, las der Compositor einmal nach. Beim Monitorwert 0 übernahm er
die globalen 200 %. Bis zum Desktop folgte kein weiteres Layout. Damit
bleibt offen, welcher Wert bei automatischer Skalierung Vorrang haben soll.

Bei allen drei Reihen mit je drei Starts meldete der zweite Neustart
ein einmaliges Auslassen der ACPI-Ereignisse. Der Hinweis kam jeweils nach
der ersten Skalierung, bei rechtzeitigem Start vor dem Layout und bei
verzögertem Start vor der Bereitschaft von `confd`. Der erste und dritte
Neustart jeder Reihe zeigten dasselbe Ergebnis ohne den Hinweis.

## Weitere Kontrollen

Mit gespeichertem Monitorwert 200 und verzögertem `confd` blieb der
Compositor vor der Änderung bei 100 %. Mit der Änderung las er nach der
Bereitschaftsmeldung von `init` einmal nach. Mit 2 und 4 GiB RAM zeigten
je zehn von zehn Starts 200 % bei Anmeldung und Desktop. Diese Reihen
prüften die Monitoreinstellung unabhängig vom globalen Vergleich.

Ohne erreichbares `displayd` und mit verzögertem `confd` blieb es bei
100 %. Der Gast mit 2 GiB startete den Anmeldeprozess nach 6.455 ms.
Diese Einzelmessung umfasst den gesamten Start bis zum Prozessaufruf.
