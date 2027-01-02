# anySky: Neues Land, Quellen und Müllabfuhr

Stand: 2027-01-02. Alle Nummern sind gebaut, Spieltests stehen aus. Ergänzt [anysky.md](anysky.md) und baut auf [anysky-gelaende.md](anysky-gelaende.md) auf.
Wie die Nummern 3 bis 5 gebaut sind, steht in [anysky-landgewinnung-umsetzung.md](anysky-landgewinnung-umsetzung.md).
Spielwerte sind Startwerte für Spieltests. Gemessenes ist als gemessen gekennzeichnet.

## Ziel

Die Insel wächst nicht nur mit Plattformen, sondern mit echtem Boden aus Stein und Erde, in verschiedenen Höhen.
Ein Bauunternehmen mit Dampfbaggern und Dampflastwagen schüttet ihn auf. Es bohrt auch Quellen, aus denen neue Bäche
entspringen. Wasseradern findet man mit der Wünschelrute. Die Müllabfuhr liefert Rohstoff für Erde und Brennstoff für Strom,
und die Verwaltung hält Straßen und Plätze sauber.

- Plattformen bleiben der schnelle, billige Weg. Land kostet mehr und kann mehr.
- Alles hängt an der Forschung und an Waren, die man selbst herstellt.
- Weiterhin keine Sackgassen, und nichts wird zerstört.

## Was es schon gibt

| Vorhanden | Was fehlt |
| --- | --- |
| Baggerhof, Felsfräse, Kanalbagger mit Aufträgen und Vorschau | Sie formen nur vorhandenen Boden, über dem Himmel geht nichts |
| Höhen von 4 Stufen unter bis 16 Stufen über dem Tal | Höhen auf neuem Land |
| Bachbett, Stauwerk, Wasserschnecke | Ein Bett muss an vorhandenem Wasser beginnen. Fünf von acht Inseln haben keines (gemessen) |
| Abraum als Ware | Abraum ist nur Füllmaterial |

**Platz** (gemessen, Mittel aus 200 Startwerten, ohne Orbitalstation): Die Inseln haben 1077 bis 1507 Felder Land. Im heutigen
Raster sind weitere 1628 bis 2058 Felder bebaubar. Jede Insel kann also mindestens doppelt so groß werden, ohne dass das Raster wächst.

## Land oder Plattform

| | Plattform | Land |
| --- | --- | --- |
| Preis für 4 × 4 Felder | 20 Kronen, 4 Stahl | 32 Stein, 16 Erde |
| Dauer | sofort | mit einer vollen Warenkette gut 4 Minuten |
| Gewicht je Feld | 0,5 t | 1 t |
| Höhe | eine, passend zum Ufer | frei wählbar, mit Hängen und Terrassen |
| Äcker, Bachbetten, spätere Erdarbeiten | nein | ja |
| Form | Stücke von 4 × 4 | beliebig, Feld für Feld |

Das Gewicht gibt dem Auftriebskessel eine neue Aufgabe: Das ganze freie Raster der Werkstattinsel (1822 Felder) braucht rund fünf davon.

### So baut man

1. Werkzeug **Land anschütten** wählen und am Ufer eine Fläche bis 16 × 16 aufziehen.
2. Mit dem Mausrad die Höhe einstellen. Jede Stufe über oder unter dem Ufer kostet je Feld einen Abraum mehr.
3. Die Vorschau zeigt Umriss, Höhe, Waren, Gewicht, Dauer und den Grund, wenn etwas nicht geht.
4. Lastwagen bringen das Material, der Bagger arbeitet sich vom Ufer nach außen. Jedes fertige Feld ist sofort nutzbar.

An der Inselkante zeigt neues Land gemauerten Stein statt Naturfels. So sieht man später noch, was man selbst gebaut hat.
Abtragen gibt Stein und Erde vollständig zurück.

### Was am Rand geschützt ist

- **Hafen und Werft** behalten mindestens eine Seite am Himmel. Schrottfänger und Brockenfänger dürfen eingebaut werden und
  arbeiten weiter: Es gibt viele davon, und sonst könnte die Insel nicht mehr wachsen (im Spieldurchlauf gemessen).
