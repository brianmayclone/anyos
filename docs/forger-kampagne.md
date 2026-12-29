# Forger: Plan der Kampagne „Das letzte Gleis“

Stand: alle acht Kapitel sind im Spiel (Startseite, „Kampagne“), mit Gesprächen, Entscheidungen,
Speichern, dem Gleisbauwagen und den vier Enden. Achtundzwanzig Geschichten am Rand gibt es, zusammen 45 Aufgaben. Es fehlen auch die Geschichte für Gäste im Netz und ein Vergleich mit echten Spielzeiten. Die Regeln stehen in `libs/libforger/src/story`. Neue Kampagnen verwenden Land 8, bestehende behalten Land 4. Dieses Dokument legt Geschichte,
Aufgaben, Entscheidungen und Spielzeit fest.

## Worum es geht

Du kommst mit dem letzten Zug nach Eikdal. Hinter dir endet die Strecke: Die Trasse,
die Tunnel und die Brücken stehen noch, aber jemand hat die Schienen aufgenommen.
Die Lok steht kalt im Bahnhof, die Dörfer sind voneinander abgeschnitten, und nachts
brennen nur Laternen. Du verbindest das Land wieder: erst mit Schienen, dann mit
Waren, dann mit Strom. Am Ende steht ein Tokamak, der Städte versorgt.

Dahinter liegt eine Frage: **Wer hat die Schienen genommen, und warum?** Im Norden
betrieb eine Gesellschaft ein Werk, dessen Reaktor schmolz. Die Dörfer nahmen danach
selbst die Gleise auf, damit niemand mehr aus dem Norden kommt. Dort blieben Menschen
zurück. Mara weiß es, Kasper verdient daran, die anderen schweigen.

## Personen

| Person | Rolle | Will |
|---|---|---|
| Mara | Vorsteherin von Eikdal | Ruhe. Sie gab damals den Befehl, die Gleise aufzunehmen. |
| Jorin | Lokführer ohne Strecke | Wieder fahren. Sein Bruder blieb im Norden. |
| Kasper | Händler | Die Bahn besitzen. Er hat die Schienen verkauft. |
| Runa | Leiterin des Labors | Wissen. Sie arbeitete früher im Werk. |
| Levin | Sprecher des Nordens | Anerkennung für die Zurückgelassenen. Er kappt anfangs die Leitungen. |

## Entscheidungen

Jede Entscheidung ändert, was danach zu tun ist. Keine ist die richtige.

| Nr. | Frage | Weg A | Weg B | Weg C | Spätere Folge |
|---|---|---|---|---|---|
| 1 | Die letzten Kohlen | Dorf heizen: Vertrauen, Lok friert ein und braucht Ersatzteile | Lok retten: früher fahren, ein Haus steht im Frühling leer | – | Wer in Kapitel 7 am Damm hilft |
| 2 | Woher die Schienen kommen | Zurückfordern: billig, zwei Dörfer grollen | Abkaufen: teuer, Kasper wird mächtig | Selbst schmieden: viel Arbeit, unabhängig | Preise und Kaspers Einfluss |
| 3 | Wem die Bahn gehört | Allen: Dörfer bauen mit, wenig Gewinn | Kasper: viel Material, er bestimmt die Fahrten | Dir: freie Hand, niemand hilft ungefragt | Wer Strecken pflegt und baut |
| 4 | Womit der erste Strom entsteht | Wasserräder: sauber, bei Hochwasser gefährdet | Kohle: stark, braucht ständig Züge | – | Was die Flut in Kapitel 7 zerstört |
| 5 | Wo die Nordbahn verläuft | Durch den Berg: kurz, lange Tunnel | An der Küste: Brücken, dem Sturm ausgesetzt | – | Fahrzeit und Sturmschäden |
| 6 | Die Wahrheit über die Gleise | Allen sagen: Mara tritt ab, der Norden kommt dazu | Nur dem Rat: Ruhe, Levin misstraut dir | Schweigen: Mara schuldet dir etwas, später bricht es auf | Wer im letzten Kapitel mitbaut |
| 7 | Kernkraft | Eigener Reaktor: viel Leistung, eigenes Risiko | Altes Werk sichern: Norden wird bewohnbar | Ganz ohne: mehr Kohle und Wasser | Woher der Anschub für den Ring kommt |
| 8 | Die Nacht am Damm | Das Werk halten: Strom bleibt | Die untere Stadt halten: Menschen bleiben | – | Was nach der Flut aufzubauen ist |
| 9 | Wem der Strom gehört | Allen, ohne Preis | Einer Gesellschaft mit festen Preisen | Dir | Das Ende |

