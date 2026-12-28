# WXE auf ARM64

Dieser Entwurf legt die Schnittstelle zwischen den von anyOS erzeugten
Windows-ARM64-DLLs und dem Kernel fest. Die Dienstnummern sind privat und
gelten nur für WXE. Der erste Zielumfang umfasst native PE32+-Programme
für ARM64 mit Konsole, Prozessende und einem weiteren Thread.

Auf Stand `ca300c153` sperrt [der Lader](../kernel/src/task/loader/windows.rs)
den Start auf ARM64. [Die Modulauswahl](../kernel/src/syscall/mod.rs)
übersetzt gemeinsame Dienste als `wxe`, verwendet für die aktiven
Windows-Hooks aber noch `without_windows.rs`. Die folgenden Abschnitte
beschreiben den Zielzustand. Ein erfolgreicher Dateitest allein reicht
für die Freigabe des Starts nicht aus.

## Bauen und prüfen

Im Wurzelverzeichnis unter Ubuntu WSL mit Clang, LLD und LLVM 21 sowie Rust
ausführen. Der Build benötigt weder ein Windows-SDK noch eine vorhandene DLL.

```sh
python3 -B scripts/arm64/build-wxe-user.py
python3 -B tests/compat/wxe-arm64/check.py .work/wxe-user
python3 -B tests/compat/wxe-arm64/unwind.py
```

Der getrennte Ausgabeordner `.work/wxe-user/` enthält sieben ARM64-DLLs
und drei EXE-Dateien. Die Prüfung umfasst die PE-Struktur, Importe, benötigte
Exporte und die Instruktionen der wichtigsten Dienstaufrufe. Alle drei EXEs
sind Konsolenprogramme ohne CRT. Sie signalisieren Erfolg mit Endstatus 42.

| Programm | Im Gast benötigte DLLs | Prüfung |
|---|---|---|
| `wxe-ntdll.exe` | `ntdll.dll` | Prozessende über Dienst 1 |
| `wxe-threads.exe` | `kernel32.dll` und `ntdll.dll` | Eigener TEB, Thread-Rückkehr, Warten, Status und CloseHandle |
| `wxe-seh.exe` | `kernel32.dll` und `ntdll.dll` | Zugriffsfehler, RaiseException, verschachteltes finally, Fortsetzung mit geändertem PC, Speicherschutz und PEB-Modulliste |

Für den zweiten Test bedeuten 51–58 der Reihe nach falscher Worker-TEB,
fehlender Haupt-TEB, Fehler beim Anlegen, Warten oder Statuslesen, falscher
Threadstatus, Fehler beim Schließen und verändertes X18. Der Worker liefert
51 über den Threadstatus, das Hauptprogramm meldet dann 56.

### Abdeckung und Lücken

- `ntdll` enthält die direkten NT-Dienste aus `rootfs.rs`, private WXE-Aufrufe,
  Rückkehrfunktionen, AVL-Tabellen, Speicher- und Unicode-Helfer. Direkte
  NT-Aufrufe ersetzen noch keine höheren Registry- und Dateiwrapper.
- `kernel32` und `kernelbase` enthalten denselben kleinen Satz an Thread-,
  Handle- und TEB-Funktionen sowie CompareStringOrdinal. Sicherheitsattribute
  für CreateThread werden abgewiesen.
- `ucrtbase` und `msvcrt` verwenden dieselbe Auswahl portabler C-Funktionen
  mit C-Dezimalpunkt. `vcruntime140` enthält Speicherfunktionen und
  `oleaut32` die DECIMAL-Arithmetik. CRT-Start, vollständige Locale-Unterstützung,
  formatierte Ein-/Ausgabe, C++-Ausnahmen und die x86-FP-Routinen fehlen.
- `missing.txt` listet pro DLL die fehlenden Namen der wörtlichen
  `dll!Export=Route`-Zeilen in `src/rootfs.rs`, auch für nicht gebaute DLLs.
  Dynamisch erzeugte Exporte und reine Ordinalimporte sind nicht erfasst.
  Ein vorhandener Name garantiert keine vollständige API-Kompatibilität.
- Die Intel-Trampoline für wxegdi, GUI, COM und SEH bleiben aus diesem
  Build ausgeschlossen. Die native ARM64-Laufzeit implementiert SEH für C.
  Da SDIV bei Division durch null keinen Fehler auslöst, erzeugt der
  Gasttest STATUS_INTEGER_DIVIDE_BY_ZERO explizit mit RaiseException.