- **Bachmündungen** werden nicht zugeschüttet: Der Bach läuft über das neue Land weiter und stürzt an der neuen Kante hinab.

Plattformen prüften beides vorher nicht. Gemessen: Auf 87 von 100 Werkstattinseln blieb der Bach ohne Abfluss, nachdem
die Mündungen überbaut waren, und jeder von 50 Häfen ließ sich ganz einschließen. **Behoben am 1. Januar 2027**, geprüft auf 500 Inseln.

### So ist es gebaut (Nummer 1)

- Thema **Landgewinnung** nach Erdbau: 800 Kronen, 30 Stahl, 6 Werkzeug, 150 Sekunden.
- Werkzeuge **Land anschütten** und **Land abtragen** unter Gelände. Abtragen nimmt freies, angeschüttetes Land vom Rand her weg,
  solange kein Stück der Insel abgetrennt wird.
- Stein, Erde und Abraum werden nicht gehandelt. Wer Land will, muss das Material herstellen oder mit Schiffen holen.
- Die Höhe ist auf zwei Stufen über oder unter dem Tal begrenzt. Ein höheres oder tieferes Ufer darf in seiner Höhe weitergehen.
  Vom Ufer steigt das Land eine Stufe je Feld an, so kommt man ohne Aufzug hinauf.
- Anschütten muss am vorhandenen Boden beginnen, nicht an einer Fläche, die erst bestellt ist. Bestelltes Land zählt schon beim Gewicht.
- Beim Abtragen kommen Stein und Erde zurück, der Abraum für die Höhe nicht.
- Tempo (gemessen, Software-Grafik auf dem Entwicklungsrechner, ganze Insel im Bild): 34 ms je Bild vorher, 41 ms mit voll ausgebautem Raster.

## Das Bauunternehmen

Der **Baggerhof wird zum Bauunternehmen**, statt ein zweites Gebäude mit derselben Aufgabe daneben zu stellen.
Vorhandene Baggerhöfe werden Stufe I. Ausgebaut wird wie bei den Drohnen: erst forschen, dann den einzelnen Hof umrüsten.

| Stufe | Bagger | Schritte pro Minute | Lastwagen | Höhe zum Tal | Umbau |
| --- | --- | --- | --- | --- | --- |
| I | **Dampfbagger** (vorhanden), Kesselhaus auf Ketten | 30 | 1 mit 8 Waren | ± 2 | – |
| II | **Löffelbagger**, zwei Zylinder am Ausleger, Messingschaufel | 45 | 2 mit 12 Waren | ± 4 | 600 Kronen, 10 Getriebe, 8 Werkzeug |
| III | **Schaufelradbagger**, großes Rad mit Eimern, eigenes Förderband | 90 | 2 mit 20 Waren | + 8 | 2400 Kronen, 20 Getriebe, 12 Röhren |
| IV | **Schreitbagger** auf vier mechanischen Beinen, grüne Lampen | 150 | 2 **große Muldenkipper** mit 45 Waren | + 16 | 8000 Kronen, 4 Rechenkerne, 12 Rumpfteile |

Ein Feld Land braucht drei Schritte: zweimal Stein, einmal Erde. Nach unten sind immer höchstens 4 Stufen möglich.
Die Höhengrenze gilt nur für neues Land. Vorhandene Werkzeuge behalten ihren Umfang.

**Dampflastwagen:** stehender Kessel hinter dem Fahrerhaus, Kippmulde aus genietetem Blech, Kettenantrieb, Speichenräder.
Stufe II bekommt einen Messingkühler, Stufe III drei Achsen und zwei Schornsteine. Alle holen Material im Lager (Stufe IV auch im Kipperschuppen), fahren über Straßen so schnell wie Karren
und das letzte Stück querfeldein halb so schnell. Auf 20 Feldern Straße schafft Stufe I etwa 40 Waren pro Minute, auf 40 Feldern nur noch 22.
Dann bremst der Weg den Bagger: Ein Lager an der Baustelle lohnt sich.