### Vier Enden

- **Das offene Land:** Strom für alle, Wahrheit gesagt. Norden und Süden feiern im selben Bahnhof.
- **Die Gesellschaft:** Alles läuft pünktlich, und Kasper stellt die Rechnungen.
- **Der Turm am See:** Der Strom gehört dir. Die Städte leuchten, aber niemand kommt dich besuchen.
- **Das geteilte Land:** Die Wahrheit kam zu spät. Der Süden leuchtet, der Norden bleibt dunkel. Nach dem Ende lässt sich das noch heilen.

Das Ende ergibt sich aus den Entscheidungen 3, 6 und 9 und dem Vertrauen der Dörfer.
Nach jedem Ende geht das Spiel weiter.

## Spielzeit, ehrlich gerechnet

```
Hauptgeschichte 94 h gerechnet + 54 h geschätzt = 148 h
Nebenaufgaben   22 h gerechnet + 25 h geschätzt = 47 h
Zusammen        116 h gerechnet + 80 h geschätzt = 196 h
Davon Bahnfahrt 708 km = 20 h
Vorsichtig, Schätzungen halbiert: 156 h, nur Hauptgeschichte 121 h
```

- **Gerechnet** heißt: Mengen mal gemessene Preise. `tests/graphics/forger_way.rs` misst
  mit den Spielregeln, wie viele Sekunden Arbeit ein Stück kostet, zum Beispiel
  0,8 s für eine Schiene, 1,3 s für einen Ziegel und 165 s für ein Ringgefäß. Hinzu
  kommen 1,2 s je gesetztem Block sowie Wege zu Fuß und mit der Bahn.
- **Geschätzt** heißt: Suchen, Kämpfen, Nachdenken und Umsehen. Das ist nicht gemessen.
- Wartezeiten auf Kolben, Maschinen und Beton sind **nicht** mitgezählt.
- Gezählt ist immer nur ein Weg je Entscheidung. Ein zweiter Durchgang bringt Neues.
- Das Ziel von 200 Stunden ist **noch nicht erreicht**: Gezählt wird nur, was im Spiel ist. Dafür kommen weitere
  Nebenaufgaben dazu, keine Wartezeiten.
- Mehrere Spieler oder gut angelernte Helfer sind schneller fertig. Wie viel, ist nicht gemessen.

### Gemessener Einstieg

Die Route in `tests/graphics/campaign/opening.rs` startet mit leerem Inventar in Welt 44.
Sie simuliert 30 Schritte pro Sekunde, sammelt Material, fertigt die Produkte und
übergibt sie den Figuren. Sie legt Wege mit 4,3 m/s auf geraden Teilstrecken zurück.
Hindernisse, Schaden, Eingaben, Dialogdauer und Suchzeit bleiben außen vor.
Die Messung beschreibt diesen Weg, keine typische Spielzeit.

| Kapitel | Aufgabennummer im Spielstand | Spielminuten für diesen Schritt |
|---|---|---:|
| 1 | 0 | 0,82 |
| 1 | 1, einschließlich Kohlevorrat für 4 | 13,64 |
| 1 | 2 | 13,32 |
| 1 | 3 | 1,31 |
| 1 | 4 | 0,31 |
| 1 | 6, Weg über Ziegel und Glas | 2,36 |
| 2 | 7 | 27,28 |
| 2 | 8, sofortige Entscheidung | 0,00 |
| 2 | 9, Rückweg und Bretter | 34,65 |