### Zwischenablage zwischen Prozessen

Mit `tests/compat/wxe-arm64/image.py --clipboard` prüft der Schreiber
`CF_UNICODETEXT`, `CF_DIB` und `CF_HDROP` im eigenen Prozess. Nach seinem
Ende liest ein zweites ARM64-Programm den Unicode-Text einschließlich
Zeilenumbruch und Surrogatpaar. Die Bilddaten und die Dateiliste fehlen
im zweiten Prozess. [USER32](../libs/libwxecore/win32/clipboard64.h)
hält die HGLOBAL-Blöcke im Prozess. Der gemeinsame Dienst
[`WxeClipboardText`](../kernel/src/syscall/windows/ui/clipboard.rs)
(`0x18c`) überträgt auf ARM64 und x86-64 nur Text. Die Sequenznummer
(`0x174`) zeigt Änderungen an, transportiert aber keine Nutzdaten.

## Aufruf aus EL0

Ein WXE-Thread hat die Kennung der 64-Bit-Windows-Prozesse. Wie bei Linux
steht sie auf ARM64 für die ABI dieses Prozessors. Der Kernel
wählt anhand der gespeicherten Kennung den WXE-Einstieg vor dem nativen
Fork-Sonderfall und der Linux-Übersetzung. Dieselbe Zahl in X8 kann bei
einer anderen Prozesskennung eine andere Bedeutung haben.

| Feld beim Eintritt | Bedeutung |
|---|---|
| X8 | Auf 64 Bit nullerweiterte private WXE-Dienstnummer |
| Instruktion | `svc #0` aus EL0. Andere SVC-Operanden als unbekannten Dienst behandeln |
| X0 bis X7 | Argumente 1 bis 8 in Reihenfolge, je ein 64-Bit-Slot |
| SP | Gesichertes SP_EL0, 16-Byte-ausgerichtet. Argument 9 bei `[SP]`, Argument 10 bei `[SP+8]`, weiter mit `SP + 8 × (n − 9)` |
| X18 | Adresse des TEB dieses Threads, reserviert |
| X30 | Rücksprungadresse des aufrufenden Codes |
| X0 nach Rückkehr | NTSTATUS als nullerweitertes DWORD oder vollständiger Wert des jeweiligen privaten Dienstes |

Der DLL-Stub lädt W8, führt `svc #0` aus und kehrt mit `ret` zurück.
SP bleibt dabei unverändert. Es gibt keinen reservierten Win64-Heimbereich
und keine Rücksprungadresse auf dem Stack. Der Kernel liest nur die
Argumente der jeweiligen Signatur. Er prüft Adressaddition, Benutzerbereich,
Zugriffsrichtung und Länge vor dem Kopieren. Ein 32-Bit-Parameter nutzt nur
das untere Wort. Zeiger, Handles und Größen in Zeigerbreite bleiben 64 Bit.
Dieser Vertrag gilt für skalare Dienstargumente. Variadische Funktionen,
FP-Argumente und indirekte Strukturrückgaben benötigen eigene DLL-Wrapper.

Der Dienst `0x2000` ist der Aufruf eines übersetzten x86-64-Programms. X0
zeigt auf RAX, R10, RDX, R8, R9, RSP und RIP des Programms, je 64 Bit. Die
Argumente stehen dann wie auf x86-64, das fünfte bei `RSP + 40`. Dienste,
die Register ersetzen oder Threads starten, lehnt er mit
`STATUS_INVALID_SYSTEM_SERVICE` ab. Die Form gehört zum Aufruf, nicht zum
Prozess: derselbe Thread darf auch native Dienste aufrufen.

Der Dienst `0x2001` meldet für einen solchen Prozess einmal den Einstieg X0
an, an dem Ausnahmen statt in ntdll weitergehen. TPIDR_EL0 zeigt dann in
jedem Thread auf zwei Werte zu 64 Bit: das obere Ende eines eigenen Stapels
für Ausnahmen und ob er belegt ist. Der Kernel setzt den zweiten Wert, der
Einstieg löscht ihn, bevor er weitermacht. Kommt vorher eine weitere
Ausnahme oder fehlt der Stapel, endet der Prozess mit einer Meldung.

