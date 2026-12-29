# AnyStream plan

> Moved from `CLAUDE.md` on 2026-12-29 without changes to the text below. Parts may be out of date, check the source before relying on them.

## AnyStream — Window Streaming Tool (geplant, noch nicht implementiert)

### Ziel

Ein Tool das auf ein laufendes anyOS zugreift, eine Anwendung startet, und das Fenster dieser Anwendung an den Host streamt — inkl. Maus/Tastatur-Forwarding. Anwendungsfaelle:
- **Tests**: Automatisierte UI-Tests die eine App starten und den Fensterinhalt pruefen
- **Remote-App**: Eine anyOS-Anwendung von einem anderen Rechner aus bedienen

### Ausgangslage (was bereits existiert)

| Vorhanden | Details |
|-----------|---------|
| `vncd` | Vollstaendiger VNC-Server, Full-Screen, Dirty-Tile + Motion-Detection, Zlib |
| `SYS_CAPTURE_SCREEN` | Kernel-Syscall fuer Fullscreen-Capture (ARGB8888) |
| `CMD_INJECT_KEY/POINTER` | Compositor IPC fuer Input-Injection |
| Window-SHM-System | Jede App schreibt in eigenen SHM-Pixel-Buffer |

### Kernidee: Offscreen-Framebuffer im Compositor

Stream-Fenster bekommen einen eigenen Offscreen-RAM-Buffer im Compositor und sind auf dem Desktop **nicht sichtbar**. Der Compositor unterscheidet `WindowType::Normal` und `WindowType::Stream`. Der anystream-Daemon mappt den Offscreen-Buffer direkt via SHM — kein `SYS_CAPTURE_SCREEN`, kein Cropping, kein Overlap-Problem.

```
Normal-Fenster:                      Stream-Fenster:

App → SHM-Surface → CMD_PRESENT      App → SHM-Surface → CMD_PRESENT
           ↓                                     ↓
  Compositor → GPU-Framebuffer        Compositor → Offscreen-RAM-Buffer
  (sichtbar am Desktop)               (UNSICHTBAR am Desktop)
                                                 ↓
                                      anystream-Daemon mappt SHM
                                      → liest Pixel direkt (zero-copy)
                                      → zlib-komprimieren → TCP streamen
```

**Vorteile gegenueber Full-Screen-Capture:**
- Kein `SYS_CAPTURE_SCREEN` noetig — Compositor hat die Pixel schon im App-SHM
- Kein Cropping, kein Focus-Stealing, kein Overlap-Problem
- Mehrere Stream-Fenster gleichzeitig moeglich
- Effizienter: Compositor kopiert direkt in Offscreen-Buffer bei `CMD_PRESENT`

### Vollstaendiger Flow

```
1. Daemon sendet CMD_REGISTER_STREAM_PID [pid=0, notify_pipe_fd]
   (pid=0 = "naechste App die ich starte")

2. Daemon: process::spawn("/Applications/paint.app") → PID

3. App: CMD_CREATE_WINDOW
   → Compositor erkennt PID als Stream-registriert
   → Allokiert Offscreen-SHM (w*h*4 Bytes, normales RAM)
   → Fenster NICHT in Desktop-Render-Liste aufnehmen (unsichtbar)
   → Antwortet mit CMD_STREAM_WINDOW_READY [win_id, shm_id, w, h]

4. Daemon mappt shm_id → hat direkten Zeiger auf Pixel-Buffer

5. App zeichnet normal, ruft CMD_PRESENT auf
   → Compositor compositet in Offscreen-SHM
   → Schreibt DirtyNotification { win_id, x, y, w, h, seq } in notify_pipe

6. Daemon liest DirtyNotification aus pipe (wakeup ohne polling)
   → Liest dirty rect aus SHM (zero-copy)
   → zlib komprimieren → FRAME-Packet senden

7. Host-Client empfaengt → anzeigen
```

### Phase 1 — Compositor-Erweiterung: Stream-Window-Support

Aenderungen in `libs/libcompositor/src/` und `libs/libcompositor_client/src/lib.rs`:

```rust
// Neue Window-Typen
enum WindowType { Normal, Stream { offscreen_shm: u32, notify_pipe: Fd } }

// Neue Commands
CMD_REGISTER_STREAM_PID  = 0x1030  // [u32 pid, u32 notify_pipe_fd]
                                    // pid=0 = naechste gespawnte App
CMD_STREAM_WINDOW_READY  = 0x1031  // Response: [u32 win_id, u32 shm_id, u32 w, u32 h]
CMD_FOCUS_WINDOW         = 0x1032  // [u32 win_id] (fuer normale Fenster, falls benoetigt)
CMD_GET_WINDOW_LIST      = 0x1033  // → [u32 count, [id, pid, x, y, w, h, title]...]
                                    // (nur Normal-Fenster, Stream-Fenster nicht aufgelistet)
```

