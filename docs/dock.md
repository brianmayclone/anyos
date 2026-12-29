# Dock

The Dock holds pinned programs and every program with an open window. Right-click
an icon to open, hide or quit a program, or to keep it in the Dock. Drag icons to
change their order. **Settings → Dock** controls the screen edge, automatic hiding,
grouping, icon size and magnification.

## App launcher

The first icon opens the launcher, a panel with the programs from
`/Applications`. The Windows key opens and closes it too. The icon always stays
in front of the pinned programs and cannot be dragged.

Programs that are installed or removed while the panel is open appear or disappear
within a few seconds.

Start typing to search. The search covers the translated name, the original name
and the keywords of a program. Programs in a subfolder of `/Applications` form a
section of their own below the others.

| Input | Action |
|---|---|
| Arrow keys, Page Up, Page Down | Move between the programs |
| Enter, or a click | Start the program, or bring its window forward |
| Escape | Clear the search. With an empty search, close the launcher |
| Windows key, or a click elsewhere | Close the launcher |

To hide the icon, turn off **Settings → Dock → App launcher → Show in Dock**, or
right-click it and choose **Remove from Dock**. The Windows key keeps working.

## Starting programs

A program appears in the Dock as soon as it starts. Its icon hops until the first
window opens. This also covers Windows, Linux, Android and macOS programs, which
can load for several seconds, and it does not matter where you started them:
Finder, desktop, Dock, launcher, Quick Search, App Store or the `open` command.

- Pinned programs hop in their own place. Others get an icon at the end.
- A Windows program shows the icon and name stored in its file from the start.
- A macOS program shows the icon and name of its application, also if it was
  started in the Terminal or is not installed with MXE.
- If the program ends or crashes, its icon disappears at once. Pinned icons stay
  and lose their dot.
- To cancel a start that hangs, right-click the icon and choose **Quit**.
- A hidden Dock comes out for a moment if the start takes longer than a second.
- After two minutes without a window the Dock stops waiting.

Without animations the icon appears with its dot and does not hop. Programs that
you start by typing their command in the Terminal, such as `wxe setup.exe`, appear
with their first window.

## Several windows of one program

From three running instances on, a program uses a single icon. Three dots mark it,
and its name shows the number of instances. Two instances keep separate icons.

Click the icon to see one card per instance, with the window title and a small
picture of the window. Click a card to bring that window forward, even if it is
hidden or minimized.

| Input | Action |
|---|---|
| Arrow keys | Move between the cards |
| Enter or Space | Open the selected window |
| Escape, or a second click on the icon | Close the cards and return to the previous window |
| Click elsewhere | Close the cards |

The cards unfold from the icon and fold back when you close them or choose a
window. They appear at once if **Settings → Display → Animations** turns
animations off.

Up to eight cards rise from the icon as a fan. More instances, a low screen or a
Dock at the left or right edge use a grid.

The context menu of a group applies to all its instances: **Show Windows**,
**Hide** and **Quit All**.

To keep one icon per instance, turn off **Settings → Dock → Group instances**.
The change takes effect immediately and applies to the signed-in user.

### Limits

- The Dock counts running instances. Several windows of one process share an icon
  as before and appear as one card.
- Windows programs stay separate. They all run in the same host, `wxeui`, and the
  Dock cannot tell yet which of them belong together.
- Linux programs without an anyOS bundle are grouped by program name.
- Windows programs and Android apps are never grouped with each other.
- The pictures are taken when the cards open and do not update. Windows that draw
  directly to video memory show the program icon instead.

## For developers

| File | Responsibility |
|---|---|
| [`launcher.rs`](../system/compositor/dock/src/launcher.rs) | Window, input, animation and drawing of the launcher |
| [`caption.rs`](../system/compositor/dock/src/caption.rs) | Names on two lines, long words divided between syllables |
| [`launcher_layout.rs`](../system/compositor/dock/src/launcher_layout.rs) | Places of the programs, arrow keys, search order. No drawing |
| [`programs.rs`](../system/compositor/dock/src/programs.rs) | Reads programs and icons in a background thread |
| [`starts.rs`](../system/compositor/dock/src/starts.rs) | Slots between the start of a program and its first window |
| [`starting.rs`](../system/compositor/dock/src/starting.rs) | Hop, what was started, which slot shows it. No drawing |
| [`pe.rs`](../system/compositor/dock/src/pe.rs) | Icon and name from a Windows program file |
| [`program_start.rs`](../libs/libdesktop/src/program_start.rs) | Message about a start, used by all sides |
| [`grouping.rs`](../system/compositor/dock/src/grouping.rs) | When slots join and split, `GROUP_FROM` |
| [`fan_layout.rs`](../system/compositor/dock/src/fan_layout.rs) | Places of the cards, arrow keys. No drawing |
| [`fan.rs`](../system/compositor/dock/src/fan.rs) | Window, input, animation and drawing of the cards |
| [`window_previews.rs`](../libs/libdesktop/src/window_previews.rs) | Exchange with the compositor, used by both sides |
| [`libconf_schema::dock`](../libs/libconf_schema/src/dock.rs) | Settings, shared with the Settings app |

The launcher is a slot with the path `/System/compositor/launcher`. It is never
saved with the pinned programs. `place_launcher()` puts it in front or takes it
away, and `first_free()` is the first place where another icon may go.

The compositor sends a tap of the Windows key straight to the window of the Dock
as `EVENT_KEY_DOWN` with `KEY_LEFT_SUPER`. Combinations such as Super+L do not
count as a tap.

The list is read one second after the Dock starts and again on each opening.
Icons that are already loaded stay in memory.

The curved tip between a panel and its icon is part of the panel shape
(`Panel::pointer`), so border and shadow follow it. `margins()` limits the space
for the shadow at the screen edge. The desktop would otherwise move the window.

The session host starts all programs of the desktop (`process::launch_app`) and
reports each one to the Dock with `program_start::publish()`: thread, path and
command line. A program that spawns a runtime itself, like the App Store with
`axe`, publishes the message too and keeps the returned value until the start is
over. `starts::announced()` then gives a slot a `start`. The first window whose
owner descends from that thread takes the slot over in `adopt()`, whatever process
of the runtime it belongs to. Later windows of the same program get the same name
and icon.

A Windows program often sets a small icon for its window. The Dock keeps the
larger one from the file (`own_edge`), unless the window belongs to another program.

A slot (`DockItem`) stores its first window owner in `tid` and further ones in
`others`. Use `owners()` to reach all of them, as `tid` alone misses the rest of a
group. `regroup()` runs whenever an instance starts or ends and when the setting
changes.

The preferences are `config/launcher` and `config/group_instances` in the user
schema `profile/dock_settings`, booleans that default to `true`. After writing one, send
event `2` on the `dock` channel so that the Dock reads its settings again.

The pictures and titles come from the compositor through
[`CMD_WINDOW_PREVIEWS`](libcompositor-api.md#window-previews).

### Tests

```bash
rustc --test -Awarnings --edition=2021 --extern libpixel=build/ci-tests/rust/liblibpixel.rlib tests/desktop_components.rs -o /tmp/desktop_components
/tmp/desktop_components
```

The tests cover starts, Windows program files, joining and splitting, the layout on five screen sizes and all
three edges for the cards and the launcher, the search, the pointer, arrow keys, picture scaling and a complete preview exchange. Input,
focus and drawing need a guest: start **Terminal** three times from Quick Search
(**Alt+R**) and click its icon. For the launcher, press the Windows key.