Beim normalen Rückweg bleibt der gesicherte Benutzerzustand bis auf X0
erhalten. ELR_EL1 zeigt bereits hinter das SVC. Ein unbekannter Dienst
liefert `STATUS_NOT_IMPLEMENTED` (`0xc0000002`) und wird niemals an eine
andere ABI weitergereicht. Ein bekannter Win32-Helfer meldet Fehler nach
seiner eigenen Signatur und setzt gegebenenfalls das DWORD LastError im
TEB. NTSTATUS und LastError sind getrennt.

## Dienste für den ersten Gasttest

Die Zuordnung folgt [den WXE-Exporten](../libs/libwxecore/src/rootfs.rs)
und [der Kerneltabelle](../kernel/src/syscall/windows/mod.rs).
Die Schreibweise Wn kennzeichnet den unteren 32-Bit-Teil von Xn.

| X8 | Export aus ntdll | Eingabe | Ergebnis |
|---|---|---|---|
| `0x0001` | `NtTerminateProcess` | X0 = −1 für den eigenen Prozess, W1 = Status | Bei Erfolg endet die gesamte Prozessgruppe |
| `0x0002` | `NtTerminateThread` | X0 = −2 für den eigenen Thread, W1 = Status | Bei Erfolg endet der Thread |
| `0x0003` | `NtClose` bzw. `WxeNtClose` | X0 = Handle | NTSTATUS |
| `0x0004`, `0x0005` | `NtReadFile`, `NtWriteFile` | X0 Handle, X1 Ereignis, X2 APC, X3 Kontext, X4 IO_STATUS_BLOCK, X5 Puffer, W6 Länge, X7 Offsetzeiger, [SP] Schlüsselzeiger | NTSTATUS |
| `0x0013` | `NtContinue` | X0 = CONTEXT*, W1 = TestAlert | Bei Erfolg direkte Fortsetzung |
| `0x0014` | `NtRaiseException` | X0 = EXCEPTION_RECORD64*, X1 = CONTEXT*, W2 = FirstChance | Zustellung oder Prozessende |
| `0x0200` bis `0x0203` | `WxeRawAlloc`, `WxeRawFree`, `WxeRawRealloc`, `WxeRawSize` | X0 = Größe für Alloc, sonst Zeiger. X1 = neue Größe für Realloc | X0 = Zeiger, BOOL bei Free oder Größe bei Size. Nur für CRT nötig |
| `0x0228` | `WxeVirtualQuery` | X0 = Adresse, X1 = Ausgabepuffer, X2 = Puffergröße | Geschriebene Bytes oder 0 |
| `0x0274` | `WxeWaitForSingleObject` | X0 = Handle, W1 = Millisekunden, `0xffffffff` für unbegrenzt | W0 = 0 bei Erfolg, 258 bei Zeitablauf, `0xffffffff` bei Fehler |
| `0x027a` | `WxeCreateThread` | X0 = Adresse von `WxeThreadExit`, X1 = Stackgröße, X2 = Startfunktion, X3 = Parameter, W4 = Flags, X5 = optionaler DWORD-Zeiger für die TID | X0 = Threadhandle oder 0 |
| `0x027c` | `WxeGetExitCodeThread` | X0 = Threadhandle, X1 = beschreibbarer DWORD-Zeiger | W0 = BOOL. Ausgabe 259 während der Ausführung, danach der Endstatus |

Die beiden Pseudohandles belegen alle 64 Bit. Die private
`WxeCreateThread`-Signatur unterscheidet sich beim ersten Argument von
Win32 `CreateThread`. Der Wrapper übergibt dort die Rückkehrfunktion.
Nicht implementierte Flags sind abzulehnen. Der erste Test verwendet
Stackgröße 0 für den Standardstack und Flags 0.

## Prozess- und Threadeintritt

Prozess und Thread beginnen in der Laufzeit, nicht im Programm. Der Kernel
legt vier Werte an SP ab und setzt X18 auf den TEB des Threads:

| Zustand | Hauptthread | Weiterer Thread |
|---|---|---|
| PC | `ntdll!WxeProcessStart` | X0 des Dienstes `0x027a` (`WxeThreadStart`) |
| `[SP]` | Adresse des PEB | Einstieg des Threads |
| `[SP+8]` | `ntdll!WxeProcessExit` | Argument des Threads |
| `[SP+16]` | Liste der Aufrufe | Paare aus Modulbasis und Funktion |
| `[SP+24]` | null | Anzahl der Paare |