Kapitel 1 endet nach 31,76 Minuten. Bis einschließlich Aufgabe 9 vergehen insgesamt
93,69 Minuten. Der weitere Verlauf von Kapitel 2 ist noch nicht gemessen.

Nachrechnen: `python3 tools/forger-campaign/hours.py`

## Damit es nicht nach Arbeit schmeckt

- Von Hand baut man jedes Teil nur, solange es neu ist. Danach hilft eine Maschine:
  Der Gleisbauwagen verlegt Schienen, Förderbänder füllen Wagen, Helfer bauen Häuser.
- Jede lange Bauaufgabe ändert sichtbar die Welt: Rauch aus Schornsteinen, Licht
  in Fenstern, Züge auf der Strecke.
- Nach höchstens zwei Bauaufgaben folgt etwas anderes: Suche, Sturm, Streit oder Reise.
- Nichts läuft gegen die Uhr, außer Sturmnacht und Damm.

## Kapitel und Aufgaben

### Kapitel 1: Endstation (2 h)

| Aufgabe | Was zu tun ist | gerechnet | geschätzt |
|---|---|---:|---:|
| Der letzte Zug | Werkbank und zwei Fackeln aufstellen | 0.0 h | 0.1 h |
| Eine Lok ohne Gleise | Jorin 12 Eisenerz und 16 Kohle bringen | 0.1 h | 0.2 h |
| Holz und Brot | 64 Stämme fällen und 12 Brote am Feuer backen | 0.2 h | 0.3 h |
| Unter Tage | 25 m tief graben, sechs Leitern und zwei Fackeln setzen | 0.0 h | 0.2 h |
| Entscheidung 1 | 40 Kohle und danach 8 Eisen oder 48 Ziegel und 12 Glas | 0.2 h | 0.2 h |

### Kapitel 2: Stille Gleise (19 h)

| Aufgabe | Was zu tun ist | gerechnet | geschätzt |
|---|---|---:|---:|
| Spuren im Gras | Der Trasse zu Fuß nach Osten folgen, zwei Dörfer finden | 0.8 h | 1.5 h |
| Entscheidung 2 | Alte Schienen zurückfordern, abkaufen oder neue schmieden | 0.7 h | 1.0 h |
| Die ersten drei Kilometer | Gleis bis ins zweite Dorf, von Hand | 2.0 h | 0.5 h |
| Der gebrochene Viadukt | Zwei Bögen und ein verschütteter Tunnel | 1.8 h | 1.0 h |
| Der Gleisbauwagen | Wagen bauen, der Schienen selbst verlegt; braucht Dampf und Räder | 0.2 h | 1.0 h |
| Bis zur Mühle | Gleis zu zwei weiteren Dörfern | 3.5 h | 0.6 h |
| Fahrplan | Zwei Bahnhöfe, Verladerampen, Wasser und Kohle an der Strecke | 3.7 h | 1.0 h |

### Kapitel 3: Was ein Dorf wert ist (17 h)

| Aufgabe | Was zu tun ist | gerechnet | geschätzt |
|---|---|---:|---:|
| Das fünfte Dorf | Gleis zum vierten Halt | 1.3 h | 0.3 h |
| Ware gegen Ware | Acht Lieferungen in vier Dörfer | 1.1 h | 1.2 h |
| Zwei Dörfer, eine Quelle | Stoßheber am Fluss, Rohre und Brunnen für zwei Dörfer | 1.1 h | 1.0 h |
| Entscheidung 3 | Wem gehört die Bahn: allen, dem Händler Kasper, dir allein; danach je Weg eine Aufgabe | 1.0 h | 0.5 h |
| Neue Häuser | Acht Häuser für Rückkehrer, mit Tür, Bett und Licht | 2.3 h | 1.2 h |
| Runas Labor | Alle dreizehn Stoffe herstellen | 0.9 h | 1.5 h |
| Hausbesuche | Seife und Salz für vier Dörfer | 0.9 h | 0.3 h |
| Das Barometer fällt | Stämme für drei Dörfer | 0.7 h | 0.3 h |
| Sturmnacht | Abstützen, den Sturm überstehen, danach je Weg aufbauen | 0.3 h | 0.8 h |

