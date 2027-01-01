# anySky: Hügel, Flüsse und Erdmaschinen

Stand: 2026-12-31. Entschieden: weiche Hügel, alle sechs Nummern. **Fertig: 1 bis 6**, auf dem Host geprüft. Ergänzt [anysky.md](anysky.md).
Der nächste Ausbau mit neuem Land, Quellen und Müllabfuhr ist in [anysky-landgewinnung.md](anysky-landgewinnung.md) geplant.
Spielwerte sind Startwerte. Gemessenes ist als gemessen gekennzeichnet.

## Ziel

Inseln bekommen Täler, Terrassen und Felswände. Bäche entspringen oben, fallen über Stufen und stürzen am Rand
in die Wolken. Dampfmaschinen formen das Gelände und erschließen, was anfangs unerreichbar ist.

- Der Anfang bleibt leicht: Um Schwebekern, Lager und Hafen liegt ein ebenes Tal.
- Höhe soll sich lohnen (Wind, Wasserkraft, Aussicht), nicht nur Bauplatz kosten.
- Weiterhin keine Sackgassen, und nichts wird zerstört.

## Heute

Das Gelände ist überall gleich hoch. Eine Insel ist ein Raster von 64 × 64 Feldern, der Bach der Quellinsel ein flacher
Streifen, und das Bild setzt Boden, Fahrzeuge und Mausklick auf Höhe 0. Ein Wasserrad liefert immer 50 kW.

## Das Höhenmodell

**Höhen gehören zu den Ecken der Felder**, in ganzen Stufen von 0,4 Feldbreiten. Benachbarte Felder teilen sich ihre
Ecken, deshalb gibt es keine Lücken. Aus den vier Ecken folgt, was ein Feld ist:

| Feld | Ecken | Erlaubt |
| --- | --- | --- |
| Eben | alle gleich hoch | alles |
| Rampe | zwei Ecken einer Seite eine Stufe höher | Straßen, Bänder, Rohre, Kabel, Gleise |
| Uneben | sonst höchstens eine Stufe Unterschied | Rohre, Kabel, Gebäude mit Sockel |
| Fels | mehr als eine Stufe | nur Rohre und Kabel |

- **Sockel:** Unterscheiden sich die Ecken der Grundfläche um höchstens eine Stufe, mauert das Spiel den Sockel
  kostenlos dazu. So scheitert das Bauen nicht an Kleinigkeiten.
- **Anschluss:** Straßen und Bänder verbinden sich nur, wo die gemeinsame Kante gleich hoch ist. Ein Gebäude
  wird von einer Straße versorgt, die höchstens eine Stufe höher oder tiefer liegt.
- **Plattformen** liegen eben und haben eine eigene Höhe. Auf Stelzen überdecken sie auch Fels.
- **Äcker** brauchen ebenen Boden ohne Sockel. So entstehen Terrassenfelder.
- **Tempo:** Karren brauchen auf einer Rampe in beide Richtungen halb so lang noch dazu, damit Hin- und Rückweg gleich bleiben. Gleise dürfen steigen, wenn vor und nach
  der Rampe ein ebenes Feld liegt. Drohnen und Luftschiffe kümmert die Höhe nicht.

## Wie groß die Inseln werden

Probe mit dem Rauschen des Spiels für die Werkstattinsel, Mittel aus 40 Startwerten, Hügel bis 10 Stufen
(4 Feldbreiten). Gezählt sind Bauplätze von 2 × 2 Feldern nebeneinander, ohne Straßen:

| Insel | Felder | Eben | Fels | Plätze eben | Plätze mit Sockel |
| --- | --- | --- | --- | --- | --- |
| heute, flach | 557 | 100 % | – | 127 | 127 |
| heutige Größe, mit Hügeln | 557 | 69 % | 22 % | 82 | 88 |
| Radius + 5 | 1062 | 62 % | 25 % | 134 | 154 |
| **Radius + 7** | 1313 | 60 % | 26 % | 158 | 185 |