Die Liste des Hauptthreads besteht aus Einträgen zu je drei 64-Bit-Werten:
Modulbasis, Funktion und Art. Art 1 ist ein TLS-Rückruf, Art 2 DllMain. Art 0
beendet die Liste und nennt den Einstieg des Programms. Gibt DllMain null
zurück, endet der Prozess mit `0xc0000142`. Ein neuer Thread ruft seine Paare
mit THREAD_ATTACH auf. An seinem Ende fragt er Dienst `0x0339`, bis dieser null
liefert, und ruft jede genannte Funktion mit THREAD_DETACH auf.

LoadLibrary (`0x0103`, `0x0104`) übergibt in X3 die Adresse eines 64-Bit-Felds.
Der Kernel schreibt dorthin eine solche Liste oder null. Danach meldet Dienst
`0x0279` (X0 = Modulbasis, X1 = Erfolg) das Ergebnis. Der Rückgabewert 1
verlangt einen weiteren Aufruf, weil zuerst eine Abhängigkeit gestartet ist.
DllMain mit PROCESS_DETACH ruft WXE bei Prozessende noch nicht auf.

Dienste ab `0x1000` führt die Laufzeit selbst aus. Der Kernel springt mit
unveränderten Registern nach `ntdll!WxeLibraryCall`, X8 enthält die Nummer.

Der Kernel richtet den Thread zunächst blockiert ein. Vor dem ersten
Lauf müssen Prozesszugehörigkeit, Kennung, Benutzerregister, Schutzseite,
TLS, Handle, Endstatus und die optionale TID-Ausgabe gültig sein.
Scheitert die Einrichtung, werden alle Teilressourcen freigegeben.
TLS-Rückrufe und DllMain erhalten X0 = Modulbasis, W1 = Grund und X2 =
reservierter Parameter, hier immer null.

### TEB und PEB

Die Offsets folgen dem 64-Bit-Layout in
[windows.rs](../kernel/src/task/loader/windows.rs) und
[threads.rs](../kernel/src/syscall/windows/threads.rs).

| Offset ab X18 | Inhalt |
|---|---|
| `0x08`, `0x10` | StackBase und StackLimit |
| `0x30` | NtTib.Self, gleich X18 |
| `0x40`, `0x48` | Prozess- und Thread-ID als zeigerbreite Werte |
| `0x58` | Zeiger auf den threadspezifischen TLS-Vektor |
| `0x60` | Gemeinsamer PEB, darin Bildbasis bei `+0x10` und Prozessparameter bei `+0x20` |
| `0x68` | LastErrorValue, 32 Bit |
| `0x1478`, `0x1480` | DeallocationStack und Beginn der dynamischen TlsSlots |
| `0x1ff0` | Privates WXE-Feld für CRT errno, 32 Bit, initial 0 |

Für jeden Thread zwei 4-KiB-Seiten als TEB reservieren. Der TLS-Vektor
beginnt frühestens auf der folgenden Seite.
Der Scheduler hält die zugewiesene TEB-Adresse unabhängig vom Benutzerregister.
Bei jedem Rückweg nach EL0 muss X18 zum aktuellen Thread passen, auch nach
Interrupt, CPU-Wechsel, Rückruf, Ausnahme und Kontextwiederherstellung.
TPIDR_EL0 und TPIDRRO_EL0 behalten ihre bisherigen Aufgaben für andere ABIs.

## Ausnahmen und ARM64-CONTEXT

Nach der Behandlung auflösbarer Seitenfehler und der ersten Debuggerchance
übersetzt der Kernel synchrone EL0-Fehler anhand von ESR_EL1, FAR_EL1 und
ELR_EL1. Bei einem Zugriffsfehler gilt `0xc0000005` mit zwei Parametern.
Der erste unterscheidet Lesen (0), Schreiben (1) und Ausführen (8).
Der zweite enthält die Fehleradresse, sofern FAR gültig ist. Weitere Fälle
sind BRK (`0x80000003`), Einzelschritt (`0x80000004`), ungültige
Instruktion (`0xc000001d`) und Stacküberlauf (`0xc00000fd`).
Bei BRK bleibt die Adresse der auslösenden ARM64-Instruktion erhalten.
`brk #0xf001` ist eine verletzte Annahme (`0xc0000420`), `brk #0xf004` eine
Division durch null (`0xc0000094`), die der Compiler selbst prüft.
Diese beiden Nummern folgen Wine, das Bit `0x10` von `ContextFlags` (X18)
folgt mingw-w64. Beides ist nicht im Wortlaut einer Quelle von Microsoft geprüft.