### Der große Muldenkipper

![Vorlage: großer Muldenkipper im Steinbruch](../images/anysky-vorlage-muldenkipper.png)

Der größte Lastwagen des Bauunternehmens kommt mit Stufe IV und ist ihr Blickfang:

| Teil | Aussehen |
| --- | --- |
| Mulde | Genietete Kupferplatten mit schwarzen Gitterrippen, glühende Fensterluken. Ein breites Vordach ragt über das Fahrerhaus |
| Fahrerhaus | Messingkabine mit Bogenfenstern und Kuppeldach, davor Manometer, Glasröhren und Laternen |
| Vorbau | Umlaufende Galerie mit Geländer, schräge Treppe, Kühlergitter, runde Doppelscheinwerfer |
| Räder | Übermannshoch mit groben Stollen und Messingspeichen, in den Naben offene Zahnräder. Hinten Zwillingsreifen |
| Antrieb | Feuerbüchse mit Glut zwischen den Achsen, Handräder und Rohre. Zwei kurze Auspuffrohre mit Kronen zwischen den Rädern, die Ladefläche bleibt frei |

- **Bewegung:** Die Zahnräder in den Naben drehen sich mit den Rädern. Beladen dampft er stärker, und aus einem Auspuff sprühen Funken.
  Beim Abladen kippt die Mulde samt Vordach nach hinten, und Staub steigt auf.
- **Ladung:** In der Mulde liegt sichtbar, was er bringt: Stein, Erde oder Abraum.
- **Größe:** Er überragt jeden Karren deutlich und braucht beide Fahrstreifen einer Straße.
- **Von weitem und ohne 3D-Karte** entfallen Geländer, Nieten und Nabenzahnräder. Vordach, große Räder und Mulde bleiben erkennbar.
- Mulde, Räder und Kabine sind eigene Bauteile. Die kleineren Lastwagen benutzen einfachere Fassungen davon, so wirkt die Flotte wie aus einer Werkstatt.

### Beide Fahrstreifen und der Kipperschuppen

- **Straße:** Der große Muldenkipper hält seinen Fahrplan ein, alle anderen richten sich nach ihm. Ein Karren, der ihm begegnen würde,
  nimmt einen Umweg, kehrt um oder wartet. Gibt es keine Ausweichstrecke, entsteht ein Stau. Der Omnibus meidet diese Straßen.
- **Doppelte Straße:** Zwei Straßen nebeneinander tragen zwei Kipper zugleich. Auf einer einzelnen wartet der zweite im Hof, bis ihm unterwegs keiner entgegenkommt,
  oder er fährt querfeldein. Im Test mit vier Küchen an der Strecke standen Karren mit der zweiten Straße rund ein Viertel so oft.
- **Kipperschuppen** (Gelände, nach Schreitwerk): 3 × 2 Felder, 400 Kronen, 18 Stahl, 6 Getriebe. Karren füllen ihn mit Stein, Abraum und Erde,
  solange Land angeschüttet wird. Große Kipper laden dann dort statt im Lager und fahren los, sobald kein Karren mehr wesentlich Nachschub bringt.
  Der Schuppen braucht einen Weg zu einem Lager. Beim Abriss kommt sein Inhalt zurück.

### So ist es gebaut (Nummer 2)

- Ladungen gehören ab der Abfahrt zum Auftrag. Beim Absagen, beim Abriss oder Umzug des Hofs kommt jede noch nicht verbaute Ware genau einmal zurück.
- Jeder Kipper speichert Weg und Fahrzeiten. Ein geladener Spielstand geht deshalb mitten in der Fahrt gleich weiter, auch nach Umbauten an der Straße.
- Bäche durchfahren die Lastwagen in einer Furt, viermal so langsam wie auf der Straße. Ist ein Ufer rundum bebaut, fahren sie im Schritt durch die Höfe.
- Ein Auftrag merkt sich die nötige Stufe. Ist jeder Hof zu klein oder fehlt ein Weg vom Lager, sagt das Fenster es.
- Spielstand-Version 18 enthält Stufen, Lastwagen und gelieferte Waren, Version 19 den Kipperschuppen und wartende Karren. Ältere Höfe laden als Stufe I.
- Im Bild weichen Karren an den Straßenrand aus, wenn der Kipper vorbeifährt. In der engen Ausfahrt eines Lagers berühren sie sich gelegentlich noch.

