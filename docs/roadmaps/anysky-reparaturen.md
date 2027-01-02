# anySky – Werkstätten, Wartung und Reparaturen

Lokaler Entwurf. Alle Zeiten, Preise und Grenzwerte sind Vorschläge für den ersten Spieltest.

## Die letzten 90 Sekunden vor dem Sturm

Auf der Sturmkante kündigt sich ein schwerer Sturm an. Die Schmiede hat noch
44 Punkte Zustand. Ein ungeschütztes Kabel am Windpark hat 42. Die einzige Kolonne mit Elektrodienst
ist frei, im Depot liegt ein Werkzeug. Was lohnt sich?

* **Das Kabel sichern.** Der angekündigte Schlag kostet zwölf Punkte. Ohne Wartung
  fällt das Kabel auf 30 und das Netz liefert nach dem Sturm weniger Leistung.
  Wer viele Betriebe an diesem Netz hat, schickt die Kolonne sofort los.
* **Die Schmiede warten.** Wer genug Dampf in Reserve hat, kann den Netzverlust tragen.
  Die Schmiede liefert weiter Werkzeug für die nächsten Einsätze. Das Kabel wartet.
* **Einen Dienstleister rufen.** Wer Kronen aus dem Warenverkauf zurückgelegt hat,
  kann beides erledigen. Der Auftrag lohnt sich nur, wenn der vermiedene Ausfall
  die Rechnung rechtfertigt.

Die Vorschau zeigt Ankunft und Arbeitsende, die betroffenen Betriebe und den erwarteten
Verlust. Ein Auftrag schützt erst nach Abschluss. Eine Wartung repariert den Zustand.
Den vorübergehenden elektrischen Ausfall während des Sturms verhindert nur der bisherige
Sturmschutz. Nach dem Sturm läuft die Fabrik von selbst wieder an.

## Was verschleißt und was kaputtgehen kann

Die ersten 20 Spielminuten bleiben frei von Verschleiß. Danach beginnt die Mechanik
frühestens mit der Freischaltung der Mechaniker. Das erste fällige Gebäude erklärt
die Werkzeugreserve. Häuser, Depots, Rettungsdienste und die Reparaturwerkstatt selbst
bleiben im ersten Ausbau ausgenommen.

| Objekt | Ursache | Auswirkung bei Schaden | Material für volle Reparatur |
| --- | --- | --- | --- |
| Produktionsmaschine | Je volle Betriebsminute ein Punkt, Stillstand zählt nicht | Längere Produktionszeit | 1 Werkzeug und 1 Getriebe |
| Dampfkessel | Laufzeit unter Last | Weniger Dampfleistung | 1 Werkzeug und 1 Stahl |
| Dampfrohr | Alter unter Druck, kein Sturmschaden | Zusätzlicher Wärmeverlust im Netz | 1 Werkzeug und 1 Stahl |
| Stromkabel | Mittlerer oder schwerer Sturm | Verlust an nutzbarer Netzleistung | 1 Werkzeug und 1 Buntmetall |
| Windrad | Laufzeit und schwere Stürme | Geringere Spitzenleistung | 1 Werkzeug und 1 Getriebe |

Jedes Objekt startet mit 100 Punkten. Ab 50 abwärts ist Wartung möglich. Bei 40 oder mehr
Punkten gibt es keinen Leistungsverlust. Bei 39 bis 21 bleiben 90 % der Leistung, bei 20 bis 0
noch 70 %. Bei null bleibt der Schaden bestehen, bis jemand ihn behebt. Es gibt weder
Abriss noch verlorene Waren. Eine vorbeugende Wartung durch die eigene Kolonne bei 40 bis 50 kostet ein Werkzeug
und dauert 20 Sekunden. Eine volle Reparatur dauert 45 Sekunden. Beide stellen 100 Punkte her.

