# Write a program with a window

You can also do this inside anyOS, without a checkout: open **anyOS Studio** and choose
**New Project → anyOS App**. See
[Create an app for anyOS](../applications.md#create-an-app-for-anyos). This page shows the
way in the source tree.

## 1. Create the files

```sh
mkdir -p apps/helloapp/src
cp apps/minesweeper/build.rs apps/helloapp/
sed 's/"minesweeper"/"helloapp"/' apps/minesweeper/Cargo.toml > apps/helloapp/Cargo.toml
```

`apps/helloapp/Info.conf`:

```ini
id=org.example.hello
name=Hello
exec=Hello
version=1.0
category=Utilities
capabilities=dll,event,thread,pipe,shm
```

`apps/helloapp/src/main.rs`:

```rust
#![no_std]
#![no_main]

use libanyui_client as ui;
use ui::Widget;

anyos_std::entry!(main);

fn main() {
    if !ui::init() {
        return;
    }
    let win = ui::Window::new("Hello", -1, -1, 360, 180);

    let label = ui::Label::new("Nobody has clicked yet.");
    label.set_position(24, 24);
    label.set_size(300, 24);
    win.add(&label);

    let button = ui::Button::new("Click me");
    button.set_position(24, 72);
    button.auto_size();
    win.add(&button);

    let mut clicks = 0;
    button.on_click(move |_| {
        clicks += 1;
        label.set_text(&anyos_std::format!("Clicks: {}", clicks));
    });

    win.on_close(|_| ui::quit());
    ui::run();
}
```

A file `Icon.ico` in the same folder becomes the icon.

## 2. Register it

In [`cmake/UserPrograms.cmake`](../../cmake/UserPrograms.cmake):

```cmake
add_app(helloapp ${CMAKE_SOURCE_DIR}/apps/helloapp "Hello")
```

## 3. Build and try it

Build as for a [command line program](Write-a-command-line-program.md#3-build-and-try-it).
**Hello** is in **Applications**.

## Layout and controls

- Add bars with `DOCK_TOP`, `DOCK_BOTTOM`, `DOCK_LEFT` or `DOCK_RIGHT` first and the
  content with `DOCK_FILL` last.
- Give a toolbar a size, otherwise it is invisible.
- Use the controls of the library instead of drawing your own. Show a state with a symbol
  and normal text, not with colored text.
- All controls: [anyui reference](../libanyui/anyui-api.md)

## Rights

`capabilities` in `Info.conf` lists what the program may do. If one is missing, the call
fails and the program may end. See [Capabilities](../applications.md#capabilities-reference).

## Pass it on

A signed package installs one program. See [Packages](../packages.md).
