# anyOS Service System

The anyOS service system provides a unified mechanism for managing background daemons, centralized logging, and log inspection. It consists of the following components:

| Component | Type | Source | Binary |
|-----------|------|--------|--------|
| **svc** | CLI tool | `system/svc/` | `/System/bin/svc` |
| **ami** | CLI tool | `bin/ami/` | `/System/bin/ami` |
| **logd** | System daemon | `system/daemons/logd/` | `/System/bin/logd` |
| **certd** | System daemon | `system/daemons/certd/` | `/System/bin/certd` |
| **crond** | System daemon | `system/daemons/crond/` | `/System/bin/crond` |
| **httpd** | System daemon | `system/daemons/httpd/` | `/System/bin/httpd` |
| **ftpd** | System daemon | `system/daemons/ftpd/` | `/System/bin/ftpd` |
| **vncd** | System daemon | `system/daemons/vncd/` | `/System/bin/vncd` |
| **vdagent** | System daemon | `system/daemons/vdagent/` | `/System/bin/vdagent` |
| **amid** | System daemon | `system/daemons/amid/` | `/System/bin/amid` |
| **fontd** | System daemon | `system/daemons/fontd/` | `/System/fontd` |
| **Event Viewer** | GUI application | `system/utilities/eventviewer/` | `/Applications/Event Viewer.app` |
| **AMI Console** | GUI application | `system/utilities/amiconsole/` | `/Applications/Management/AMI Console.app` |

### Managed Services

The following services are configured in `/System/etc/svc/` and started at boot via `svc start-all`:

| Service | Description |
|---------|-------------|
| **logd** | Centralized logging daemon (collects app + kernel messages) |
| **certd** | Loads missing certificates and lists of revoked ones for `libtls`, see `docs/certificates.md` |
| **crond** | Cron job scheduler (periodic task execution) |
| **httpd** | HTTP web server |
| **ftpd** | FTP server (PASV mode, config at `/System/etc/ftpd/`) |
| **vncd** | VNC server (remote desktop) |
| **vdagent** | SPICE guest agent (clipboard / host integration) |
| **networkd** | Network configuration daemon (DHCP/static apply, link monitoring) |
| **domain-sync** | Refresh supported interactive AD logon rights on enrolled machines |
| **dnsd** | DNS resolver daemon (cache, hosts integration, stats/reload IPC) |
| **ntpd** | Sets the clock by a time server, see below |
| **keyringd** | Keyring of each user |
| **contactsd** | Address book of each user, see [Contacts](contacts.md) |
| **spoold** | Print jobs |
| **rdpd** | Remote desktop with RDP |
| **lxed** | Decides who may use or change the Linux environment, see [LXE](lxe/architecture.md) |

### Time server and hardware clock

`ntpd` asks `pool.ntp.org` after the start and then once an hour. As long as nobody answers it tries
again after 5, 10, 20 and 40 seconds, then about once a minute. The
switch "Automatic time" in Settings, General, writes `/System/settings/network-time.conf`. Differences of up to two
seconds stay, larger ones are corrected in one step. Times since boot never change.

The kernel works in UTC. Windows keeps local time in the hardware clock. If the first answer shows that the clock is off
by just the offset of the time zone, in winter or summer time, `ntpd` remembers this in
`/System/settings/hardware-clock.conf` (quarters of an hour ahead of UTC) and leaves the hardware clock as it is. At the
next start it applies the value before it uses the network. anyOS does not change such a clock for summer time: the other
system does, and `ntpd` notices the new difference. As long as nobody has chosen a time zone, any full hour counts as
local time. The rules are in `system/daemons/ntpd/src/hardware.rs`, the test is `tests/hardware_clock.rs`.

### System Daemons (non-svc)

These daemons are started directly by the compositor, sessionhost, or init — not managed by `svc`.

**Compositor core services** — launched by the compositor at startup (before login):

| Daemon | Binary | Description |
|--------|--------|-------------|
| **fontd** | `/System/fontd` | Font server — loads TTF fonts into SHM on demand, shared across all processes. Compositor waits for `EVT_FONTD_READY` (0x6000) before initializing libfont. See `docs/libfont-api.md` for protocol details. |
| **amid** | `/System/bin/amid` | Anywhere Management Interface daemon — shared runtime state store with `LIST`/`WATCH`-style IPC. Spawned early by the kernel before the compositor so core services can register immediately. |
| **confd** | `/System/bin/confd` | Registry with the settings of the system. Spawned by the kernel right after amid |
| **displayd** | `/System/displayd` | Arrangement of several monitors. Spawned by the compositor |

