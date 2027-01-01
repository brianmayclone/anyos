# anySky: Plan

Stand: 2026-12-30. Alle Meilensteine sind gebaut, bis auf das, was unten als offen steht. Siehe [Stand der Arbeit](#stand-der-arbeit). Branch `anySky`.
Das Spiel entsteht vorerst nur lokal, parallel zu anyOS: keine Tickets auf GitHub, kein Push dieses
Branches, kein Merge nach `main`. Commits hier tragen deshalb kein `Refs #N`.
Offene Entscheidungen stehen am Ende. Alle Spielwerte sind Startwerte und werden beim Testen angepasst.

## Worum es geht

**Ein Aufbauspiel über schwebende Fabriken, Raumfahrt und eine KI, die du selbst wieder aufbaust.**

Die Erde liegt unter einer geschlossenen Wolkendecke. Darüber schweben Inseln, die früher eine KI
namens LOTSE in der Luft hielt und versorgte. Eines Tages verstummte sie. Chipfabriken gibt es nicht
mehr, also bauen die Überlebenden mit dem, was sie haben: Messing, Dampf, Röhren und geborgene Rechenkerne.

Du übernimmst eine kleine Werkstattinsel mit einem beschädigten Kern von LOTSE. Du baust Warenketten
auf, versorgst Bewohner, bringst der KI bei, die Fabrik mitzusteuern, und erreichst am Ende den Orbit.
Dort liegt die Antwort auf die Frage: **Warum hat LOTSE aufgehört zu sprechen?**

### Was woher kommt

| Vorbild | Anteil | In anySky |
| --- | --- | --- |
| Anno | trägt das Spiel | Warenketten, Bewohnerstufen, Handel, mehrere Inseln, Blick von oben |
| Fabrikspiele | viel | Bänder, Drohnen, Netze, Nebenprodukte, Engpässe |
| Idle-Tycoon | mittel | läuft in Abwesenheit weiter, Forschung, lange Raumflüge |
| Minecraft | wenig | die Insel wächst Stück für Stück aus Plattformen |

### Abgrenzung zu Forger

| | Forger | anySky |
| --- | --- | --- |
| Rolle | Figur in der Welt | Leitung eines Werks, keine Spielfigur |
| Blick | Ich-Perspektive | frei drehbar von oben |
| Welt | Landschaft aus Blöcken | Inseln aus Plattformen, Gebäude als ganze Maschinen |
| Tätigkeit | graben, bauen, erkunden | planen, verbinden, optimieren, automatisieren |
| Eisenbahn | selbst fahren, als Teil der Geschichte | Strecken und Fahrpläne planen, als Teil der Warenketten |
| Thema | Dörfer, Natur, Überleben | Energie, Raumfahrt, KI, Zukunft |

Auch technisch ist das Spiel unabhängig: kein Code, keine Texturen, keine Töne und keine Werkzeuge
von Forger. Ein Test prüft, dass `anysky` und `libanysky` nichts davon einbinden.

## Optik: zwei Ansichten derselben Fabrik

![Vorlage: Luftschiff im Gewitter](../images/anysky-vorlage.png)

**Vorlage für die Werkansicht** ist dieses Bild: realistisch statt gezeichnet, patiniertes Kupfer, Messing
und genietetes Eisen, ein grünblauer Gewitterhimmel, Regen, warmes Licht auf Metall und grün leuchtende
Zeichen, Lampen und Kabel. Daran wird jedes Gebäude und jedes Fahrzeug gemessen.

![Vorlage: Dampfschlepper vor einer Backsteinfabrik](../images/anysky-vorlage-traktor.png)

Die Vorlage für Schlepper, Straßen und Fabriken: genieteter Kessel, Kupferrohre, offene Zahnräder,
Schwungrad, Messingfelgen mit Stollenreifen, Backstein mit Bogenfenstern und nasses Kopfsteinpflaster.

![Vorlage: große Dampflok mit grünem Licht](../images/anysky-vorlage-lok.png)

Die große Lok zieht lange Züge: genieteter Kessel mit Grünspan, vorn eine Glaskuppel voller Zahnräder,
grüne Scheinwerfer, leuchtende Röhren am Umlauf, mehrere Schornsteine, Tender. Die **kleine Lok** ist
gedrungen und ein einziger Wagen auf vier großen Speichenrädern: Tonnendach aus Grünspankupfer,
Messingspanten, rundes Kabinenfenster mit Manometern, grüne Röhren in den Seiten, eine Lampe am Bug.

| | Werkansicht | Signalansicht |
| --- | --- | --- |
| Richtung | Steampunk und Makerwerkstatt | Matrix |
| Bild | Messing, Kupfer, Nieten, Zahnräder, Dampf, Glasröhren, offene Platinen, Kabelbündel | dunkle Umrisse, darüber leuchtend grüne Ströme aus Zeichen |
| Licht | warmes Glühen vor dunklem Himmel | nur Daten leuchten |
| Zweck | bauen und zusehen | verstehen und optimieren |

Die Signalansicht ist **kein Filter, sondern das wichtigste Werkzeug**. Jeder Strom zeigt eine echte
Ware: Dichte ist Menge, Tempo ist Durchsatz. Wo es stockt, stauen sich die Zeichen und färben sich
bernstein, wo etwas fehlt, reißt der Strom ab. Eine Taste wechselt mit einer kurzen Überblendung.

Die Zeichen sind eine eigene Schrift aus Schaltsymbolen und Zahnradformen. Namen, Zeichenregen und
Figuren aus dem Film werden nicht nachgebaut. Gebäude sehen gebastelt aus, und keines ist nur ein
Kasten: Man soll am Lauf der Maschine erkennen, ob sie arbeitet.

### Bewohner, Häuser und Fahrzeuge

Alles, was in der Werkansicht zu sehen ist, gehört zur selben Steampunk-Welt, auch Drohnen und Raketen.

| Stufe | Kleidung | Häuser |
| --- | --- | --- |
| Schrauber | Lederschürze, Schutzbrille, Werkzeuggürtel | Hütten aus Kesselblech und Schiffsteilen, schiefe Schornsteine |
| Mechaniker | Weste, Schiebermütze, mechanischer Handschuh | Backstein und Messing, Dampfheizung, Zahnraduhr am Giebel |
| Signaltechniker | langer Mantel, Kopfhörer, leuchtende Röhren am Gürtel | Türme mit Antennen, Kabeln und Röhrenlicht |
| Orbitalisten | Druckanzug aus Leder und Messing, runder Helm | Kuppeln aus Glas und Kupfer, Bullaugen, Teleskope |
| Synths | sichtbares Uhrwerk, Porzellangesicht, glühender Kern | Ladenischen in einer Halle voller Spulen |

| Fahrzeug | Aufgabe |
| --- | --- |
| Dampfkarren | bringt Waren vom Lager zu den Häusern |
| Dampfeisenbahn | große Mengen auf langen Wegen, über Brücken auch zu nahen Inseln |
| Glühkopfschlepper nach Art des Lanz Bulldog | zieht schwere Anhänger ohne Schienen, bestellt Felder, treibt über einen Riemen Maschinen an |
| Dampfwalze | baut befestigte Straßen, auf denen alle Fahrzeuge schneller sind |
| Dampfkran und Dampfbagger | bauen große Gebäude und neue Plattformen |
| Dampfomnibus und Dampfautomobil | bringen Bewohner zur Arbeit |
| Einrad | Bewohner unterwegs, nur Zierde |
| Drohne mit Messingrumpf und Propellern | kleine Mengen, auch zwischen Inseln |
| Luftschiffe mit Ballon und Dampfmaschine | verbinden alle Inseln, siehe unten |
| Rakete mit Nieten, Kupferdüsen und Bullaugen | Orbit und Asteroiden |

Alle Fahrzeuge mit Aufgabe fahren wirklich für die Fabrik und lassen sich verfolgen. Selbst steuern
lassen sie sich nicht. Der Schlepper bekommt einen eigenen Namen und eine eigene Form, denn Lanz ist eine Marke.

#### Schwebekern

Der Schwebekern steht auf jeder Insel und ist ihr Wahrzeichen (`view/heart.rs`):

- Genietete Kugel auf einem gestuften Sockel, mit vier großen gravierten Bullaugen. Sie schauen leicht nach oben,
  damit die Spielkamera von jeder Seite hineinsieht.
- Innen brennt der Kern: weiße Mitte, goldene Spiralarme, blaue Blitze an der Glaskugel, drei Kardanringe und ein
  Strahl zwischen zwei leuchtenden Platten. Er schlägt zweimal und ruht dann, wie in der Geschichte.
- Außen vier Glasröhren mit blauem und orangem Plasma, Kupferrohre, Handräder, Manometer, Zahnräder und vier kleine
  Kessel. Der Kopf sitzt auf Federn, aus zwei Ventilen kommt Dampf, und manchmal springt ein Funke auf eine Röhre.
- Nachts liegt sein blaues Licht auf dem Boden ringsum.
- Am Sockel hängt das Schild mit dem geritzten »Ich halte.«. Lesbar ist es nur von nahem, und immer auf Deutsch.

Alles Bewegte und alles Licht folgt aus der Zeit (`view/heart/pulse.rs`), es wird nichts gespeichert. Ohne 3D-Karte
entfallen Glas und Gravur, und die Federn sind von weitem schlichte Säulen.

#### Luftschiffe

Sie sind das Wahrzeichen des Spiels: genähte Hüllen mit Messingrippen, hölzerne Gondeln, große
Propeller, Dampffahnen und nachts leuchtende Bullaugen. Am Himmel ist immer eines zu sehen.

| Luftschiff | Aufgabe |
| --- | --- |
| Kurier | klein und schnell, eilige Waren und Post |
| Frachter | 200 Waren je Fahrt, das Rückgrat zwischen den Inseln |
| Passagierschiff | bringt neue Bewohner und Besucher, die Geld ausgeben |
| Kranschiff | trägt ganze Gebäude und Plattformen auf andere Inseln |
| Forschungsschiff | sucht neue Inseln, sammelt in Stürmen Messwerte |
| Händler | gehört anderen, kauft und verkauft im Hafen |

- **Hafen:** Luftschiffe legen an Ankermasten und Docks am Inselrand an. Dort laden sie Waren,
  Briketts und Wasser. Die Werft baut sie sichtbar Stück für Stück, vom Gerippe bis zur Hülle.
- **Linien:** Du legst Routen mit Halten und Ladelisten fest. LOTSE kann Linien später übernehmen.
- **Ausbau:** Kessel, Hülle, Propeller und Laderaum lassen sich einzeln verbessern, Farbe, Name und
  Wappen frei wählen.
- **Wetter:** Gegenwind bremst, Rückenwind hilft. Mit Dampf fliegen sie auch durch
  elektromagnetische Stürme, wenn die Drohnen längst gelandet sind. Abstürzen können sie nicht.

**Man sieht, wie es läuft:** Bewohner gehen zur Arbeit, stehen am Markt und sitzen abends vor dem Haus.
Bei guter Versorgung leuchten die Fenster, und die Häuser bekommen Anbauten. Fehlt etwas, bleiben
Fenster dunkel, und über dem Haus erscheint die fehlende Ware. In der Signalansicht werden Bewohner
zu Lichtpunkten, die ihre Bedürfnisse als Zeichen mit sich tragen.

## Der Kreislauf

1. **Bauen:** Gebäude setzen, mit Bändern, Rohren und Kabeln verbinden.
2. **Versorgen:** Bewohner verbrauchen Waren, zahlen und steigen auf.
3. **Verstehen:** In der Signalansicht den Engpass finden.
4. **Automatisieren:** LOTSE Aufgaben übergeben und Regeln setzen.
5. **Ausgreifen:** neue Inseln, dann Orbit und Asteroiden.

## Systeme

Jedes System kommt einzeln dazu, wenn das vorige sitzt. So wird das Spiel komplex, ohne am Anfang zu erschlagen.

### Auftrieb

Jedes Gebäude und jede Plattform hat Masse, und der Schwebekern trägt nur eine bestimmte Last. Mehr
Auftrieb kostet Waren und Energie. An der Grenze lässt sich nichts mehr bauen, abstürzen kann die Insel nie.

### Bewohner

| Stufe | Wer | Braucht zusätzlich | Schaltet frei |
| --- | --- | --- | --- |
| 1 | Schrauber | Wasser, Nahrung | Dampf, Metall, Getriebe |
| 2 | Mechaniker | Werkzeug, Kleidung, Heizung | Bahn, Schlepper, Wind- und Wasserkraft, zweite Insel |
| 3 | Signaltechniker | Röhrenradios, Licht | Drohnen, Solarfelder, Rechenleistung, LOTSE |
| 4 | Orbitalisten | Druckanzüge, Medizin | Raumfahrt |
| – | Synths | nur Strom und Rechenleistung | Arbeit an Orten ohne Atemluft |

Fehlt etwas, sinken Einnahmen und Aufstieg. Niemand stirbt oder zieht aus.

**Aufwerten** (`rules/people.rs`) dauert 1, 2 und 3 Minuten Spielzeit bis Stufe 2, 3 und 4. Bezahlt wird am Anfang. Bis das
Gerüst fällt, wohnen, arbeiten und zahlen die Bewohner wie vorher. Solange lässt sich das Haus nicht verladen, ein Abriss
gibt auch die Kosten des Umbaus zurück.

**Zufriedenheit** (`rules/mood.rs`): Jedes Haus hat 0 bis 100 Punkte. Bis zu 60 kommen aus den Waren, bis zu 40 aus
dem Viertel, jeweils gleich verteilt auf das, was die Stufe verlangt. Wer alles bekommt und ruhig wohnt, hat auch ohne
Dampfschänke 80 Punkte.

| Bedürfnis | Erfüllt durch | Ab Stufe |
| --- | --- | --- |
| Ruhe | keine laute Maschine im Umkreis von 3 Feldern | 1 |
| Geselligkeit | Dampfschänke | 1 |
| Sauberkeit | Badehaus | 2 |
| Basteln | Makerspace, selbst laut | 2 |
| Unterhaltung | Lichtspielhaus | 3 |
| Fernweh | Sternwarte | 4 |

Die Gebäude wirken im Umkreis von 8 Feldern und nur, solange sie laufen.

Im Baumenü „Feierabend“ stehen Messinglaterne, Dampfbrunnen und Uhrensäule. Sie wirken bis zu acht Felder weit.
Die beiden Statuen, das Luftschifferdenkmal und der Messingkoloss, erreichen Häuser bis zu zwölf Felder entfernt.
Jede der fünf Arten bringt einem Haus vier zusätzliche Punkte. Mehrere Exemplare derselben Art zählen pro Haus einmal.
Das Haus zeigt seinen Dekobonus an. Die Zufriedenheit erreicht höchstens 100 Punkte.

| Punkte | Folge |
| --- | --- |
| unter 40 | 10 % weniger Arbeit |
| ab 70 | das Haus darf aufsteigen, wenn auch die übrigen Bedingungen stimmen |
| ab 80 | 10 % mehr Arbeit und 5 bis 25 % mehr Einnahmen |

**Erfindungen** (`rules/ideas.rs`): Alle Makerspaces füllen einen gemeinsamen Balken, zufriedene Gäste füllen ihn schneller.
Ist er voll, wählt man eine von drei Ideen. Es gibt zwölf, jede einmal. Während der Abwesenheit wird höchstens eine reif.

**Die Tüftelbank** öffnet sich über den Makerspace oder im Baumenü unter „Feierabend“. Man wählt eine erforschte Maschine als
Grundmodell und bestückt sie mit Kessel, Getriebe, Röhren und Platine. Die Werkbank zeigt vor dem Bau Tempo,
Dampf- und Strombedarf, Lärmreichweite und Störfestigkeit. Jedes Werk nach diesem Entwurf braucht die Bauteile
zusätzlich zum Grundpreis. Bis zu acht benannte Baupläne stehen inselübergreifend im Baumenü bereit. Einen
unbenutzten Entwurf kann man dort wieder an die Werkbank holen und überarbeiten. Neue und geänderte Pläne
werden im eingeschalteten Makerspace der aktuellen Insel gespeichert.

![Die Tüftelbank mit dem Entwurf „Kupferfink“ und seinen vier Instrumenten](../images/anysky-tueftelbank.png)

**Wünsche und Feste** (`rules/pleas.rs`): Ab 30 Bewohnern bittet ab und zu ein Haus um Waren. Wer den Wunsch erfüllt, bekommt
ein Fest: 10 Minuten lang 15 Punkte mehr für die Häuser ringsum. Wer ihn übergeht, verliert nichts.

### Energie, das durchgehende Thema

Fast jede Maschine braucht Energie, vom ersten Hammerwerk bis zum Fernschiff. Die Grundfrage lautet immer:
**robuster Dampf oder moderner Strom?**

| | Dampf | Strom |
| --- | --- | --- |
| Stärke | **unempfindlich gegen elektromagnetische Störungen**, viel Kraft | sauber, reicht weit, braucht keinen Brennstoff |
| Schwäche | braucht Brennstoff und Wasser, verliert mit jedem Meter Rohr Druck | fällt bei Störungen aus, Sonne und Wind schwanken |
| Treibt an | Pressen, Hütten, Pumpen, Bahn, Schlepper, Walzen | Drohnen, Labore, Rechenwerke, LOTSE, Synths |

| Quelle | Leistung | Eigenheit |
| --- | --- | --- |
| Dampfkessel | 100 kW Dampf | 7,5 Briketts und 7,5 Wasser pro Minute |
| Elektrokessel | macht aus 100 kW Strom 80 kW Dampf | 7,5 Wasser pro Minute, keine Briketts, leise. Heizt nicht für Turbinen allein, fällt im starken Sturm aus |
| Dampfturbine | macht aus 100 kW Dampf 60 kW Strom | überbrückt Flauten |
| Solarfeld | 40 kW am Tag, im Mittel 20 kW | über den Wolken immer klar, braucht viel Fläche |
| Windrad | 10 bis 60 kW, im Mittel 30 kW | am besten am Inselrand und auf der Sturmkante |
| Wasserrad und Wasserturbine | 50 kW, gleichmäßig | nur auf Inseln mit Quelle, das Wasser stürzt über den Rand |
| Fusion | 1000 kW | spätes Spiel, braucht Rechenleistung zur Steuerung |

Briketts kommen aus Algen und wachsen nach: Eine Brikettpresse macht in 8 s aus 2 Algen 1 Brikett
und versorgt damit genau einen Kessel. **Speicher:** Druckkessel für Dampf, Batterien und Schwungräder
für Strom, Stausee für Wasser.

**Elektromagnetische Stürme** ziehen regelmäßig vorbei:

| Stärke | Wirkung |
| --- | --- |
| schwach | Drohnen fliegen langsamer, die Signalansicht rauscht |
| mittel | Drohnen landen, Rechenwerke laufen mit halber Leistung |
| stark | Strom aus, LOTSE verstummt. Dampf, Bahn, Schlepper und Luftschiffe laufen weiter |

Ein Sturm kündigt sich an und zerstört nie etwas, er hält nur an. Schutz bieten Abschirmung aus
Kupfer, mechanische Steuerungen und ein Notbetrieb mit Dampf. Wer nur auf Strom setzt, steht still,
wer nur auf Dampf setzt, kommt nicht in den Orbit. Gute Fabriken mischen beides. Die Stürme führen
auch zur Geschichte: LOTSE verstummte im stärksten von allen.

**Rechenleistung** ist das dritte Netz. Rechenwerke machen sie aus Strom und erzeugen dabei Wärme,
die Häuser heizen oder Wasser für Kessel vorwärmen kann.

### LOTSE, die KI

- **Aufgaben:** LOTSE übernimmt Bereiche, etwa Drohnen verteilen, Rezepte umschalten, Lager
  ausgleichen oder Energie sparen. Jeder Bereich kostet Rechenleistung.
- **Regeln:** Du baust sie aus Bausteinen: „Wenn Messing unter 50, dann Getriebe anhalten.“
- **Lernen:** Je länger ein Bereich läuft, desto besser wird er. Das sind feste Spielwerte, kein echtes KI-Modell.
- **Freiheit:** Je Bereich wählst du Vorschlagen, Nachfragen oder Selbst handeln. Mehr Freiheit
  bringt mehr Leistung, aber LOTSE verfolgt dann auch eigene Vorhaben und verbraucht dafür Waren.
  Gebäude reißt sie nie ohne Zustimmung ab.
- **Folge:** Wie viel Freiheit du gibst, bestimmt das Ende der Geschichte.

### Lochkarten

Regeln, die mit Dampf laufen (`rules/cards.rs`). Es gibt sie vor LOTSE, sie kosten keine Rechenleistung, und kein
Sturm hält sie auf. LOTSE bleibt bequemer: Sie prüft alle Regeln alle 15 Sekunden und denkt selbst mit.

| | Große Karten | Kleine Karten |
| --- | --- | --- |
| Spalten | 80, eckige Löcher | 96, runde Löcher in drei Reihen |
| Bedingungen je Karte | eine | bis zu zwei |
| Forschung | Lochkarten, nach den Mechanikern | Kleine Karten, nach den Signaltechnikern |
| Leser | Kartenleser, laut, 5 s je Karte | Kompaktleser, leise, 2,5 s je Karte |
| Stapel je Insel | 8 Karten | 10 Karten |

- **Stanzen:** Dafür muss auf der Insel ein Kartenlocher laufen. Herausnehmen und Umsortieren geht immer.
- **Bedingungen:** Bestand einer Ware, Sturm (ab mittlerer Stärke, 90 Sekunden vorher) und Nacht, jeweils auch umgekehrt.
- **Reihenfolge:** Für jede Gebäudeart gilt die letzte Karte, die zutrifft. Trifft keine zu, gilt das Gegenteil der ersten.
- **Vorrang:** Kleine Karten gehen vor großen, beide vor LOTSE. Das gilt nur, solange der Stapel gelesen wird.
- **Keine Sackgasse:** Kartenlocher, Leser, Dampfkessel und Elektrokessel lassen sich nicht per Karte abschalten.
- **Mehrere Leser** einer Größe teilen sich den Stapel und sind zusammen schneller.
- Die Löcher sind der echte Code (`view/punch.rs`), die Regel lässt sich also von der Karte ablesen.

![Eine kleine Karte wird gestanzt](../images/anysky-lochkarten.png)

**Erinnerungskarten** (`rules/memory.rs`): Auf sechs Inseln liegt je ein Stapel mit fünf Karten von LOTSE, durcheinander
und verwittert. Text, Kartennummer und ein Bleistiftstrich quer über den Stapel verraten die Reihenfolge. Ein laufender
Leser liest den sortierten Stapel ein. Das erzählt ein Stück Geschichte, und LOTSE gewinnt in jeder Aufgabe Erfahrung.

### Raumfahrt

| Schritt | Bringt |
| --- | --- |
| Höhenluftschiff | Karte der oberen Luftschichten, erster Schritt zum Orbit |
| Startturm und Rakete | Satelliten: mehr Reichweite für Drohnen, Wettervorhersage |
| Orbitalstation | eigene Baufläche ohne Auftriebsgrenze, dafür mit Hitze und Luft als Problem |
| Asteroidenflüge | seltene Metalle, Flüge dauern Stunden und laufen in Abwesenheit |
| Fernschiff | Schlussprojekt, danach geht das Spiel weiter |

### Inseln

| Insel | Besonderheit | Rohstoff |
| --- | --- | --- |
| Werkstatt | Start | Schrott, Wasser |
| Glasbank | viel Staub, verstopft Filter | Quarz |
| Sturmkante | viel Wind, häufige elektromagnetische Stürme | Windkraft, Kupfer |
| Quellinsel | Wasserfälle über den Rand | Wasserkraft, Ackerland |
| Gewächsinsel | Reste alter Biotechnik | Fasern, Wirkstoffe |
| Altes Rechenzentrum | abgeschaltete Teile von LOTSE | Rechenkerne |
| Startfeld | verlassener Raumhafen | Raketentechnik |

## Wirtschaft

Ziel für die fertige Fassung: etwa 45 Waren und 70 Gebäude. Die ersten Ketten, durchgerechnet:

| Gebäude | Takt | Verbraucht | Liefert | Pro Minute |
| --- | --- | --- | --- | --- |
| Kondensator | 3 s | – | 1 Wasser | 20 |
| Algentank | 6 s | 1 Wasser | 1 Alge | 10 |
| Garküche | 6 s | 1 Alge, 1 Wasser | 1 Nahrung | 10 |
| Schrottfänger | 4 s | – | 1 Schrott | 15 |
| Sortierwerk | 8 s | 2 Schrott | 1 Stahl, 1 Buntmetall | je 7,5 |
| Messinghütte | 8 s | 1 Buntmetall | 1 Messing | 7,5 |
| Getriebewerkstatt | 8 s | 1 Stahl, 1 Messing | 1 Getriebe | 7,5 |
| Staubabscheider | 4 s | – | 1 Quarz | 15 |
| Glashütte | 8 s | 2 Quarz | 1 Glas | 7,5 |
| Röhrenwerk | 8 s | 1 Glas, 1 Messing | 1 Röhre | 7,5 |
| Kernwerk | 16 s | 2 Röhren, 1 Getriebe | 1 Rechenkern | 3,75 |

- **Einstieg:** Kondensator, Algentank und Garküche passen genau 1 : 1 : 1.
- **Fortgeschritten:** 2 Kernwerke brauchen 2 Röhrenwerke, 2 Glashütten, 2 Staubabscheider,
  1 Getriebewerkstatt, 3 Messinghütten, 3 Sortierwerke und 3 Schrottfänger, zusammen 18 Gebäude.
- **Nebenprodukte:** Dabei bleiben 15 Stahl pro Minute übrig. Werden sie nicht verbraucht, blockiert
  das Sortierwerk. Daraus entstehen Plattformen, oder du verkaufst sie. Solche Knoten sind der Reiz der späteren Ketten.

**Keine Sackgassen:** Wasser und Schrott gehen nie aus, und Abriss erstattet alles. Kondensator,
Algentank, Brikettpresse und Schrottfänger sind kostenlos und laufen von Hand auch ganz ohne Energie.
So lässt sich jeder erloschene Kessel wieder anheizen.

**Energie rechnet mit:** Die Tabelle nennt nur Waren. Kessel, Turbinen und Leitungen kommen dazu,
bei der Kernkette also auch die Frage, was im Sturm weiterlaufen soll.

**Transport:** Bänder tragen 60 Waren pro Minute, aber nur auf der Insel. Drohnen fliegen auch
zwischen Inseln, tragen 4 Waren und schaffen bei 100 m Abstand etwa 8 pro Minute. Luftschiffe
übernehmen große Mengen: Ein Frachter schafft bei 500 m Abstand etwa 75 pro Minute (10 m/s, zweimal
30 s Laden). Ein Zug mit 4 Wagen zu 50 Waren schafft auf einem Rundkurs von 400 m
etwa 170 pro Minute (8 m/s, 20 s Laden), braucht aber Platz für Gleise. Dampfkarren beliefern die Häuser über Wege. Wie viele Häuser ein
Lager versorgt, hängt vom Weg ab, wie bei den Marktplätzen in Anno.

## Technik

### Aufteilung

| Ort | Inhalt |
| --- | --- |
| `libs/libanysky` | `rules`: alle Regeln und das Speicherformat. `view`: Modelle, Shader, Anzeigen. `play`: Werkzeuge, Fenster, Kamera. `no_std`, ohne Systemaufrufe |
| `apps/anysky` | Fenster, Eingabe, `libgl`, Schrift und Dateien von anyOS |
| `tools/anysky-host` | dasselbe Spiel unter Linux, dazu Bilder nach einem Script. `tests/` prüft Regeln, Bedienung und Shader |

Waren, Gebäude und Rezepte stehen in Tabellen, nicht im Programmablauf. Ein Test rechnet jede Kette
nach und meldet Waren ohne Quelle oder ohne Abnehmer. Die App ändert die Welt nur über Befehle,
damit sich Abläufe in Tests nachspielen lassen. LOTSE benutzt dieselben Befehle.

### Welt

Jede Insel ist ein Raster von höchstens 128 × 128 Feldern mit bis zu 8 Ebenen für Brücken, Rohre und
Bänder. Erweitert wird sie in Plattformen von 4 × 4 Feldern. Gebäude sind eigene Objekte mit Grundfläche und Anschlüssen.

### Simulation

- **Ein Modell:** Offenes Spiel und Abwesenheit benutzen denselben Code, auch für LOTSE und Raumflüge.
- **Ereignisse statt Takte:** Gebäude melden, wann sie fertig sind, Bänder, wann etwas ankommt.
  Wartende Gebäude kosten nichts.
- **Netze:** Dampf, Strom und Rechenleistung werden nur neu gerechnet, wenn sich etwas ändert.
  Wetter und Stürme folgen aus dem Startwert der Welt, damit sie auch in Abwesenheit gleich ablaufen.
- **Ganze Zahlen und feste Reihenfolge:** Gleicher Stand und gleiche Befehle ergeben immer dasselbe.
- **Abwesenheit:** zuerst höchstens 8 Stunden, mit Forschung bis 24. Danach berichtet LOTSE, was
  entstanden ist und was gefehlt hat. Die Zeit kommt aus `anyos_std::sys::time` (UTC). Geht die Uhr
  rückwärts, zählt sie als null.

Überschlag für 8 Stunden: 500 Gebäude mit 8 s Takt sind 1,8 Millionen Durchläufe. Bei zehn Ereignissen
je Durchlauf und angenommenen 100 bis 200 ns je Ereignis dauert das 2 bis 4 Sekunden, ohne Netze und
LOTSE. Gemessen ist das noch nicht. Reicht es nicht, wird abschnittsweise hochgerechnet: ein Stück
genau rechnen, Raten messen, bis zum nächsten vollen oder leeren Lager springen.

### Darstellung

- Gebäude entstehen aus Bauteilen wie Kessel, Zahnrad, Rohr, Röhre und Platine. So sehen 70 Gebäude
  verschieden und trotzdem zusammengehörig aus.
- Zahnräder, Kolben, Waren und Signalströme bewegt der Shader anhand der Zeit. `libgl_client` hat
  kein Instancing, deshalb liegen gleiche Teile gesammelt in Puffern.
- Bewohner auf den Wegen sind reine Darstellung und werden aus dem Stand der Häuser abgeleitet. Die
  Simulation rechnet je Haus, nicht je Person. Wie viele zu sehen sind, hängt von der Grafikleistung ab.
- Figuren, Häuser und Fahrzeuge entstehen aus demselben Baukasten wie die Maschinen.
- Beide Ansichten benutzen dieselbe Geometrie mit anderen Shadern.
- Ohne Grafikkarte läuft das Spiel mit weniger Licht und Dampf.

### Speichern und Rechte

- Spielstände liegen in `~/.anysky`, unter Linux in `saves`: je Spiel `N.anysky`, der Stand davor als `N.old`.
  Eine neue Datei ersetzt die alte erst, wenn sie vollständig ist. `settings.txt` hält die Einstellungen.
- Was in den Dateien steht, legt `play/shelf.rs` fest. Die Programme darum herum können nur Dateien lesen und
  schreiben. Die Insel der ersten Fassung wird einmal übernommen, ihre Datei bleibt unverändert.
- Im Fenster »Spielstände« lassen sich Spiele als `Name.anysky` exportieren und importieren (`play/parcel.rs`). Das Programm
  darum herum fragt nach der Datei: unter anyOS mit dem Dateidialog, unter Linux mit `zenity`, das beim Export nur nach dem Ordner fragt. Ein Import wird geprüft und
  bekommt immer eine freie Nummer, vorhandene Spiele bleiben unberührt.
- Größen und Verweise werden beim Laden geprüft, damit beschädigte Stände nichts zum Absturz bringen.
- `Info.conf` nennt nur die nötigen Rechte, nicht `all` und nicht `network`. Der Kernel bleibt unverändert.

## Meilensteine

| Nr. | Inhalt | Fertig, wenn |
| --- | --- | --- |
| 1 | **Stilprobe:** App, Kamera, eine Insel, drei laufende Maschinen, zwei Häuser, einige Bewohner, Dampfkarren, Schlepper und Luftschiff, beide Ansichten | Die Optik gefällt. 30 FPS bei 800 × 600 mit dem Software-Renderer |
| 2 | **Fabrikkern:** Rezepte, Lager, Bänder, Auftrieb, Speichern | Nahrungskette liefert 10 pro Minute. 8 Stunden am Stück und in Teilen ergeben denselben Stand. 500 Gebäude brauchen höchstens 5 s |
| 3 | **Erste spielbare Fassung:** Stufen 1 und 2, Dampf, erste Fahrzeuge, Geld, Forschung, Getriebekette, Abwesenheit, Einführung | Jemand ohne Vorwissen versorgt in 20 Minuten die ersten Bewohner. **Hier entscheiden wir, ob es Spaß macht** |
| 4 | **Energie und Inseln:** Strom aus Solar, Wind und Wasser, Speicher, Stürme, Eisenbahn, Drohnen, Hafen, Werft und Luftschiffe, Glasbank, Sturmkante und Quellinsel | Zwei Inseln versorgen sich auch in Abwesenheit. Eine gemischte Fabrik übersteht einen starken Sturm, eine rein elektrische steht still und läuft danach von selbst wieder an |
| 5 | **LOTSE:** Rechenleistung, Kernkette, Regeln, Freiheit je Bereich | Eine Fabrik läuft 24 Stunden Spielzeit nur unter LOTSE |
| 6 | **Raumfahrt:** Stufe 4, Synths, Rakete, Orbitalstation, Asteroiden | Vom Start bis zur ersten Asteroidenfracht ohne Sackgasse |
| 7 | **Geschichte und Feinschliff:** übrige Inseln, Fernschiff, Enden, Ton, Musik, Übersetzungen | Durchspielbar, Aufnahme in den App-Katalog |

Nicht in der ersten Version: Mehrspieler, Kampf, Mods, Fassungen für andere Systeme.

## Stand der Arbeit

Gemessen am 2026-12-29:

| Ziel | Ergebnis |
| --- | --- |
| 30 FPS ohne 3D bei 800 × 600 | leere Insel **fast erreicht:** 28 FPS bei 1000 × 620, VM mit 4 Kernen. Große Stadt **nicht erreicht:** höchstens 26 FPS, auf einem belasteten Host etwa 20 |
| 8 Stunden am Stück und in Teilen gleich | erreicht, Byte für Byte |
| 500 Gebäude in höchstens 5 s | 419 Gebäude, 8 Stunden: 1,3 s auf dem Host |
| Erste Bewohner in 20 Minuten | per Script: 30 Bewohner nach 4,5 Minuten. Mit einem Menschen noch nicht geprüft |

**Gebaut** (2026-12-30), 25 Waren, 58 Gebäude, 5 Dekorationen, 30 Forschungen, 8 Inseln:

- Energie: Dampf, Elektrokessel, Turbine, Wind, Sonne, Wasserrad, Fusion, dazu Druckkessel und Batterie.
- Fahrzeuge: Karren, zwei Loks, Schlepper auf Äckern, Walze für schnelle Straßen, Drohnen, Omnibus, eigene Luftschiffe
  mit Farben und Wappen, Kran- und Forschungsschiff und Raketenfähre.
- Bewohner in vier Stufen und Synths, mit Zufriedenheit, Wünschen, Festen und Erfindungen (Fenster „Bewohner“, Taste Z).
  Abends gehen sie aus, die Fenster leuchten je nach Zufriedenheit, die Signalansicht färbt die Häuser danach.
  Ein Klick auf „in 14 von 37 Häusern“ markiert die betroffenen Häuser auf der Insel und rückt sie ins Bild.
- Alltag auf den Wegen und daneben, nur fürs Auge und aus Uhr und Stand der Häuser abgeleitet (nicht gespeichert):
  - Kinder, Erwachsene und Alte mit Gelenken, Schrittlänge nach Größe, Gesten und Atem (`view/motion.rs`, `view/actors.rs`).
  - Spaziergänger bleiben an Denkmälern, Brunnen und Uhren stehen, schauen und unterhalten sich. Auch auf dem Gehweg
    halten zwei für ein Gespräch an (`view/street/meet.rs`).
  - Auf Äckern wird gehackt, gesät und gemäht. Pflügt der Schlepper, treten die Leute an den Rand. Vor den Häusern wird
    gefegt, geplaudert und abends auf der Bank gesessen, an der Sternwarte schaut nachts jemand hinauf (`view/life.rs`).
  - Feldarbeiter wohnen in Häusern der Umgebung, höchstens 48 Felder Weg entfernt. Sie gehen morgens mit dem Werkzeug
    los und abends heim (`view/street/hands.rs`, Wege in `ways.rs`). Lohnt es sich, fahren sie mit dem Omnibus: Er hält,
    wo jemand ein- oder aussteigen will, und sie sitzen oben. Ohne bewohntes Haus an der Straße bleibt der Acker leer.
  - Für Äcker nebeneinander reicht eine Straße: Karren beliefern die hinteren über den vorderen (`rules/carts.rs`), und
    die Leute gehen von Ecke zu Ecke über die Nachbaräcker. Sie warten dort, bis kein Schlepper kommt.
  - Der Ackerschlepper fährt aus dem Hof über die Straße zum Acker, pflügt vier Reihen und nimmt den nächsten, direkt
    hinüber oder über die Straße (`view/street/farm.rs`). Er biegt erst ein, wenn alle am Rand stehen. Nach jeder Runde,
    abends und ohne Brennstoff fährt er heim. Nur ohne Straße fährt er quer über die Wiese. Der Ertrag hängt davon nicht ab.
  - Nachts tragen manche eine Laterne, die den Boden beleuchtet. Bei Sturm sitzt niemand draußen, und vom Feld gehen alle heim.
- Seit Version 6 bleiben Baupläne und ihre Maschinen im Spielstand erhalten. Version 7 aktualisiert beim Laden von Version 6 den Dekobonus für die größere Reichweite. Version 8 enthält die Lochkarten, Version 9 laufende Umbauten von Häusern. `tests/saves.rs` prüft die Versionen 1 bis 8.
- Tüftelbank im Makerspace mit benannten Bauplänen für eigene Maschinen. In anyOS unter QEMU wurde „Kupferfink“
  entworfen, gespeichert, neu geladen und als „Messingfink“ gebaut. Der Werkbankdialog wurde im Software-Renderer
  und über VirGL2 auf einer RTX 2060 geprüft.
- Lochkarten mit 80 und 96 Spalten und sechs Stapel Erinnerungskarten (Taste C). Im Script zeigt sie `cards`.
- LOTSE mit sechs Aufgaben, Vorschlägen, eigenen Regeln und eigenen Plänen. Drei Enden der Geschichte.
- Satellit, Orbitalstation, Asteroidenflug und Fernschiff.
- Startbildschirm, beliebig viele Spielstände, Einstellungen, Karte, Logbuch, Gebäudeübersicht (Taste G).
- Schriftzug auf dem Startbildschirm als Maschine (`view/sign.rs`, Buchstaben aus `view/cast.rs`): Zahnräder, Ziffernröhren, Rauch und ein Luftschiff. Ist das Fenster zu schmal, steht der Name klein im Kasten.
- Klang und Musik, vom Spiel selbst berechnet (`libanysky/src/sound`).
  - Jede Insel und der Startbildschirm haben einen eigenen Musikstil (`sound/tunes.rs`), aus dem `sound/music.rs` immer
    neue Stücke macht. Beim Inselwechsel wird sie aus- und danach die andere eingeblendet.
  - Auf dem Flug läuft die alte Dampfmaschine des Luftschiffs mit (`sound/engine.rs`): Maschinentelegraf, Zylinder,
    Ventile, Getriebe und Propeller. Sie kommt auf Touren und wird bei der Ankunft gedrosselt.
  - Ein angeklicktes Gebäude ist von innen zu hören (`sound/spots.rs`, `sheets.rs`, `deeds.rs`), die Musik tritt solange
    zurück. Steht der Betrieb, bleibt nur der leise Raum. Neue Gebäude bekommen ihren Klang in `play/ears.rs`.
    Im Script wählt `choose Tavern` ein Gebäude, `record` nimmt es auf.
- Flug zwischen den Inseln (`play/voyage.rs`, `view/voyage.rs`): Die Kamera folgt knapp vier Sekunden einem Luftschiff durch
  eine Wolkenbank, zur Orbitalstation und zurück einer Rakete. Ein Klick, Leertaste, Eingabe oder Escape kürzt ab.
  Im Script zeigt ihn `fly Spring`.

**Offen:**

- Klang unter anyOS nach den jüngsten Änderungen prüfen.
- Ein Mensch hat das Spiel noch nicht bis zum Ende gespielt. Preise und Zeiten der späten Stufen sind Schätzungen.
- Tempo ohne 3D-Karte bei großen Städten.
- Übersetzungen und App-Katalog.
- Bewusst einfacher als geplant: Rechenleistung ist ein gemeinsamer Vorrat ohne Leitungen und Wärme.

Auf jedem zusammenhängenden Gleis fährt ein Zug. Karren, Omnibus und Fußgänger warten an Übergängen auf den Zug, auch kurz bevor er abfährt, und fahren einander nicht um (`view/street.rs`). Das ist nur das Bild: Lieferzeiten rechnen die Regeln ohne Stau.

## Ideen

Für Jahreszeiten, öffentliche Verwaltung, Kinder, Spielplätze, Schulen und Ausbildung gibt es einen
[eigenen Stufenplan zum Stadtleben](anysky-stadtleben.md).

Gesammelt am 2026-12-30, noch nicht entschieden und ohne Spielwerte. Auch hier gilt: Nichts wird zerstört,
es gibt keine Sackgassen und keine Spielfigur.

| Idee | Worum es geht | Reiz |
| --- | --- | --- |
| **Königswelle und Riemen** | Eine große Dampfmaschine treibt über Wellen und Lederriemen eine ganze Halle an. Das spart Rohre, die Maschinen müssen aber in einer Reihe stehen | Rätsel beim Anordnen |
| Blitzfänger | Tesla-Türme laden im Sturm die Batterien | Die Gefahr wird zur Ernte |
| Rohrpost | Kapseln in Glasröhren, schnell und sturmfest, nur für kleine Mengen | Weiterer Weg für eilige Waren |
| Reparaturcafé | Schrottfänger finden ab und zu ein defektes Fundstück. Repariert wird es ein Einzelstück mit kleinem Bonus | Sammeln, Reparieren statt neu kaufen |
| Maker-Messe | Luftschiffe bringen regelmäßig Gäste, die eigene Erfindungen ansehen. Je origineller, desto mehr Besucher | Bühne für Tüftelbank und Erfindungen |
| Drucker aus Messing | Stellt jedes Bauteil her, aber sehr langsam | Hilft bei Engpässen, ersetzt keine Kette |
| Baupläne als Text | Teile der Fabrik als kurzer Code zum Kopieren und Einfügen, ohne Netzwerk | Teilen mit anderen |
| Großes Uhrwerk | Wahrzeichen in vielen Bauabschnitten. Zur vollen Stunde zeigen Figuren, was die Insel gerade herstellt | Langes Ziel, Blickfang |
| Dampforgel | Spielt im Takt der Fabrik: harmonisch, wenn alles läuft, schief bei einem Engpass | Engpässe hören |
| Luftschiffrennen | Das eigene Schiff tritt gegen Händler an, Wind und Ausbau entscheiden | Nutzen für ausgebaute Schiffe |
| Funkraum | An Skalen Sender suchen: Bruchstücke von LOTSE, Hinweise auf Inseln, Morsezeichen | Erzählt die Geschichte |
| Tauchglocke | Eine Kapsel am Seil sinkt unter die Wolkendecke und holt Fundstücke der alten Welt herauf | Gegenpol zum Weg nach oben |

Vorgeschlagene Reihenfolge: zuerst Blitzfänger und Rohrpost, weil Stürme, Batterien und Transport schon da
sind. Die Tüftelbank wurde vorgezogen. Der vollständige Spieltest durch einen Menschen steht weiter aus.

## Testen

- **Regeln:** auf dem Host, ohne anyOS und ohne VM.
- **Bild:** `tools/anysky-host --shots ORDNER [SCRIPT]` zeichnet mit OpenGL ES des Hosts. Die Schritte
  eines Scripts stehen in `tools/anysky-host/src/main.rs`.
- **Fenster und Klang:** Die Schritte `title`, `open Settings`, `act Continue` und `record name 10` zeigen
  Startbildschirm und Fenster und schreiben eine WAV-Datei.
- **Shader:** `libgl` setzt für unbekannte Funktionen still 0 ein, auch für `step` und `smoothstep`.
  `tests/shaders.rs` lässt deshalb nur bekannte zu.
- **Alles ausprobieren:** Auf dem Startbildschirm die linke Alt-Taste halten und `anysky` tippen. Das legt einen neuen
  Spielstand „anysky“ an und öffnet ihn: alle neun Inseln besiedelt, jedes Gebäude, jede Schiffsklasse, zwei Züge und
  in jedem Fenster etwas zu entscheiden. Satellit und Fernschiff stehen startbereit, zwei Forschungen sind offen. Der Stand liegt als `play/showcase.save` im Spiel
  und entsteht in `tools/anysky-host/src/showcase.rs`. Kommt ein Gebäude dazu, dort eintragen und ihn mit den Schritten
  `showcase` und `save showcase.save` neu erzeugen. `tests/showcase.rs` meldet, was fehlt.
- **Bewohner ansehen:** `evening` ist die Stadt mit allen Orten für den Feierabend, `dusk` wartet bis zum Abend,
  `rebuild` wertet alle Häuser auf, die es können, `feast` beginnt ein Fest und `ripe` macht eine Erfindung reif.
  `life` ist die Stadt mit Äckern und Denkmälern, `hour 250` wartet bis zu dieser Tageszeit (in Tausendsteln, 500 ist
  Nachtbeginn), `find Hoe 0.8 0.35 2.4` schaut jemanden bei einer Tätigkeit an (auch `Walk`, `Meet`, `Gaze`), `show Deeds`
  zeigt alle Haltungen nebeneinander. `find HandWalk`, `HandWait`, `HandRide` und `HandOff` finden Feldarbeiter unterwegs. `find Tractor` zeigt den Ackerschlepper.
  `farm` ist die Stadt mit Äckern ohne eigene Straße. `tests/life.rs` prüft Körper, Tageszeiten, Begegnungen und den
  Arbeitsweg über zwei Tage.
- **Fahrzeuge ansehen:** `show LargeEngine x y z drehung rollweg` in einem Script, dazu `SmallEngine`,
  `Tractor`, `Ship`, `Track`, `People` und `Finer`; `train drehung neigung abstand` schaut auf den ersten Zug; `bare` blendet die Tafeln aus.
- **anyOS selbst:** QEMU am Ende jedes Meilensteins, einmal mit und einmal ohne 3D.

### Stand der Darstellung

Oberflächen, Himmel und Rauch werden beim Start berechnet (`view/skin.rs`), es gibt keine Bilddateien.
Schatten fallen auf alles, was fest steht; Fahrzeuge und Personen werfen nur einen weichen Fleck.
Klares Glas wird nach allem anderen gezeichnet, das fernste zuerst (`view/tanks.rs`). Die Tafeln und
Fenster sind Schilder aus Messing mit Zeigern und Zahnrädern (`view/dress.rs`). Der Glaskessel darin ist einmal
gemalt, Sud, Blasen und Glühfäden werden in jedem Bild neu dahinter gezeichnet (`view/vessel.rs`). Vorlagen dafür:
`docs/images/anysky-vorlage-tank.png` und `docs/images/anysky-vorlage-menue.png`.

Jedes Modell gibt es in vier Stufen (`view/models.rs`): Was kleiner als ein Bildpunkt ist, fällt weg, was
außerhalb des Bildes liegt, wird nicht gezeichnet. Die Insel liegt in Kacheln, ein neuer Weg baut nur seine neu.
Ohne 3D-Karte sind Boden, Häuser und Himmel auf den schnellen Weg von `libgl` zugeschnitten (`SWIFT_FS`).
Er hängt an den Namen `vLighting` und `vTexCoord`.

| Rechner | Bilder je Sekunde |
| --- | --- |
| Linux, RTX 2060, große Stadt, 1280 × 800 | etwa 160, mit Zurücklesen (2026-12-31), vorher etwa 70 |
| anyOS in QEMU ohne 3D, leere Insel | 28, vorher 14 |
| anyOS in QEMU ohne 3D, große Stadt (2027-01-01) | höchstens 26, vorher 18. Auf belastetem Host etwa 20, vorher 17 |
| anyOS in QEMU, VirGL auf dem Prozessor gerechnet, große Stadt | 7 |

anyOS einzeln gemessen am 2026-12-29 bei 1000 × 620 mit 4 Kernen, die große Stadt ohne 3D wieder am 2027-01-01. Auf echter Hardware
unter anyOS noch nicht geprüft.

### Leistung

Umgesetzt am 2026-12-31, gemessen auf dem Host in der großen Stadt:

| Was | Vorher | Nachher |
| --- | --- | --- |
| Bild nach dem Bau eines Kabels oder Hauses | 100 bis 115 ms | 8 bis 13 ms |
| dasselbe ohne 3D | etwa 60 ms | 3 bis 4 ms |
| Die Walze macht ein Feld fest | 90 bis 140 ms, alle 3,5 s | keines über 30 ms |
| Rechenzeit des Prozessors je Bild | 3,2 ms | 1,7 ms |
| Bild zurücklesen für das Fenster unter Linux | 9,8 ms | 2,4 ms |

- **Schatten:** Die Karte bleibt im Speicher (20 MiB, ohne 3D 5 MiB). Neu gemalt und geladen wird nur, wo sich ein
  Schatten ändert (`view/shade.rs`). `tests/shade.rs` prüft, dass dabei dasselbe herauskommt wie beim Malen der ganzen Karte.
- **Was sich bewegt:** Zahnräder, Räder, Reifen, Rumpf und Kopf entstehen einmal und werden dann nur noch
  eingesetzt (`view/parts.rs`), höchstens 24 MiB.

Ohne 3D zeichnet `libgl`. Gemessen am 2027-01-01 mit der großen Stadt, alt und neu abwechselnd, jeweils der beste Wert:

| Was | Vorher | Nachher |
| --- | --- | --- |
| Ganzes Bild in QEMU, 4 Kerne | 54,6 ms | 37,9 ms |
| Rechenzeit für halb durchsichtige Flächen, auf dem Host | 58,0 ms | 20,7 ms |
| Rechenzeit für deckende Flächen, auf dem Host | 32,2 ms | 24,4 ms |

- **Tafeln der Oberfläche:** Sie brauchten mehr als die Hälfte der Rechenzeit, weil jeder Punkt den allgemeinen Weg mit
  Shader ging. Programme, die nur Bild mal Farbe rechnen, erkennt `libgl` jetzt selbst (`rasterizer/tinted.rs`).
- **Mischen und Abtasten:** Die vier Kanäle werden zusammen gerechnet. 11 Vergleichsbilder sind Byte für Byte gleich,
  `tests/graphics/gl_tinted.rs` sichert das Rechnen ab.

Noch offen, nach erwartetem Nutzen:

| Was | Warum |
| --- | --- |
| 30 FPS ohne 3D in der großen Stadt | Es fehlen knapp 5 ms je Bild. Vom besten Bild entfallen etwa 18 ms auf das Füllen, 10 ms auf die Eckpunkte (71.000 Dreiecke) und 9 ms auf alles außerhalb von `libgl`. Zuerst die 9 ms aufschlüsseln, dann weniger Dreiecke in der Ferne |
| `libgl` beim Zusammenführen mit `main` | Der Branch fragt den Prozessor nach seinen Kernen (`34f59b657`), `main` weckt die Helfer besser (`0ca91dec1`, `2c0eafdb8`). Es braucht beides: Mit `main` allein läuft nur ein Helfer, gemessen etwa 8 FPS |
| Bewegliche Teile auf der Grafikkarte drehen | Je Bild gehen weiter 7 MB an die Karte, aus der Nähe fast 10. Braucht einen Shader mit voller Drehung und gebündelte Aufrufe |
| Start | Etwa 1,7 s auf dem Host, vermutlich vor allem für die Oberflächen (`view/skin.rs`). Noch nicht aufgeschlüsselt |

Kleinigkeiten, jede höchstens etwa 0,15 ms je Bild:

- Wartende Karren suchen ihren Weg in jedem Bild neu (`Mover::errand`). Den Weg behalten, bis Platz ist.
- Der Himmel ohne 3D (`haze`) rechnet seine 252 Felder immer neu. Nur nötig, wenn Kamera oder Wolken sich bewegen.
- Arme und Beine der Bewohner, Blasen in den Tanks und die Flügel der Windräder als Teile behalten.
- Den Platz für Rauch, Schilder und Tafeln wie bei `corners` von Bild zu Bild weiterverwenden.
- Ohne 3D werden zwei Schattenkarten geladen, meist wird nur eine gezeigt.

## Risiken

| Risiko | Gegenmittel |
| --- | --- |
| Der Umfang ist groß | Jeder Meilenstein ist für sich spielbar. Ab 4 nur weiter, wenn 3 Spaß macht |
| Komplexität überfordert | Ein System nach dem anderen, die Signalansicht erklärt Engpässe |
| Die Optik kostet zu viel Leistung | Stilprobe und Messung zuerst |
| LOTSE nimmt dem Spieler das Spiel ab | Rechenleistung ist knapp, Layout und Ausbau bleiben beim Spieler |
| Nachrechnen dauert zu lange | Messung in Meilenstein 2, Hochrechnung als Ausweg |

## Entscheidungen

Fest: unabhängig von Forger, eher Anno als Minecraft, Science-Fiction mit Raumfahrt und KI, Optik aus
Matrix, Steampunk und Makerszene. Energie ist das durchgehende Thema. Bewohner in Stufen, sie selbst, ihre Häuser und alle Fahrzeuge im
Steampunk-Stil.

| Offen | Vorschlag |
| --- | --- |
| Eigenwille von LOTSE | Ja, mit einstellbarer Freiheit je Bereich |
| Geschichte | Leichter roter Faden mit mehreren Enden, freies Bauen steht im Vordergrund |
| Abwesenheit | 8 Stunden, mit Forschung bis 24 |