**Vorschlag: Radius + 7.** Die Insel hat dann etwa 2,4-mal so viel Fläche und auch ohne Erdarbeiten mehr Bauplatz als heute.
Sie passt weiter in das Raster von 64 × 64, Spielstand und Schattenbild müssen also nicht wachsen. Hafen und Kai rücken
mit nach außen, auf allen Inseln außer der Orbitalstation, die flach bleibt.

Die Probe zeigt auch ein Problem: Nur 3 bis 7 % der Felder sind gerade Rampen. Der Generator muss deshalb zu
mindestens einer Terrasse bewusst eine Auffahrt legen. Weiter oben beginnt die Arbeit der Maschinen.

| Insel | Landschaft |
| --- | --- |
| Werkstatt | ein Tal, zwei Terrassen, ein kleiner Bach |
| Quellinsel | höchster Berg, Bach mit Fallstufen und See, großer Wasserfall |
| Glasbank | weiche Dünen, kaum Fels |
| Sturmkante | schmaler Grat, oben der stärkste Wind |
| Gewächsinsel | Kessel mit feuchtem Grund und Terrassen |
| Altes Rechenzentrum | Stufen aus überwachsenen Betondecks |
| Startfeld | große Ebene mit Randwall |
| Wrackinsel | Schlucht unter dem Frachter |

## Wasser, das bergab fließt

- **Verlauf:** Der Generator beginnt an einer Quelle oben und sucht den Weg zum Rand, der nie ansteigt. In Mulden
  entsteht ein See, der an der tiefsten Stelle überläuft.
- **Bild:** Auf ebenen Feldern fließt der Bach ruhig, auf Rampen schnell mit Schaum, an Fels fällt er als Wasserfall
  mit Gischt. Das Rauschen wird mit der Fallhöhe lauter.
- **Keine Flüssigkeitsrechnung:** Der Verlauf ändert sich nur, wenn jemand baut. Das bleibt schnell, gleicher Stand
  ergibt gleiches Ergebnis, und die Abwesenheit rechnet sich wie bisher.
- **Wasserkraft:** Ein Wasserrad liefert 50 kW und 25 kW mehr je Stufe Gefälle neben ihm, höchstens 125 kW.
  Jede Stufe treibt nur ein Rad.
- Erdarbeiten dürfen Ecken am Wasser nicht verändern. Dafür gibt es Kanal und Wehr.

## Was Höhe bringt

| Vorteil | Regel |
| --- | --- |
| Wind | Windräder liefern 5 % mehr je Stufe über dem Tal |
| Aussicht | Häuser ab 4 Stufen über dem Tal bekommen 4 Punkte Zufriedenheit |
| Ruhe | Ein Hügel zwischen Maschine und Haus hält den Lärm ab |

## Die Maschinen

Alle fahren oder laufen sichtbar, brauchen Briketts oder Dampf und arbeiten Aufträge ab, auch in Abwesenheit.

### Gelände formen

| Maschine | Aufgabe | Aussehen | Forschung |
| --- | --- | --- | --- |
| **Dampfbagger** | hebt und senkt Boden, eine Ecke um eine Stufe in 4 s | drehbares Kesselhaus auf Ketten, Ausleger mit Kette und Zahnradkranz, Schaufel aus Messing | Erdbau, nach Straßenbau |
| **Felsfräse** | baut Fels ab und bohrt Tunnel | Walze mit Bohrkopf aus drei Zahnkränzen, grüne Lampen, Dampffahne | Bergbau, nach Mechaniker |
| **Kanalbagger** | gräbt Bachbetten, setzt Wehre | Eimerkette an einem Portal auf Schienen | Wasserbau, nach Wasserkraft |

**Bedienung:** Fläche aufziehen und Ebnen, Rampe, Anheben oder Absenken wählen. Eine Vorschau zeigt das Ergebnis,
die Menge Abraum und die Dauer. Danach arbeitet die Maschine Ecke für Ecke. Aufträge lassen sich anhalten und löschen.
Der Dampfbagger formt erdige Hänge bis zwei Stufen, steilere Wände brauchen die Felsfräse.