### Kapitel 4: Das erste Licht (11 h)

| Aufgabe | Was zu tun ist | gerechnet | geschätzt |
|---|---|---:|---:|
| Strom für die Schmiede | Zwei Wasserräder, Kabel, Schalter und vier Lampen | 0.4 h | 0.6 h |
| Entscheidung 4 | Acht Wasserräder am Fluss oder ein Kohlekraftwerk mit vier Generatoren | 0.8 h | 0.8 h |
| Fünf Dörfer am Netz | Masten entlang der Bahn, fünf Anschlüsse | 3.8 h | 1.0 h |
| Wer hat das Licht genommen? | Lücke in der Leitung finden, nachts wachen, Verfolgung, Levin anhören | 1.2 h | 1.2 h |
| Förderband und Aufzug | Aufzug und zwölf Bänder unter Strom, 45 m tief | 0.7 h | 0.8 h |

### Kapitel 5: Die Nordbahn (38 h)

| Aufgabe | Was zu tun ist | gerechnet | geschätzt |
|---|---|---:|---:|
| Die alte Karte | Fünf Orte aus Truhenkarten finden, Türme und Tempel | 2.0 h | 4.0 h |
| Vermessung | Beide Trassen ablaufen, Pfähle setzen | 1.4 h | 1.0 h |
| Entscheidung 5 | Durch den Berg oder am Wasser entlang: eigene Strecke, 6 km | 15.6 h | 3.0 h |
| Zwei Bahnhöfe im Norden | Bahnhof, Lager, Lokschuppen | 3.0 h | 1.0 h |
| Das Werk im Nebel | Die Ruine der Gesellschaft: Schutzanzug, Zähler, Tagebücher | 0.7 h | 3.0 h |
| Entscheidung 6 | Die Wahrheit über die Gleise: allen sagen, nur dem Rat, niemandem | 2.0 h | 1.5 h |

Ziel der Nordbahn ist ein Dorf an der nächsten Bahnlinie, rund 6 km nördlich von Eikdal
(`Lines::north`). Neue Kampagnen suchen ein Land, in dem es höchstens 1,5 km seitlich liegt.
Ältere Welten behalten ihr Land, dort kann der Weg länger sein.

Beide Trassen berechnet `land/route.rs` aus dem Gelände. Im Mittel über 60 Welten ist die gerade
6,0 km lang, davon 1,2 km durch hohes Land; die am Wasser 6,5 km, davon 0,4 km hohes Land und
0,8 km Wasser. An jeder der fünf Markierungen muss ein Pfahl stehen, und das Gleis muss an allen
fünf der gewählten Trasse vorbei bis an den Bahnsteig im Norden führen. Es beginnt am westlichen
Ende des Bahnsteigs in Eikdal, eine Weiche braucht es nicht.

**Bahnhöfe:** einer am Bahnsteig im Norden, einer an der dritten Markierung der gewählten Trasse.
Jeder besteht aus drei Teilen, die einzeln zählen (`life/depot.rs`): Warteraum (geschlossener Raum
mit Tür, Licht, 40 freien Feldern und vier Stühlen), Lager (ebenso, mit sechs Regalen) und
Lokschuppen (14 Schienen in einer Linie unter einem Dach, 4 bis 9 Felder hoch, mit Wänden auf
beiden Seiten).

**Das Werk** (`land/ruin.rs`) liegt 460 bis 980 Felder nördlich des letzten Bahnhofs auf möglichst
ebenem, trockenem Boden. Die Kampagne legt es als Änderung in die Welt, sobald beide Trassen
abgesteckt sind. So bleibt das Land bestehender Spielstände gleich, und was Spieler dort gebaut
haben, bleibt stehen. Im geplatzten Hallenbau liegt ein echter geschmolzener Kern: Ohne Schutzanzug
kostet er fünf Felder daneben rund 1,5 Punkte Gesundheit in der Sekunde, mit Anzug 0,06.
Vier Tagebücher liegen am Tor, im Schlafhaus, im Büro und im Raum neben der Halle.