## Woher das Material kommt

| Gebäude | Takt | Verbraucht | Liefert | Pro Minute |
| --- | --- | --- | --- | --- |
| **Brockenfänger** (Inselrand) | 4 s | – | 1 Abraum | 15 |
| **Steinbrecher**, 20 kW Dampf | 8 s | 2 Abraum | 1 Stein | 7,5 |
| **Kompostwerk** | 16 s | 2 Algen, 1 Wasser | 1 Erde | 3,75 |
| **Kompostwerk** mit Bioabfall | 16 s | 2 Bioabfall, 1 Wasser | 2 Erde | 7,5 |

- Die drei passen genau **1 : 1 : 1** und reichen für 3,75 Felder pro Minute.
- Der Brockenfänger angelt mit Kran und Greifer treibende Felsbrocken. Er läuft ohne Energie, deshalb geht Material nie ganz aus.
- Abraum aus Erdarbeiten und Tunneln geht ebenfalls in den Steinbrecher. Wer einen Berg abträgt, baut damit neues Ufer.
- Kompost ist auch ohne Müllabfuhr möglich, mit ihr doppelt so ergiebig und ohne Algen.

## Quellen und neue Bäche

### Mit der Wünschelrute suchen

Quellen gibt es nur auf Wasseradern, und die sind zunächst unsichtbar. Ein **Rutengänger** aus dem Labor sucht sie.
Seine Rute ist eine Messinggabel mit Manometer und einem leuchtenden Glasröhrchen in der Mitte.

1. Das Thema „Wünschelrute“ erforschen, dann im Labor oder unter Gelände den Rutengänger wählen und eine Fläche von 8 × 8 Feldern antippen.
2. Er geht sie in einer Minute ab. Eine Suche kostet 50 Kronen, je Insel läuft eine zur Zeit.
3. Das Ergebnis bleibt auf der Karte stehen:

| Ausschlag | Bedeutung |
| --- | --- |
| Stark | Ader in der Fläche. Sie wird mit Fördermenge und Höhe eingezeichnet |
| Schwach, mit Richtung | Nächste Ader höchstens 8 Felder neben der Fläche |
| Keiner | Hier und in der Nähe ist nichts |

- Jede Insel außer der Orbitalstation hat mindestens drei Adern, eine davon in der Höhe. Sie stehen mit dem Startwert fest.
- Adern liefern 40, 60 oder 90 Wasser pro Minute. Mindestens eine je Insel bringt 60 oder mehr.
- Abgesuchte Flächen bleiben markiert, die Suche endet also immer mit einem Fund. Neues Land hat keine eigenen Adern.
- Liegt eine Ader unter einem Gebäude, wird sie trotzdem gefunden. Gebohrt wird erst, wenn der Platz frei ist.

### Bohren und pumpen

**Die Balancierpumpe** folgt dem Vorbild der Balancier-Dampfmaschinen und nickt wie eine Erdölpumpe. Ihr Takt zeigt, wie viel Dampf ankommt.

| Teil | Aussehen |
| --- | --- |
| Waagebalken | Schwerer Balken aus brüniertem Kupfer, in der Mitte auf einer dunklen, nach oben schmaleren Säule gelagert |
| Zylinder, links | Stehend, dunkle Trommel mit drei breiten Messingbändern voller Nieten. Die Kolbenstange hängt am Balken, seitlich sitzt das Ventilgestänge |
| Schwungrad, rechts | Großes Speichenrad mit Kurbel. Eine Pleuelstange verbindet es mit dem Balken, eine Messingwelle führt zum Zylinder |
| Zahnräder, vorn rechts | Mehrere liegende Räder greifen offen ineinander |
| Sockel | Dunkle Platte mit profiliertem Rand auf einem kupfernen Kasten, darin ein runder Messingdeckel über dem Bohrloch |

