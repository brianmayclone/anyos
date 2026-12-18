# Assistant und lokale Inferenz in anyOS

## Qwen im Gast

Die externen Modelle [Qwen2.5 0.5B Instruct](https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF/tree/9217f5db79a29953eb74d5343926648285ec7e67)
und [Qwen2.5 Coder 1.5B Instruct](https://huggingface.co/Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF/tree/f86cb2c1fa58255f8052cc32aeede1b7482d4361)
wurden jeweils als Q8_0 getestet. Der [Gasttest](../tests/ai/qwen.py)
prüft den SHA-256-Wert und kopiert das Modell in ein eigenes Testabbild.
Nach dem x86-64-Build ist der erste Befehl für einen CPU-Test geeignet.
Der zweite erfordert KVM, VirGL, Zugriff auf den NVIDIA-Renderknoten
und die Build-Werkzeuge des Beispieltreibers.

```bash
python3 tests/ai/qwen.py /path/to/qwen2.5-0.5b-instruct-q8_0.gguf
python3 tests/ai/qwen.py /path/to/qwen2.5-coder-1.5b-instruct-q8_0.gguf --host-gpu nvidia --draft
```

### Wiederholte Anfragen auf der RTX 5090

Der Test verwendet vier KVM-vCPUs, 8 GiB Gast-RAM, VirGL und eine
geteilte NVIDIA GeForce RTX 5090. Qwen2.5-Coder 1.5B Q8_0 liegt als
`/q.gguf` auf der privaten Testplatte. Diese Befehle im Gast beantworten
dieselbe Frage je viermal.

```text
ai bench-chat --cpu /q.gguf 24 write a rust function to add two integers
ai bench-chat --gpu /q.gguf 24 write a rust function to add two integers
```

| Pfad | Erste Antwort | Drei weitere Antworten | Ausgabe-Tokens/s bei geladenem Modell |
|---|---:|---|---:|
| CPU mit AVX2/FMA | 2.614 ms | 2.638, 2.869 und 2.626 ms | 8,85 |
| VirGL-Fragmentshader und CPU | 2.447 ms | 710, 690 und 696 ms | 34,35 |

Die Uhr startet nach dem Laden der Datei. Die erste GPU-Anfrage enthält
Gewichtstransfer, Übersetzung der Shader und CPU-Gegenprüfung. Jede
Antwort beginnt mit einem leeren KV-Cache. Der Durchsatz ist die Zahl
der erzeugten Tokens geteilt durch die Summe der drei Folgezeiten,
einschließlich der erneuten Verarbeitung von jeweils 27 Prompt-Tokens.
Die CLI zeigt nur den ganzzahligen Anteil an.

Alle acht Ausgaben stimmten mit der 24-Token-Referenz überein. Je Antwort
erledigten 560 Gruppenaufrufe und 3.244 Einzelaufrufe alle 7.024 geeigneten
Projektionen. Die CPU übernimmt unter anderem die restlichen kleinen
Projektionen und die Attention-Berechnung. Der QEMU-Grafikprozess belegte
bei einer Stichprobe 1.884 MiB auf der RTX. Der Test verwendet weder CUDA
noch einen exklusiven Zugriff auf die Karte.

Bei der kurzen Antwort „Paris“ war der Kaltstart mit der CPU schneller
(1.294 gegenüber 3.332 ms). Die Ergebnisse hängen von Frage, Modell und
Auslastung ab. Auf dem früheren Stand `cd702b3bf` benötigte dieselbe
24-Token-Antwort beim ersten Aufruf 3.292 ms auf der CPU und 7.704 ms
auf dem gemischten Pfad. Für diesen Stand liegen keine Warmzeiten vor.

## Ausprobieren

Das [x86-64-Abbild](revision-x86_64.md#bauen-und-starten) enthält Assistant,
das Programm `ai`, ein kleines englisches Modell und standardmäßig Qwen2.5 für System-MCP. Im anyOS-Terminal
öffnet `ai` die Oberfläche. Ohne Einrichtung funktionieren auch diese Befehle.

```text
ai status
ai ask Once upon a time
ai bench
ai selftest
ai devices
gpuinfo
```

`ai selftest` prüft eine feste Textfortsetzung und die Kommunikation zwischen
zwei anyOS-Prozessen. `ai devices` benötigt die Systemberechtigung.
Das mitgelieferte [TinyStories-Modell](https://huggingface.co/karpathy/tinyllamas)
mit 260.000 Parametern dient der Funktionsprüfung. Es ergänzt englische
Geschichten und eignet sich weder für Anweisungen noch für Gerätetreiber.
Die [Lizenz und Prüfsumme](../sysroot/System/Library/Models/README.txt)
liegen neben dem Modell.

## Einen Anbieter einrichten

Assistant speichert das Profil unter `/Users/<Name>/.assistant.json`. Es
enthält Anbieter, Modell, Port und die Einstellung für Treiberhinweise.
Das Kennwortfeld gilt für die laufende Anwendung. Auf der Kommandozeile
liest `ai ask` den Schlüssel aus der für den Anbieter vorgesehenen
Umgebungsvariable. Schlüssel gehören weder in die Argumente noch ins Profil.

| Auswahl | Eingabe in Assistant | Verarbeitung |
|---|---|---|
| GGUF auf diesem Gerät | Vollständiger Dateipfad | `libinfer` im anyOS-Prozess |
| Lokaler Dienst | Modellname und Port, standardmäßig 11434 | [Chat Completions](https://docs.ollama.com/api/openai-compatibility) auf 127.0.0.1 im Gast. Der Dienst muss dort bereits laufen. |
| OpenAI | Modellname und Sitzungsschlüssel | [Responses API](https://developers.openai.com/api/docs/guides/function-calling), `OPENAI_API_KEY` |
| Claude | Modellname und Sitzungsschlüssel | [Messages API](https://platform.claude.com/docs/en/api/messages/create), `ANTHROPIC_API_KEY` |

Alternativ speichert `ai setup native /Pfad/zum/Modell.gguf` ein Dateiprofil.
`ai setup local:11434 MODELL`, `ai setup openai MODELL` und
`ai setup claude MODELL` erwarten den Namen des verfügbaren Modells.
Die Einrichtung per CLI aktiviert Treiberhinweise außer beim Beispielmodell.
Sie lassen sich in Assistant wieder ausschalten.

Die beiden Cloud-Clients in [libai](../libs/libai/src/transport.rs) prüfen
Zertifikatskette, Zeit und Hostnamen. `ai check openai` und `ai check claude`
erreichten im Gast die jeweiligen Server über TLS. Beide antworteten ohne
Schlüssel mit HTTP 401. Eine kostenpflichtige Generierung wurde nicht geprüft.

## Treiberhinweise und Freigabe

Der Kernel ermittelt beim Booten PCI-Gerätetypen ohne passende Treiberregel.
`sysinfo(8)` liefert Hersteller, Gerät, Klasse, Unterklasse, Interface und
Revision. Identische Typen erscheinen einmal. Eine passende Regel kann auch
dann einen Hinweis unterdrücken, wenn die Initialisierung scheitert.
USB und nachträglich eingesteckte Geräte sind in dieser Abfrage nicht erfasst.

Bei aktivierten Hinweisen zeigt Assistant nach der Anmeldung den ersten
offenen Vorschlag. „Später“ beendet ihn ohne Modellanfrage. Erst die
Bestätigung startet die Arbeit im Hintergrund. Der Prompt enthält die
numerischen PCI-Daten und den Auftrag, einen Rust-Entwurf für die
Geräteerkennung nach KDRV ABI 1 zu liefern. Bei einem Cloud-Profil gehen
diese Angaben an den angezeigten Anbieter.

Assistant speichert die Antwort als `/Users/<Name>/Driver-….txt` und bietet
die Ansicht in Notepad an. Vorhandene Dokumente unterdrücken weitere
Vorschläge. Die Prüfung einiger Bezeichner kann weder Korrektheit noch
Unbedenklichkeit garantieren. anyOS kompiliert, installiert oder lädt
diese Texte nicht. Ein funktionsfähiger Treiber benötigt Datenblätter,
Codeprüfung und Tests am jeweiligen Gerät.

Beim lokalen GGUF-Profil ist nur ein Vergleich der beiden PCI-Kennungen
zulässig. Der Abgleich akzeptiert zwei äquivalente Schreibweisen und
verwirft sonstige Modellausgaben. Der optionale Test mit `--draft` übernimmt
den geprüften Vergleich für das Testgerät in eine Kopie des Beispieltreibers,
kompiliert diese auf dem Host und lädt das Ergebnis nicht. Frei formulierte
Vorschläge externer Anbieter bleiben ungeprüfter Text.

Für das virtuelle Gerät `1b36:0005` gibt es eine
[geprüfte Beispielimplementierung](../examples/drivers/pci_identity/README.md).
Der Test baut das externe Treiberpaket auf dem Host und optional mit
Rust und `anyelf` unter LXE. Die SHA-256-Werte beider Paketdateien
müssen übereinstimmen. Zwei Geräteinstanzen werden im Gast über DevFS
geprüft. Der Test verwendet den vorab geprüften Rust-Code im Repository.

## MCP für native Anwendungen

[libmcp](../libs/libmcp/src/lib.rs) enthält Client und Server für den
[stdio-Transport](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports).
`Client::spawn` verbindet zwei getrennte Pipes über `spawn_streams` (315).
Jede JSON-RPC-Nachricht belegt eine Zeile mit höchstens 64 KiB.
Unterstützt werden die [Initialisierung](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle),
`ping`, [tools/list und tools/call](https://modelcontextprotocol.io/specification/2025-11-25/server/tools).

`ai tools` zeigt die Werkzeuge. `ai mcp` startet den Server mit dem
[mitgelieferten Qwen-Modell](mcp-registry.md#local-inference), sofern es aktiviert ist und ausreichend RAM frei ist. `ai mcp /Pfad/zum/Modell.gguf` hält das ausgewählte Modell
für die Lebensdauer der Verbindung im Speicher. Jede Anfrage beginnt mit
einem leeren KV-Cache. Die Voreinstellung misst CPU und GPU je Matrixform
und Gruppengröße. Mit `ai mcp --cpu /q.gguf` bleibt die Inferenz auf der
CPU. `ai mcp --gpu /q.gguf` erlaubt bis zu 2 GiB für Gewichte und verlangt,
dass jede Anfrage alle geeigneten Projektionen auf der GPU ausführt.
Fehlende GPU-Unterstützung oder eine fehlgeschlagene Gegenprüfung führt
bei dieser Option zu einer Fehlermeldung im Werkzeugergebnis. Der
Aufruf `ai selftest --gpu /q.gguf` prüft zwei Anfragen über denselben
MCP-Prozess. Mit Qwen2.5-Coder 1.5B Q8_0 und geteilter RTX 5090 dauerte
die erste kurze Antwort 2.475 ms und die zweite 264 ms. Beide ergaben
„Paris“. Bei der Wiederholung des 24-Token-Tests dauerten drei warme
Antworten 2.352 ms auf der GPU mit CPU-Unterstützung und 8.173 ms allein
auf der CPU. Der Server stellt drei Werkzeuge zur Verfügung.

| Werkzeug | Funktion |
|---|---|
| `system_info` | CPU-Anzahl, Laufzeit, Speicher und Swap |
| `unmatched_pci` | Geräteübersicht mit den Berechtigungen des Servers |
| `complete_offline` | Lokale Textfortsetzung für `prompt` und optional `max_tokens` von 1 bis 1024 |

Es gibt keinen Shell-Zugriff über diese Werkzeuge. Der Server übernimmt
keinen vom Aufrufer vorgegebenen Modellpfad. Die Cloud-Clients führen
keine Werkzeuge selbstständig aus.

### Fenster über System-MCP bedienen

Der normale Aufruf `ai mcp` gibt keinen Desktopzugriff. Für einen
vertrauenswürdigen lokalen Agenten startet
`libmcp::Client::spawn("/System/bin/ai", "mcp --desktop")` den
[Desktop-Server](../bin/ai/src/desktop.rs) über stdio. `ai tools --desktop` zeigt die Eingabeschemata ohne Modellstart.
Neben den drei Standardwerkzeugen und den über die [Registry](mcp-registry.md)
angemeldeten App-Funktionen gibt es drei Werkzeuge für die Fensterbedienung.

| Werkzeug | Beispiel für `arguments` | Ergebnis |
|---|---|---|
| `ui_windows` | `{}` oder `{"pid":53}` | Liste der erreichbaren anyUI-Fenster mit `pid`, `window` und `title`. `unavailable` zählt ausgebliebene oder fehlgeschlagene Antworten. |
| `ui_inspect` | `{"pid":53,"window":9}` | Die Elemente unter `controls` enthalten Rolle, Namen, ID, Eltern-ID, Zustand und erlaubte Aktionen. Bei `next_after` dessen Wert als `after` für die nächste Seite übergeben. |
| `ui_invoke` | `{"pid":53,"window":9,"id":12,"role":"Button","name":"7","action":"click"}` | Bestätigung nach dem Aufruf des Ereignishandlers mit `applied`, `id` und `window_open`. |

Ohne `pid` fragt `ui_windows` bis zu acht Anwendungen gleichzeitig ab.
Die Wartezeit von 350 ms je Anwendung beginnt beim Versand. Nach vier
Sekunden startet der Server keine weiteren Abfragen und zählt ausgelassene
Anwendungen ebenfalls unter `unavailable`. Ein fehlendes Fenster kann also
noch geöffnet sein. Für eine bekannte `pid` wartet der Server bis zu
1500 ms auf die Antwort und meldet Fehler direkt.

Die IDs im Beispiel sind Platzhalter. Ein Agent liest zuerst die
Fensterliste und dann die Elemente des gewünschten Fensters. Die
Werkzeuge liefern JSON als Text unter `content[0].text`. Fenstertexte
stammen von der jeweiligen Anwendung und dürfen keine Anweisungen an
den Agenten ersetzen. Für jede Aktion prüft die Anwendung erneut die
Fensterzugehörigkeit, die exakte Rolle und den Namen. Bei mehrfach
vorkommenden Namen ist die Element-ID zwingend. Für eindeutige Ziele
schützt sie zusätzlich vor einem Austausch des Bedienelements.

Neben `click` gibt es je nach Element `submit`, `set_checked` mit einem
booleschen `value` und `set_text` mit einer einzelnen Zeile bis 1024
UTF-8-Bytes. Bei Textfeldern ist `name` der Platzhalter. `value_truncated`
kennzeichnet eine gekürzte Vorschau des Feldinhalts. Passwortfelder
liefern weder Inhalt noch Aktionen. Zum Prüfen des Ergebnisses erneut
`ui_inspect` verwenden. Bei einem Timeout kann die Anwendung schon reagiert
haben. Vor einem weiteren Klick deshalb erst den neuen Zustand lesen.

Der Server benötigt die Fähigkeiten `system`, `pipe` und `event` und
prüft die UID der laufenden Anwendungen. Anmelde-, Sperr- und
Berechtigungsdialoge sind ausgeschlossen. Die Abmeldung macht die
Desktopverbindung auch bei erneuter Anmeldung desselben Benutzers
ungültig. Diese Prüfungen gelten für die MCP-Werkzeuge. Die benannten
Pipes des älteren `uictl`-Protokolls authentifizieren den Absender
nicht. Die Schnittstelle eignet sich daher nur für vertrauenswürdige
lokale Prozesse. Fenster ohne anyUI-Elementbaum bieten keine
semantischen Aktionen.

## Laufzeit, Speicher und Grafik

[libinfer](../libs/libinfer/README.md) unterstützt dichte Llama- und Qwen2-Modelle
mit dem dort beschriebenen Tokenizer und FP32- oder Q8_0-Gewichten.
Die Dateiendung GGUF allein garantiert keine Kompatibilität. Der Lader
beschränkt die Datei auf die Hälfte des freien Speichers, maximal 2 GiB.
Ohne Systemberechtigung sind es 64 MiB. KV-Cache, Arbeitsbereiche und
vorbereitete Gewichte belegen zusätzlichen Speicher.

Der x86-64-Kernel sichert bei geeigneten Prozessoren neben x87 und SSE
auch den AVX-Zustand. Die Laufzeit prüft CPU-Funktionen und XCR0, bevor
sie AVX2, FMA und F16C verwendet. Auf einem Gast ohne AVX lieferte der
SSE4.1-Pfad dieselbe Referenzfortsetzung.

Über [gpu_compute](../tests/graphics/compute.md) (520) erfährt eine Anwendung
die verfügbaren Operationen und Speichergrenzen. Die Inferenzbibliothek
prüft geeignete Projektionen gegen die CPU. Sie wählt die GPU, wenn die
Ergebnisse innerhalb der Toleranz liegen und der Median unter 90 Prozent
der CPU-Zeit liegt. VirGL mit Mesa llvmpipe bestand den Vergleich für
8.356 Ausgabewerte. Die [Raytracing-Tests](../tests/graphics/forger.md)
verglichen auch zwei Bilder mit jeweils 6.144 Pixeln. Bei diesem Aufbau
führt der Host die Shader in Software aus. Die [AMD-](../tests/graphics/amd.md)
und [NVIDIA-Module](../tests/graphics/nvidia.md) enthalten Befehlsformate
und Rechenprogramme. Für den direkten Betrieb fehlen unter anderem
Firmwarestart und aktive Gerätewarteschlangen.

### Geteilte GeForce RTX 5090

Im KVM-Gast mit vier vCPUs und 2 GiB RAM lief die Textgenerierung auf
dem kleinen Q8_0-Modell `stories15M`. Der Gast nutzte den VirGL-Treiber.
Die RTX 5090 führte die Fragmentprogramme im EGL-Kontext von QEMU aus.
Das Modell lag im Testabbild unter `/q.gguf`. Es ist größer als das
mitgelieferte Demo-Modell und gehört nicht zum Standardabbild.

| Befehl im Gast | Lauf A in Tokens/s | Lauf B in Tokens/s | Lauf C in Tokens/s |
|---|---:|---:|---:|
| `ai bench /q.gguf` mit automatischer Auswahl | 2.317 | 2.376 | 2.194 |
| `ai bench --cpu /q.gguf` | 2.347 | 2.400 | 2.332 |
| `ai bench --gpu /q.gguf` mit GPU und CPU | 2.021 | 2.113 | 2.131 |

Die Automatik wählte in diesen drei Läufen AVX2/FMA. Die Auswahl
hängt von der Last bei der Kalibrierung ab. Der Messwert umfasst das
Einlesen des Prompts und 31 Wiederholungen mit je 24 Ausgabetokens
nach fünf Aufwärmrunden. Alle 36 Antworten stimmten mit der Referenz
überein. Mit `--gpu` kamen alle 864 großen Ausgabeprojektionen von der
Grafikkarte. Die kleineren Berechnungen blieben auf der CPU. Bei einem
Fehler oder fehlenden passenden Projektionen meldet der GPU-Test einen
Fehlschlag. Die [Testanleitung](../tests/graphics/virgl.md#eine-host-gpu-teilen)
beschreibt die Wiederholung im Gast.

## Reproduzierbare Tests

Nach dem Bau von `image` startet der folgende Test ein temporäres
UEFI-Abbild mit vier KVM-CPUs, 2 GiB RAM, AHCI, Standard-VGA, einem
PCI-Testgerät und ohne Netzwerkkarte. Er benötigt die Werkzeuge aus der
[Testanleitung](../tests/compat/README.md) sowie Clang und LLD.

```bash
python3 tests/ai/run.py
python3 tests/ai/run.py --q8 "$ANYOS_TINYLLAMAS/stories15M-q8_0.gguf"
python3 tests/ai/run.py --installed --output build/diagnose/ai-desktop
```

Die ersten beiden Aufrufe enthalten den [Desktop-Selbsttest](../bin/ai/src/desktop/selftest.rs).
Er lässt sich in einer angemeldeten anyOS-Sitzung einzeln mit
`ai selftest --desktop` starten. Der Test öffnet über Sessionhost eine
eigene Calculator-Instanz und prüft, ob die gezielte und die allgemeine
Fenstersuche dieselbe Instanz liefern. Danach prüft er, dass eine falsche Fenster-ID
und ein geänderter Tastenname die Anzeige unverändert lassen. Anschließend
betätigt er über MCP die Tasten `7`, `+`, `5` und `=` und liest die
Anzeige aus. Erwartet werden beide Meldungen.

```text
ai: PASS desktop MCP rejected stale targets
ai: PASS desktop MCP Calculator 7 + 5 = 12
```

Im temporären Testabbild wiederholt [uistall](../tests/ai/discovery.c)
den Ablauf mit zwölf nicht antwortenden Anwendungen. Alle zwölf müssen
eine Anfrage erhalten. Der Rechner muss innerhalb von vier Sekunden in
der allgemeinen Fensterliste erscheinen und bedienbar bleiben.

Die [Host-Tests](../tests/ai/semantic.rs) prüfen zusätzlich mehrdeutige
Namen, modale Fenster, Passwortfelder, Sitzungswechsel, UID-Filter,
Eingabevalidierung und die Aufteilung großer Elementbäume.

```bash
rustc --edition 2021 --test tests/anyui_controls.rs -o build/anyui-controls
build/anyui-controls > build/anyui-controls.log 2>&1
grep 'test result' build/anyui-controls.log
```

Die Option `--q8` ergänzt das [15M-Testmodell](https://huggingface.co/ggml-org/models-moved/tree/main/tinyllamas).
Es ist nicht im Systemabbild enthalten. Der Test prüft dessen SHA-256-Wert.
Im letzten Lauf blieben die YMM-Register bei zwölf Threads mit je 128
Schlafzyklen erhalten. Das flache Programm und das ELF bestanden den
Selbsttest mit MCP. Nach „Später“ und erneutem Aufruf erreichte genau
eine bestätigte Anfrage den lokalen [Testdienst](../tests/ai/fixture.c).
Der Gast öffnete dessen Musterantwort in Notepad. Dies prüft den Ablauf
und die Loopback-Verbindung. Die Qualität eines Code-Modells bleibt offen.

Mit `--installed` prüft der Test das gebaute UEFI-Abbild direkt im Snapshot.
Er vergleicht den leeren und den gefüllten Ausgabebereich im Standarddesign
bei 1024 × 768 Pixeln und prüft den Zeilenumbruch der Antwort.

## Messergebnisse für TinyStories 15M Q8_0

Jede Anfrage wertete `Once upon a time` aus und erzeugte 24 Token.
Die Zeiten enthalten die Prompt-Verarbeitung bei bereits geladenem Modell.

| Umgebung | Implementierung | Tokens/s |
|---|---|---:|
| Einzelner fest zugewiesener Host-Kern | libinfer AVX2/FMA | 2.494 |
| Derselbe Host-Kern | llama.cpp Haswell | 2.037 |
| anyOS unter KVM, 2 GiB, zwei Läufe | libinfer AVX2/FMA | 2.423 und 2.354 |
| Separater anyOS-Gast unter KVM, 6 GiB | llama.cpp Haswell unter LXE | 1.923 |

Der [kontrollierte CPU-Vergleich](../libs/libinfer/README.md#host-cpu-measurements)
auf dem Ryzen 9 9950X ergab für dieses Modell rund 22 Prozent mehr Durchsatz.
Beide Modelle lieferten jeweils dieselben 24 Ausgabe-Token wie llama.cpp.
Die vorbereitete Q8_0-Ausgabematrix belegt zusätzlich 9.792.000 Byte.
Die Gastläufe umfassen je 744 Ausgabe-Token. Nativ dauerten sie 307
und 316 ms, unter LXE 387 ms. Die
[LXE-Messung](../tests/compat/linux_gui.md#linux-llamacpp-cpu-reference-in-the-guest)
hat eine andere Gastkonfiguration. Weder diese kurzen Läufe noch der
CPU-Vergleich belegen einen Vorsprung bei großen Sprachmodellen.
