# Terminal features

> Moved from `CLAUDE.md` on 2026-12-29 without changes to the text below. Parts may be out of date, check the source before relying on them.

## Terminal — Implementierte Features

### ANSI Escape Sequences ✅
- [x] **256-Farben + True-Color** — `\x1B[38;5;Nm`, `\x1B[48;5;Nm`, `\x1B[38;2;R;G;Bm`, `\x1B[48;2;R;G;Bm`
- [x] **Hintergrundfarben (BG)** — `\x1B[40-47m`, `\x1B[100-107m` + Extended
- [x] **Underline** — SGR 4 / 24
- [x] **Italic** — SGR 3 / 23 (attr tracked, Rendering font-abhängig)
- [x] **Strikethrough** — SGR 9 / 29
- [x] **Blink** — SGR 5 / 25 (attr tracked, kein visuelles Blinken)
- [x] **Reverse Video** — SGR 7 / 27
- [x] **Bold/Bright** — SGR 1 / 22 (schaltet auf Bright-Farbpalette)
- [x] **Alternate Screen Buffer** — `\x1B[?1049h/l` (für vi, nano, htop)
- [x] **Scroll-Regionen** — `\x1B[r` (DECSTBM)
- [x] **Tab Stops** — 8-Spalten-Tabs (kein HTS/TBC)
- [x] **Insert/Delete Line/Char** — `\x1B[L`, `\x1B[M`, `\x1B[@`, `\x1B[P`, `\x1B[X`
- [x] **Cursor Show/Hide** — `\x1B[?25h/l`
- [x] **Window Title (OSC)** — `\x1B]0;title\x07`, `\x1B]2;title\x07`

### Terminal-Emulation ✅
- [x] **Mouse Tracking** — Modi 1000, 1002, 1003, 1006 (SGR) + Forwarding an Kindprozesse
- [x] **Bracketed Paste Mode** — `\x1B[?2004h/l` + Forwarding an Kindprozesse
- [x] **Bell** — `\x07` (BEL, erkannt, still ignoriert)
- [x] **DEC Private Modes** — ?25, ?47, ?1047, ?1049, ?1000, ?1002, ?1003, ?1006, ?2004
- [x] **Hyperlinks** — OSC 8 (Cell.link_id, Hyperlink-Tabelle, Ctrl+Click zum Öffnen)

### Text & Rendering ✅
- [x] **Unicode Wide Characters (CJK)** — `char_width()`, 2-Spalten-Rendering, Continuation-Cells
- [x] **Combining Characters** — diakritische Zeichen via `Cell.combining`, `is_combining()`
- [x] **Regex-Suche im Scrollback** — `simple_regex_match()` Engine, Ctrl+R Toggle

### Shell-Features ✅
- [x] **Job Control** — `bg`, `fg`, `jobs`, Ctrl+Z (SIGTSTP/SIGCONT, vollständiges Stop/Resume)
- [x] **Hintergrundprozesse** — `sleep 5 & echo bereit` gibt sofort „bereit“ aus. Bei `sleep 5 & sleep 8 &` bleibt die Eingabe frei. Bei `cat < eingabe > kopie & sleep 1` liest der Hintergrundprozess direkt aus der Datei. Ein wörtliches `&` etwa in einer URL in Anführungszeichen setzen. [Gastprobe](../tests/compat/shell_background.py) [Gastprobe mit eingebautem `echo`](../tests/compat/terminal_background.py)
- [x] **Logical Operators** — `&&`, `||`, `;` via `split_logical_operators()`
- [x] **Input-Redirection** — `< file` via `parse_input_redirect()`. Bei `sh < skript` teilen sich die Shell und ihre Vordergrundprogramme die Leseposition. Liest ein Programm Eingabedaten, setzt die Shell das Skript hinter den gelesenen Bytes fort. Direkt vor solchen Daten bei einer Pipe LF als Zeilenende verwenden. Bei einer regulären Datei erkennt die Shell dort auch CRLF.
- [x] **Output-Redirection** — `>`, `>>`, `2>`, `2>>` via `parse_redirects()`
- [x] **Variablen-Expansion** — `$VAR`, `${VAR}` via `expand_vars()`
- [x] **Command Substitution** — `$(cmd)` und Backticks via `capture_command_output()`
- [x] **Here-Documents** — Bei `cat > note.txt << E` oder `cat << E | cat > note.txt` beendet eine Zeile mit genau `E` die Eingabe. Leerzeilen und der Text einschließlich `$` bleiben erhalten. Strg+C bricht ab. Unterstützt wird ein Here-Dokument für den ersten Befehl im Vordergrund, ohne weitere Eingabeumleitung oder Befehlskette. [Gastprobe](../tests/compat/terminal_heredoc.py)
- [x] **Pipes** — `cmd1 | cmd2 | cmd3` via `execute_pipeline()`. Eine Pipeline läuft auch mit abschließendem `&` im Vordergrund.

### Terminal TODO — Noch nicht implementiert
- [ ] **Sixel Graphics** — Inline-Grafiken im Terminal
- [ ] **Drag & Drop** — Dateien ins Terminal ziehen
- [ ] **Fallback-Fonts** — fehlende Glyphen aus alternativen Fonts laden
- [ ] **Ligature-Support** — z.B. `->`, `=>`, `!=` als Ligaturen
- [ ] **Notifications** bei Befehlsende (Desktop-Notification)
- [x] **Ctrl+Z Suspend** — Kernel SIGTSTP/SIGCONT + Terminal Ctrl+Z Handler
- [ ] **Tab Stop Customization** — HTS (`\x1BH`), TBC (`\x1B[3g`)