**Abraum** ist eine neue Ware: Jede gesenkte Ecke liefert je Stufe eine Einheit, jede angehobene verbraucht eine. Ist das Lager voll,
kippt der Bagger den Rest über den Rand. Graben geht also immer, und fürs Auffüllen gibt es immer Nachschub.
Ein 2 × 2-Platz hat 9 Ecken, eine Stufe dauert dort 36 Sekunden.

### Höhen erschließen

| Bauwerk | Aufgabe | Forschung |
| --- | --- | --- |
| **Schrägaufzug** | zwei Wagen am Seil über Fels, nehmen Karren mit. Ein großes Schwungrad an der Bergstation | Seilbahnen, nach Erdbau |
| **Viadukt** | gerade Brücke aus genieteten Bögen über Tal und Bach, für Straße und später Gleis | Brückenbau, nach Eisenbahn |
| **Tunnel** | gerader Weg durch den Berg mit zwei Portalen, gebohrt von der Felsfräse | Bergbau |
| **Zahnradbahn** | Gleise dürfen ohne ebene Zwischenfelder steigen | Zahnradbahn, nach Große Lok |

Aufzug, Viadukt und Tunnel sind für die Wegsuche dasselbe: eine **Verbindung** zwischen zwei Feldern mit fester Fahrzeit.
Das ist nur einmal zu bauen, und das Feld darunter oder darüber bleibt frei.

### Wasser nutzen

| Bauwerk | Aufgabe |
| --- | --- |
| **Wehr** | staut den Bach zu einem See auf ebenem Grund |
| **Wasserschnecke** | hebt Wasser mit überschüssigem Strom in den oberen See. Bei Flaute läuft es über die Räder zurück, ein großer Speicher |

## Technik

| Bereich | Änderung |
| --- | --- |
| `rules/land.rs` (neu) | Höhen der 65 × 65 Ecken als ein Byte je Ecke, Art eines Feldes, gemeinsame Kanten, Sockel |
| `rules/relief.rs` (neu) | Generator für Hügel, Auffahrten und Bachläufe. Entlastet `sites.rs` |
| `rules/command.rs`, `carts.rs`, `belts.rs`, `rails.rs` | Prüfung von Höhe und Kanten beim Bauen, Fahren und Weitergeben |
| `rules/earth.rs`, `rules/links.rs` (neu) | Aufträge der Maschinen, Verbindungen |
| `rules/save.rs` | Version 10 mit eigenem Block für Höhen. Das Byte je Feld ist voll belegt |
| `view/ground.rs` | Boden, Fels und Wasser aus den Eckhöhen, Stützmauern, Stelzen |
| `view/camera.rs` | Mausklick trifft das Gelände statt der Ebene auf Höhe 0, die Kamera folgt der Höhe |
| `view/shade.rs`, `view/shaders.rs` | Schatten auf Hängen. Pfützen und Bodenlicht hängen heute an festen Höhen |
| Fahrzeuge, Personen, Leitungen | Höhe und Neigung aus einer gemeinsamen Funktion `height_at(x, z)` |
| Signalansicht | Höhenlinien aus grünen Zeichen |

**Alte Spielstände** laden mit überall gleicher Höhe und spielen sich wie bisher. Neu besiedelte Inseln bekommen auch dort
Hügel, und die Maschinen funktionieren auf den alten Inseln ebenso.

## Reihenfolge