Die Fusionskammer schaltet sich unter 25 % Zustand ab und liefert sofort keinen Strom mehr.
Eine Behelfsreparatur auf 40 % lässt die Startsperre bestehen. Sobald die Werkstatt oder
der mobile Reparaturdienst die Revision auf 100 % abgeschlossen hat, lässt sich die Kammer
wieder einschalten.

Pro Insel trifft ein mittlerer Sturm höchstens eine exponierte Stelle für sechs Punkte,
ein schwerer höchstens zwei verschiedene Stellen für je zwölf. Schwache Stürme bleiben
folgenlos. Die Auswahl erfolgt bei der regulären Vorwarnung aus ungeschützten Kabeln
und Windrädern, bevorzugt am Inselrand. Abschirmung nimmt eine Stelle aus der Auswahl.
Beim Sturmstart Schutz erneut prüfen. Entfallene Treffer werden nicht umgeleitet.
Der Satellit zeigt die Risikozonen frühzeitig, die konkrete Auswahl folgt 90 Sekunden vorher.

**Leitungen bleiben übersichtlich.** Pro festem 8×8-Kartenbereich und Netzart höchstens
eine aktive Schadstelle je zusammenhängendem Leitungsstück markieren. Ein Auftrag deckt
das Stück ab. Dampfleitungen verlieren zunächst einen Punkt je zwei Minuten unter Druck.
Für Kabel und Rohre gilt je Netz nur die stärkste Schadensstufe als zusätzlicher Verlust.
Die Anzeige nennt gleich schwere Stellen, die ebenfalls behoben werden müssen.
Ein kleines Netz mit 100 kW verfügbarer Leistung liefert so bei schwerem Schaden 70 kW.
Die Verbindung bleibt erhalten. Es gibt keine simulierte Umleitung einzelner Stromflüsse.

## Das Steampunk-Observatorium

