# Dock

The Dock holds pinned programs and every program with an open window. Right-click
an icon to open, hide or quit a program, or to keep it in the Dock. Drag icons to
change their order. **Settings → Dock** controls the screen edge, automatic hiding,
grouping, icon size and magnification.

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
- The pictures are taken when the cards open and do not update. Windows that draw
  directly to video memory show the program icon instead.

## For developers

| File | Responsibility |
|---|---|
| [`grouping.rs`](../system/compositor/dock/src/grouping.rs) | When slots join and split, `GROUP_FROM` |
| [`fan_layout.rs`](../system/compositor/dock/src/fan_layout.rs) | Places of the cards, arrow keys. No drawing |
| [`fan.rs`](../system/compositor/dock/src/fan.rs) | Window, input, animation and drawing of the cards |
| [`window_previews.rs`](../system/compositor/shared/src/window_previews.rs) | Exchange with the compositor, used by both sides |
| [`settings.rs`](../system/compositor/dock/src/settings.rs) | Settings, shared with the Settings app |

A slot (`DockItem`) stores its first window owner in `tid` and further ones in
`others`. Use `owners()` to reach all of them, as `tid` alone misses the rest of a
group. `regroup()` runs whenever an instance starts or ends and when the setting
changes.

The preference is `config/group_instances` in the user schema
`profile/dock_settings`, a boolean that defaults to `true`. After writing it, send
event `2` on the `dock` channel so that the Dock reads its settings again.

The pictures and titles come from the compositor through
[`CMD_WINDOW_PREVIEWS`](libcompositor-api.md#window-previews).

### Tests

```bash
rustc --test -Awarnings --edition=2021 tests/desktop_components.rs -o /tmp/desktop_components
/tmp/desktop_components
```

The tests cover joining and splitting, the layout on five screen sizes and all
three edges, arrow keys, picture scaling and a complete preview exchange. Input,
focus and drawing need a guest: start **Terminal** three times from Quick Search
(**Alt+R**) and click its icon.