**Entscheidung 6** führt zu drei verschiedenen Aufgaben: die Seiten in vier Dörfern vorlesen, dem
Norden ohne Erklärung Holz und Brot bringen, oder Runa mit Zement und Glas beginnen lassen.

### Kapitel 6: Der glühende Stein (21 h)

| Aufgabe | Was zu tun ist | gerechnet | geschätzt |
|---|---|---:|---:|
| Tief unten | Mine auf 60 m, Leuchtgestein für zwei Kerne, Blei fehlt: Beton | 2.5 h | 2.0 h |
| Beton | Kalkofen, Tongrube, Mischplatz am Fluss | 1.0 h | 1.0 h |
| Entscheidung 7 | Eigener Reaktor, alten Standort sichern oder ganz ohne Kernkraft | 2.7 h | 3.0 h |
| Zehn Dörfer | Netz nach Norden, fünf weitere Anschlüsse | 4.0 h | 1.0 h |
| Das Leck | Acht Stellen mit dem Zähler finden, ausgraben, mit Beton füllen, Leitung für Trinkwasser | 1.7 h | 2.5 h |

**Entscheidung 7** führt zu drei verschiedenen Aufgaben:

- **Das zweite Feuer:** Thema „Die Kette“ erforschen, dann 600 kW aus einem eigenen Reaktor, ohne
  Alarm und mit mindestens 90 % geschlossener Hülle.
- **Der steinerne Sarg:** Der alte Kern gilt als eingeschlossen, wenn auf 95 % der Wege nach oben
  und zur Seite zusammen drei Blöcke Beton liegen (`sim/shell.rs`). Danach hebt sich der Nebel.
- **Kohle und Wasser:** acht Generatoren, zwölf Wasserräder und 400 Kohle für Mara.

**Das Leck** (`land/leak.rs`): acht Taschen aus strahlender Schlacke liegen drei Felder unter der
Erde zwischen Werk und letztem Dorf. Die Karte zeigt nur die Gegend, der Zähler findet sie auf
rund 40 Felder. Verschlossen ist eine Tasche, wenn alle 18 Felder aus Beton sind. Die Schlacke
kommt erst mit der Aufgabe in die Welt, alte Spielstände bleiben sonst unverändert.

### Kapitel 7: Hochwasser (9 h)

| Aufgabe | Was zu tun ist | gerechnet | geschätzt |
|---|---|---:|---:|
| Der lange Regen | Dämme um die unteren Häuser von drei Dörfern, zwei Reihen Sandsäcke oder Stein, dazu Brot | 1.7 h | 1.0 h |
| Entscheidung 8 | Die Nacht am Damm: das Werk halten oder die untere Stadt | 0.3 h | 0.8 h |
| Nach der Flut | Je nach Entscheidung sechs Häuser am Fluss oder der gerissene Mast und Kabel; dazu die Brücke mit ihrem Gleis | 1.8 h | 1.2 h |
| Vom Dorf zur Stadt | Zwei Dörfer bekommen zusammen 24 Häuser; die Bewohner bauen, du lieferst | 1.2 h | 1.0 h |

### Kapitel 8: Eine Sonne im Ring (31 h)

| Aufgabe | Was zu tun ist | gerechnet | geschätzt |
|---|---|---:|---:|
| Alles, was man wissen muss | Magnete, Kälte, Plasma, schweres Wasser, Fusion | 5.3 h | 1.5 h |
| Der Platz am See | Ebener Boden aus Beton am Wasser, darauf das Herz | 2.6 h | 1.0 h |
| Sechzehn Kammern | Kammern, Spulen, Kühler, Pumpen | 3.2 h | 1.2 h |
| Der erste Anstoß | Heizer, Turbinen, schweres Wasser und Generatoren für den Start | 4.6 h | 1.0 h |
| Entscheidung 9 | Zünden, 3000 Kilowatt halten, und wem das Licht gehört | 1.3 h | 1.5 h |
| Was die Antwort verlangt | Lampen für drei Dörfer, Zähler für Kasper oder ein Turm am See | 0.4 h | 0.6 h |
| Licht für das ganze Land | Zwei Städte und zehn Dörfer am Ring, dann die Heimfahrt | 5.2 h | 1.5 h |