**Bewegung:** Balken, Kolbenstange, Kurbel, Schwungrad und Zahnräder laufen im selben Takt. Ohne Dampf bleibt alles stehen.
Neben dem Sockel tritt das Wasser aus und füllt das Bachbett.

1. Mit **Quelle bohren** die Pumpe auf eine gefundene Ader setzen und in einem Zug das Bachbett bis zum Rand oder zu anderem Wasser ziehen.
2. Das Bauunternehmen bohrt, der vorhandene Kanalbagger gräbt das Bett.

| Eigenschaft | Wert |
| --- | --- |
| Energie | 30 kW Dampf. Läuft damit auch im Sturm |
| Wasser | Je nach Ader. 60 pro Minute reichen für zwei Pumpwerke oder sechs Äcker |
| Ohne Energie | Der Bach versiegt zu Pfützen, das Bett bleibt. Kommt Dampf zurück, fließt er wieder |

- **Bewässerung (neu):** Äcker direkt an einem fließenden Bach brauchen kein geliefertes Wasser. Das gilt auch für natürliche Bäche.
- **Keine Energie aus dem Nichts:** Ein Wasserrad liefert heute 50 bis 125 kW, mehr als die Pumpe verbraucht. An einem gepumpten Bach
  liefern deshalb alle Räder zusammen höchstens 10 kW. Natürliche Bäche bleiben, wie sie sind.

### So ist es gebaut (Nummer 3)

- Der Rutengänger steht unter **Gelände**. Solange er gewählt ist, zeigt die Karte abgesuchte Flächen und Funde.
- Eine Pumpe lässt sich nur auf eine gefundene Ader setzen, und zusammen mit dem Bachbett in einem Zug.
- Im Mittel findet die zweite Suche eine Ader (gemessen auf 800 Inseln, im schlechtesten Fall die achte).
- Pumpwerke, Äcker und Wasserräder teilen sich das Wasser von der Quelle abwärts. Reicht es für einen Acker nicht ganz, liefern die Karren wie bisher.
- Das Spiel merkt sich, welche Betten eine Pumpe speist. Nach dem Abriss bleiben sie trocken, auch nach dem Laden.
- Spielstand-Version 21. Inseln aus älteren Spielständen bekommen ihre Adern beim Laden.

## Müll und Verwaltung

Ab 30 Bewohnern auf einer Insel stellen die Häuser Tonnen vor die Tür. Eine Tonne fasst den Müll von 6 Minuten.
Wird sie nicht geleert, landet jeder weitere Müll als Haufen auf öffentlichen Flächen: erst auf der Straße vor dem Haus,
dann rund um Schänke, Badehaus und Brunnen.

### Was liegen bleibt, macht unzufrieden

| Zustand | Zufriedenheit des Hauses |
| --- | --- |
| Tonne wird regelmäßig geleert | + 4 |
| Tonne quillt über | – 4 |
| Müllhaufen im Umkreis von 4 Feldern | – 2 je Haufen, höchstens – 8 |

- Mehr als 12 Punkte verliert ein Haus nie, und niemand zieht aus. Der Abzug kann aber einen Hausausbau aufhalten, der 70 Punkte verlangt.
- Haufen versperren keine Straße. Auf jeder Insel liegen höchstens 64, weiteren Müll trägt der Wind über den Rand.
- Ein Klick auf das Haus nennt den Grund und die Abhilfe. Der Wolkenbote druckt Beschwerdebriefe mit dem schlimmsten Ort.
- Alte Spielstände beginnen mit leeren Tonnen und einem Hinweis.

### Wer sich kümmert