Für WXE erhält `KiUserExceptionDispatcher` in X0 einen Zeiger auf
`EXCEPTION_RECORD64` und in X1 einen Zeiger auf den ARM64-Kontext. Beide
liegen vollständig auf geprüftem Benutzerstack. Der Datensatz umfasst
`0x98` Byte mit Code und Flags bei 0 und 4, Verkettung und Adresse bei
8 und 16, Parameterzahl bei 24 und höchstens 15 64-Bit-Werten ab 32.
SP und Kontext sind 16-Byte-ausgerichtet. X18 bleibt gültig. Der Dispatcher
setzt einen geprüften Kontext fort oder meldet die Ausnahme als unbehandelt.
Ein fehlender Dispatcher, ein unbrauchbarer Stack oder ein Fehler beim
Zustellen darf keine endlose erneute Zustellung auslösen.

| Offset im ARM64-CONTEXT | Feld und Breite |
|---|---|
| `0x000`, `0x004` | ContextFlags und CPSR, je 32 Bit |
| `0x008` bis `0x0f8` | X0–X30, je 64 Bit, einschließlich X18 bei `0x098`, FP bei `0x0f0` und LR bei `0x0f8` |
| `0x100`, `0x108` | SP und PC, je 64 Bit |
| `0x110` | V0–V31, je 128 Bit |
| `0x310`, `0x314` | FPCR und FPSR, je 32 Bit |
| `0x318`, `0x338` | BCR[8] mit 32 Bit und BVR[8] mit 64 Bit je Eintrag |
| `0x378`, `0x380` | WCR[2] mit 32 Bit und WVR[2] mit 64 Bit je Eintrag |

Gesamtgröße `0x390` Byte. ContextFlags enthält die ARM64-Kennung
`0x00400000` und die tatsächlich gelieferten Gruppen für Steuerzustand
(1), Ganzzahlregister (2), Gleitkomma (4) und Debugregister (8).
Nicht unterstützte Debugfelder bleiben null. Vor der Fortsetzung prüft
der Kernel Flags, Benutzeradressen, 4-Byte-PC-Ausrichtung, SP-Ausrichtung,
X18 und die zulässigen CPSR-Bits. Er erzwingt EL0 und stellt auch die
gesicherten Vektorregister wieder her. Ein erfolgreicher Kontextwechsel
darf X0 nicht durch den normalen SVC-Rückgabewert überschreiben.
`brk #0xf003` beendet den Prozess mit `0xc0000409`, ohne einen Handler zu
rufen.

### Register eines anderen Threads

Dienst `0x0318` mit Modus 5 (lesen) und 6 (setzen) bekommt in X2 den
ARM64-CONTEXT des Programms, nicht das eigene Format von x86-64. `ContextFlags`
wählt die Teile. Beim Lesen bleiben die übrigen Felder unverändert, und das
Bit `0x40000000` fragt, ob der Thread in einem Dienst steht. Beim Setzen gelten
dieselben Prüfungen wie bei `NtContinue`. X18 bleibt immer der TEB, Haltepunkte
werden mit Fehler 50 abgewiesen. Bei einem noch nicht gestarteten Thread lassen
sich nur PC und SP ändern.

Der Kernel findet die Register oben auf dem Kernelstack des Threads. Deshalb
beginnt jeder Sprung in ein Programm mit einem leeren Kernelstack.

## Unwind in der Laufzeit

Das PE-Ausnahmeverzeichnis verweist auf eine nach Beginn geordnete Tabelle
mit 8-Byte-Einträgen. Das erste DWORD ist die Beginn-RVA. Die unteren zwei
Bits des zweiten DWORDs unterscheiden die Form.

| Wert | Inhalt |
|---|---|
| 0 | Ausgerichtete RVA eines vollständigen Datensatzes in `.xdata` |
| 1 | Gepackte Beschreibung einer Funktion |
| 2 | Gepackte Beschreibung eines Funktionsfragments |
| 3 | Reserviert, als ungültig ablehnen |