Dirty-Notification-Struct (wird in notify_pipe geschrieben):
```rust
struct DirtyNotification {
    win_id: u32,
    x: u32, y: u32,    // geaenderter Bereich
    w: u32, h: u32,
    seq: u32,          // Sequenznummer fuer Reihenfolge-Pruefung
}  // 24 Bytes, atomar in pipe schreibbar
```

**Aufwand**: ~250 Zeilen in `libs/libcompositor/`, ~50 Zeilen Client-API

### Phase 2 — anystream-Daemon auf anyOS

Neues Programm `bin/anystream/` — TCP-Server (Port 7722).

#### Protokoll (binaer, 1 Byte Type + Payload)

**Client → Server**:
```
0x01  LAUNCH       [u16 path_len][path][u16 args_len][args]
0x02  STOP         [u32 session_id]
0x03  INPUT_KEY    [u32 scancode][u32 char_val][u8 is_down][u8 modifiers]
0x04  INPUT_PTR    [u32 x][u32 y][u8 buttons]   (x/y relativ zum Stream-Fenster)
0x05  PING
0x06  SCREENSHOT                                 (einmaliger Frame, kein Stream)
0x07  LIST_WINDOWS                               (nur Normal-Fenster am Desktop)
0x08  RESIZE       [u32 session_id][u32 w][u32 h]
```

**Server → Client**:
```
0x80  SESSION_START   [u32 session_id][u32 win_id][u32 w][u32 h][u16 title_len][title]
0x81  WINDOW_RESIZED  [u32 session_id][u32 w][u32 h]
0x82  FRAME           [u32 session_id][u32 x][u32 y][u32 w][u32 h]
                      [u32 data_len][zlib ARGB8888]
0x83  WINDOW_CLOSED   [u32 session_id]
0x84  PONG
0x85  WINDOW_LIST     [u32 count][[u32 id,pid,x,y,w,h, u16 title_len, title],...]
0x86  SCREENSHOT_DATA [u32 w][u32 h][u32 data_len][zlib ARGB8888]
0xF0  ERROR           [u16 msg_len][message]
```

#### Daemon-Implementierung

```
- TCP accept-Loop, pro Verbindung ein Session-State
- CMD_REGISTER_STREAM_PID an Compositor senden (notify_pipe anlegen)
- App spawnen, auf CMD_STREAM_WINDOW_READY warten
- SESSION_START an Client senden
- Haupt-Loop: pipe-fd via poll() auf DirtyNotification warten
  → Dirty-Rect aus SHM lesen
  → Dirty-Tile-Vergleich (32x32 Tiles) gegen prev-Buffer
  → Geaenderte Region zlib-komprimieren → FRAME senden
  → prev-Buffer aktualisieren
- Input-Packets vom Client → CMD_INJECT_KEY/POINTER an Compositor
```

**Dateien**: `bin/anystream/src/main.rs`, `protocol.rs`, `stream.rs`, `input.rs`
**Dependencies**: `anyos_std`, `libcompositor_client`
**Aufwand**: ~500 Zeilen

### Phase 3a — Host-Client: anystream CLI (Linux/macOS/Windows)

Rust-Projekt `tools/anystream-client/` (laeuft nativ auf Linux/macOS/Windows):

```bash
anystream --host 192.168.1.100:7722 launch /Applications/paint.app
anystream --host ... screenshot /Applications/calc.app --output out.png
anystream --host ... list
```

Fensteranzeige mit `winit` + `softbuffer` (pure Rust, keine C-Deps):

```toml
[dependencies]
winit = "0.30"
softbuffer = "0.4"
flate2 = "1.0"   # zlib decode
clap = "4"
```

**Aufwand**: ~400 Zeilen

### Phase 3b — anyOS-native Streaming-App: anystream GUI

GUI-App `apps/anystream/` fuer anyOS selbst — damit kann man von einem anyOS-Rechner
eine Anwendung auf einem anderen anyOS starten und in einem lokalen Fenster bedienen.

```
┌─────────────────────────────────────────────────────┐
│  AnyStream                                    _ □ ✕ │
├──────────┬──────────────────────────────────────────┤
│ Verbinden│  Host: [192.168.1.100      ] Port: [7722]│
│          │  [Verbinden]                             │
│ Sessions │──────────────────────────────────────────│
│ ▶ calc   │                                          │
│   paint  │   [Gestreamtes Fenster wird hier         │
│          │    in einem Canvas gerendert]            │
│ [Starten]│                                          │
│          │   App starten: [________________] [▶]    │
└──────────┴──────────────────────────────────────────┘
```

**Layout:**
- Sidebar (DOCK_LEFT, 200px): Verbindungs-Eingabe, Session-Liste, App-Launcher
- Canvas (DOCK_FILL): Empfangene Frames werden via `canvas.set_pixels()` gezeichnet
- Statusbar (DOCK_BOTTOM): Verbindungsstatus, FPS, Latenz

