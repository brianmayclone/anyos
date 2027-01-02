# anySky: Plan

Stand: 2027-01-01. Alle Meilensteine sind gebaut, bis auf das, was unten als offen steht. Siehe [Stand der Arbeit](#stand-der-arbeit). Branch `anySky`.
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
| Fernweh | [Sternwarte](#das-steampunk-observatorium) | 4 |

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
Ist er voll, wählt man eine von drei Ideen. Es gibt fünfzehn, jede einmal. Während der Abwesenheit wird höchstens eine reif.

**Die Tüftelbank** öffnet sich über den Makerspace oder im Baumenü unter „Feierabend“. Man wählt eine erforschte Maschine als
Grundmodell und bestückt sie mit Kessel, Getriebe, Röhren und Platine. Die Werkbank zeigt vor dem Bau Tempo,
Dampf- und Strombedarf, Lärmreichweite und Störfestigkeit. Jedes Werk nach diesem Entwurf braucht die Bauteile
zusätzlich zum Grundpreis. Bis zu acht benannte Baupläne stehen inselübergreifend im Baumenü bereit. Einen
unbenutzten Entwurf kann man dort wieder an die Werkbank holen und überarbeiten. Neue und geänderte Pläne
werden im eingeschalteten Makerspace der aktuellen Insel gespeichert.

![Die Tüftelbank mit dem Entwurf „Kupferfink“ und seinen vier Instrumenten](../images/anysky-tueftelbank.png)

**Wünsche und Feste** (`rules/pleas.rs`): Ab 30 Bewohnern bittet ab und zu ein Haus um Waren. Wer den Wunsch erfüllt, bekommt
ein Fest: 10 Minuten lang 15 Punkte mehr für die Häuser ringsum. Wer ihn übergeht, verliert nichts.

### Landwirtschaft und Fruchtfolge

**Geplanter Ausbau.** Im Herbst braucht die Stadt Brot. Auf dem letzten Getreideacker
droht nach zwei gleichen Anbauperioden ein Befall. Der Spieler kann das Getreide auf
ein anderes Feld verlegen, den geringeren Ertrag akzeptieren oder die Apotheke mit
Pflanzenschutz beauftragen. Die Hofansicht vergleicht für jede Wahl die erwarteten
Brotvorräte, den Wasserbedarf und die verbleibende Medizinreserve.

#### Was auf den Feldern wächst

Der vorhandene 4×4-Acker bleibt erhalten. Am Schlepperhof wählt man pro Feld eine
Kultur. Das erste Rezept bleibt unverändert. Alle weiteren Mengen sind Testwerte
für einen Durchlauf von zwölf Sekunden vor saisonalen Tempoänderungen.

| Kultur | Wasser → Ernte | Verwendung | Auf der Insel sichtbar |
| --- | --- | --- | --- |
| Getreide | 2 → 3 Getreide | Dampfbäckerei liefert weiterhin Brot | Goldene Ähren und Garben |
| Kartoffeln | 2 → 3 Kartoffeln | Garküche kocht aus 2 Kartoffeln und 1 Wasser zwei Portionen Nahrung | Erddämme und Körbe |
| Bohnen | 1 → 2 Bohnen | Garküche kocht aus 2 Bohnen und 1 Wasser eine Portion Nahrung. Die nächste andere Kultur braucht im ersten Drittel der Saison weniger Wasser. | Grüne Rankgerüste |
| Flachs | 2 → 2 Flachs | Weberei verarbeitet 2 Flachs zu 1 Kleidung | Blaue Blüten und Faserbündel |
| Brache | 0 → keine Ernte | Unterbricht die Fruchtfolge ohne Wasserverbrauch und ohne Schlepperfahrt | Wildblumen und ruhender Pflug |

Garküche und Weberei behalten ihre Algenrezepte. Der Spieler wählt ein festes Rezept
oder eine Reihenfolge für verfügbare Zutaten. Ein laufender Auftrag behält seine Zutaten.
Heilkräuter bleiben eine Spezialität der Gewächsinsel, damit der Handel seinen Wert behält.

#### Sechs Felder, eine verlässliche Brotversorgung

Ein Schlepperhof betreut bis zu sechs Äcker in zehn Feldern Entfernung. Die Vorlage
„Brot und Eintopf“ versetzt drei Kulturen um jeweils eine Saison. Auch mit nur drei
Äckern funktioniert sie, dann mit einem Feld pro Zeile.

| Felder | Frühling | Sommer | Herbst | Winter | Nächster Frühling |
| --- | --- | --- | --- | --- | --- |
| 1 und 2 | Getreide | Kartoffeln | Bohnen | Getreide | Kartoffeln |
| 3 und 4 | Kartoffeln | Bohnen | Getreide | Kartoffeln | Bohnen |
| 5 und 6 | Bohnen | Getreide | Kartoffeln | Bohnen | Getreide |

Die Folge läuft über den Jahreswechsel weiter. Immer zwei Äcker versorgen die Bäckerei.
Wer Kleidung für Luftschiffe braucht, kann eine Kartoffelphase durch Flachs ersetzen.
Auf einer kleinen Insel genügt der Wechsel zwischen zwei Kulturen. Vor einem Wechsel
zeigt die Vorschau, wie lange der Brotbestand ohne eigene Getreideernte reicht.

#### Monokulturen und Schädlingsbefall

Eine Anbauperiode entspricht einer [Jahreszeit](anysky-stadtleben.md#ein-kalender-für-alle-inseln).
Die vielen kurzen Ernten innerhalb einer Periode zählen gemeinsam. Die Feldtafel zeigt
die letzten Kulturen, die geplante Aussaat und den erwarteten Ertrag vor der Bestätigung.

| Gleiche Kultur in Folge | Zustand | Ertrag je 100 Einheiten |
| --- | --- | --- |
| 1. Saison | Gesund | 100 |
| 2. Saison | Erste Fraßspuren, Warnung für die nächste Aussaat | 90 |
| 3. Saison | Sichtbarer Befall | 70 |
| Ab der 4. Saison | Starker Befall | 50 |

Die Werte sind feste Spielregeln. Wechsel oder eine volle Saison Brache unterbrechen
die Serie. Bei Bohnen als Vorfrucht spart die nächste andere Nutzkultur im ersten
Saisondrittel bei jedem zweiten Durchlauf eine Einheit Wasser. Brache löscht diesen
Bonus. Stillstand durch Wassermangel zählt weder als Ernte noch als Brache.
Erst die erste abgeschlossene Ernte einer Saison schreibt die Kultur einmalig fort.
Ein Wechsel im Menü plant nur die nächste Saison. Bei Abriss bleibt die Historie am
Boden, damit Neubau am selben Ort den Befall nicht löscht.

**Apotheke.** Nach Erforschung der Heilkunde gibt es neben Medizin einen zweiten
Auftrag „Pflanzenschutzmittel“. Als Spielrezept verbraucht eine Charge zwei Kräuter
und ein Glas für zwei versiegelte Vorratsdosen. Eine Dose behandelt einen befallenen
Acker für den Rest der Saison. Ab der nächsten Ernte steigt der Ertrag auf 90 %.
Die Anbauserie bleibt bestehen. Ein Kulturwechsel bringt wieder 100 % ohne Folgekosten.

Die Apotheke bedient zuerst die eingestellte Medizinreserve. Automatische Aufträge
für Felder dürfen die dafür benötigten Zutaten nicht verbrauchen. Der Hof bestellt
nur bei freigegebener Behandlung und prüft vor der Entnahme, ob der Einsatz noch
nützlich ist. Bei Saisonwechsel verfallen offene Aufträge ohne Warenverlust.
Auch ohne Apotheke kann jeder Hof durch Fruchtwechsel zum vollen Ertrag zurückkehren.

#### Was die Maker beitragen

Die vorhandene Tüftelbank kann bereits Apotheken und Dampfbäckereien verbessern.
Als neue Erfindungen sollen die Maker drei sichtbare Anbauten für den Schlepperhof
entwickeln. Jeder Hof hat zunächst einen Montageplatz. Die Werkstatt baut das gewählte
Gerät nach dem Entwurf, der Spieler kann es zwischen den Saisons austauschen.

| Erfindung | Mechanik | Wann lohnt sie sich? |
| --- | --- | --- |
| Saatwalze mit Lochstreifen | Ein Messingzylinder speichert eine Kulturfolge je Feld und rückt beim Saisonwechsel eine Position weiter. Ohne Strom oder LOTSE. | Sechs versetzt bestellte Felder laufen auch in Abwesenheit weiter. |
| Mechanischer Käfersammler | Bürsten und Fangkorb am Schlepper erhöhen den Ertrag befallener Felder des Hofs um 15 Prozentpunkte, höchstens auf 90 %. | Die Gewächsinsel ist noch unerreichbar oder das Spital braucht die Kräuter. |
| Dosierwagen | Ein Präzisionsventil versorgt zwei befallene Felder desselben Hofs mit einer Dose in einer Fahrt. Bei nur einem Feld bleibt der Verbrauch eine Dose. | Mehrere Äcker müssen trotz Befall kurzfristig Getreide liefern. |

Bei Behandlung und Käfersammler gilt nur der bessere Ertrag. Fruchtwechsel und
Einzelbehandlung sind von Anfang an von Hand möglich. Die Saatwalze ist ein eigener
mechanischer Speicher am Hof. Bestehende Lochkarten behalten ihr Format. Später kann
LOTSE bei drohendem Brotmangel eine andere Folge vorschlagen. Vor der Aussaat zeigt
das Pult die Abweichung und den erwarteten Mehrverbrauch an Wasser und Medizinrohstoffen.

#### Umsetzung und Abnahme der Landwirtschaft

1. **Kulturen und Verarbeitung.** Neue Waren in `rules/goods.rs` hinten anfügen.
   In `rules/farms.rs` Feld und Schlepperhof zuordnen, in `rules/kinds.rs` Rezeptvarianten
   vorsehen. Lager, Handel, Symbole, Übersetzungen und Baupläne der Tüftelbank mitprüfen.
   Bestehende Äcker starten mit Getreide und leerer Historie. Die erste Saison liefert
   weiterhin drei Getreide für zwei Wasser je Durchlauf.
2. **Fruchtfolge.** Die Feldhistorie in `rules/save.rs` versionieren. Beim Start eines
   Durchlaufs Kultur, Saison und Ertragsfaktor festhalten. Eine über die Grenze laufende
   Ernte zählt zur alten Saison. Bruchteile je Feld und Kultur als ganze Hundertstel
   mitführen. Zehn Ernten zu drei Getreide liefern bei 70 % genau 21 Getreide.
   Saisonales Tempo ändert die Laufzeit, Befall nur die Menge.
3. **Apotheke und Maker.** Neue Entwürfe über `rules/ideas.rs` freischalten.
   Mit einer Dose und zwei befallenen Feldern behandelt der normale Hof genau ein
   Feld, der Dosierwagen beide. Beim Laden während der Fahrt weder doppelt abbuchen
   noch einen zweiten Effekt vergeben. Bei knappen Kräutern hat die Medizinreserve Vorrang.
4. **Vergleichspartie im Host.** Sechs Felder über fünf Saisons beobachten. Die
   versetzte Vorlage hält zwei Getreidefelder ohne Befall. Dauergetreide fällt auf
   50 %, behandelt auf 90 %, nach Wechsel auf 100 %. Spielzeit am Stück, nach Laden
   und in Abwesenheit liefert dieselben Waren, Restmengen und Walzenpositionen.

### Gesundheit und öffentliche Sicherheit

Zwei weitere Dienste der Gemeinde sind [lokal spielbar](#gemeinde-gesundheit-und-stadtwache-ab-spielstandformat-26). Im Winter konkurrieren eine mobile
Sprechstunde und eine zusätzliche Nachtstreife um denselben freien Platz im Gemeindebüro.
Wer Wohnviertel gut versorgt und Lagerwege beleuchtet, hat mehr Spielraum im Haushalt.

* **[Gesundheit und Rettungsdienst](anysky-stadtleben.md#gesundheit-und-rettungsdienst).**
  Fehlendes Wasser, Nahrung und Wärme belasten Haushalte. Badehäuser beugen vor,
  Arztpraxen behandeln vor Ort. Dampfkrankenwagen verbinden Außenviertel mit dem
  Inselspital. Medizin aus der Apotheke beschleunigt die Genesung.
* **[Stadtwache und Kriminalität](anysky-stadtleben.md#stadtwache-und-kriminalität).**
  Diebe stehlen nachts Handelswaren. Wiederholte Erfolge locken eine Bande an.
  Messinglaternen, selbst geplante Streifenwege und ein Polizeirevier schützen Depots.
  Ermittler können gestohlene Ware aus einem Versteck zurückholen.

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

### Das Steampunk-Observatorium

**Geplanter Ausbau.** Die Sternwarte aus „Feierabend“ wird zum Wahrzeichen der Insel. Ihr Platzbedarf
von 2×2 Feldern bleibt erhalten. Weiterhin erfüllt sie „Fernweh“ im Umkreis von
acht Feldern. Damit entsteht eine Standortfrage. Am Rand über den Wolken kommt
der Turm gut zur Geltung, mitten im Wohnviertel erreicht er mehr Menschen.
Ein Platz an der Kante eines hoch gelegenen Viertels verbindet beides.

#### Von der Inselansicht bis zum Okular

| Bildvorlage | Gestaltungsmerkmale |
| --- | --- |
| 1 · Innenansicht (180 × 336 px) | Das Messingfernrohr steht im Gegenlicht der Glaskuppel. Der Blick führt von der filigranen Galerie über das Uhrwerk bis zum offenen Buch im warmen Lampenlicht. |
| 2 · Außenansicht (438 × 662 px) | Der Turm steht an einer steilen Felskante über den Wolken. Das Abendlicht zeichnet den Kuppelrand, die Rohre und das große Handrad vor dem dunklen Metall nach. |

* **Außenansicht.** Ein hoher, genieteter Rundturm aus
  dunkel patiniertem Kupfer trägt eine drehbare Kuppel. Messingrohre folgen der
  Außenwand bis zum Zahnkranz. Über dem Rundbogentor sitzt ein großes Handrad.
  Der schmale Wartungssteg folgt der Turmwand und bleibt innerhalb der Baufläche.
  Aus der Ferne erkennt man den Turm am hellen Kuppelspalt und der Silhouette
  des langen Fernrohrs im Abendlicht.
* **Innenansicht.** Ein Klick auf „In die Sternwarte“ öffnet
  einen aufgeschnittenen Turm im Gebäudefenster. Oben führt eine Galerie unter
  gläsernen Kuppelrippen zum Messingfernrohr. Auf der mittleren Ebene zeichnet
  ein Barograf den Luftdruck auf. Unten liegen ein aufgeschlagenes Beobachtungsbuch,
  Sternkarten und warm beleuchtete Instrumente auf einem halbkreisförmigen Pult.
  Die Ebenen sind bedienbar. Das Fernrohr zeigt den Nachthimmel, der Barograf die
  Sturmprognose und das Buch die letzten Beobachtungen und Wartungen.
* **Tagesablauf.** In klaren Nächten öffnet sich der Spalt, das Fernrohr schwenkt
  auf einen Stern und Besucher treten auf die Galerie. Tagsüber arbeitet die
  Wetterstation weiter. Bei Sturm fährt das Fernrohr ein, die Schalen schließen
  sich und hinter den Bogenfenstern bleibt bei vorhandener Energie Licht sichtbar.

#### Das Teleskop aufwerten

Ein Klick auf das Fernrohr öffnet „Optik ausbauen“. Eine Vorschau zeigt das
nächste Modell auf der Galerie, seine Funktion, die fehlenden Teile und die
Umbauzeit. Jede Sternwarte lässt sich unabhängig auf derselben Grundfläche ausbauen.
Die Zahlen sind Startwerte für den Spieltest.

| Stufe | Sichtbarer Umbau | Kosten und Dauer | Beobachtung |
| --- | --- | --- | --- |
| I · Messingfernrohr | Schlanker Tubus mit Handrädern | Beim Bau enthalten | Sterne anvisieren und im Beobachtungsbuch festhalten |
| II · Linsenfernrohr | Größere Frontlinse, ausziehbarer Tubus und zweites Okular | 8 Glas, 4 Messing, 1 Minute | Mondkrater kartieren und eine erste Mondkarte für das Lichtspielhaus anfertigen |
| III · Uhrwerkteleskop | Zahnkranz, Gegengewichte und motorisierte Nachführung | 4 Getriebe, 6 Messing, 2 Werkzeuge, 2 Minuten | Ein gewähltes Ziel über mehrere Nächte automatisch verfolgen und seine Bahn auf der Sternkarte einzeichnen |
| IV · Großer Refraktor | Massiver, mehrfach gefasster Tubus auf einem genieteten Drehsockel | 12 Glas, 6 Röhren, 2 Rechenkerne, 3 Minuten | Eine Asteroidenbahn vermessen und den nächsten Asteroidenflug vorbereiten |

**Bildvorlage 3 – Großer Refraktor.** Wie im Teleskopmotiv trägt ein breiter,
gestufter Sockel das schwere Instrument. Helle Messingbänder und freiliegende
Feintriebe heben sich vom dunkel patinierten Tubus ab. Durch den Kuppelspalt
fällt ein schmaler, bläulicher Lichtkegel auf die Mechanik. Beim Schwenken
dreht sich der Sockel, während sich das Gegengewicht mit dem Fernrohr neigt.

Für eine Asteroidenbahn braucht der Refraktor drei klare Spielminuten bei Nacht.
Dämmerung, Stromausfall und Sturm pausieren die Messung. Bei Abschluss liegt
im Buch ein Kurs für den nächsten Start bereit. Wer ihn beim Start einsetzt,
verkürzt den Flug von 20 auf 18 Minuten. Die Fracht bleibt bei 24 Iridium.
Pro Welt lässt sich ein Kurs vormerken. Weitere Türme stapeln den Bonus nicht.
Der Flug bleibt ohne Teleskop möglich. Die Wetterstation behält ihre eigenen Warnzeiten.

Beim Umbau werden die Teile einmalig abgebucht. Nur die Beobachtung pausiert.
Ein Ausbau repariert den Kuppelantrieb nicht, eine Reparatur erhält alle Optikstufen.
Alte Spielstände starten auf Stufe I. Stufe, Umbauende und Messfortschritt reisen
mit dem Gebäude. Beim Laden und beim Nachholen von Spielzeit dürfen weder Kosten
noch Kurse doppelt verbucht werden.

#### Sternwarte mit Rechenwerken und Lochkarten steuern

Am Messingpult unter der Galerie stellt der Spieler einen **Beobachtungsplan** zusammen.
Jeder Eintrag enthält Ziel, Aufgabe und Wiederholung („einmal“ oder „bei Bedarf“).
Das Pult zeigt den nächsten Auftrag, den letzten Schaltbefehl samt Quelle und den
Grund für eine Pause. Im Sichtfenster läuft die gerade gelesene Karte vorbei.
Ein Zeiger am Himmelsglobus zeigt, wohin das Fernrohr als Nächstes schwenkt.

**Beispiel für eine automatische Nachtschicht.** Der Spieler wählt am Großen Refraktor
„Asteroidenkurs auf Vorrat“ und danach „Mondkarte ergänzen“. Eine kleine Karte gibt
nachts bei ruhigem Wetter die Beobachtung frei. Das Rechenwerk prüft den Kursvorrat.
Fehlt ein Kurs, richtet sich der Refraktor auf den Asteroiden. Sobald der Kurs im Buch
steht, wechselt das Fernrohr zum Mond. Nach Verbrauch des Kurses beim nächsten Flug
kehrt die Asteroidenmessung auf die Liste zurück. Den Raketenstart entscheidet der Spieler.

| Steuerung | Was der Spieler einstellt | Wirkung |
| --- | --- | --- |
| Große Lochkarte | „Wenn Nacht, Beobachtungsplan freigeben“ | Alle Sternwarten der Insel führen bei Nacht ihren jeweils gewählten Einzelauftrag aus. Tagsüber pausieren sie. |
| Kleine Lochkarte | „Wenn Nacht und keine Sturmwarnung, Beobachtungsplan freigeben“ | Die Beobachtung pausiert bereits bei der Vorwarnung. Die Messung setzt nach der Entwarnung am letzten Stand fort. |
| Rechenwerk | Ziele je Turm nach Priorität sortieren und Wiederholung wählen | Alle 15 Spielsekunden den ersten ausführbaren Auftrag wählen. Erledigte, gesperrte und bereits anderweitig vergebene Ziele überspringen. |
| LOTSE | Aufgabe „Sternwarte“ auf Aus, Nachfragen oder Selbst handeln stellen | Bei mehreren Türmen eine geeignete Sternwarte für einen offenen Auftrag vorschlagen oder auswählen. Den Großen Refraktor bevorzugt für Asteroiden freihalten. |

**Aufgabenteilung.** Ohne Rechenwerk kann der Kartenleser den am Turm eingestellten
Einzelauftrag wiederholt starten und pausieren. Der lokale Planer kostet als erster
Testwert fünf Einheiten Rechenleistung pro aktivem Turm und funktioniert unabhängig
von LOTSE. Die optionale Koordination durch LOTSE kostet wie die anderen Aufgaben
weitere fünf Einheiten für alle Inseln zusammen. Wird die Rechenleistung knapp,
bleibt der gewählte Einzelauftrag per Karte steuerbar. Ein dampfbetriebener Leser
arbeitet im Sturm weiter. Das Teleskop selbst braucht weiterhin Strom.

**Vorrang und Sicherheit.** Ein Sturm schließt die Kuppel sofort, auch mitten im
Lesedurchlauf. Danach gilt eine manuelle Sperre vor allen automatischen Befehlen.
Für die Freigabe gelten die bestehenden Stapelregeln, kleine vor großen Karten.
Erst nach einem vollständigen Durchlauf ändert sich die Freigabe. Sie betrifft nur
die Beobachtung. Wetterstation, Warnungen und „Fernweh“ bleiben aktiv. Ohne zuständigen
Leser gilt die am Pult eingestellte Grundfreigabe. Der Planer und LOTSE dürfen keine
Sperre übergehen. Die bisherige Sturmkarte behält ihre 90 Sekunden Vorlauf.
Für das längere Warnfenster gibt es die neue Bedingung „Sturmwarnung der Insel“.

**Ausbaugrenzen.** Das Pult zeigt ab Stufe I die Sternliste, ab II die Mondkarte,
ab III die automatische Nachführung und ab IV die Kursberechnung. Eine Karte
ersetzt keine fehlende Optik. Einmalige Aufträge bleiben nach Abschluss erledigt,
auch wenn dieselbe Karte erneut gelesen wird. Ein reserviertes Kursziel ist weltweit
nur einem Turm zugeordnet. Beim Abbruch oder Abriss wird es wieder frei.

#### Was die Sternwarte für die Werkstatt leistet

Eine laufende Sternwarte meldet einen Sturm auf ihrer Insel **drei Spielminuten**
im Voraus. Das Barometer zeigt Stärke und Ankunft. Auf der Karte erscheinen
gefährdete Kabel und Windräder mit ihrem Zustand. Jetzt kann der Spieler
eine Wartung am Windpark vorziehen oder Werkzeug ins Depot liefern lassen. Erst 90 Sekunden
vor dem Sturm stehen die konkreten Treffer fest. Wer früh eine Anlage wartet,
geht also das Risiko ein, dass es eine andere trifft.

Es gilt je Insel die längste verfügbare Vorwarnzeit. Ohne Sternwarte sind es
90 Sekunden, mit Sternwarte 180 und mit Satellit 600. Mehrere Türme addieren
keine Zeit. Die Zustandskarte bleibt auch nach dem Satellitenstart nützlich.
Eine bereits ausgegebene Warnung bleibt bei Stromausfall im Beobachtungsbuch.

Der Kuppelantrieb verschleißt nur während der Nachführung. Unter 40 Punkten
klemmt die Kuppel gelegentlich sichtbar, die Vorwarnzeit der Sternwarte sinkt
auf 120 Sekunden. Bei 20 oder weniger entfällt ihr Zeitvorteil. Die mechanische
Werkstatt ersetzt das Getriebe mit einem Werkzeug und einem Getriebe. Damit
kehrt die volle Vorwarnzeit zurück. Die Grundwarnung und „Fernweh“ bleiben
vom Getriebeschaden unberührt. Für die Sternwarte gilt ausschließlich diese
Sonderregel, kein zusätzlicher Produktionsabzug.

#### Umsetzung und Spieltest

Voraussetzung ist Etappe 3 im [Reparaturplan](anysky-reparaturen.md#spielbare-etappen-und-abnahme) mit Sturmschäden und Leitungsnetzen.

1. Die vorhandene Kupferkuppel und das Fernrohr in `view/leisure.rs` ausbauen.
   Die Besucher aus `view/life.rs` übernehmen. Details im Gebäudefenster separat
   zeichnen, damit die Inselansicht auch mit mehreren Türmen flüssig bleibt.
2. Die Vorwarnzeit in `rules/world.rs` je Insel ermitteln. Die erste Warnung
   pro Sturm speichern. Beim Einschalten innerhalb des Warnfensters sofort
   nachmelden, wenn noch keine Warnung vorliegt. Die Zielauswahl bleibt unabhängig.
3. Im Host dieselbe Insel mit festem Wetterverlauf ohne Turm, mit intaktem und
   beschädigtem Turm sowie mit Satellit vergleichen. Erwartet werden 90, 180,
   120 beziehungsweise 600 Sekunden Vorlauf und dieselben Treffer bei unverändertem
   Schutz. Laden während der Vorwarnzeit darf keine zweite Meldung erzeugen.
   Eine bestehende Sternwarte erhält beim Laden den intakten Antrieb ohne Neubau.
4. Alle vier Optikstufen in beiden Ansichten prüfen. Während des Umbaus speichern,
   bei Sturm eine Messung unterbrechen und anschließend zwei Asteroidenflüge
   ohne erneute Messung starten. Nur der erste Flug mit vorgemerktem Kurs dauert 18 Minuten.
5. In `rules/cards.rs` die Beobachtungsfreigabe als eigenen Schaltbefehl und die
   Inselwarnung als Bedingung ergänzen. In `view/punch.rs` beide lesbar stanzen.
   Bestehende Ein/Aus-Karten behalten ihre Bedeutung. Pult, Karten, Planer und
   `rules/lotse.rs` nutzen dieselbe Prüfung für Optik, Sperren und Reservierungen.
6. Zwei Türme mit demselben Kursziel testen. Kleine und große Karten widersprechen
   sich, dann fallen Rechenleistung und Strom nacheinander aus. Während der Messung
   speichern und laden. Nach zwei Nächten müssen laufendes und nachgeholtes Spiel
   dieselben Aufträge, Messzeiten und genau einen Kurs ergeben. Alte Spielstände
   starten mit manueller Steuerung.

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

Für die [Nachtschicht der Sternwarte](#sternwarte-mit-rechenwerken-und-lochkarten-steuern)
sollen Karten die Beobachtung freigeben und Rechenwerke die Zielwahl übernehmen.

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

### Der Wolkenbote

**Die erste Ausgabe gehört der eigenen Insel.** Beim ersten großen Ereignis klappert
ein kleiner Fernschreiber am Bildschirmrand. Ein gefaltetes Blatt rutscht heraus.
Wer es öffnet, sieht den Namen seiner Insel im Zeitungskopf, einen Holzschnitt des
Ereignisses und darunter die Geschichte des letzten Spieltags. Der Zeitungstitel
lässt sich umbenennen. Der vorgeschlagene Name ist „Der Wolkenbote“.

#### Eine mögliche Titelseite

> **DER WOLKENBOTE** · Morgenausgabe Nr. 17 · Werkstattinsel
>
> **DIE ERSTE FRACHT VON DEN STERNEN**
>
> **24 Einheiten Iridium sind gelandet.** Zwanzig Minuten nach dem Start ist die
> erste Asteroidenfahrt der Insel geglückt. Was aus dem Metall wird, entscheidet
> sich jetzt unten in den Werkhallen.
>
> **Aus der Werkstatt** · Der Makerspace meldet drei Entwürfe zur Auswahl.
> Welcher davon gebaut wird, ist noch offen.
>
> **Kleinanzeige** · Für ein Karussell fehlen uns zehn Stahl. Wer aushelfen kann,
> melde sich am Platz bei der Uhrensäule.
>
> **Berichtigung** · Die Redaktion hat gestern den Mond für eine neue Insel gehalten.
> Wir danken der Sternwarte für den diskreten Hinweis.

Das ist eine Musterausgabe. Die tatsächliche Flugdauer, Fracht und offene Wünsche
stammen aus dem jeweiligen Spielstand. Der letzte Absatz gehört zur klar markierten
Humorspalte „Druckfehlerteufel“. Sie erscheint nur gelegentlich und enthält keine
Spielaufträge. Bei 800 × 600 bleibt die Schlagzeile über die ganze Breite lesbar.
Das Lesegerät steht als Maschine auf einer Werkbank: ein geneigter Eisenrahmen mit
Messingklammern und dem Schild „Ausgabe N“, darin eine Kupferplatte, auf der die ganze
Ausgabe in drei Spalten eingraviert ist. Dahinter stehen die übrigen Platten als Fächer auf
der Walze. Seitlich tragen geschwungene Messingwangen Zahnräder, Federn und zwei
Kupferkessel. Der Holzschnitt entsteht aus dem Modell des Gebäudes, von dem die
Titelgeschichte handelt.

| Bedienung | Wirkung |
| --- | --- |
| **N** | öffnet das Lesegerät |
| Kurbel anklicken, nach unten ziehen oder Mausrad | nächste Platte |
| Kurbel nach oben ziehen | vorige Platte |
| Glasröhre Handel, Werkstatt oder Land und Leute | wählt die Spalte mit dem festen Platz, die Röhre glüht ätherblau |
| Artikel anklicken | schwenkt die Messinglupe darüber, ein weiterer Klick verstaut sie |
| Rechte Maustaste ziehen | dreht und neigt die Maschine, die Inselkamera bleibt stehen |

Solange es nur eine Ausgabe gibt, wechselt die Kurbel zwischen den drei Spalten. Ein Wechsel
dauert anderthalb Sekunden: Die Platte schwenkt um die obere Achse hoch und gibt das Innere
frei, senkt sich und rastet hörbar ein. Das Ventil lässt Dampf ab. Dahinter arbeiten zwischen
Messingrippen Zahnräder und Federn wie in den Wangen, drei Glaszylinder mit Kolben auf
leuchtendem Äther sowie zwei Glaskolben, aus denen Funken durch gläserne Röhren laufen. Wer
weiterkurbelt, solange die Platte oben ist, bekommt die nächste ohne neues Anheben.
Schatten, Spiegelungen und Werkstatt werden beim ersten Öffnen über
mehrere Bilder verteilt berechnet, solange blendet das Lesegerät ein. Ohne Grafikkarte steckt
das Licht fest in den Farben, Spiegelungen entfallen.
Das Lesegerät funktioniert unabhängig von der optionalen Zustellung gedruckter Exemplare.

#### Was man mit der Zeitung tun kann

* **Zum Schauplatz springen.** Der Holzschnitt führt zum Landeplatz, die Anzeige
  zum bittenden Haus. Dort prüft der Spieler die Lieferung wie gewohnt. Ist der
  Wunsch inzwischen abgelaufen, bleibt der Text erhalten und der Knopf zeigt „Beendet“.
* **Eine Geschichte weiterverfolgen.** Wer den Karussellwunsch erfüllt, findet am
  nächsten Morgen einen kleinen Holzschnitt vom Fest und einen Rückverweis auf die
  Anzeige. Scheitert die Lieferung, gibt es keinen erfundenen Festbericht.
* **Eine Spalte bestellen.** „Handel“ zeigt die drei umsatzstärksten Waren,
  „Werkstatt“ offene Erfindungen und „Land und Leute“ Wünsche und Ernten.
  Die gewählte Spalte bekommt einen festen Platz. Der Rest wechselt mit den Ereignissen.
* **Das erste Mal sammeln.** Erste besiedelte Insel, erster Satellit und erste
  Asteroidenfracht erhalten eigene Titelblätter im gebundenen Jahrgang. Beim Blättern
  bleiben damalige Namen, Messwerte und Bilder erhalten. Ein später umbenanntes Schiff
  schreibt die Geschichte nicht um.

#### Redaktionsschluss und Druckerei

Zum Tagesanbruch erscheint höchstens eine reguläre Ausgabe für alle besiedelten Inseln.
Eine Premiere hat Vorrang vor einem neuen Produktionsrekord, dieser vor einer
Handelsmeldung. Wiederholte Verkäufe werden zusammengezählt. Bei Gleichstand kommt
zuerst die Insel zu Wort, die am längsten keine Titelgeschichte hatte. Ein ruhiger
Tag ergibt eine kurze Ausgabe mit einem Vergleich zum Vortag. Dringende Sturmwarnungen
erscheinen weiterhin sofort. Ein Extrablatt zu einer Premiere ersetzt deren Wiederholung
am Morgen. Nach längerer Abwesenheit wartet nur die neueste Ausgabe am Bildschirmrand.

Mit erforschten **Mechanikern** stehen unter **Feierabend** die Druckerei und der Lesekasten
zum Bau bereit. Die Druckerei braucht Dampf. Verbinde sie per Straße mit einem oder mehreren
Lesekästen und schalte die Zustellung in der Druckerei oder im Lesegerät ein. Dieser Schalter
gilt für alle Inseln. Jede Insel mit einer aktiven Zustellroute verbraucht zum Tagesanbruch
eine Einheit Kleidung aus ihrem Lager für die gesamte Auflage. Lumpen aus der geplanten
Wiederverwertung sind als künftiger Papierrohstoff vorgesehen.

Der Bote fährt mit dem Rad zum Kasten und kehrt für das nächste Exemplar zur Druckerei zurück.
Der Kasten zeigt die erwartete Ankunftszeit. Bei der Übergabe erscheint das Blatt hinter Glas
und die rote Fahne geht hoch. Das Exemplar bleibt bis zur nächsten Lieferung im Kasten.
Solange die Ausgabe im Archiv liegt, kannst du sie dort öffnen. Enthält sie ein noch gültiges Gesuch der Insel,
markiert der ausgewählte Kasten das Wohnhaus. **Zum bittenden Haus** schwenkt die Kamera dorthin.

Alte Städte können die kleine Presse im Makerspace der Heimatinsel weiter betreiben.
Sobald dort eine Druckerei oder ein Lesekasten steht, übernimmt die Straßenzustellung.
Das Lesegerät und sein Archiv stehen auch ohne Druckerei, Kleidung oder Straßenverbindung zur Verfügung.

#### Umsetzung und Abnahme der Zeitung

1. Zuerst Besiedlung, Forschung, Asteroidenflug und Bürgerwünsche erfassen. In
   `rules/world.rs` ist die Meldungsliste auf 32 Einträge begrenzt und wird von
   `play/session.rs` geleert. Deshalb am Ereignis selbst einen kurzen Datensatz mit
   Spielzeit, Insel, stabiler Kennung und damaligen Werten in `rules/paper.rs` anlegen.
   Auch unbeobachtete Inseln berücksichtigen. Die Kartenansicht darf die Ausgabe nicht verändern.
2. Pro Tag nur Titelkandidaten, Summen und offene Fortsetzungen behalten. In
   `rules/save.rs` die letzten zwölf Ausgaben und je eine Sonderseite pro festgelegter
   Premiere sichern. Textbausteine erst beim Lesen übersetzen. Motiv und damalige
   Ausbaustufe bestimmen den Holzschnitt. Alte Spielstände beginnen ohne erfundene Vorgeschichte.
3. Im Host eine Anzeige erfüllen, das Haus später abreißen und dessen Bauplatz neu
   vergeben. Der alte Artikel bleibt lesbar und führt nie zum falschen Haus.
   Einen Spieltag mit mehr als 32 Meldungen, Inselwechsel und Laden vor Redaktionsschluss
   mit nachgeholter Spielzeit vergleichen. Titel, Summen und Folgebericht müssen übereinstimmen.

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

**Transport.** Bänder tragen 60 Waren pro Minute, aber nur auf der Insel. Drohnen fliegen auch
zwischen Inseln und tragen je nach [Ausbaustufe](#drohnen-im-drohnenturm) 4 bis 10 Waren. Luftschiffe
übernehmen große Mengen: Ein Frachter schafft bei 500 m Abstand etwa 75 pro Minute (10 m/s, zweimal
30 s Laden). Ein Zug mit 4 Wagen zu 50 Waren schafft auf einem Rundkurs von 400 m
etwa 170 pro Minute (8 m/s, 20 s Laden), braucht aber Platz für Gleise. Dampfkarren beliefern die Häuser über Wege. Wie viele Häuser ein
Lager versorgt, hängt vom Weg ab, wie bei den Marktplätzen in Anno.

#### Drohnen im Drohnenturm

Nach den Signaltechnikern schaltet das Labor die Drohnentürme frei. Jeder neue Turm
erhält vier Drohnen der Stufe I. Die drei Folgeforschungen schalten
Baupläne für alle Inseln frei. Unter **Drohnenturm → Drohnen ausbauen** wählt man
das einzelne Fluggerät. Der Knopf **Zur Forschung** führt zum fehlenden Bauplan.

| Stufe | Waren | Flugzeit je Feld | Radius | Inselflug | Kosten je Umbau |
|---|---:|---:|---:|---:|---|
| I · Basis | 4 | 110 ms | 9 Felder | 4.800 m | im Turm enthalten |
| II · Lastgreifer | 6 | 100 ms | 10 Felder | 5.400 m | 180 Kronen, 4 Getriebe, 6 Messing |
| III · Doppelrotor | 8 | 85 ms | 12 Felder | 6.300 m | 360 Kronen, 4 Röhren, 4 Werkzeug |
| IV · Fluglotse | 10 | 70 ms | 14 Felder | 7.500 m | 650 Kronen, 2 Radios, 6 Buntmetall |

Die Werte gelten bei ruhigem Wetter ohne Satellit. Der Satellit bringt jeder Stufe
weitere 5 Felder und 2.700 m. Bei schwachem Sturm verdoppelt sich die Flugzeit.
Ab mittlerem Sturm startet keine Drohne. Bei einer festen Inselroute bleiben Drohnen
mit zu wenig Reichweite am Boden. Auf der eigenen Insel können sie weiterhin kurze
Wege übernehmen, wenn der Turm auf lokale Versorgung eingestellt ist.

Ein Umbau am Boden wirkt sofort. Im Flug bezahlt man den Auftrag beim Vormerken.
Die Drohne kehrt mit ihrer bisherigen Ladung und Flugzeit zurück und startet danach
mit der neuen Stufe. Spielstände ab Version 13 speichern Stufe und Auftrag je Drohne.
Ältere Flotten beginnen auf Stufe I. Das Kranschiff übernimmt die Ausrüstung beim Umzug.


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
| 8 | **Geplanter Ausbau der [Sternwarte](#das-steampunk-observatorium)** mit vier Teleskopstufen, Wetterstation, Innenansicht und wartbarem Kuppelantrieb | Karten und Rechenwerk führen die Nachtschicht selbstständig aus. Die Instrumente sind bedienbar. Eine Reparatur stellt die volle Vorwarnzeit wieder her. Bestehende Sternwarten funktionieren ohne Neubau. |
| 9 | **[Gesundheit und öffentliche Sicherheit](#gesundheit-und-öffentliche-sicherheit)** mit Praxen, Spital, Stadtwache und Kriminalität | Eine Streife verhindert einen Einbruch, Ermittler sichern Beute und Patienten erholen sich auch ohne Medizin. Laufendes und nachgeholtes Spiel stimmen überein. |
| 10 | **[Landwirtschaft und Fruchtfolge](#landwirtschaft-und-fruchtfolge)** mit neuen Kulturen, Schädlingsbefall, Apotheke und Maker-Geräten | Ein Hof hält mit versetzter Aussaat die Brotversorgung aufrecht. Wechsel, Käfersammler und Pflanzenschutz haben überprüfbar unterschiedliche Folgen. |
| 11 | **[Der Wolkenbote](#der-wolkenbote)** mit Titelblatt, Kleinanzeigen und Archiv | Ein echter Bürgerwunsch führt über die Anzeige zum Haus und nach Erfüllung zum Festbericht. Das Archiv übersteht Speichern und Laden. |

Nicht in der ersten Version: Mehrspieler, Kampf, Mods, Fassungen für andere Systeme.

## Stand der Arbeit

### Lokal spielbar seit 1. Januar 2027

Die folgenden Funktionen gehören zum Spielstandformat 10. Ältere Spielstände starten
beim Umstieg im Frühling. Die ausführlichen Entwürfe oben enthalten auch weitere Ausbaustufen.

- **Jahreszeiten.** Eine Jahreszeit dauert zehn Spielminuten auf allen Inseln. Vor dem Sommer lohnt sich ein Blick auf die Wasservorräte, vor dem Winter auf die Briketts. Die Übersicht zeigt den Bedarf je Insel.
- **Fruchtfolge.** Am Feld zwischen Getreide, Kartoffeln, Bohnen, Flachs und Brache wechseln. Wiederholte Monokultur senkt den Ertrag. Die Apotheke liefert Pflanzenschutzmittel, der Makerspace steuert Sämaschine, Falle und Dosierer bei.
- **Wartung.** In der Übersicht beschädigte Leitungen und Anlagen suchen. Für einzelne Einsätze kann man einen Dienstleister bezahlen. Für regelmäßige Einsätze lohnt sich eine eigene Reparaturwerkstatt.
- **Sternwarte.** Das Teleskop hat vier Stufen. Beobachtungen lassen sich über Computer und Lochkarten automatisieren. Das Bedienfenster zeigt das Instrument schematisch. Eine begehbare Kuppel bleibt offen.
- **Wolkenbote.** Mit **N** die Morgenausgabe öffnen, einer Anzeige zum Haus folgen und später im Archiv nachlesen, was daraus wurde. Die letzten zwölf Ausgaben bleiben erhalten. Die [Druckerei](#redaktionsschluss-und-druckerei) schickt morgens einen Radboten zu den Lesekästen der Insel.

Gemessen am 2026-12-29:

| Ziel | Ergebnis |
| --- | --- |
| 30 FPS ohne 3D bei 800 × 600 | leere Insel **fast erreicht:** 28 FPS bei 1000 × 620, VM mit 4 Kernen. Große Stadt **nicht erreicht:** höchstens 26 FPS, auf einem belasteten Host etwa 20 |
| 8 Stunden am Stück und in Teilen gleich | erreicht, Byte für Byte |
| 500 Gebäude in höchstens 5 s | 419 Gebäude, 8 Stunden: 1,3 s auf dem Host |
| Erste Bewohner in 20 Minuten | per Script: 30 Bewohner nach 4,5 Minuten. Mit einem Menschen noch nicht geprüft |

**Gebaut** (2027-01-01), 26 Waren, 63 Gebäude, 5 Dekorationen, 36 Forschungen, 8 Inseln:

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
- Seit Version 6 bleiben Baupläne und ihre Maschinen im Spielstand erhalten. Version 7 aktualisiert beim Laden von Version 6 den Dekobonus für die größere Reichweite. Version 8 enthält die Lochkarten, Version 9 laufende Umbauten von Häusern, Version 10 Jahreszeiten, Fruchtfolge, Wartung, Sternwarte und Zeitung, Version 11 Dampfstraßen und Masten, Version 12 drei Spannungsebenen, Version 13 Ausbaustufen der Drohnen, Version 14 Höhen, Erdarbeiten und Verbindungen. `tests/saves.rs` prüft die Versionen 1 bis 10, `tests/uphill.rs` die Versionen 12 und 13.
- Leitungen im Gelände: Ein Hügel zwischen zwei Masten unterbricht die Freileitung, ein Mast auf der Kuppe führt sie darüber. Auf Wänden und unter Viadukten stehen keine Masten. Karren umfahren gesperrte Dampfstraßen auch über Viadukte und Schrägaufzüge, und eine Sperre unter einem Viadukt hält oben niemanden auf.
- Hügel, Baumaschinen und Wasserbau: [anysky-gelaende.md](anysky-gelaende.md).
- Neues Land, Bauunternehmen, Quellen, Müllabfuhr und Gemeindebüro (34 Waren, 79 Gebäude und 51 Forschungen bis Spielstand-Version 23): [anysky-landgewinnung.md](anysky-landgewinnung.md).
- Tüftelbank im Makerspace mit benannten Bauplänen für eigene Maschinen. In anyOS unter QEMU wurde „Kupferfink“
  entworfen, gespeichert, neu geladen und als „Messingfink“ gebaut. Der Werkbankdialog wurde im Software-Renderer
  und über VirGL2 auf einer RTX 2060 geprüft.
- Lochkarten mit 80 und 96 Spalten und sechs Stapel Erinnerungskarten (Taste C). Im Script zeigt sie `cards`.
- LOTSE mit sechs Aufgaben, Vorschlägen, eigenen Regeln und eigenen Plänen. Drei Enden der Geschichte.
- Satellit, Orbitalstation, Asteroidenflug und Fernschiff.
- Forschung als Plan (Taste F, `play/panels/research.rs`): Rohre verbinden jede Karte mit dem, was darauf aufbaut. Messing ist erforscht,
  Bernstein offen, dunkles Eisen noch verschlossen. Zeigt die Maus auf eine Karte, leuchtet der ganze Weg dorthin. Ziehen und
  Mausrad bewegen den Plan. Neue Themen brauchen einen Platz in `PLACES`. Im Script legt `known Förder Werkst` fest, was erforscht ist.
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
  - Stimmen entstehen in einem nachgebildeten Kehlkopf und Mund (`sound/throat.rs`). `sound/people.rs` lässt feste Gäste
    abwechselnd reden, murmeln, rufen, summen und lachen. Lachen steckt an, Nebentische sind dumpf zu hören.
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

### Familien und Bildung ab Spielstandformat 24

Unter **Feierabend** lassen sich Spielplatz, Kindergarten und Schule bauen.
**Bewohner → Familien** zeigt die Warteliste und den Lernstand. Wer einen
Engpass in der Produktion hat, kann dort nach zwei Schulsaisons einen Lehrbetrieb
wählen. Ein freier Makerspace betreut die Gruppe. Der Abschluss verkürzt die
Produktionszeit des Betriebs für ein Spieljahr um zehn Prozent.
[Regeln für Schulplätze und Lehre](anysky-stadtleben.md#vom-spielplatz-in-die-werkstatt)

### Gemeinde, Gesundheit und Stadtwache ab Spielstandformat 26

87 Gebäude, neu sind Arztpraxis, Rettungswache, Inselspital, Wachstube und Polizeirevier.

- **Gemeinde.** Das Büro betreut ein Vorhaben pro Jahreszeit, das Rathaus zwei. Die Stadtkasse
  rechnet jede Jahreszeit ab, im Frühling folgt der Jahresbericht. **Dienste** zeigt alle
  öffentlichen Dienste nebeneinander, jeden Morgen kommt eine Meldung über den Vortag.
- **Gesundheit.** Wem Wasser, Nahrung oder im Winter Briketts fehlen, wird krank. Ärzte gehen zu
  Fuß, der Dampfkrankenwagen bringt Kranke in ein reserviertes Bett.
- **Stadtwache.** Nachts locken überschüssiger Stahl, Messing und Getriebe Diebe an. Laternen,
  Streifen und Ermittler halten dagegen.
- **Bilder dazu:** Im Script legt `civic` eine kleine Stadt mit allen Diensten an, `sick 3` macht drei
  Häuser krank, `thief 0` bis `thief 2` führen in die Nacht eines Diebstahls. `carview` und
  `thiefview` richten die Kamera auf Fahrzeuge und Diebe.

Die ganze Partie in `tests/whole` reagiert empfindlich: Ein Stahl weniger am Anfang verschiebt das Ende
um Stunden. Auf Hügelinseln schaffte der Testspieler in 24 Partien ohne Diebe 14 in der vorgesehenen Zeit,
in 24 mit Dieben 7. Deshalb darf er dort bis zu fünfmal neu beginnen. Ob Diebe das Spiel spürbar
bremsen, ist damit nicht geklärt.

[Regeln und Spielwerte](anysky-stadtleben.md#gesundheit-und-rettungsdienst)

## Ideen

Für Jahreszeiten, öffentliche Verwaltung, Kinder, Spielplätze, Schulen und Ausbildung gibt es einen
[eigenen Stufenplan zum Stadtleben](anysky-stadtleben.md).
Der [Plan für Wartung und Reparaturen](anysky-reparaturen.md) beschreibt Verschleiß,
Sturmschäden, Werkstätten und externe Dienste.

### Neue Geschichten für die Inselzeitung

Die erste Zeitung lässt sich schon mit den vorhandenen Spielereignissen bauen.
Danach bietet sich die Wiederverwertung an, damit die Dampfpresse eigenes Papier erhält.
Jede weitere Idee liefert eine Entscheidung im Spiel und eine mögliche Geschichte.

| Erweiterung | Was der Spieler entscheidet | Mögliche Schlagzeile |
| --- | --- | --- |
| Feuerwehr | Wasserreserve am Werk anlegen oder eine zweite Wache am Hafen bauen. Überhitzte Maschinen ruhen bis zum Löschen. | „Dampfspritze rettet die Nachtschicht“ |
| Inselbank und Versicherung | Einen Luftschiffbau mit Kredit vorziehen oder Eigenkapital ansparen. Eine Police erstattet einen Teil belegter Reparaturkosten. | „Letzte Rate für das erste Luftschiff bezahlt“ |
| Tourismus | Hotelgäste zur Sternwarte und zur Maker-Messe bringen. Auf dem Luftschiff konkurrieren Gäste und Fracht um Platz. | „Ausgebucht zur ersten Sternennacht“ |
| Viehzucht und Käserei | Eine Saison Klee für die Weide einplanen oder weiter Brotgetreide anbauen. Milch wird in der Käserei haltbar. | „Erster Käse von der Quellinsel“ |
| Wiederverwertung | Einen Sammelwagen zwischen Weberei, Werkstatt und Druckerei einsetzen. Stoffreste werden Papier, Altmetall wird Schrott. | „Heute lesen Sie die Schürzen von gestern“ |
| Inselpost | Am Postamt entscheiden, ob der nächste Flug Briefe, Pakete oder Zeitungsbündel mitnimmt. Die Rohrpost übernimmt eilige Sendungen vor Ort. | „Erster Leserbrief von der Sturmkante“ |
| Kultur und Feste | Den Festplatz für Erntedank, Theater oder Erfindermesse reservieren. Vereine inserieren ihren Materialbedarf vorab. | „Vorhang auf in der alten Maschinenhalle“ |
| Fotowerkstatt der Maker | Eine Plattenkamera am Hafen oder am Observatorium aufstellen. Die nächste Premiere dort erhält ein eigenes historisches Bild im Archiv. | „Der Augenblick, in dem die Rakete abhob“ |

### Frühere Ideen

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

Für die früheren Ideen zuerst Blitzfänger und Rohrpost, weil Stürme, Batterien und Transport schon da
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
  Alle Inseln sind fast so groß, wie es das Raster erlaubt. Auf den acht Bodeninseln liegen die Viertel auf Terrassen über
  oder unter dem Tal, dazwischen bleiben ebene Bauplätze frei. Die Orbitalstation liegt auf einem ebenen Deck.
  In einer Bucht am Rand hat der Baggerhof neues Land angelegt: einen Hügel von 2 bis 8 Stufen und eine Senke, auf der
  Wrackinsel bis zur größten Höhe. Die Höfe aller vier Stufen kommen vor. Zu Beginn sind noch Aufträge in Arbeit: neues Land,
  ein eingeebneter Hang, ein Bachbett auf der Quellinsel und ein Tunnel auf der Sturmkante.
  Auf der Quellinsel liegen die Äcker bei den Wasserwerken. Auf der Sturmkante führt ein Tunnel zu den
  Schrottfängern, auf der Wrackinsel ein Viadukt. Die Zahnradbahn der Wrackinsel fährt über zwei Steigungen.
  Im alten Rechenzentrum führt ein Schrägaufzug zum Wohnhaus auf der Anhöhe. Neben den drei Sonderwegen
  gibt es jeweils eine Zufahrt für die Werkstatt. Die drei Spannungsebenen und beide Arten von
  Umspannstationen lassen sich an der Bahnstrecke der Werkstattinsel verfolgen.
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
An den Flanschen der Dampfrohre zischt ab und zu für ein paar Sekunden Dampf heraus, wenn das Rohr welchen führt. Verloren geht dabei nichts (`view/leaks.rs`).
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