| Gebäude | Aufgabe |
| --- | --- |
| **Gemeindebüro**, ohne Forschung ab 30 Bewohnern | Sein Bauhof schickt einen Straßenkehrer mit Dampfkehrkarren. Er räumt 3 Haufen pro Minute, die schlimmste Stelle zuerst |
| **Rathaus**, Ausbau des Gemeindebüros | Drei Straßenkehrer |
| **Müllhof** | Ein Dampfmüllwagen mit Greifarm und Pressschnecke leert die Tonnen am Straßennetz. Der Hof trennt je zur Hälfte Bioabfall und Restmüll |
| **Müllkraftwerk** | Verbrennt alle 8 s einen Restmüll und liefert 60 kW Strom. Ofen mit Glutfenster, Turbine, hoher Schornstein mit Filter. Laut |

- **Haufen räumt nur die Verwaltung**, Tonnen leert nur der Müllhof. Wer früh einen Müllhof baut, sieht kaum Haufen.
- Ein Straßenkehrer hält mit dem Müll von 60 Bewohnern Schritt, das Rathaus mit 180. Größere Städte brauchen die Müllabfuhr.
- Ohne Müllhof kippen die Kehrer alles über den Rand. Mit Müllhof bringen sie es dorthin, und es wird Kompost und Strom.
- Im Gemeindebüro zeigt eine Karte alle Haufen und vollen Tonnen. Dort lässt sich ein Viertel vorziehen.
- 100 Bewohner machen 5 Müll pro Minute, also 2,5 Bioabfall und 2,5 Restmüll.
- **300 Bewohner** lasten ein Müllkraftwerk und ein Kompostwerk voll aus: 60 kW Strom und 7,5 Erde pro Minute.
- Ist der Hof voll, kippt er Restmüll über den Rand, wie der Bagger den Abraum. Die Abfuhr blockiert nie.

