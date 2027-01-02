# anySky – Stadtleben im Jahreslauf

Entwurf zu [#3200](https://github.com/brianmayclone/anyos/issues/3200). Alle Zahlen sind Startwerte für Spieltests.

## Die erste Entscheidung im Herbst

Die Uhrensäule zeigt noch drei Minuten bis zum Winter. Im Depot reichen die Briketts für
sieben der zehn Winterminuten. Gleichzeitig warten vier Kinder aus der unteren Gasse
auf einen Schulplatz. Das Gemeindebüro kann vor dem Winter ein Vorhaben betreuen.

* Wer die **Wärmestube** einrichtet, reduziert den Mehrbedarf und gewinnt Zeit für
  eine zweite Brikettlinie. Die vier Kinder behalten ihren Platz auf der Warteliste.
* Wer die **zweite Schulschicht** bezahlt, bekommt bald Lehrlinge für die Werkstatt.
  Für den Winter bleiben Handel, eigene Produktion oder vorübergehend geringere Einnahmen.

Im Frühling zeigt die Gemeinde, wie lange die Wärme gereicht hat und wie viele Kinder
einen Abschluss geschafft haben. Ein Klick auf die offene Aufgabe führt zum betroffenen
Haus oder Betrieb. So wird aus der Statistik die nächste Bauentscheidung.

## Ein Kalender für alle Inseln

Ein Jahr dauert zunächst 40 Spielminuten. Neue Partien beginnen im Frühling.
Die Jahreszeit bestimmt den längerfristigen Bedarf. Das vorhandene Wetter sorgt weiterhin
für kurzfristige Ereignisse wie Stürme. Die Prognose zeigt die nächste Änderung von Anfang
an, auch ohne Rathaus oder LOTSE.

| Jahreszeit | Was auf der Insel zu sehen ist | Wirkung und mögliche Antwort |
| --- | --- | --- |
| Frühling | Blüten an den Feldrändern, Kinder am Kreisel | Felder arbeiten 15 % schneller. Überschüsse für den Sommer einlagern. |
| Sommer | Sonnensegel über Spielplätzen | Wohnhäuser brauchen 10 % mehr Wasser. Brunnen und Depotwege prüfen. |
| Herbst | Laub in den Gassen, Erntewagen | Felder arbeiten 10 % schneller. Die Gemeinde öffnet die Winterplanung. |
| Winter | Rauhreif, beleuchtete Schulfenster, Schlitten | Häuser ab Stufe 2 brauchen 25 % mehr Briketts. Vorräte oder Wärmestube einsetzen. |

Die Anzeige nennt Bestand, Verbrauch und Zufluss pro Minute je angeschlossenem Depot.
Bei einem Defizit ergibt Bestand geteilt durch Fehlmenge die Reichweite. Bei ausreichendem
Zufluss steht dort „gedeckt“. Lieferungen von anderen Inseln zählen erst bei Ankunft.
Die Vorschau rechnet mit dem nächsten Saisonbedarf und kennzeichnet geschätzte Zuflüsse.
Beim Wechsel bleiben begonnene Feldarbeiten unverändert, der nächste Durchlauf nutzt das neue Tempo.
Die [Fruchtfolge am Schlepperhof](anysky.md#landwirtschaft-und-fruchtfolge) bestimmt die nächste Aussaat.
Bei Befall konkurrieren Pflanzenschutz und Medizin um die Vorräte der Apotheke.

## Öffentliche Verwaltung als Teil des Aufbaus

Ab 30 Bewohnern bietet der erste Bürgerwunsch den Bau eines Gemeindebüros an.
Der Bau bleibt auch nach Ablauf des Wunsches verfügbar. Ein Büro pro Insel braucht
Straßenanschluss, Personal und Platz. Der Ausbau zum Rathaus kostet Stahl und Messing
und erlaubt zwei verschiedene Vorhaben gleichzeitig. Weitere Büros vervielfachen die Wirkung nicht.

**Lokal spielbar mit Spielstandformat 26.** Sobald 30 Menschen auf einer Insel wohnen, wünschen
sie sich ein Gemeindebüro. Ein Klick darauf zeigt die Ämter, unter **Vorhaben** wählt man für die
nächste Jahreszeit aus: Wärmestube (nur im Herbst), zweite Schulschicht, mobiler Spielplatz, mobile
Sprechstunde und zusätzliche Nachtstreife. Das Rathaus betreut zwei verschiedene zugleich.

Die **Stadtkasse** bucht jede Krone einer Jahreszeit unter Abgaben, Handel, Unterhalt oder
Vorhaben und zeigt die letzten vier Jahreszeiten. Im Frühling folgt der **Jahresbericht**:
wie viele Winterminuten die Häuser warm waren, wie viele Gruppen einen Abschluss schafften
und welche Aufgaben offen sind. Ein Klick auf eine Aufgabe führt zum Haus oder Betrieb.

| Dienst | Daueraufgabe | Befristetes Vorhaben für eine Jahreszeit |
| --- | --- | --- |
| Einwohnermeldeamt | Zeigt Kinder, Schulbedarf und freie Plätze je Viertel | Schulamt organisiert eine zweite Schicht mit vier zusätzlichen Plätzen an einer Schule |
| Versorgungsamt | Meldet Engpässe pro Depot | Wärmestube halbiert den winterlichen Mehrbedarf im gewählten Depotgebiet |
| Bauhof | Zeigt unversorgte Wohnhäuser auf der Karte. Straßenkehrer räumen [Müllhaufen](anysky-landgewinnung.md#müll-und-verwaltung) | Baut mit Werkzeug einen mobilen Spielplatz für eine Gasse auf |
| Gesundheitsamt | Zeigt Erkrankungen, Wartezeiten und freie Behandlungsplätze | Finanziert eine mobile Sprechstunde mit zwei zusätzlichen Plätzen in einem Depotgebiet |
| Sicherheitsamt | Zeigt Vorfälle, unbeleuchtete Depots und die nächste Streife | Bezahlt eine zusätzliche Nachtstreife für ein Depotgebiet |
| Stadtkasse | Zeigt laufende Kosten und den Saldo der letzten Saison | Bezahlt das gewählte Vorhaben aus dem vorhandenen Spielgeld |

Die Stadtkasse ist die gemeinsame Abrechnung und belegt keinen Platz für Vorhaben.
Ämter beginnen als Funktionen im selben Gebäude. Eigenständige Gebäude lohnen sich dort,
wo der Standort zählt, etwa bei Schule und Spielplatz.

Vor der Zusage stehen Kosten, benötigte Waren, betroffene Häuser und erwartete Wirkung
nebeneinander. Beim Saisonbeginn einmal abbuchen, sofern Geld und Waren verfügbar sind.
Andernfalls bleibt der Platz frei und die Anzeige nennt den Fehlbetrag. Keine automatische
Verlängerung. Laufende Kosten öffentlicher Gebäude sind vorab sichtbar. Bei Geldmangel
ruhen Zusatzangebote, Grundversorgung und bereits erworbene Abschlüsse bleiben erhalten.

## Vom Spielplatz in die Werkstatt

**Lokal spielbar mit Spielstandformat 24.** Unter **Feierabend** stehen Spielplatz,
Kindergarten und Schule. Über **Bewohner** oder ein bewohntes Haus öffnet man die
Familienübersicht. In der Beispielstadt sind bereits Gruppen bereit für eine Lehre.

Jedes bewohnte Haus bekommt eine kleine Gruppe von zwei Kindern.
Sie zählt getrennt von den bisherigen Erwachsenen, zahlt keine Abgaben und besetzt keine
Arbeitsplätze. Der Haushaltsbedarf deckt die Kinder zunächst mit ab. Ein Schuljahr ist
ein Spielzyklus, keine Simulation biologischer Lebensjahre.

1. **Spielplatz.** Ab der ersten Wohnstufe lassen sich Schaukel und Messingkarussell
   zwischen Häuser setzen. Im bekannten Radius von acht Feldern zählt der Platz für
   Familien als weitere Möglichkeit, Geselligkeit zu erfüllen. Zwei Plätze verdoppeln
   den Bonus nicht. Am Nachmittag sind Kinder auf dem Weg dorthin zu sehen.
2. **Schule.** Ab der Mechanikerstufe versorgt eine Schule zwölf Kinder im selben Radius.
   Zu Saisonbeginn erhalten zuerst die am längsten wartenden Gruppen Plätze, bei Gleichstand
   haben Gruppen mit aktivem Kindergarten im Umkreis von acht Feldern Vorrang.
   Danach entscheiden Entfernung und Hausnummer. Über **Schulplätze** lässt sich
   für 200 Kronen eine zweite Schicht kaufen, die dauerhaft vier weitere Plätze schafft. Jede Gruppe belegt genau eine Schule.
   Nach zwei besuchten Saisons ist sie bereit für die Lehre. Unterbrechungen erhalten den Fortschritt.
3. **Ausbildung.** Ein Makerspace und ein ausgewählter Betrieb bieten gemeinsam eine
   Lehrstelle für eine Gruppe. Am ersten Saisonwechsel nach mindestens einer vollen Saison
   verbraucht der Abschluss ein Werkzeug aus dem Insellager. Fehlt es,
   pausiert die Lehre. Der Betrieb produziert regulär weiter. Erst der Abschluss bringt
   für ein Jahr 10 % kürzere Produktionszeiten im Ausbildungsbetrieb, höchstens einmal je Betrieb.
4. **Generationenwechsel.** Die Absolventen gehen in der bestehenden Belegschaft auf.
   Im nächsten Frühling beginnt im Haus eine neue Gruppe. Wer keinen Ausbildungsplatz
   findet, kann nach einem Jahr regulär abschließen. Die Anzeige nennt beide Wege.

Die Hausstufe bestimmt weiterhin Warenbedarf und Freischaltungen. Ausbildung verbessert
gezielt einen Engpass. Kein Rezept und kein Schritt zum Orbit verlangt einen Abschluss.
Beim Umbau bleibt die Gruppe am Haus. Beim Abriss werden Plätze freigegeben. Beim Inselwechsel
reist der Lernstand mit und die Platzvergabe beginnt vor Ort neu.

## Gesundheit und Rettungsdienst

**Lokal spielbar mit Spielstandformat 26.** Unter **Versorgung** stehen Arztpraxis,
Rettungswache und Inselspital. Ein Haus mit blauem Kreuz ist krank. Ein Klick auf ein
Fahrzeug zeigt Ziel, Aufgabe und Ankunft, das **Gesundheitsamt** im Rathaus die Plätze,
die Fälle und die eiserne Reserve an Medizin.

Sobald Mechaniker auf einer Insel wohnen, wird krank, wem drei Minuten lang Wasser oder
Nahrung fehlen, im Winter auch Briketts. Ein Badehaus in der Nähe verdoppelt diese Zeit. Ein
Arzt geht zu Häusern in der Umgebung zu Fuß, andere holt der Dampfkrankenwagen in ein freies
Bett, das vom Losfahren an reserviert ist. Eine Behandlung dauert zwei Minuten, im Spital mit
Medizin eine. Ohne Hilfe wird jeder nach sechs Minuten von selbst gesund, niemand stirbt.

**Ein Winterabend in der unteren Gasse.** Drei Häuser melden Erkrankungen, die Praxis
hat zwei Plätze. Ein Luftschiff bringt erst morgen Medizin. Die Gemeinde kann eine
mobile Sprechstunde bezahlen. Dann fehlt der Platz für die zusätzliche Nachtstreife
am Hafen. Wer dort schon Laternen aufgestellt hat, kann das eher riskieren.

### Vom Hausbesuch bis zum Inselspital

| Einrichtung | Aufgabe und Standort | Entscheidung |
| --- | --- | --- |
| Arztpraxis ab Mechanikern | Zwei Plätze für Häuser bis acht Felder Entfernung auf derselben Insel. Arzt und Pflegekraft gehen zu Fuß. | Eine zentrale Praxis oder zwei kleine Standorte für getrennte Wohnviertel? |
| Rettungswache ab Signaltechnik | Ein dampfbetriebener Krankenwagen bringt pro Fahrt eine erkrankte Gruppe über Straßen zur nächsten freien Behandlung. | Eine befestigte Zufahrt verkürzt Wege. Der Wagen schafft keine zusätzlichen Betten. |
| Inselspital nach Erforschung der Heilkunde | Sechs Plätze, Aufnahme aus dem ganzen Straßennetz über die Rettungswache. Eigene Sprechstunde im Umkreis von acht Feldern. | Medizin für das Spital einlagern oder für die Haushalte der Orbitalisten zurückhalten? |

Die kleine Insel kommt ohne importierte Medizin aus. Jedes bewohnte Haus sammelt
ab dem ersten Mechanikerhaus auf der Insel pro Spielminute höchstens einen Belastungspunkt,
wenn Wasser oder Nahrung fehlt oder im Winter der bisherige Heizbedarf ungedeckt ist.
Ein laufendes Badehaus im bekannten Radius halbiert den Zuwachs. Bei guter Versorgung
sinkt der Wert um einen Punkt pro Minute. Die Hausansicht nennt Ursache und Abhilfe.

Bei drei Punkten erkrankt eine Gruppe im Haus. Das Fenster zeigt ein blaues Kreuz,
die Zufriedenheit sinkt vorübergehend um fünf Punkte, höchstens bis auf null.
Pro Haus gibt es höchstens einen Fall. Während der Erkrankung steigt die Belastung
nicht weiter. Nach sechs Minuten erholt sich die Gruppe auch ohne Behandlung.
Danach beginnt das Haus bei null mit drei Minuten Erholungsschutz. Niemand stirbt,
zieht aus oder verliert einen Ausbildungsplatz.

Eine Behandlung dauert zwei Minuten ab Ankunft. Das Spital kann sie mit einer
Einheit Medizin auf eine Minute verkürzen. Die Apotheke nutzt weiterhin zwei Kräuter
von der Gewächsinsel und ein Glas. Eine einstellbare Depotreserve schützt die
Haushalte. Bei fehlender Medizin läuft die normale Behandlung weiter. Eine Behandlung
darf die natürliche Genesung nie verzögern. Frei werdende Plätze gehen zuerst an
die am längsten wartende Gruppe. Unterwegs reservierte Betten zeigt die Karte separat.

## Stadtwache und Kriminalität

**Lokal spielbar mit Spielstandformat 26.** Unter **Versorgung** stehen Wachstube und
Polizeirevier. Ein Lager anklicken und **Bewachung** wählen: Der Bericht nennt Risiko, freien
Überschuss, Beleuchtung, nächste Streife und möglichen Verlust. Bei einer gewählten Wache
legt ein Klick auf die Lager der Karte die Runde fest. Ohne Auswahl geht die Streife zum
nächsten Lager. Ermittler beginnen morgens von selbst mit dem dringendsten Fall, im Fenster
kann man sie auch gezielt schicken. Läutet die Glocke, versucht der Dampfwagen, vor den Dieben
am Ausgang der Insel zu sein. Untersucht der Ermittler die Spuren am Tor noch am selben Tag,
bleibt die Bande weg.

Ab 30 Bewohnern und zwei Depots auf derselben Insel entsteht nachts Gelegenheit für Diebstahl.
Die erste Nacht zeigt nur Hinweise. Ein Messingauge am Depot öffnet den Bericht mit
Risikofaktoren, Zeitpunkt der nächsten Streife und dem möglichen Verlust.
Das Risiko hängt am Lagerbestand und an der Bewachung des Orts.

| Vorfall | Sichtbarer Ablauf | Gegenmittel |
| --- | --- | --- |
| Gelegenheitsdiebstahl | Ein Dieb schleicht mit einer Tasche zum Depot und flieht mit einer Kiste. | Messinglaterne am Eingang, Nachtwächter auf kurzer Runde |
| Organisierter Einbruch | Nach zwei gelungenen Diebstählen am selben Depot kundschaftet eine Bande das Lager eine Nacht vorher aus. Am Folgetag meldet der Verwalter Spuren am Tor. | Polizeirevier ermittelt, Streife zum betroffenen Depot umleiten |
| Hehlerei | Die Bande versteckt die Beute bis zum Ende der folgenden Nacht in einem markierten Schuppen am Hafen oder beim Depot. | Ermittler verfolgen die Spur und bringen die Ware zurück. Danach zerstreut sich die Bande. |

**Vom Nachtwächter zum Polizeirevier.** Eine Wachstube stellt eine Fußstreife.
Der Spieler markiert bis zu drei Depots als Runde. Der Weg folgt den tatsächlichen
Straßen. Eine Laterne im Umkreis von drei Feldern halbiert das Risiko einmalig.
Eine Streife am Depot verhindert die Tat, auf dem Fluchtweg kann sie den Dieb noch abfangen, wenn beide dasselbe Straßenfeld erreichen.
Das Polizeirevier ergänzt einen schnelleren Dampfwagen und einen Ermittler. Wird er
zum Versteck geschickt, kann er zur gleichen Zeit keinen weiteren Fall untersuchen.
Die Übergabe an die Wache beendet die Verfolgung ohne Kampf.

**Erste Spielwerte.** Einmal pro Nacht und Insel kommt höchstens ein Versuch infrage.
Nur Depots mit mindestens zehn frei verfügbaren Einheiten einer Handelsware zählen.
Zur Auswahl stehen Stahl, Messing und Getriebe oberhalb der eingestellten Reserve.
Das Depot mit dem größten ungeschützten Überschuss ist zuerst gefährdet, Gleichstände
entscheidet die feste Gebäudekennung. Bei der Auswahl zählen beleuchtete Überschüsse zur Hälfte. Die Grundchance beträgt 20 Prozent pro Nacht,
beleuchtet zehn Prozent. Ein angekündigter Bandeneinbruch ersetzt den normalen Wurf.
Eine Streife kann auch diesen Einbruch verhindern. Danach beginnt die Zählung am Depot neu. Ohne erreichbaren Fluchtweg entfällt der Versuch.

Beim Zugriff erneut den freien Überschuss prüfen. Ein Dieb nimmt höchstens eine
Einheit, eine Bande höchstens drei. Nahrung, Wasser, Briketts, Medizin, reservierte
Teile und Missionsgüter bleiben sicher. Beute wechselt vom Depot in die Tasche,
bei Banden ins Versteck und bei Sicherstellung zurück ins Depot. Entkommt ein
einzelner Dieb, ist seine Beute sofort verloren. Bei vollem Depot wartet
sie in der Asservatenkammer. Nach Ablauf der Frist wird ungesicherte Beute als Verlust
verbucht. Das Fallbuch trennt Versuche, verhinderte Taten und tatsächliche Verluste.

### Was auf den Straßen zu sehen ist

Am Abend entzündet der Nachtwächter seine Laterne. Bei einem Einbruch läutet am
Wachhaus eine Glocke, der Dampfwagen rückt aus. Vor dem Spital rollen Tragen über
eine Rampe. Beim Anklicken eines Fahrzeugs erscheinen Ziel, Auftrag und Ankunftszeit.
Die Gemeinde fasst Fälle pro Morgen zusammen. Laufende Dienste arbeiten selbstständig
weiter, auch wenn der Spieler gerade auf einer anderen Insel baut.

## Umsetzung und Abnahme

**Gemeinsamer Betrieb, lokal spielbar mit Spielstandformat 26.** Im Gemeindebüro zeigt der
Reiter **Dienste** nebeneinander, wer im Einsatz ist, was wartet und was jeder Dienst pro
Minute kostet. Jeden Morgen meldet das Büro Erkrankte, Behandelte, Diebstähle und Verluste des
Vortags, ein ruhiger Tag bleibt ohne Meldung. Mit Schritt 8 sind alle Schritte umgesetzt.

| Schritt | Eingriff in anySky | Woran wir erkennen, dass es funktioniert |
| --- | --- | --- |
| 1. Kalender und Wärme | In `rules/time.rs` die Saison aus Spielzeit und gespeichertem Jahresbeginn ableiten. Verbrauch in `people.rs` und Vorschau aus derselben Berechnung speisen. | Ein Haus der Stufe 1 verbraucht auch im Winter keine Briketts. Bei Stufe 2 stimmen Prognose und gemessener Bedarf einschließlich Rundungsresten überein. |
| 2. Gemeinde | Vorhaben über `rules/command.rs`, Hinweise über `pleas.rs`, zuerst nur Büro und Wärmestube. | Zwei Depots auf einer Insel, nur eines verbraucht weniger. Doppelklick, fehlendes Geld und Neuladen führen zu keiner zweiten Abbuchung. |
| 3. Familien | Gruppen an Häuser binden, Reichweite aus `mood.rs` verwenden, Wege in der Stadtansicht darstellen. | Ein Spielplatz hilft auf acht Feldern, auf neun nicht. Ohne Spielplatz bleibt die bisherige Zufriedenheit erreichbar. |
| 4. Schule und Lehre | Platzvergabe und Lernstand in einem eigenen Regelmodul, zweite Schicht und Lehrbetrieb ergänzen. | Bei acht Häusern warten vier von 16 Kindern. Die zweite Schicht deckt den Bedarf. Schulabriss und Werkzeugmangel verlieren keinen Fortschritt. |
| 5. Voller Jahreslauf | Feldtempo, Wasser, Bauhof, Rathaus, saisonale Bilder und Jahresbericht ergänzen. | Zwei Inseln über mehrere Jahre spielen. Beide Entscheidungen aus dem Herbstbeispiel sind tragfähig. Eine Vergleichspartie erreicht den Orbit ohne öffentliche Gebäude. |
| 6. Gesundheit | In einem neuen Modul `rules/health.rs` Belastung, Fall und Platzreservierung führen. Wege aus `carts.rs` nutzen. | Drei Fälle, zwei Plätze. Ein Fall wartet. Kein Bett wird doppelt vergeben. Bei fehlender Medizin, Straßenabriss und voller Praxis erholen sich alle spätestens nach sechs Minuten. |
| 7. Stadtwache | In einem neuen Modul `rules/security.rs` Nachtversuch, Streifen und Beute führen. Spielstartwert, Insel und Nacht bestimmen den Wurf. | Mit identischem Wurf von 15 % gelingt der Versuch im Dunkeln und entfällt bei Beleuchtung. Eine anwesende Streife verhindert den Einbruch. Speichern während der Flucht verdoppelt keine Ware. |
| 8. Gemeinsamer Betrieb | Dienste, Wartezeiten und Verluste im Rathaus zusammenführen. | Mit einem freien Vorhaben ist nur einer der beiden Zusatzdienste finanzierbar. Nach zwei Nächten stimmen bei laufendem und nachgeholtem Spiel Fälle, Waren, Reservierungen und Kosten überein. |

Ab Schritt 1 den Spielstand in `rules/save.rs` versionieren. Alte Welten starten beim
ersten Laden im Frühling ohne rückwirkende Kosten. Neue Daten jeweils mit ihrer Etappe
speichern. Saisonwechsel vor gleichzeitigen Verbrauchsereignissen verarbeiten. Bei langen
Pausen jede Grenze genau einmal berücksichtigen. Ein Host-Test vergleicht laufendes Spiel,
Speichern und Laden sowie das Nachholen derselben Zeit auf Bestände, Geld, Plätze und Abschlüsse.

Zuerst die Herbstentscheidung mit einer kleinen Testinsel ausprobieren. Können Spieler
vor der Zusage erklären, was sie gewinnen und was warten muss? Falls immer dieselbe Wahl
gewinnt, Kosten und Reichweiten anpassen, bevor weitere Ämter hinzukommen.