**Compositor login services** — launched before the login screen. The list is in the registry under `login/programs_blob` of the compositor:

| Daemon | Binary | Description |
|--------|--------|-------------|
| **inputmon** | `/System/inputmon` | Input device monitoring (keyboard layout ready at login) |

**Compositor autostart** — launched after successful login. notifyd, netmon, btmon and audiomon are in the registry under `autostart/programs_blob` of the compositor, the others always start:

| Daemon | Binary | Description |
|--------|--------|-------------|
| **sessionhost** | `/System/Sessionhost` | App launcher — handles .app spawn requests from Dock/Finder, launches crash dialog on app crashes |
| **notifyd** | `/System/notifyd` | Notification daemon — renders iOS-style notification banners (top-right, always-on-top) |
| **netmon** | `/System/netmon` | Network monitoring |
| **btmon** | `/System/btmon` | Bluetooth menu with adapter status and user-initiated classic discovery |
| **audiomon** | `/System/audiomon` | Volume in the menu bar. Asks before a program [records](capture.md) and shows that it does |
| **storekeeper** | `/System/storekeeper` | Keeps the catalogs of the App Store and installed Android apps current, see [App Store](app-store.md#android-apps-stay-current). Each source is one entry in `system/compositor/storekeeper/src/source.rs` |
| **searchd** | `/System/bin/searchd` | Keeps the index for the search for files, with the rights of the user |
| **axe keep** | `/System/bin/axe` | Runs the services that all Android apps share, and starts a closed app when a message for it arrives. After signing in it ends at once unless the user allowed messages. See [AXE](axe/README.md) |

**Compositor-spawned** — launched directly by the compositor:

| Daemon | Binary | Description |
|--------|--------|-------------|
| **login** | `/System/login` | Login manager (spawned by compositor at startup, destroyed after authentication) |
| **dock** | `/System/compositor/dock` | Desktop dock (spawned after login succeeds) |
| **desktopd** | `/System/Desktop` | Icons on the desktop (spawned together with the dock) |

**Sessionhost-spawned** — launched on demand by sessionhost:

| Daemon | Binary | Description |
|--------|--------|-------------|
| **crashdialog** | `/System/crashdialog` | Crash report dialog (spawned when an app crashes) |
| **permdialog** | `/System/permdialog` | Permission dialog (spawned when an app needs elevated capabilities) |
| **certdialog** | `/System/certdialog` | Asks whether a server may be trusted whose certificate was refused. Opened by `libtls::ask`, and by Settings for an own certificate authority; the decision is stored in the keyring of the user and listed under Settings → Certificates |

**Kernel-spawned** — launched on demand by the kernel:

| Daemon | Binary | Description |
|--------|--------|-------------|
| **graphics-service** | `/System/bin/graphics-service` | Vulkan on the processor for programs without a card that offers it. Starts with the first program that asks and ends after two minutes without one, see [Graphics interface](graphics-api.md#start-and-end) |

**Manually started** — not auto-started at boot:

| Daemon | Binary | Description |
|--------|--------|-------------|
| **wifimon** | `/System/wifimon` | WiFi tray icon — macOS-style WiFi status/scanning menu in the menu bar |

---

## Table of Contents

- [Service Manager (svc)](#service-manager-svc)
  - [Commands](#commands)
  - [Service Configuration](#service-configuration)
  - [Dependencies](#dependencies)
  - [Thread Detection](#thread-detection)
  - [Boot Integration](#boot-integration)
- [Logging Daemon (logd)](#logging-daemon-logd)
  - [Architecture](#architecture)
  - [Configuration](#logd-configuration)
  - [Log Format](#log-format)
  - [Log Rotation](#log-rotation)
  - [Kernel Messages](#kernel-messages)
- [Logging API (anyos_std::log)](#logging-api-anyos_stdlog)
  - [Macros](#macros)
  - [Wire Protocol](#wire-protocol)
  - [Source Detection](#source-detection)
  - [Lazy Pipe Initialization](#lazy-pipe-initialization)
- [Event Viewer](#event-viewer)
  - [UI Layout](#ui-layout)
  - [Filtering](#filtering)
  - [Auto-Refresh](#auto-refresh)

---

## Service Manager (svc)

The `svc` command manages system services defined by configuration files in `/System/etc/svc/`. It detects running services by querying the kernel thread list (not PID files), and for AMI-aware daemons it also waits for an explicit readiness signal before considering startup successful.

**Note —** `svc` calls `detach()` (syscall 314) on every spawned service. This ensures services survive `svc`'s own exit. Without detach, the kernel's cascade-kill mechanism would terminate all services when `svc start-all` returns. The `detach()` syscall sets the child's `parent_tid` to 0, making it a root process exempt from cascade-kill.

**Source:** `system/svc/src/main.rs`

### Commands

```
svc <command> [service] [args...]
```

| Command | Description |
|---------|-------------|
| `svc start <name> [args]` | Start a service (with optional extra arguments) |
| `svc stop <name>` | Stop a running service (sends SIGKILL) |
| `svc status <name>` | Check if a service is running (prints TID) |
| `svc restart <name> [args]` | Stop then start a service |
| `svc list` | List all configured services with status |
| `svc start-all` | Start all configured services that are not already running |

#### Example Output

```
$ svc list
SERVICE          STATUS   EXEC
-------          ------   ----
crond            running  /System/bin/crond
ftpd             stopped  /System/bin/ftpd
httpd            stopped  /System/bin/httpd
logd             running  /System/bin/logd
vncd             stopped  /System/bin/vncd

$ svc start ftpd
ftpd: started (TID 42)

$ svc status ftpd
ftpd: running (TID 42)
```

### Service Configuration

Each service is defined by a plain-text configuration file in `/System/etc/svc/`. The filename is the service name.

**Sysroot source path:** `sysroot/System/etc/svc/`

#### File Format

```
exec=<path to binary>
args=<optional command-line arguments>
depends=<comma-separated list of hard dependency service names>
wants=<comma-separated list of soft dependency service names>
after=<comma-separated list of ordering-only predecessors>
startup_timeout_ms=<optional readiness timeout via AMI>
```

All keys are optional except `exec`. If `exec` is missing or empty, the config file is considered invalid and the service is skipped.

If `startup_timeout_ms` is non-zero, `svc` waits for the daemon to publish `svc.<name>.ready=true` or `svc.<name>.state=ready` via AMI. If the daemon reports `state=failed` or the timeout expires first, startup fails and hard dependents are not started.

#### Example Configurations

**`/System/etc/svc/logd`**
```
exec=/System/bin/logd
args=
```

**`/System/etc/svc/crond`**
```
exec=/System/bin/crond
args=
```

**`/System/etc/svc/httpd`**
```
exec=/System/bin/httpd
args=
```

**`/System/etc/svc/ftpd`**
```
exec=/System/bin/ftpd
args=
```

**`/System/etc/svc/vncd`**
```
exec=/System/bin/vncd
args=
```

**Service with dependencies (example):**
```
exec=/System/bin/webapp
args=--port 8080
depends=logd,networkd
startup_timeout_ms=5000
```

### Starting a service and accepting connections

`services/<name>/config/enabled` belongs to `svc`: it says whether the service is
started automatically. `ftpd` and `vncd` keep a separate value,
`services/<name>/config/accept_connections`. While it is off the daemon runs but
opens no port. FTP Settings and VNC Settings change this value; allowing access
there also turns on the automatic start and starts the daemon if necessary.

### Off after installation

`ftpd`, `httpd` and `vncd` are not started until someone turns them on in FTP Settings, Web Manager or VNC Settings, or
with `svc enable <name>` and `svc start <name>`. `ftpd` and `vncd` then still refuse connections until access is allowed
in their settings. Starting the web server in Web Manager also turns on its automatic start, stopping it turns that off.
FTP starts without anonymous sign-in and keeps users inside their share. VNC has no preset password: without
one `vncd` opens no port. `tests/network_services.py` checks these defaults. Stored settings of an existing
installation stay as they are, except for the former preset VNC password, which no longer counts.

### Older settings

Until schema version 2 both meanings shared `enabled`. On an update the old value
is copied once to `accept_connections`. `httpd` has a switch per site, and `rdpd`
keeps its own setting under `rdpd/`.

### Dependencies

Services can declare three kinds of graph edges:

1. `depends=` — hard dependency. `svc` starts it first and aborts the current service if it cannot be started.
2. `wants=` — soft dependency. `svc` tries to start it first, but the current service may still start if the wanted service fails.
3. `after=` — ordering-only edge. `svc` does not auto-start the referenced service just because of `after=`, but when both are part of the start set it ensures the referenced service is ordered first.

`svc start-all` builds a dependency graph across all configured services and topologically orders the start sequence. `svc start <name>` recursively walks that service's hard and soft dependencies before spawning the target service.

For services with `startup_timeout_ms > 0`, dependency resolution waits for AMI readiness, not just for the thread to exist. This allows daemons such as `networkd` and `dnsd` to declare real startup dependencies.

### Cycles

`svc` detects circular references in the dependency graph.

It does **not** fail the whole boot sequence immediately. Instead, it logs the cycle and ignores the currently encountered back-edge so the rest of the graph can still start. This is intentionally the least-destructive behavior:

1. detect the cycle
2. break only the recursive back-edge that caused the loop
3. continue starting the remaining services

This means a cycle such as `A depends=B` and `B depends=A` will still allow both daemons to come up, rather than stalling the whole service manager.

### Service Lifecycle via AMI

AMI-aware daemons should use `libsvc`, which is a thin lifecycle wrapper built on `libami`.

`libsvc` publishes a standard namespace:

- `svc.<name>.state`
- `svc.<name>.ready`
- `svc.<name>.error`
- `svc.<name>.tid`
- `svc.<name>.started_at`
- optional health/details such as `svc.<name>.health`

Typical lifecycle:

1. `notify_starting()`
2. `notify_ready()` when the service is operational
3. `notify_failed(reason)` if startup cannot complete
4. `notify_stopping()` during shutdown

The following daemons already publish lifecycle state through `libsvc`:

- `logd`
- `crond`
- `httpd`
- `ftpd`
- `vncd`
- `vdagent`
- `networkd`
- `dnsd`
- `domain-sync`

### Thread Detection

Unlike traditional init systems that use PID files, `svc` queries the kernel's live thread list via the `sysinfo` syscall (command 1). Each 80-byte thread entry includes the following fields.

| Offset | Size | Field |
|--------|------|-------|
| 0 | 4 | TID (u32 LE) |
| 5 | 1 | State (0=ready, 1=running, 2=blocked, 3=dead, 4=stopped) |
| 8 | 23 | Thread name (null-terminated) |

The kernel assigns the thread name from the binary filename (e.g., `/System/bin/ftpd` becomes `ftpd`). A service is considered **running** if any non-terminated thread (state 0, 1, or 2) matches the service name.

This approach is crash-safe: if a service crashes, there is no stale PID file to clean up. The next `svc status` call will correctly report it as stopped.

### Bounded logd recovery

When root starts the enabled, stock `/System/bin/logd` using `svc`, a
detached supervisor waits for its exact TID. Custom binaries, arguments
and dependency overrides bypass automatic recovery. Other services retain
their existing startup policies. A restart is attempted after 1, 2 and
4 seconds. The retry budget resets after 60 seconds of continuous
operation following a verified startup. A manual `svc start logd` can
rearm the supervisor after exhaustion.

`svc status logd` also prints the latest recovery state. AMI exposes
`svc.logd.recovery`, `svc.logd.supervisor_tid` and the raw exit status
`svc.logd.last_exit`. The monitor checks daemon readiness, process
identity and a new log pipe. A live daemon that misses the initial
readiness timeout is reported as `unready` and left running. A missing
registry, unavailable AMI or ambiguous process list inhibits automatic
relaunch. Use `svc stop logd` for an intentional stop. This cancels
pending retries before terminating the process.

Run the deterministic policy and pipe tests with the following commands.

```sh
rustc --edition 2021 --test tests/service_recovery.rs -o /tmp/service_recovery
/tmp/service_recovery
```

In a disposable anyOS guest, inspect `svc status logd`, use
`killall logd` once to simulate an unexpected exit, and check that
`svc status logd` shows a new TID and `monitoring attempts=1`.
After `svc stop logd`, wait five seconds and check for `manual-stop`.
Use `svc start logd` to restore logging.

### Boot Integration

Services are started at boot by `init`, which launches `svc start-all --boot`. The sign-in screen appears while they start. With `--boot`, `svc` then also gets the parts for Windows and Android programs ready.

When `svc start-all` runs, it:
1. Reads all service config files from `/System/etc/svc/`
2. Skips services that are already running
3. Resolves and starts dependencies
4. Starts each remaining service
5. Reports how many services were started vs. already running

---

## Logging Daemon (logd)

The `logd` daemon is a central logging service that collects messages from two sources and writes timestamped, structured log entries to disk with automatic rotation.

**Source:** `system/daemons/logd/src/main.rs`
**Binary:** `/System/bin/logd`
**Config:** `/System/etc/logd.conf`
**Log output:** `/System/logs/system.log`

### Architecture

```
+------------------+       +------------------+
| Application      |       | Kernel           |
| anyos_std::log   |       | serial_println!  |
|   log_info!(...)  |       |   dmesg buffer   |
+--------+---------+       +--------+---------+
         |                          |
    pipe_write("log")         sys::dmesg()
         |                          |
         v                          v
+--------+------- logd -------------+---------+
|                                             |
|  Pipe Reader          Dmesg Tracker         |
|  (poll pipe_read)     (poll new offsets)     |
|         |                    |              |
|         +-------> LogWriter <+              |
|                   (buffer + flush)          |
|                      |                      |
+----------------------|----------------------+
                       v
             /System/logs/system.log
             /System/logs/system.log.1
             /System/logs/system.log.2
             ...
```

**Data flow:**
1. **Application messages** arrive via the named pipe `"log"`. Apps write using the `anyos_std::log` macros. Format: `LEVEL|source|message\n`
2. **Kernel messages** are polled from the dmesg ring buffer. A `DmesgTracker` records the last-read offset and only processes new bytes.
3. Both sources are timestamped and written to an in-memory buffer.
4. The buffer is flushed to disk periodically (default: every 5 seconds) or when it exceeds 4 KiB.

### logd Configuration

**Path:** `/System/etc/logd.conf`

| Key | Default | Description |
|-----|---------|-------------|
| `log_dir` | `/System/logs` | Directory for log files (created automatically) |
| `max_size` | `1048576` (1 MiB) | Maximum size of `system.log` before rotation |
| `max_files` | `4` | Number of rotated files to keep |
| `kernel` | `true` | Enable kernel dmesg polling |
| `flush_interval` | `5000` | Milliseconds between disk flushes |

**Example `/System/etc/logd.conf`:**
```
log_dir=/System/logs
max_size=1048576
max_files=4
kernel=true
flush_interval=5000
```

### Log Format

All log entries use a consistent format:

```
[YYYY-MM-DD HH:MM:SS] LEVEL source: message
```

**Timestamp:** Real-time clock (RTC) via `sys::time()`. Persists across reboots.

**Level field** (padded to 5 characters):

| Level | Description | Color (ARGB) |
|-------|-------------|--------------|
| `INFO` | Informational message | `0xFF58D68D` (green) |
| `WARN` | Warning | `0xFFFFAA00` (orange) |
| `ERROR` | Error condition | `0xFFFF4444` (red) |
| `DEBUG` | Debug/diagnostic | `0xFF969696` (grey) |
| `KERN` | Kernel message (from dmesg) | `0xFF5DADE2` (blue) |

**Examples:**
```
[2026-02-22 20:03:12] INFO  logd: logging daemon started
[2026-02-22 20:03:12] INFO  ftpd: listening on port 21
[2026-02-22 20:03:15] KERN  E1000: link up 1000 Mbps
[2026-02-22 20:04:01] WARN  webapp: connection pool 80% full
[2026-02-22 20:04:02] ERROR webapp: database connection timeout
```

### Log Rotation

When `system.log` exceeds `max_size`, logd rotates files:

1. Delete `system.log.<max_files-1>` (oldest)
2. Rename `system.log.<N-1>` to `system.log.<N>` (shift existing)
3. Rename `system.log` to `system.log.1`
4. Reset `current_size` to 0 (new `system.log` starts empty)

If `max_files=1`, the file is truncated instead of rotated.

### Kernel Messages

When `kernel=true`, logd polls the dmesg ring buffer using `sys::dmesg()`:

- **Baseline**: On startup, reads the current dmesg buffer and records the offset. Boot messages are NOT re-logged (they are already visible via the `dmesg` command).
- **Polling**: Each loop iteration reads dmesg and compares against `last_offset`. Only new bytes are processed.
- **Wrap detection**: If the new offset is less than `last_offset`, the ring buffer has wrapped. All current data is treated as new.

Each kernel message line is prefixed with `KERN` level.

---

## Logging API (anyos_std::log)

The standard library provides a zero-configuration logging API that sends structured messages to `logd` via the named pipe.

**Source:** `libs/stdlib/src/log.rs`

### Macros

```rust
use anyos_std::*;

// Informational message
log_info!("server started on port {}", port);

// Warning
log_warn!("connection pool {}% full", usage);

// Error
log_error!("failed to open {}: {}", path, err);

// Debug (verbose diagnostics)
log_debug!("packet received: {} bytes", len);
```

All macros use `format_args!()` internally, which means:
- **Zero heap allocation** for the format string
- Full `core::fmt` formatting support (`{}`, `{:?}`, `{:#x}`, etc.)
- Message is built in a 512-byte stack buffer

### Wire Protocol

Messages are sent over the named pipe `"log"` in this format:

```
LEVEL|source|message\n
```

| Field | Description |
|-------|-------------|
| `LEVEL` | One of `INFO`, `WARN`, `ERROR`, `DEBUG` |
| `source` | Program name derived from argv[0] (see below) |
| `message` | Free-form text (max ~460 bytes per message) |

**Pipe delimiter:** `|` (0x7C)
**Line terminator:** `\n` (0x0A)

### Source Detection

The source name is automatically derived from the program's argv[0]:

1. Read raw args via `process::getargs()`
2. Find end of argv[0] (first space or end of string)
3. Extract filename after last `/`
4. Truncate to 31 characters

Example: `/System/bin/httpd` becomes `httpd`.

### Lazy Pipe Initialization

The first log call opens the named pipe and caches its ID. An absent
daemon leaves the cache empty so later calls can discover it. When a
restarted logger replaces the endpoint, a write to the obsolete ID
returns `u32::MAX`. The client invalidates this exact cached ID and
retries the atomic record once on the new pipe. A full pipe returns
zero and the client drops the record without blocking or retransmission.
Records buffered in a dead daemon or its old endpoint can be lost.

---

## Event Viewer

The Event Viewer is a GUI application modeled after the Windows Event Viewer (Ereignisanzeige). It reads log files produced by `logd` and displays them in a sortable, filterable table with a detail pane.

**Source:** `system/utilities/eventviewer/src/main.rs`
**Binary:** `/Applications/Event Viewer.app`
**UI Framework:** libanyui (not uisys)

### UI Layout

```
+----------------------------------------------------------+
| [Refresh]  | Level: [All|Error|Warn|Info|Kern|Debug] | Q  |  <- Toolbar (36px)
+----------------------------------------------------------+
| Time          | Level | Source     | Message              |  <- DataGrid header
|---------------|-------|-----------|----------------------|
| [00:03:12.456]| INFO  | logd      | logging daemon sta.. |  <- DataGrid rows
| [00:03:12.510]| INFO  | ftpd      | listening on port 21 |     (DOCK_FILL)
| [00:03:15.023]| KERN  | E1000     | link up 1000 Mbps    |
| [00:04:01.789]| WARN  | webapp    | connection pool 80.. |
| [00:04:02.001]| ERROR | webapp    | database connection. |
+----------------------------------------------------------+
| Details                                                   |  <- Detail pane
| [00:04:02.001] ERROR webapp: database connection timeout  |     (100px, monospace)
+----------------------------------------------------------+
| 5 events                                                  |  <- Status bar (24px)
+----------------------------------------------------------+
```

**Window:** 800 x 520 pixels, dark theme (0xFF1E1E1E background)

**Controls used:**
- `Toolbar` — top bar with Refresh button, level filter, search field
- `SegmentedControl` — level filter tabs (All, Error, Warn, Info, Kern, Debug)
- `SearchField` — full-text search with per-keystroke filtering
- `DataGrid` — main log table (monospace font, 20px row height, color-coded level column)
- `Divider` — separator between grid and detail pane
- `Label` — detail view (monospace), status bar
- `View` — container for detail pane and status bar

### Filtering

The Event Viewer supports two simultaneous filter dimensions:

**Level filter** (via SegmentedControl):
| Index | Filter | Shows |
|-------|--------|-------|
| 0 | All | All entries |
| 1 | Error | `ERROR` entries only |
| 2 | Warn | `WARN` entries only |
| 3 | Info | `INFO` entries only |
| 4 | Kern | `KERN` entries only |
| 5 | Debug | `DEBUG` entries only |

**Text search** (via SearchField):
- Case-insensitive substring match
- Searches across source, message, and level fields
- Filters in real-time on each keystroke

Both filters are combined (AND logic). The status bar shows `"X of Y events"` when filters are active.

### Auto-Refresh

The Event Viewer automatically reloads log files every **10 seconds** via `ui::set_timer()`. Manual refresh is available via the Refresh button.

**Log files read:**
1. `/System/logs/system.log` (current)
2. `/System/logs/system.log.1` through `.8` (rotated, stops at first missing file)

Entries are displayed newest-first. Clicking a row shows the full entry in the detail pane.

### Color Coding

The Level column uses color-coded text:

| Level | Color | Hex |
|-------|-------|-----|
| ERROR | Red | `#FF4444` |
| WARN | Orange | `#FFAA00` |
| INFO | Green | `#58D68D` |
| KERN | Blue | `#5DADE2` |
| DEBUG | Grey | `#969696` |

---

## Adding a New Service

To add a new managed service:

1. **Create the service** in `system/daemons/<name>/`, as a Rust program without a window

2. **Create the service config** at `sysroot/System/etc/svc/<name>`:
   ```
   exec=/System/bin/<name>
   args=
   depends=
   ```

3. **Add to build system** — `cmake/UserPrograms.cmake`:
   ```cmake
   add_rust_user_program(<name>)
   ```
   Also add the folder to `members` in the `Cargo.toml` at the top.

4. The service will be started automatically at boot by `svc start-all`.

## Sending Log Messages from Applications

Any user program can send structured log messages:

```rust
#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    anyos_std::log_info!("application started");

    // ... application logic ...

    if let Err(e) = do_something() {
        anyos_std::log_error!("operation failed: {}", e);
    }

    anyos_std::log_info!("shutting down gracefully");
}
```

Messages appear in `/System/logs/system.log` and the Event Viewer within the configured flush interval (default 5 seconds).

## Domain policy refresh

`domain-sync` starts after the network and DNS services. Readiness reports
that the process has started. It does not delay local sign-in while waiting
for the domain controller. A joined machine attempts a refresh at boot and
every 90–120 minutes thereafter. Failures retry after 1, 2, 4, 8 and then
15 minutes. A change to the machine record's size or modification time
wakes the timer within 30 seconds.

An administrator can run `/System/bin/domain-sync --once` to request an
immediate refresh. No arguments carry credentials. The command returns 1
on failure and 0 for a successful refresh or an unconfigured machine.
AMI reports `svc.domain-sync.health` as `current`, `unconfigured`,
`refresh-failed` or `update-failed`. A successful refresh also records
`svc.domain-sync.last_success` in RTC time and
`svc.domain-sync.profiles_changed` for the current boot.

Only active AD profiles matching the DNS suffix, NetBIOS domain, controller
and certificate pin take part. Each explicitly defined console right replaces
its previous assignment, including an explicit empty list. Omitted rights
and logon hours stay unchanged. Local accounts, LDAP accounts and disabled
profiles remain outside the update. An empty or unresolved policy selection
leaves the previous rights in place.

During a batch update the kernel writes the inactive profile generation
(`UID.conf` or `UID.policy.conf`) for every changed account before replacing
the password database once. Its recorded digest identifies the active
generation. Use Settings to edit the active profile. See
[directory login](directory-login.md) for scope and recovery.