Bei gepackten Angaben enthalten Bits 2–12 die Länge in 4-Byte-Instruktionen,
13–15 RegF, 16–19 RegI, 20 H, 21–22 CR und 23–31 die Framegröße in
16-Byte-Einheiten. Bei `.xdata` zuerst Länge, Version, X und E auswerten,
dann gegebenenfalls das Erweiterungswort, Epilogbereiche, Unwind-Codes
und Handler-RVA. Die aktuelle PC-Position in Prolog und Epilog bestimmt,
welche Sicherungen tatsächlich rückgängig zu machen sind. Bei einem
Blatt ohne eigenen Stackrahmen führt der Rückweg über LR.

Der Kernel prüft beim Laden die Bereiche und Zugriffsrechte der Module.
Die ARM64-Laufzeit implementiert Suche, `RtlVirtualUnwind` und die
Behandlung dynamisch registrierter Tabellen. Sie prüft RVA- und
Längenrechnungen, ausführbare Ziele und Stackgrenzen vor jedem Zugriff.
Die [PE-Vorprüfung](../libs/libwxecore/src/pe_arm64.rs) ersetzt die
Dekodierung dieser Datensätze nicht.

Der Hosttest prüft von Clang erzeugte Prologe und Epiloge einschließlich
großer Frames und Vektorregister. Für den nativen Benutzermodus gelten die
[ARM64-Unwind-Codes von Microsoft](https://learn.microsoft.com/en-us/cpp/build/arm64-exception-handling?view=msvc-170).
SVE/SME, ARM64EC und Kernel-Trapframes sind ausgenommen.

## Kernel-Checkliste für Claude

- [ ] In `task/abi.rs` eine eigene Kennung mit eindeutigem Scheduler-Tag
  und Rückübersetzung ergänzen. In `arch/arm64/syscall.rs` und der
  SVC-Behandlung in `kernel/asm/aarch64/exceptions.S` WXE vor den
  anderen ABIs auswählen und den SVC-Operanden prüfen.
- [ ] In `syscall/mod.rs` die aktiven WXE-Hooks für Registry, Warten und
  Aufräumen anschließen. In `syscall/windows/mod.rs` einen ARM64-Zugriff
  auf Argumente 1–8 und die Stackargumente ab 9 bereitstellen. Argumente
  5–8 dürfen nicht den AMD64-Helfer `stack_arg` verwenden. Dienst 10
  muss `NtFreeVirtualMemory` erreichen, obwohl anyOS 10 für Fork nutzt.
- [ ] In `task/loader/windows.rs` und den Modulpfaden EXE und DLL auf
  `0xaa64`, PE32+ `0x20b`, Little Endian, gültige Abschnitte, Importe,
  DIR64-Relokationen und ausführbare Einstiege prüfen. AMD64, i386,
  ARM64EC und ARM64X getrennt abweisen. Seitenrechte setzen und den
  Instruktionscache vor dem ersten Aufruf synchronisieren.
- [ ] Prozessblock, TEB, TLS und Rückkehrfunktionen einrichten.
  `syscall/windows/threads.rs`, `handles.rs` und `waits.rs` für
  Threadstart, blockierendes Warten, Statusabfrage und Schließen anbinden.
  Bei Prozessende durch einen Worker bleibt der Prozessstatus abholbar.
- [ ] In `arch/arm64/exceptions.rs`, `syscall/windows/faults.rs` und
  `debugger.rs` Fehlerzustellung sowie Kontextlesen und -schreiben mit
  dem ARM64-Layout abgleichen. Größe und Offsets in C und Rust prüfen.
- [ ] Im Gast [ntdll.c](../tests/compat/wxe-arm64/ntdll.c) mit Endstatus
  42 prüfen. [threads.c](../tests/compat/wxe-arm64/threads.c) muss
  unterschiedliche TEBs, stabilen X18 des Elternthreads, Warten, Endstatus
  42 und Handle-Schließung bestätigen. Zusätzlich Argument 9 und 10,
  ungültige Benutzerzeiger, unbekannte Dienste und einen CPU-Wechsel testen.
- [ ] Vor allgemeiner Freigabe je eine behandelte und unbehandelte Ausnahme,
  Rückkehr mit geändertem PC, intakte Vektorregister, gepacktes Unwind und
  einen `.xdata`-Fall prüfen. Die bestehenden Intel- und Linux-Pfade
  separat auf unverändertes Verhalten testen.
