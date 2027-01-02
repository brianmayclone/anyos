# anySky: Umsetzung von Quellen, Müllabfuhr und Verwaltung

Stand: 2027-01-01. Umsetzungsplan für die Nummern 3 bis 5 aus [anysky-landgewinnung.md](anysky-landgewinnung.md).
Was gebaut wird und warum, steht dort. Hier steht, wie: Daten, Regeln, Schritte, Tests. Ticket:
[#3216](https://github.com/brianmayclone/anyos/issues/3216). Preise und Zeiten sind Startwerte für Spieltests.

## Reihenfolge

| Nr. | Inhalt | Spielstand | Braucht |
| --- | --- | --- | --- |
| 2 | Bauunternehmen abschließen | 18 | – |
| 3 | Quellen und Bewässerung | 19 | Nummer 2: Der Bagger bohrt |
| 4 | Müllabfuhr und Müllkraftwerk | 20 | Kompostwerk aus Nummer 1 |
| 5 | Gemeindebüro, Rathaus, Straßenkehrer | 21 | Nummer 4: Tonnen und Müllhof |

**Vor Nummer 3:** Nummer 2 liegt noch nicht eingecheckt im Arbeitsbaum, und vier Tests schlagen dort fehl (1. Januar 2027):

| Test | Meldung |
| --- | --- |
| `reclaim`: `streams_run_on_to_the_new_rim` | Startwert 2 der Werkstattinsel: Auftrag wird nicht fertig |
| `play`: `the_yard_opens_research_and_its_own_upgrades_raise_the_preview_limit` | bricht in Zeile 627 ab |
| `play`: `instruments_have_a_place_of_their_own_at_every_size` | zwei Bilder überdecken sich |
| `showcase`: `every_isle_building_and_ship_is_there` | ein Baggerhof einer Stufe fehlt |

Erst wenn sie bestehen und Nummer 2 eingecheckt ist, beginnt Version 19. Sonst ändern sich zwei Formate gleichzeitig.

## Gemeinsame Regeln

- **Listen nur am Ende erweitern:** 32 → 34 Waren, 74 → 78 Gebäude, 47 → 51 Themen. Die 64 Bit für Themen reichen.
  Das Symbolbild fasst 162 Bilder, belegt sind 130.
- **Ein Datenblock je Insel:** `Springs`, `Waste` und `Council` liegen in `World` und `Isle`. Jeder neue Block muss in
  `exchange_isle` (`rules/sites.rs`) mitgetauscht werden, sonst landet der Müll auf der falschen Insel.
- **Ereignisse statt Bildtakt:** Neue Einträge kommen ans Ende von `Event` und bekommen eine eigene Nummer im Spielstand.
  Beim Laden wird wie in `save/haul.rs` geprüft, dass zu jeder Fahrt genau ein Ereignis gehört.
- **Spielstand:** Jede Nummer bekommt eine eigene Datei unter `rules/save/`, eine Zeile mit den alten Listenlängen und einen alten
  Stand als Test (`tests/saves/v18.save` und folgende). `save.rs` hat über 1000 Zeilen und wächst nur um die Aufrufe.
- **Abriss und Kran:** `take_down` löscht Fahrten, Tonnen und Ereignisse des Gebäudes. `Kit::value` rechnet den Ausbau zum Rathaus mit.
- **Jedes neue Gebäude braucht:** Eintrag in `kinds.rs`, Modell, Klang in `play/ears.rs`, Platz in der Werkzeugleiste (`play/act.rs`),
  Platz im Forschungsplan, englische Texte, einen Platz in der Vorführwelt und einen Eintrag in `tests/models.rs`.

### Neue Gebäude und Themen

| Gebäude | Größe | Gewicht | Preis | Leute | Energie |
| --- | --- | --- | --- | --- | --- |
| Balancierpumpe | 3 × 3 | 40 t | 900 Kronen, 20 Stahl, 10 Messing, 8 Getriebe | 2 | 30 kW Dampf |
| Müllhof | 3 × 2 | 24 t | 350 Kronen, 12 Stahl, 4 Getriebe | 4 | – |
| Müllkraftwerk | 3 × 3 | 34 t | 900 Kronen, 20 Stahl, 12 Messing, 6 Getriebe | 4 Mechaniker | liefert 60 kW Strom |
| Gemeindebüro | 2 × 2 | 18 t | 150 Kronen, 6 Stahl | 3 | – |
| → Rathaus (Stufe 2) | 2 × 2 | 18 t | 1200 Kronen, 20 Stahl, 12 Messing | 3 | – |

| Thema | Preis | Dauer | Platz im Forschungsplan |
| --- | --- | --- | --- |
| Wünschelrute | 500 Kronen, 12 Messing, 4 Getriebe | 90 s | Spalte 4, Zeile 7 |
| Quellbohrung | 1400 Kronen, 16 Getriebe, 10 Werkzeug | 150 s | Spalte 5, Zeile 7 |
| Stadtreinigung | 500 Kronen, 12 Getriebe, 6 Werkzeug | 120 s | Spalte 2, Zeile 14 |
| Müllkraftwerk | 1200 Kronen, 20 Messing, 10 Werkzeug | 180 s | Spalte 3, Zeile 14 |

## Nummer 3: Quellen und Bewässerung

### Daten

`rules/springs.rs`, je Insel:

| Feld | Inhalt |
| --- | --- |
| `veins` | Feld, Fördermenge (40, 60 oder 90) und ob gefunden |
| `searched` | abgesuchte Flächen von 8 × 8 mit Ergebnis und Richtung |
| `walk` | laufende Suche: Fläche, Beginn, Ende |
| `beds` | Felder, deren Wasser aus einer Pumpe stammt |

- **Adern** entstehen einmal beim Besiedeln aus dem Startwert, in alten Ständen beim ersten Laden. Danach stehen sie im Spielstand.
  So verschiebt eine spätere Änderung am Inselgenerator keine Ader, und alte flache Inseln bekommen ebenfalls passende.
- **Bedingungen:** mindestens drei je Insel, 8 Felder Abstand, 3 × 3 Felder Fels mit höchstens einer Stufe Unterschied,
  eine in der Höhe, eine mit 60 oder mehr.
- **`beds` muss gespeichert werden.** Sonst gilt ein Bett nach dem Abriss der Pumpe wieder als natürlicher Bach: endlos Wasser und volle
  Wasserkraft für den Preis einer Bohrung. Ein Bett, das von dort abzweigt, und ein See am Stauwerk erben die Herkunft.

### Regeln

1. **Suche:** `Command::Dowse { x, y }` kostet 50 Kronen und endet nach 60 s mit `Event::Dowsed`. Je Insel läuft eine.
2. **Bohren:** `Command::Bore { x, y, turn, to }` prüft Ader, Platz, Bagger und Kanalbagger, bevor etwas bezahlt wird. Danach stellt es die
   Pumpe auf und gibt zwei Aufträge: `Task::Bore` (Bagger, 20 Schritte) und `Task::Canal` (Kanalbagger). Beide müssen in die
   Warteschlange passen, sonst wird der ganze Befehl abgelehnt.
3. **Bett:** `World::bed` verlangt heute Wasser am Anfang. Der Suchteil wird herausgelöst und bekommt Startfelder und Starthöhe
   übergeben. Für eine Quelle sind das die Felder um die Pumpe. Länge (40 Felder) und Mündung werden wie bisher geprüft.
4. **Wasser verteilen:** `share_water` läuft nach `share_falls` und bei jeder Änderung der Pumpe. Je Pumpe gilt: Fördermenge mal Tempo, verteilt
   von der Quelle abwärts, bei Gleichstand nach Gebäudenummer. Ein Pumpwerk braucht 30 pro Minute, ein Acker 10.
5. **Natürliche Bäche** haben weiterhin keine Grenze. Mündet ein gepumpter Bach in einen natürlichen, gilt ab dort der natürliche.
6. **Bewässerung:** Ein Acker mit Anschluss an fließendes Wasser bestellt keines mehr und verbraucht beim Start einer Runde keines.
   `recipe()` bleibt unverändert, damit beim Abriss kein Wasser verloren geht. Reicht das Wasser nicht für den ganzen Acker, liefern die Karren
   wie bisher.
7. **Wasserräder** an `beds` teilen sich höchstens 10 kW je Pumpe. Die 30 kW Dampf ergäben in einer Turbine 18 kW, ein Gewinn ist also
   ausgeschlossen.

**Achtung, Kreislauf:** Pumpe → Bach → Wasserrad → Elektrokessel → Dampf → Pumpe. Die Energieverteilung bricht nach 16 Durchgängen ab.
Deshalb rechnet das Rad mit dem Tempo der Pumpe aus dem vorigen Durchgang, wie heute schon die Abwärme des Rechenwerks.

### Darstellung

- Rutengänger mit Messinggabel, die bei einem Fund ausschlägt. Karte der abgesuchten Flächen, solange das Werkzeug gewählt ist.
- Balancierpumpe (`view/springs.rs`): Balken, Kolbenstange, Kurbel, Schwungrad und Zahnräder hängen an einer einzigen Taktzahl.
- Trockenes Bett mit Pfützen in `view/ground.rs`. Schaum und Rauschen nur, wo Wasser fließt.
- Fenster der Pumpe: Fördermenge, Abnehmer, Rest und bei Stillstand der Grund.

### Schritte

1. Adern, Suche, Spielstand 19, Tests ohne Bild
2. Bohren, Bett ab Quelle, Herkunft der Felder
3. Wasser verteilen, Grenze für Räder, Bewässerung
4. Werkzeuge, Fenster, Texte, Klang
5. Modelle, trockenes Bett, Vorführwelt

### Fertig, wenn

- 100 Startwerte je Insel: mindestens drei Adern, jede mit einem möglichen Bett zum Rand.
- Auf der Glasbank wächst Getreide an einem gepumpten Bach, ohne dass ein Karren Wasser bringt.
- Nach dem Abriss der Pumpe ist das Bett trocken, auch nach Speichern und Laden.
- Pumpe, Räder, Elektrokessel und Turbine in einem Netz: Ohne weitere Quelle kommt das Netz zum Stillstand.
- Erster Fund im Mittel nach höchstens fünf Suchen. Eine vereinfachte Rechnung auf einer runden Insel ergab 2,3 Suchen im Mittel,
  höchstens 5 in 99 von 100 Fällen. Auf echten Inseln nachmessen.

## Nummer 4: Müllabfuhr und Müllkraftwerk

### Daten

Waren **Bioabfall** und **Restmüll**, beide mit Preis 0 und damit nicht handelbar. `rules/waste.rs`, je Insel:

| Feld | Inhalt |
| --- | --- |
| `bins` | Haus → Müll in Tausendsteln |
| `raw` | Müllhof → ungetrennter Müll, höchstens 40 |
| `vans` | je Müllhof ein Wagen: Ladung, Weg, Zeiten, Halte |

### Regeln

1. **Entstehen:** In `live` legt jedes Haus alle 30 s 25 Tausendstel je Bewohner in die Tonne, sobald die Insel 30 Bewohner hat.
   Die Tonne fasst den Müll von 6 Minuten bei vollem Haus: 3 bis 8,4 Einheiten je nach Stufe.
2. **Überlauf** verfällt in Nummer 4 ohne Folgen. Haufen und Unzufriedenheit kommen erst mit Nummer 5, zusammen mit der Abhilfe.
3. **Tour:** Der Wagen trägt 20 Einheiten und fährt ab, wenn eine Tonne zu einem Drittel voll ist. Er beginnt bei der vollsten und nimmt dann jeweils
   die nächste, höchstens 40 Felder vom Hof. Jeder Halt dauert 2 s. Die Tonne wird bei der Ankunft geleert, nicht bei der Abfahrt.
   Die Wegsuche aus `haul.rs` wird dafür gemeinsam nutzbar gemacht, aber nur auf Straßen.
4. **Trennen:** Der Müllhof bekommt ein Rezept ohne Zutaten: alle 4 s 1 Bioabfall und 1 Restmüll. `wanted` lässt es nur laufen, wenn 2 Einheiten
   in `raw` liegen, und der Start bucht sie ab. Karren, Bänder, Bahn und Wartung funktionieren dadurch ohne Sonderfall.
5. **Nie blockieren:** Was über 40 Einheiten hinausgeht, kippt der Hof über den Rand.
6. **Kompostwerk:** zweites Rezept in `alternatives` (`crops.rs`) mit 2 Bioabfall und 1 Wasser für 2 Erde. Es wechselt ab 8 Bioabfall im Lager dorthin
   und bei 0 zurück. Ohne diesen Abstand stünde es ständig im Umbau, denn jeder Wechsel wartet, bis es leer ist.
   `wants` und `holds` führen Ersatzrezepte einzeln auf und müssen Bioabfall kennen.
7. **Müllkraftwerk:** Rezept 8 s, 1 Restmüll, kein Ergebnis. Während der Runde liefert es 60 kW mal Besetzung. Es verbrennt auch ohne Abnehmer
   für den Strom, sonst stapelt sich der Müll.

**Achtung, Strom:** Heute verteilt nur neu, was `fired()` ist, und das läuft nur bei Bedarf. Das Müllkraftwerk braucht das eine ohne das andere.
Dafür kommt eine eigene Abfrage `feeds()` in `kinds.rs`, die `finish` und `supplied` benutzen.

### Darstellung

- Tonnen vor jedem Haus in drei Füllständen. In der Ferne entfallen sie.
- Dampfmüllwagen mit Greifarm und Pressschnecke. Fahrbild und Kippen kommen aus `view/haulers.rs`.
- Müllkraftwerk mit Glutfenster, Turbine und Filterschornstein. Es zählt in `mood.rs` als laut.
- Fenster des Müllhofs: Einwohner im Gebiet, Müll pro Minute, Stand der Tour, was über den Rand ging.

### Schritte

1. Waren, Tonnen, Spielstand 20
2. Müllhof mit Wagen und Trennung
3. Kompostwerk mit Bioabfall, Müllkraftwerk mit `feeds()`
4. Fenster, Texte, Klang, Modelle, Vorführwelt

### Fertig, wenn

- 300 Bewohner liefern über 30 Minuten im Mittel 60 kW und 7,5 Erde pro Minute, mit höchstens 5 % Abweichung.
- Die Summe stimmt: erzeugt = Tonnen + Wagen + Hof + Lager + verbraucht + verfallen + über den Rand.
- Hof abreißen, Straße trennen und Laden mitten in der Tour verdoppeln oder verlieren nichts.
- Das Kompostwerk läuft ohne Müllhof unverändert mit Algen.

## Nummer 5: Gemeindebüro, Rathaus und Straßenkehrer

### Daten

`rules/council.rs`, je Insel: Haufen je Feld, Auftrag je Kehrer (Feld, Beginn, Ende) und das vorgezogene Viertel mit Ablaufzeit.
Das Rathaus ist Stufe 2 des Gemeindebüros und nutzt `Building::level`, wie die Stufen des Baggerhofs.

### Regeln

1. **Bau:** ohne Forschung, ab 30 Bewohnern, eines je Insel, mit Straße. Dafür kommen zwei neue Ablehnungen mit Text hinzu.
2. **Haufen:** Jede ganze Einheit Überlauf wird ein Haufen auf einem freien Straßenfeld im Umkreis von 4 Feldern um das Haus, danach rund um Schänke,
   Badehaus und Brunnen. Ein Haufen je Feld, höchstens 64 je Insel, der Rest verweht.
3. **Kehren:** Ein Kehrer braucht 20 s je Haufen, Weg eingerechnet, also 3 pro Minute. Das Rathaus hat drei Kehrer. Zuerst kommt das vorgezogene Viertel,
   dann das Feld mit den meisten Haufen im Umkreis von 4, dann das nächste. Zwei Kehrer nehmen nie denselben Haufen.
4. **Wohin:** mit Müllhof am Straßennetz in dessen `raw`, sonst über den Rand.
5. **Zufriedenheit** in `ask`: + 4 bei einer Tonne, die in den letzten 6 Minuten geleert wurde, innerhalb der Grenze von 100. Danach – 4 bei
   überquellender Tonne und – 2 je Haufen im Umkreis von 4, höchstens – 8. Zusammen nie mehr als – 12.
6. **Viertel vorziehen:** `Command::Sweep { x, y }` gilt für 8 Felder Umkreis und 5 Minuten.
7. **Hinweise:** Die Hausansicht nennt Grund und Abhilfe. Der Wolkenbote druckt höchstens einen Beschwerdebrief je Ausgabe.
   Alte Spielstände beginnen mit leeren Tonnen und einer Meldung.

Die Ämter und Vorhaben aus dem [Plan zum Stadtleben](anysky-stadtleben.md#öffentliche-verwaltung-als-teil-des-aufbaus) sind nicht Teil dieser Nummer.

### Darstellung

- Müllhaufen in drei Formen, auf der Straße am Rand, damit Karren sichtbar vorbeikommen.
- Kehrer mit Dampfkehrkarren und rotierender Walze, Weg über die Straße aus dem vorhandenen Fußgängerbild.
- Gemeindebüro mit Aushang und Uhr. Das Rathaus bekommt Turm und Balkon auf derselben Grundfläche.
- Fenster mit Inselkarte: Haufen, volle Tonnen, Kehrer. Ein Klick zieht das Viertel vor.

### Schritte

1. Haufen, Spielstand 21, Gemeindebüro mit einem Kehrer
2. Zufriedenheit und Hinweise
3. Rathaus, Viertel vorziehen, Karte
4. Modelle, Klang, Beschwerdebrief, Vorführwelt

Schritt 1 und 2 werden zusammen ausgeliefert, damit es nie einen Abzug ohne Abhilfe gibt.

### Fertig, wenn

- Ein Dorf mit 60 Bewohnern hat nach einer Stunde allein mit dem Gemeindebüro höchstens drei Haufen, eines mit 180 mit dem Rathaus.
- Ohne jede Abfuhr verliert kein Haus mehr als 12 Punkte, und niemand zieht aus.
- Die vier ganzen Spieldurchläufe (`tests/whole`) erreichen weiter das Fernschiff in 300 bis 600 Minuten. Der Abzug kann Hausausbauten
  aufhalten, die 70 Punkte verlangen. Der Testspieler braucht dann vermutlich ein Gemeindebüro in seinem Plan.

## Prüfung nach jeder Nummer

| Prüfung | Womit |
| --- | --- |
| Regeln | neue Datei `tests/springs.rs`, `tests/waste.rs` oder `tests/council.rs` |
| 8 Stunden am Stück = in Teilen = mit Speichern und Laden dazwischen | derselbe Vergleich wie in den vorhandenen Tests |
| Alte Spielstände laden, beschädigte werden abgelehnt | `tests/saves.rs` |
| Alle Texte englisch vorhanden | `tests/words.rs` |
| Ganzes Spiel | `tests/whole` |
| Tempo | Vorführwelt ohne 3D-Karte vorher und nachher. Ziel: höchstens 5 % mehr Zeit je Bild |
| Bilder | `cargo +stable run --release -- --shots ORDNER SCRIPT` aus `tools/anysky-host` |
| anyOS | Abbild bauen, in QEMU starten, alten Stand laden |

## Offene Entscheidung vor Nummer 5

**Tonnen ohne Müllhof:** Der Straßenkehrer räumt nur Haufen. Ohne Müllhof quillt deshalb jede Tonne dauerhaft über, und jedes Haus verliert 4 Punkte,
auch wenn die Straßen sauber sind.

| Möglichkeit | Folge |
| --- | --- |
| **So lassen (Vorschlag)** | Das Gemeindebüro hält sauber, erst der Müllhof macht zufrieden. Beide Gebäude bleiben sinnvoll |
| Kehrer leert auch Tonnen | Kein Abzug mehr, aber kleine Inseln brauchen nie einen Müllhof |
| Abzug nur für Haufen | Mildere Regel, der Müllhof bringt dann nur noch + 4, Erde und Strom |
