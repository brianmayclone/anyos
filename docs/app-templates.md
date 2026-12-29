# Program templates and common patterns

> Moved from `CLAUDE.md` on 2026-12-29 without changes to the text below. Parts may be out of date, check the source before relying on them.

## User Program Template (Rust CLI)

```rust
#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut args_buf = [0u8; 256];
    let raw = anyos_std::process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"");
    anyos_std::println!("Hello from anyOS!");
}
```

Cargo.toml:
```toml
[package]
name = "progname"
version = "0.1.0"
edition = "2021"

[dependencies]
anyos_std = { path = "../../libs/stdlib" }

[profile.dev]
panic = "abort"
opt-level = 2

[profile.release]
panic = "abort"
```

Register in `cmake/UserPrograms.cmake`:
```cmake
add_rust_user_program(progname)
```

## GUI App Template (anyui)

```rust
#![no_std]
#![no_main]

use anyos_std::{String, Vec};
use libanyui_client as anyui;

anyos_std::entry!(main);

struct AppState {
    // UI widget handles and app data
}

static mut APP: Option<AppState> = None;
fn app() -> &'static mut AppState { unsafe { APP.as_mut().unwrap() } }

fn main() {
    if !anyui::init() { return; }

    let win = anyui::Window::new("My App", -1, -1, 800, 500);

    // Toolbar (DOCK_TOP, must set size explicitly)
    let toolbar = anyui::Toolbar::new();
    toolbar.set_dock(anyui::DOCK_TOP);
    toolbar.set_size(800, 36);
    toolbar.set_color(0xFF252526);
    toolbar.set_padding(4, 4, 4, 4);
    let btn = toolbar.add_icon_button("Action");
    btn.set_size(80, 28);
    win.add(&toolbar);

    // Status bar (DOCK_BOTTOM, add before DOCK_FILL)
    let status = anyui::View::new();
    status.set_dock(anyui::DOCK_BOTTOM);
    status.set_size(800, 24);
    status.set_color(0xFF252525);
    win.add(&status);

    // Content area (DOCK_FILL, add last)
    let content = anyui::View::new();
    content.set_dock(anyui::DOCK_FILL);
    win.add(&content);

    // Initialize global state
    unsafe { APP = Some(AppState { /* ... */ }); }

    // Register callbacks
    btn.on_click(|_| { /* handle click */ });
    win.on_close(|_| { anyui::quit(); });

    anyui::run();
}
```

Cargo.toml:
```toml
[package]
name = "myapp"
version = "0.1.0"
edition = "2021"

[dependencies]
anyos_std = { path = "../../libs/stdlib" }
dynlink = { path = "../../libs/dynlink" }
libanyui_client = { path = "../../libs/libanyui_client" }

[profile.dev]
panic = "abort"
opt-level = 2

[profile.release]
panic = "abort"
```

Register in `cmake/UserPrograms.cmake`:
```cmake
add_app(myapp ${CMAKE_SOURCE_DIR}/apps/myapp "My App")
```

## Key Patterns

### Global State Singleton (used by all GUI apps)
```rust
static mut APP: Option<AppState> = None;
fn app() -> &'static mut AppState { unsafe { APP.as_mut().unwrap() } }
```

### File I/O
```rust
// Read file
let fd = anyos_std::fs::open(path, 0);
let mut buf = [0u8; 512];
let n = anyos_std::fs::read(fd, &mut buf);
anyos_std::fs::close(fd);

// Write file
anyos_std::fs::write_bytes(path, data).is_ok();

// Directory listing
let mut buf = [0u8; 64 * 128];
let count = anyos_std::fs::readdir(path, &mut buf);
// Each entry: [type:u8, name_len:u8, flags:u8, pad:u8, size:u32, name:56bytes]
```

### Mount / Unmount
```rust
// Mount exFAT partition
anyos_std::fs::mount("/mnt/usb", "2", 0);    // 0 = FAT/exFAT

// Mount SMB share
anyos_std::fs::mount("/mnt/share", "//10.0.0.1/docs", 5);  // 5 = SMB

// Unmount
anyos_std::fs::umount("/mnt/data");

// fs_type constants: 0=FAT/exFAT, 1=ISO9660, 4=NTFS, 5=SMB
```

CLI usage:
```
mount -t fat 2 /mnt/usb           # FAT/exFAT partition
mount -t smb //10.0.0.1/share /mnt/share
mount                              # List all mounts
umount /mnt/data                   # Unmount
```

### FileDialog
```rust
if let Some(path) = anyui::FileDialog::open_file() {
    // User selected a file
}
if let Some(path) = anyui::FileDialog::save_file("default.txt") {
    // User chose save location
}
```

### JSON Persistence
```rust
use anyos_std::json::Value;

// Parse
let val = Value::parse(json_str).unwrap();
let name = val["key"].as_str().unwrap_or("");     // Index operator returns Null if missing
let num = val["count"].as_i64().unwrap_or(0);
if let Some(arr) = val["items"].as_array() { /* iterate */ }

// Build
let mut obj = Value::new_object();
obj.set("key", "value".into());                    // .set() not .insert()
obj.set("num", (42i64).into());                    // .into() for type inference
let mut arr = Value::new_array();
arr.push(item);                                     // .push() for arrays
obj.set("items", arr);
let json = obj.to_json_string_pretty();
```

### Clipboard API
```rust
// Read clipboard
let mut buf = [0u8; 4096];
let len = anyui::clipboard_get(&mut buf);           // Returns 0 if empty
let text = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");

// Write clipboard
anyui::clipboard_set("text to copy");
```

### DataGrid with Per-Cell Colors
```rust
let grid = anyui::DataGrid::new(600, 400);
grid.set_columns(&[
    anyui::ColumnDef::new("Name").width(200),
    anyui::ColumnDef::new("Value").width(100).align(anyui::ALIGN_RIGHT).numeric(),
]);
grid.set_row_count(n as u32);
grid.set_data_raw(&data_buf);            // 0x1E=row sep, 0x1F=col sep
grid.set_cell_colors(&text_colors);       // Flat array: row * cols + col
grid.set_cell_bg_colors(&bg_colors);      // Same indexing
```

## Network Architecture

- **Loopback interface** (`lo` 127.0.0.1/255.0.0.0) defined in `/System/etc/network/interfaces`
- **Own-IP loopback**: Packets to the host's own configured IP are routed via loopback (not ARP)
- **FTP server** (`ftpd`): Config at `/System/etc/ftpd/ftpd.conf` and `/System/etc/ftpd/shares.conf`
  - PASV mode default, auto-creates share directories on startup
  - Loopback-aware: PASV reply uses 127.0.0.1 when client connects via loopback
- **Interface config**: `/System/etc/network/interfaces` parsed by `kernel/src/net/interfaces.rs`
  - Supports `static`, `dhcp`, and `loopback` methods
  - Auto-injects `lo` if not present in config file

## App Capabilities

GUI apps in `apps/` have an `Info.conf` that lists required capabilities. Missing capabilities cause crashes.
Common capabilities: `filesystem`, `network`, `display`, `dll`, `event`, `thread`, `pipe`, `shm`, `process`

Example (`apps/anyzilla/Info.conf`):
```
capabilities=filesystem,network,display,dll,event,thread,pipe,shm,process
```

**Important**: Apps using `Thread::spawn_with_stack()` or `process::kill()` need the `process` capability.