Der [Hauptplan zur Sternwarte](anysky.md#das-steampunk-observatorium) beschreibt
Gestaltung, Wartung des Kuppelantriebs und Sturmwarnungen. Nach Etappe 3 prüft
die mechanische Werkstatt am Observatorium erstmals einen Schaden, der die
Vorwarnzeit verkürzt.

## Wer die Arbeit übernimmt

| Angebot | Stärke | Preis und Grenze |
| --- | --- | --- |
| Mobiler Reparaturdienst | Für den Einstieg, abgelegene Inseln und Auftragsspitzen. Bringt Teile selbst mit. | 120 Kronen je Auftrag, Ankunft nach 30 Sekunden, danach normale Arbeitszeit. Eine externe Kolonne je Insel. Ist sie unterwegs, kommen weitere Aufträge auf eine Liste und werden nacheinander erledigt. Bezahlt wird beim Bestellen, Wartende lassen sich gegen volle Erstattung abbestellen. |
| Mechanische Werkstatt | Eine Dampfkolonne wartet Maschinen, Kessel und Rohre automatisch. | Baufläche, zwei Arbeitskräfte, Straßenanschluss und Teile aus dem angebundenen Depot. |
| Elektrodienst | Ausbau der Werkstatt ab Signaltechnik. Schaltet Kabel und Windräder für die eigene Kolonne frei. | Zusätzliche Baukosten. Für parallele Einsätze braucht es eine zweite Werkstatt. |
| Kommunaler Bauhof | Spätere Verbindung zur Stadtverwaltung. Organisiert vor einem Sturm eine zusätzliche Schicht. | Belegt ein öffentliches Vorhaben für eine Saison und verbraucht normale Ersatzteile. |

Der externe Dienst ist ab dem ersten Verschleiß verfügbar, auch ohne Hafen, Strom oder
Straße. Er wird nur ausdrücklich gebucht. Die Vorschau zeigt den Festpreis und das
verbleibende Guthaben. Bei leerer Kasse und fehlenden Teilen bleibt eine **Behelfsreparatur**
möglich. Eine örtliche Hilfskolonne hebt genau ein schwer beschädigtes Objekt in zwei
Spielminuten kostenlos auf 40. Inselweit nur ein solcher Einsatz gleichzeitig, keine
Automatik. So kann die eigene Werkzeugproduktion wieder anlaufen.

### Wie sich die Strategie mit der Stadt ändert

* **Kleine Insel.** Einzelne Schäden extern beheben, Kronen für Erweiterungen sparen.
  Die erste Werkstatt lohnt sich, sobald regelmäßig mehrere Betriebe Wartung brauchen.
* **Industrieviertel.** Werkstatt nahe am Depot bauen und kurze, befestigte Zufahrten
  schaffen. Im Depot z. B. zwei Werkzeuge für Notfälle sperren. Vorbeugende Wartung
  darf diese Reserve nicht verbrauchen, dringende Reparaturen schon.
* **Mehrere Inseln.** Auf der Werkstattinsel Getriebe und Werkzeug herstellen, mit
  Luftschiffen verteilen. Für seltene Einsätze auf Außenposten bleibt der Fremddienst
  attraktiv. Eine zweite Werkstatt ist die Alternative zu langen Warteschlangen.

Bei einer Wartung alle 50 Betriebsminuten erzeugen 30 dauerhaft laufende Maschinen
im Mittel 0,6 Aufträge pro Minute. Bei 20 Sekunden Arbeit und 10 Sekunden Fahrt je
Auftrag ist eine Kolonne damit zu 30 % ausgelastet. Das ist der Ausgangspunkt für
die Balance. Gleichzeitig gebaute Anlagen können trotzdem eine Wartungswelle auslösen.
Die Automatik verteilt vorbeugende Einsätze über das ganze Fenster von 50 bis 40.

## Bedienung und sichtbares Stadtleben

Im Baumenü steht die Reparaturwerkstatt bei den Versorgungsgebäuden. Die Inselansicht
erhält eine Ebene „Zustand“. Schraubenschlüssel, Riss und Warnschild unterscheiden
Wartung, Schaden und dringenden Einsatz auch ohne Farbe. Auf der Karte sieht man
Dampf aus einer undichten Muffe, Funken am Kabel und einen kleinen Messingwagen mit
Werkzeugkiste. Effekte verschwinden mit dem tatsächlichen Abschluss des Auftrags.

Die Werkstatt zeigt „unterwegs“, „in Arbeit“, „wartet auf Getriebe“ oder „kein Zugang“.
Ein Klick führt zum Ziel. Drei Betriebsarten reichen zunächst aus.

* **Sparsam** repariert erst bei einem Leistungsverlust.
* **Vorausschauend** wartet ab 50, sofern die Reserve reicht.
* **Manuell** fährt nur ausdrücklich gewählte Ziele an.

Vorrang haben manuell vorgezogene Aufträge, danach schwere Versorgungsschäden,
andere Schäden und zuletzt Wartungen. Innerhalb einer Gruppe zählt die Wartezeit,
dann der kürzere Weg und schließlich die stabile Zielkennung. Blockierte Aufträge
überspringen. Pro Insel nur eine Sammelmeldung, wenn Hilfe nötig ist.

Später können Absolventen der [Lehre](anysky-stadtleben.md) die Einsatzzeit einer
Werkstatt verkürzen. Im Winter lässt sich der Heizkessel priorisieren. Beide Erweiterungen
bleiben optional. Das bereits angedachte Reparaturcafé kümmert sich weiter um Fundstücke.

## Technische Umsetzung in libanysky

1. **Zustand und Laufzeit.** Im neuen Modul `rules/maintenance.rs` Zustand, Restlaufzeit und letzten
   Abrechnungszeitpunkt verwalten. Bei Start, Stopp und Ratenwechsel bisherige aktive
   Zeit zuerst abrechnen. Für die erste Fassung nur Maschinen mit laufendem Arbeitsgang
   einbeziehen. Bei `world.rs::minute` fällige Schwellen prüfen. Den Faktor einmal auf
   die neu berechnete Grundrate anwenden, dann `set_rate` für die Restarbeit nutzen.
   Keine wiederholte Multiplikation der bereits verringerten Rate.
2. **Aufträge.** Im neuen Modul `rules/service.rs` je Insel eine gemeinsame Liste führen. Ein Ziel
   darf nur einmal vergeben sein. Teile bei Abfahrt genau einmal aus dem Depot entnehmen.
   Wegsuche und Fahrzeiten aus `carts.rs` teilen. Der Wagen fährt zum nächsten erreichbaren
   Straßenfeld am Gebäude oder höchstens zwei Felder von der Leitung entfernt. Rückfahrt
   zählt zur Belegung. Bei Wegfall des Ziels ungenutzte Teile zurückgeben oder die externe
   Gebühr erstatten. Ereignisse über Auftragsnummer und Zielgeneration absichern.
3. **Sturm und Netze.** In `world.rs::weather` auf Zeitgrenzen reagieren. Vorwarnung,
   Zielauswahl und Treffer je Insel und Sturm genau einmal ausführen, auch außerhalb
   der sichtbaren Insel. Seed, Insel, Sturmbeginn und Koordinaten liefern eine feste
   Reihenfolge. Schäden an Kartenfeld und Leitungsart speichern, nie am flüchtigen
   Netzindex. Bei Netzumbau betroffene Abschnitte neu gruppieren. In `energy.rs` den
   Verlust nach den normalen Leitungsverlusten und vor der Verteilung anwenden.
   Speicher beim Entladen mit derselben Verlustregel abrechnen.
4. **Spielstand und Oberfläche.** Ab der ersten Etappe `rules/save.rs` versionieren.
   Alte Spielstände starten mit intakten Anlagen und 20 Minuten Schonzeit ab Migration.
   Laufzeiten, Aufträge, Ladung, Fristen und vorgemerkte Sturmziele sichern. Beim
   Krantransport Zustand und Restlaufzeit in `errands.rs` mitführen. Bei Abriss keine
   kostenlose Erneuerung durch volle Materialerstattung ermöglichen. Vor dem Abriss
   den zustandsabhängigen Rückgabewert zeigen. Befehle über `command.rs` auslösen.
   Stadtansicht und Host lesen dieselben Simulationsdaten.

## Spielbare Etappen und Abnahme

| Etappe | Umfang | Nachweis in tools/anysky-host |
| --- | --- | --- |
| 1 | Eine Schmiede, Zustandsanzeige, externer Dienst und Behelfsreparatur | Nach 60 Betriebsminuten seit Ende der Schonzeit noch volle Leistung, nach 61 Minuten 90 %. Stillstand zählt nicht. Reparatur während eines Auftrags dupliziert keine Ware. |
| 2 | Werkstatt, Wege, Teile und Automatik | Zwei Werkstätten reservieren dasselbe Ziel nur einmal. Fehlendes Getriebe blockiert andere Einsätze nicht. Abbruch erstattet Material genau einmal. |
| 3 | Kessel, Windrad, Kabel, Rohre und Elektrodienst | Das Einstiegsbeispiel mit festem Seed nachspielen. Ein Treffer je Ziel, Abschirmung wirkt, Dampf bleibt sturmfest. Netztrennung und Wiederanschluss verschieben keinen Schaden. |
| 4 | Mehrere Inseln, Wartungsübersicht und Balancing | Zwei Stunden laufend, mit Neuladen während einer Fahrt und als nachgeholte Spielzeit vergleichen. Zustände, Guthaben, Waren und Aufträge stimmen überein. Ohne Geld, Werkzeug und Strom bleibt ein Ausweg. |

**Empfehlung für den ersten Prototyp:** Nur die Schmiede, den Fremddienst und die
Behelfsreparatur testen. Danach die eigene Werkstatt ergänzen.
Wenn bei 30 Maschinen regelmäßig einzelne Aufträge von Hand bestätigt werden müssen,
zuerst die Automatik verbessern. Erst dann Leitungen und weitere Schadensarten aufnehmen.