| Nr. | Inhalt | Fertig, wenn |
| --- | --- | --- |
| 1 | **Stilprobe:** Höhenmodell, eine hügelige Insel mit Bach, Kamera, Mausklick, Schatten. Fahrzeuge folgen dem Boden | Bilder vom Host gefallen. **Hier entscheiden wir, ob es weitergeht** |
| 2 | **Bauen am Hang:** Regeln für Rampen, Sockel und Anschlüsse, Spielstand Version 10 | Alte Stände laden unverändert. Kein Weg und kein Band überspringt eine Kante |
| 3 | **Neue Inseln:** Generator für alle Inseln, größere Flächen, Bäche mit Gefälle, Wasserkraft und Wind nach Höhe | Bei 1000 Startwerten je Insel: Tal eben, Hafen frei, eine Auffahrt vorhanden, Bach fließt nie bergauf |
| 4 | **Dampfbagger:** Aufträge, Vorschau, Abraum, Terrassen | Der Spieler im Test macht aus einem Hang Bauland. 8 Stunden am Stück und in Teilen ergeben denselben Stand |
| 5 | **Verbindungen:** Schrägaufzug und Viadukt, dann Felsfräse mit Tunnel | Karren versorgen Häuser auf einer Hochebene ohne Auffahrt |
| 6 | **Wasserbau und Zahnradbahn:** Kanalbagger, Wehr, Wasserschnecke | Ein Speichersee überbrückt eine Flaute |

Nach Nummer 3 ist das Gelände für sich vollständig spielbar, jede weitere Nummer kommt einzeln dazu.

**Umgesetzt** (2026-12-31):

- Eigene Gruppe „Gelände“ in der Werkzeugleiste: Ebnen, Rampe, Anheben, Absenken, Bachbett, Schrägaufzug, Viadukt und
  Tunnel werden mit gedrückter Maustaste aufgezogen. Die Vorschau zeigt Höhen, Abraum, Dauer und den Grund, wenn etwas
  nicht geht. Aufträge lassen sich am Baggerhof, Fräsenschuppen oder bei den Kanalbaggern absagen.
- Sechs Forschungen: Erdbau, Bergbau, Wasserbau, Schrägaufzüge, Brückenbau, Zahnradbahn.
- Regeln in `rules/earth.rs`, `rules/links.rs` und `rules/water.rs`, geprüft in `tests/earth.rs`. Das Script `works` in
  `tools/anysky-host` zeigt alle Bauwerke in einer Szene.
- Beim Graben werden nur die Schatten neu gemalt, die sich ändern, samt der Höhe des Bodens darunter (`view/shade.rs`).
  `tests/shade.rs` prüft, dass dabei dasselbe herauskommt wie beim Malen des ganzen Bildes.
- **Offen:** Tempo ohne 3D-Karte in anyOS messen, und das langsamste Bild beim Graben auf einem ruhigen Rechner
  (`time 900` nach `works`). Am 2027-01-01 waren es neben anderen Programmen 42 bis 73 ms.

## Risiken

| Risiko | Gegenmittel |
| --- | --- |
| Tempo ohne 3D-Karte: schon heute 28 Bilder je Sekunde auf leerer Insel, 17 in großer Stadt. Mehr Fläche kostet zusätzlich | In Nummer 1 messen. Ausweg: weniger Gras und Steine in der Ferne, Radius + 5 |
| Bauen wird mühsam | Kostenloser Sockel, ebenes Tal, klare Vorschau, warum etwas nicht passt |
| Hügel verdecken Gebäude | Kamera frei drehbar, Umrisse verdeckter Gebäude beim Bauen |
| Schräge Übergänge sehen falsch aus | Gleise und Straßen nur auf geraden Rampen, keine Kurven am Hang |
| Balance der ersten 20 Minuten verschiebt sich | Der automatische Spieler in `tests/whole` muss weiter durchkommen |

## Offene Entscheidungen

| Frage | Vorschlag |
| --- | --- |
| Kantige Terrassen oder weiche Hügel? | Weiche Hügel mit ebenen Terrassen und einzelnen Felswänden |
| Wie hoch? | Bis 10 Stufen, also 4 Feldbreiten. Die Quellinsel bis 14 |
| Darf man alles einebnen? | Ja, aber es kostet Zeit und Briketts |
| Abraum als Ware? | Ja, nur für Erdarbeiten, nicht verkäuflich |