### Nebenaufgaben im Spiel (47 h)

| Aufgabe | Was zu tun ist | gerechnet | geschätzt |
|---|---|---:|---:|
| Die Blätter aus der Schublade | Zwölf Blätter in alten Türmen und Tempeln, nach Karten | 0.7 h | 2.5 h |
| Der Hof am Hang | Hof einzäunen, sechs Tiere mit Futter gewinnen | 0.2 h | 1.0 h |
| Wolle für den Winter | 30 Wolle, 16 Milch, 20 Eier von eigenen Tieren | 0.4 h | 1.0 h |
| Der große Fisch | Fische angeln und bringen | 0.0 h | 0.7 h |
| Salz und Seife | Erste Seife und Salz für Runa | 0.1 h | 0.3 h |
| Jorin will aufs Wasser | Floß oder Schiff bauen, drei Kilometer fahren | 0.2 h | 0.7 h |
| Unter dem See | Taucheranzug, sechs Meter tief, Ton heben | 0.2 h | 0.7 h |
| Drei Fenster | 90 Scheiben Glas in drei Farben | 0.2 h | 0.5 h |
| Die Kinder von Eikdal | Schule mit Regalen, Tischen, Stühlen und Licht | 0.3 h | 0.5 h |
| Hausbesuche mit dem Zug | Seife in acht Dörfer entlang der Strecke | 1.5 h | 0.3 h |
| Drei Tempel | Drei Tempel nach Karten finden und erkunden | 0.3 h | 1.0 h |
| Mäntel für den Norden | Zwölf Häute und zwanzig Federn von der Jagd | 0.4 h | 1.2 h |
| Licht unter dem Berg | Stollen auf 45 m, abgestützt, sechs Lampen mit Strom | 0.2 h | 0.5 h |
| Den Sternen näher | Sternwarte auf einem Gipfel, Lampen mit Strom | 0.7 h | 1.0 h |
| Die Halle der Maschinen | Sechs Maschinenarten laufen unter einem Dach | 0.3 h | 1.2 h |
| Eimer für Eikdal und der Waldbrand | Acht Eimer bauen, bei Trockenheit 40 Flammen am Wasser löschen | 0.3 h | 0.9 h |
| Klopfen im Berg | Drei Einbrüche einer Mine freigraben und abstützen, drei Leute hinauslassen | 0.3 h | 0.7 h |
| Kaspers Schulden | Ihm Gold bringen und entscheiden; vier Ladungen Salz nachts an Wachen vorbei oder drei Dörfern Bescheid sagen | 1.2 h | 0.7 h |
| Der letzte Lokführer | Eine verschüttete Lok ausgraben, reparieren, über eigene Schienen heimfahren und einen Rekord schlagen | 1.0 h | 1.0 h |
| Ein Helfer mit Ehrgeiz | Ein Haus vormachen, den Helfer bis zur dritten Stufe üben lassen, drei Häuser in einer Straße, dann entscheiden | 0.9 h | 0.8 h |
| Der Wegweiser | Nebenstrecke zu einem Dorf ohne Zug, mindestens 1,4 km, dann 192 Kohle dorthin | 3.2 h | 1.2 h |
| Der Postbote mit dem Fahrrad | Vier pünktliche Runden mit Briefen für jeden Halt über vier Abschnitte | 1.5 h | 0.4 h |
| Sommer hinter Glas | Geschlossenes Gewächshaus mit Glasdach und Wasser, darin sechzig Ähren | 0.3 h | 0.6 h |
| Der lange Tisch | Brot, gebratener Fisch, Milch, Eier und Weizen für ein Fest | 0.3 h | 0.8 h |
| Die Wölfe des Nordens | Fünf Orte einer Fährte finden, entscheiden; Wölfe jagen, drei Nächte Schafe hüten oder sie mit Fleisch wegführen | 0.3 h | 0.6 h |
| Der große Schornstein | Kohlekraftwerk mit 300 kW: Kessel, gemauerter Schornstein, Turbinen, Wasser | 0.8 h | 0.6 h |
| Kohle von allein | Förderband oder Güterwagen bringt 96 Kohle zum Kessel | 0.3 h | 0.4 h |
| Das tiefe Flöz | Schacht mit Aufzug auf 60 m, vierzig Stämme, acht Lampen, 160 Kohle | 1.3 h | 0.8 h |
| Das Licht am Kap | Leuchtturm am Wasser mit Lampe unter Strom | 0.5 h | 0.4 h |
| Heim bei Nacht | Vom Leuchtturm 600 m hinaus und im Dunkeln zurück | 0.2 h | 0.3 h |
| Ein Loch im See | Im Winter acht Fische durch das Eis angeln | 0.2 h | 0.2 h |
| Die Winterstraße | 1500 m über Eis, dann Brot und Wolle für Levin | 0.4 h | 0.2 h |
| Die dunklen Wochen | Zwei Kessel an einer Leitung, 600 kW, Licht in fünf Dörfern, Kohle in drei davon | 1.7 h | 0.6 h |
| Weiß und leise | Fahrdraht über drei Kilometer, Umspannwerk, Triebkopf und Wagen, 120 km/h | 1.7 h | 0.5 h |
| Bevor der Kaffee kalt ist | Mit Triebkopf und Wagen in vier Minuten zum nächsten Halt | 0.3 h | 0.3 h |

