# Forger: Stimmen der Kampagne

Die Kampagne wird vorgelesen: Einleitung, Brief, alle Gespräche, Zurufe, Hinweise der ersten beiden
Kapitel und das Ende, auf Englisch, Deutsch, Französisch und Italienisch. Aufgabenlisten, Menüs und
Tagebuchseiten bleiben Text. Der Text steht immer auch im Bild.

## Besetzung

Alle Stimmen wurden aus einer Beschreibung entworfen (ElevenLabs, Voice Design). Keine gehört einer
echten Person. Jede Figur behält ihre Stimme in allen vier Sprachen. Die genauen Beschreibungen stehen in
`tools/forger-voices/cast.json`.

| Figur | Stimme | Warum |
|---|---|---|
| Erzähler | Mann um 60, tiefer, ruhiger Bariton | Erzählt wie am Feuer und steht über der Handlung |
| Mara | Frau um 70, tief, trocken, fest | Führt das Dorf und verbirgt ihre Sorgen hinter kurzen Sätzen |
| Jorin | Mann um 60, rau, langsam | Vierzig Jahre Kohle und Rauch, trockener Humor |
| Kasper | Mann um 45, heller, flinker Tenor | Händler, der immer etwas verkauft |
| Runa | Frau um 45, klar, genau, zurückhaltend | Wissenschaftlerin mit Vergangenheit |
| Levin | Mann um 25, schlank, etwas heiser | Misstrauisch und stolz, der Jüngste der Runde |
| Dorfbewohner | Frau um 30, Mann um 35, sehr alte Frau, sehr alter Mann | Je Name fest zugeteilt, siehe `story/voices.rs` |

## So findet das Spiel eine Aufnahme

Der Dateiname ist eine Prüfsumme (FNV-1a) aus Sprecher und angezeigtem Text:
`voices/<Sprache>/<16 Zeichen>.ogg`. **Wer einen gesprochenen Text ändert, macht die Zeile stumm**, bis sie
neu aufgenommen ist. Sie klingt also nie falsch. Fehlt das ganze Paket, läuft alles wie ohne Stimmen.

- `apps/forger/src/voices.rs`: wer wann spricht. `libs/libsynth/src/speech.rs`: mischt die Stimme dazu und macht alles andere leiser.
- Einstellungen, Seite „Spiel“: „Sprachausgabe“, „Lautstärke der Stimmen“ und „Hinweise“.
- Im gemeinsamen Spiel hört jeder seine eigene Sprache.

## Hinweise

`libs/libforger/src/story/advice.rs` hält zu jeder Aufgabe der Kapitel 1 und 2 mindestens vier Sätze der
Figur bereit, die die Aufgabe gibt. Nach vier Minuten ohne Fortschritt kommt der erste, nach weiteren vier
der nächste, genauere. Sind alle gesagt, kommen sie seltener wieder. Gespräche, Menüs und Verletzungen
schieben sie auf. Hinweise auf Kohle, Eisen und Gold fallen nur, wenn im Umkreis von 56 Blöcken etwas
liegt; Richtung und Entfernung stehen nur im Bild.

## Musik

Acht ruhige Stücke (Menü, Tag, Nacht, Regen, Höhle, Schnee, Vulkan, Dorf), erzeugt mit
`tools/forger-voices/music.py make`, auf gleiche Lautstärke gebracht und zur Schleife geschlossen mit
`music.py pack`. **Die Bedingungen von ElevenLabs verbieten, die Stücke als Sammlung zum Herunterladen
anzubieten** (elevenlabs.io/music-terms, 4.2 und 4.8 f). Sie stecken deshalb nur in den fertigen Installern,
nie im Repository oder als lesbares Paket. Es gilt `tools/forger-voices/LICENSE-music.txt`, nicht MIT.

## Neu aufnehmen

```
python3 tools/forger-voices/make.py list de     # alle Zeilen mit Sprecher
python3 tools/forger-voices/make.py read        # nimmt auf, was fehlt
python3 tools/forger-voices/make.py check       # vergleicht mit einer Spracherkennung
python3 tools/forger-voices/make.py pack        # Paket nach build/stimmen/voices
```

`service.py` nennt die Datei mit dem Schlüssel, der nie ins Repository gehört. `make.py` hört auf, bevor es
mehr als 300.000 Credits im Monat verbraucht. Klingt eine Zeile schlecht, bekommt sie in `speech.json`
unter `again` eine andere Zahl; unter `silent` bleibt sie stumm. Schreibweisen für die Aussprache von Namen
stehen unter `names`.

Stand 29.12.2026: 253 Zeilen je Sprache, 85 MB, Modell `eleven_v4_turbo`. Die Spracherkennung hat alle
1012 Aufnahmen verstanden. Mit dem Ohr geprüft ist nur die Hörprobe (Einleitung und eine Szene).

## Lizenz

Die Aufnahmen stehen **nicht** unter MIT. Sie dürfen unverändert zusammen mit Forger weitergegeben werden,
siehe `tools/forger-voices/LICENSE-voices.txt`. Der bezahlte Tarif erlaubt die kommerzielle Nutzung, die
Rechte an den Aufnahmen bleiben beim Kunden. Ob man sie unter eine freie Lizenz stellen dürfte, regeln die
Bedingungen nicht ausdrücklich, deshalb der eigene Hinweis. Der Abspann nennt die künstliche Herkunft.
Quellen: elevenlabs.io/terms-of-use-eu, elevenlabs.io/use-policy.