**Implementierungsdetails:**
- Netzwerk-Thread: TCP-Verbindung, Frame-Empfang, zlib-Dekomprimierung → Frame-Queue
- UI-Thread: Canvas per Timer-Callback (~30fps) aus Frame-Queue befuellen
- Input-Forwarding: `canvas.on_mouse_move/click()` + `win.on_key()` → INPUT_PTR/INPUT_KEY an Daemon
- Koordinaten-Mapping: Canvas-Pixel → Fenster-Koordinaten (bei Skalierung)

**Cargo.toml**:
```toml
[dependencies]
anyos_std        = { path = "../../libs/stdlib" }
dynlink          = { path = "../../libs/dynlink" }
libanyui_client  = { path = "../../libs/libanyui_client" }
```
(zlib-Dekomprimierung ueber anyos_std oder eigene miniz-Implementierung)

**Dateien**: `apps/anystream/src/main.rs`, `net.rs`, `ui.rs`
**cmake/UserPrograms.cmake**: `add_app(anystream ${CMAKE_SOURCE_DIR}/apps/anystream "AnyStream")`
**Info.conf**: `capabilities=filesystem,network,display,dll,event,thread,pipe`
**Aufwand**: ~600 Zeilen

### Phase 4 — Test-Bibliothek: anyos_testkit

Rust-Crate `tools/anyos_testkit/` fuer automatisierte UI-Tests:

```rust
use anyos_testkit::AnyStream;

#[test]
fn test_calculator() {
    let stream = AnyStream::connect("localhost:7722").unwrap();
    let session = stream.launch("/Applications/calc.app").unwrap();
    session.wait_ready(Duration::from_secs(5)).unwrap();
    session.click(150, 200).unwrap();
    session.type_text("3+4=").unwrap();
    session.wait_for_pixel(300, 50, |px| px.r > 200, Duration::from_secs(2)).unwrap();
    session.screenshot().unwrap().save("result.png").unwrap();
}
```

API: `connect()`, `launch()`, `screenshot()`, `click(x,y)`, `right_click(x,y)`, `type_text()`, `press_key()`, `wait_ready()`, `wait_for_pixel()`, `window_size()`, `close()`

**Aufwand**: ~300 Zeilen

### Umsetzungsreihenfolge

```
Phase 1: Compositor Stream-Window-Support                           (~2 Tage)
         (WindowType::Stream, Offscreen-SHM, DirtyNotification-Pipe,
          CMD_REGISTER_STREAM_PID, CMD_STREAM_WINDOW_READY)
    ↓
Phase 2a: anystream-Daemon Grundgeruest (TCP, LAUNCH, SCREENSHOT)  (~2 Tage)
    ↓
Phase 2b: Frame-Streaming (Dirty-Detection, zlib, notify_pipe)      (~1 Tag)
    ↓
Phase 3a: Host-Client CLI für Linux/macOS/Windows                   (~2 Tage)
Phase 3b: anyOS-native GUI-App apps/anystream/                      (~2 Tage)
    (3a und 3b koennen parallel entwickelt werden, teilen dasselbe Protokoll)
    ↓
Phase 4: anyos_testkit Crate                                        (~1 Tag)
```

### Hinweise zur Implementierung

- **Offscreen-SHM-Groesse**: w*h*4 Bytes (ARGB8888). Bei Resize: neuen SHM allokieren, SESSION_START erneut senden.
- **Mehrere Stream-Sessions**: Jede Session bekommt eigene notify_pipe + eigenen Offscreen-SHM. Compositor unterstuetzt N gleichzeitige Stream-Fenster.
- **QEMU Port-Forwarding**: `-netdev user,hostfwd=tcp::7722-:7722` in `scripts/run.sh` eintragen.
- **VNC-Koexistenz**: anystream laeuft auf Port 7722, vncd auf 5900 — keine Konflikte.
- **Authentifizierung**: Erstimplementierung ohne Auth. Spaeter Token-basiert (wie vncd-Passwort).
- **App-Sicht**: Die gestreamte App bemerkt nicht, dass sie im Stream-Modus laeuft — sie nutzt die normale Compositor-API unveraendert.
- **Localhost-Betrieb**: anystream funktioniert auch mit `127.0.0.1:7722` auf demselben anyOS-Rechner. anyOS hat ein Loopback-Interface (`lo`, 127.0.0.1/255.0.0.0). Anwendungsfaelle:
  - **Tests direkt auf anyOS**: `anystream-client --host 127.0.0.1:7722 launch /Applications/calc.app` ohne externen Host
  - **Fenster-im-Fenster**: `apps/anystream` verbindet sich per Localhost und zeigt eine gestreamte App im Canvas — auf demselben Rechner
  - **Sandboxed-Vorschau** (nach Offscreen-Framebuffer-Implementierung): App laeuft unsichtbar im Hintergrund, nur im Stream-Canvas sichtbar — kein Fenster am Desktop
  - **Automatisierte UI-Tests** mit `anyos-testkit` koennen direkt auf anyOS laufen ohne Netzwerk zu einem zweiten Rechner