## Was dafür gebaut werden muss

| Baustein | Vorhanden | Fehlt |
|---|---|---|
| Land der Kampagne | Landnummer 4: Trasse **ohne Schienen**, ein Dorf an jedem der ersten neun Halte, gebrochener Viadukt, verschütteter Tunnel, Werk im Norden, untere Häuser am Wasser | In den freien Welten liegen Dörfer im Mittel 6,7 km auseinander, der Plan rechnet mit 3,1 km. |
| Geschichte | Aufgaben, Entscheidungen und Vertrauen für alle acht Kapitel, vier Enden mit Abspann, Geschenke von Freunden und Preise nach dem Ruf | Geschichte für Gäste |
| Gespräche | Mara, Jorin, Kasper, Runa und Levin in Eikdal mit eigenen Gesichtern, Leute an den Halten, Antworten zur Auswahl, Tagebuch | – |
| Bahn | Schienen, Lok, Wagen, Fahrt, Gleisbauwagen, Lücken in Viadukt und Tunnel | Güterfahrten mit Auftrag |
| Strom | Netz mit Grenzen, Dorfanschluss, Reaktor, Tokamak, zwei Städte mit je 1200 Kilowatt mehr Bedarf | – |
| Dörfer | Bewohner, Berufe, Märkte, Reparatur, Zuzug in selbst gebaute Häuser, Wasser durch Rohre, Wachsen durch geliefertes Material | – |
| Ereignisse | Sturm, auch angekündigt zu einem Kapitel, Flutnacht mit Dämmen, Schnee | – |
| Speichern und Netz | Stand der Geschichte im Spielstand | Geschichte für alle Spieler gemeinsam |

Alte Welten bleiben, wie sie sind. Die Kampagne ist eine eigene Wahl beim Anlegen einer Welt.

## Reihenfolge

1. Kern der Geschichte mit eigenen Tests: Aufgaben, Entscheidungen, Vertrauen, Speichern.
2. Land ohne Schienen mit festen Orten und Personen.
3. Gespräche mit Antworten, Tagebuch und Auswahl im Menü.
4. Kapitel 1 und 2 mit Gleisbauwagen, dann in anyOS spielen und Zeiten vergleichen.
5. Kapitel 3 und 4, danach 5 und 6, zuletzt 7 und 8 mit den Enden.
6. Nebenaufgaben jeweils mit dem Kapitel, in dem sie beginnen.