Gemeindebüro und Rathaus sind dieselben wie im [Plan zum Stadtleben](anysky-stadtleben.md#öffentliche-verwaltung-als-teil-des-aufbaus).
Hier entsteht ihre erste Fassung, nur mit dem Bauhof. Das Kehren ist Daueraufgabe und belegt keinen Platz für Vorhaben.

### So ist es gebaut (Nummern 4 und 5)

- Der Müllwagen beginnt bei der vollsten Tonne und nimmt dann jeweils die nächste, höchstens 40 Felder vom Hof. Er fährt nur auf Straßen.
- Abriss, getrennte Straßen und Laden mitten in der Tour verdoppeln oder verlieren keinen Müll.
- Hat das Lager nur noch für eine der beiden Abfallsorten Platz, sortiert der Hof weiter und kippt die andere über den Rand. Das Müllkraftwerk bekommt seinen Brennstoff also auch ohne Kompostwerk.
- Das Kompostwerk wechselt ab 8 Bioabfall im Lager von Algen zu Abfall und bei 0 zurück.
- Der Straßenkehrer erreicht nur Haufen am selben Straßennetz wie das Gemeindebüro. Je Insel gibt es ein Büro.
- **Ohne Müllhof** quellen die Tonnen dauerhaft über. Die Kehrer halten dann die Straßen sauber, die 4 Punkte Abzug bleiben.
- Das Rathaus kostet 1200 Kronen, 20 Stahl und 12 Messing und ersetzt das Büro auf derselben Fläche.
- Spielstand-Version 22 enthält Tonnen, Wagen und Höfe, Version 23 Haufen, Kehrer und das vorgezogene Viertel.

## Forschung

| Thema | Nach | Schaltet frei |
| --- | --- | --- |
| Landgewinnung | Erdbau | Land anschütten, Brockenfänger, Steinbrecher, Kompostwerk |
| Löffelbagger | Landgewinnung | Stufe II |
| Schaufelrad | Löffelbagger | Stufe III |
| Schreitwerk | Schaufelrad | Stufe IV, Kipperschuppen |
| Wünschelrute | Wasserbau | Rutengänger, Suche nach Wasseradern |
| Quellbohrung | Wünschelrute | Balancierpumpe, Bewässerung |
| Stadtreinigung | Mechaniker | Müllhof, Bioabfall im Kompostwerk |
| Müllverbrennung | Stadtreinigung | Müllkraftwerk, Strom aus Restmüll |

Der Spielstand fasst 64 Themen. Belegt sind 51.

## Weitere Ideen

Nicht Teil der Schritte unten, nach erwartetem Nutzen sortiert:

| Idee | Worum es geht |
| --- | --- |
| **Kompost als Dünger** | Erde auf dem Acker gleicht eine schlechte Fruchtfolge teilweise aus |
| **Lumpensammler** | Ausbau des Müllhofs: Ein Teil des Restmülls wird Papier für die Druckerei, statt Kleidung zu verbrauchen |
| **Putztag** | Bewohner räumen nach einem erfüllten Bürgerwunsch ihr Viertel selbst auf, mit kleinem Fest |
| **Schlacke** | Das Müllkraftwerk liefert nebenbei etwas Stein. Der Kreislauf schließt sich |
| **Uferpark** | Bänke, Bäume und Stege am Bach. Häuser in der Nähe werden zufriedener, auch ein Badeteich am Stauwerk zählt |
| **Schwimmende Nebeninsel** | Ein Viadukt verbindet neues Land, das nicht am Ufer hängt. Eigenes Viertel oder laute Industrie weit weg |
| **Klärwerk** | Abwasser der Häuser wird Wasser für Äcker und Schlamm für das Kompostwerk |
| **Altglas und Altmetall** | Ausbau des Müllhofs: Ein Teil des Restmülls wird Schrott und Glas |
| **LOTSE als Bauleiter** | Arbeitet eine gezeichnete Ausbaufläche ab, sobald Material übrig ist |
| **Baustelle im Wolkenboten** | „Insel wächst um hundert Felder“, mit Einweihungsfest am neuen Ufer |

## Technik

| Bereich | Änderung |
| --- | --- |
| `rules/shore.rs`, `rules/reclaim.rs` (neu) | Schutz von Rand und Mündungen, auch für Plattformen. Land anschütten und abtragen: Prüfung, Vorschau, Arbeit |
| `rules/earth.rs` | Neue Aufgabe neben Boden, Bachbett und Tunnel. Gemeinsame Warteschlange |
| `rules/haul.rs`, `rules/wide.rs` (neu) | Lastwagen, ihre Wege und Ladungen. Material wird beim Beladen genau einmal abgebucht. Vorfahrt der großen Kipper, Umkehren und Stau |
| `rules/springs.rs` (neu) | Wasseradern aus dem Startwert, Suche, Fördermenge, welcher Bach gerade fließt |
| `rules/water.rs`, `land.rs`, `energy.rs` | Ein Bett darf an einer Quelle beginnen. Grenze für Räder an gepumpten Bächen |
| `rules/waste.rs` (neu) | Müll je Haus, Müllwagen, Abfuhr, Trennung |
| `rules/council.rs` (neu) | Haufen, Gemeindebüro, Rathaus, Aufträge der Straßenkehrer |
| `rules/mood.rs` | Zuschlag und Abzug für Müll. Der Abzug zählt nach der Obergrenze von 100, sonst verschwindet er hinter Dekoration |
| `goods.rs`, `kinds.rs`, `research.rs` | 4 Waren (Stein, Erde, Bioabfall, Restmüll), 7 Gebäude, 8 Themen, jeweils am Ende der Listen |
| `rules/save.rs` | Versionen 17 bis 23 mit eigenen Blöcken unter `rules/save/`: gebaute Felder, Stufen, Ladungen, abgesuchte Flächen, Quellen, Tonnen, Haufen. Das Byte je Feld ist voll. |
| `view/` | Modelle für Bagger II bis IV, Lastwagen, Müllwagen, Kehrkarren, Rutengänger, Pumpe und sechs weitere Gebäude. Müllhaufen, volle Tonnen, gemauerte Inselkante, trockenes Bachbett |
| Klang, Texte | Jedes Gebäude braucht einen Klang in `play/ears.rs` und englische Texte in `words/` |

Neues Land ist für alle übrigen Regeln gewöhnlicher Fels mit Eckhöhen. Gebäude, Straßen und Erdarbeiten funktionieren darauf ohne Sonderfälle.

## Reihenfolge

| Nr. | Inhalt | Fertig, wenn |
| --- | --- | --- |
| 0 | **Schutz am Rand** für Plattformen (fertig) | Auf 100 Startwerten bleibt kein Bach ohne Abfluss und kein Hafen ohne Himmel |
| 1 | **Neues Land** (fertig, Spieltest steht aus): Werkzeug, drei Gebäude, Höhen, vorhandener Bagger ohne Lastwagen | Ein Acker und ein Haus stehen auf neuem Land zwei Stufen über dem Ufer. **Hier entscheiden wir, ob es Spaß macht** |
| 2 | **Bauunternehmen** (fertig, Spieltest steht aus): Lastwagen, Stufen II bis IV, Kipperschuppen | Abbrechen und Laden während einer Fahrt verdoppelt oder verliert keine Ware |
| 3 | **Quellen** (fertig, Spieltest steht aus): Wünschelrute, Balancierpumpe, versiegender Bach, Bewässerung | Auf 100 Startwerten führt die Suche auf jeder Insel zu mindestens drei Adern. Auf der Glasbank wächst Getreide an einem gepumpten Bach. Pumpe und Räder erzeugen zusammen nie Strom |
| 4 | **Müllabfuhr** (fertig, Spieltest steht aus): Müllhof, Müllkraftwerk, Bioabfall | 300 Bewohner liefern 60 kW und 7,5 Erde pro Minute |
| 5 | **Verwaltung** (fertig, Spieltest steht aus): Gemeindebüro, Rathaus, Straßenkehrer, Haufen, Abzug bei der Zufriedenheit | Ein Dorf mit 60 Bewohnern bleibt allein mit dem Gemeindebüro sauber. Ohne jede Abfuhr verliert kein Haus mehr als 12 Punkte |

Den Abzug gibt es erst in Nummer 5, zusammen mit der Abhilfe. Jede Nummer ist für sich spielbar und lädt alte Spielstände. Für jede gilt: 8 Stunden am Stück und in Teilen ergeben denselben Stand.

## Risiken

| Risiko | Gegenmittel |
| --- | --- |
| Tempo ohne 3D-Karte: Große Städte liegen schon unter 30 Bildern je Sekunde, doppelt so viel Land kostet mehr | Gemessen: ein Bild dauert rund ein Fünftel länger. In anyOS selbst noch nicht gemessen. Ausweg: weniger Gras und Steine in der Ferne |
| Land ist zu teuer, alle bauen nur Plattformen | In Nummer 1 Preis und Dauer vergleichen, vor den Lastwagen |
| Noch mehr Fahrzeuge verstopfen das Bild | Im Bild höchstens so viele Lastwagen wie in der Tabelle, Müllwagen einer je Hof |
| Müll wird zur lästigen Pflicht | Abzug begrenzt, Gemeindebüro ohne Forschung, alles läuft nach dem Bau von selbst |
| Die Suche mit der Rute wird zum Abklappern | Schwacher Ausschlag nennt die Richtung. Gemessen: erster Fund im Mittel nach zwei Suchen |
| Zu viele Waren im Lager | Nur vier neue, Abraum und Lagerregeln bleiben |

## Entschieden am 1. Januar 2027

- Quellen gibt es nur auf Wasseradern. Man findet sie mit der Wünschelrute.
- Der Baggerhof wird zum Bauunternehmen ausgebaut, vorhandene Höfe sind Stufe I. Felsfräse und Kanalbagger bleiben eigene Gebäude.
- Der große Muldenkipper nach der Vorlage ist die höchste Ausbaustufe der Lastwagen im Bauunternehmen (Stufe IV).
- Die Balancierpumpe läuft mit Dampf.
- Das Raster bleibt bei 64 × 64 Feldern.
- Liegen gebliebener Müll macht unzufrieden und sammelt sich auf öffentlichen Flächen. Die Verwaltung räumt ihn weg.

Am 2. Januar 2027: Der große Muldenkipper belegt beide Fahrstreifen. Ein Kipperschuppen nahe der Baustelle dient ihm als Umschlagplatz. Auf der Ladefläche liegt nur Ladung.
