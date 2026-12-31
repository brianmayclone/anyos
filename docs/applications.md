# anyOS Applications Reference

This guide covers selected native apps. Open **Applications** in Finder to
see the apps installed on your system. The [App Store](app-store.md) also
adds launchers for Linux desktop apps to the same folder.

Native bundles in `/Applications/<AppName>.app/` contain an executable,
`Info.conf`, an icon and optional resources. Check each app’s
[manifest in the source tree](../apps/) for its current permissions.

## Categories

| Category | Apps |
|---|---|
| **System** | Installer, Keyboard, Runner, Settings, Updater, App Store, FTP Settings, VNC Settings |
| **Utilities** | Activity Monitor, Calculator, Clipboard Manager, Clock, Font Viewer, Icon Browser, Notifications, Web Manager |
| **Productivity** | [Assistant](ai-inferenz.md), [Contacts](contacts.md#implementierungsstand), [anyCal](anycal.md), Notepad, Texts, [anyPage](anypage.md), PDF Editor, Diff, Markdown Viewer |
| **Internet** | Surf (Browser), anyMail, anyzilla (FTP) |
| **Graphics** | Paint, Image Viewer |
| **Development** | anyOS Studio, anyUI Demo, GL Demo |
| **Games** | Minesweeper, Solitaire, Sudoku, Forger |
| **Media** | Video Player |
| **Benchmark** | anyBench |
| **Diagnostics** | Diagnostics, [Event Viewer](services.md#event-viewer), Screenshot |
| **Virtualization** | [AVM](avm-control-center.md) |

---

## Application Details

### anyBench
**System benchmark suite**

| | |
|---|---|
| ID | `com.anyos.anybench` |
| Category | Utilities |
| Capabilities | filesystem, dll, event, thread, pipe, shm, system, process |

Comprehensive benchmark tool testing:
- **CPU**: Integer arithmetic, floating-point, memory bandwidth, matrix multiplication, crypto (SHA-256), sorting algorithms
- **GPU**: Fill rate, pixel throughput, line drawing, alpha blending
- **3D**: Rendering performance

Results are displayed in a DataGrid with scores and comparisons.

---

### anyOS Studio
**Integrated Development Environment**

| | |
|---|---|
| ID | `com.anyos.code` |
| Bundle name | anyOS Studio |
| Category | System |
| Capabilities | all |
| Special | `working_dir=bundle` |

The editor includes the following tools.
- Syntax-highlighted code editor with line numbers
- File manager sidebar with tree view
- Git integration panel (status, diff, commit)
- Toolbar with build/run actions
- Status bar (line, column, encoding, language)
- Find/replace with regex support
- Multiple file tabs

#### Open a project

Use **Open Folder** to discover a workspace or **Open Project** to select a
specific manifest. For example, if a folder contains both `Cargo.toml` and
`demo.csproj`, select `demo.csproj` to open the C# project. anyOS Studio remembers
the selected manifest when you reopen the project.

The [start page](../assets/screenshots/anyos-studio-home.png) lists installed tools by environment.
Choose **Show missing** to see additional tools for that environment. Detection reads files
without starting the tool or installing dependencies. Press **F7** to build
or **F5** to run the selected target. Check **Output** for the result.
**Shift+F5** stops the running task.

| Workspace | Tool selection |
|---|---|
| Native anyOS folder | Native tools, including ccargo for Cargo projects |
| LXE folder | Cargo and rustc, CMake and Make, GCC or G++, Node.js and npm |
| WXE `.csproj`, `.sln` or `.slnx` | .NET SDK for builds. Select a `.csproj` to run a project. |

For an LXE build, open a writable project under `/System/var/lxe/rootfs/`.
Keep the path short and free of spaces. A native `/Users/Shared` folder
is outside that filesystem. For a Windows build, open a project under
`/System/var/wxe/drive_c/`. anyOS Studio looks for the SDK in
`C:\Program Files\dotnet\sdk`. A runtime alone cannot build projects.

These workflows ran from the editor in an x86-64 anyOS guest with the
corresponding LXE packages installed.

| Open | Required tools for the example | Verified action |
|---|---|---|
| `Cargo.toml` | `cargo`, `rustc`, GCC and `libc6-dev` | Build and run a Rust binary without external crates |
| `Makefile` | Make, `g++` and `libc6-dev` | Compile and link a C++ program, then run its `run` target |
| `package.json` | `nodejs` | Launch `index.js` with Node.js |

#### Create an app for anyOS

Choose **New Project** and **anyOS App**. The project is written to the Linux
home folder because LXE builds it. anyOS Studio offers to install Rust, Make, GDB
and Git if they are missing.

| File | Content |
|---|---|
| `src/main.rs` | opens the window |
| `src/ui/main_form/MainForm.Designer` | the form. Double-click a control to write what it does, see `docs/anycode-designer.md` |
| `src/ui/main_form/events.rs` | your code for the controls. `ui` gives access to all of them |
| `Info.conf` | name, version and capabilities of the app |
| `Makefile` | builds `build/NAME.app`. The first build loads the anyOS libraries into `sdk` |

The libraries come from the published anyOS sources and match the running
system. The first build therefore needs a network connection.

**Run** starts the app with the capabilities of anyOS Studio. Those listed in
`Info.conf` apply when the app is opened as a bundle. Open it once from Files
to find out whether one is missing.

#### Choose a .NET target

When a Windows workspace has multiple projects, open **Choose .NET target**
in the toolbar. Select a solution to build the group or choose a specific
`.csproj` to run. The list includes local subprojects referenced by
`.sln` and `.slnx` files. For example, choose `src/Gui/Gui.csproj` to work
on the desktop client instead of its test project.

The editor restores that choice when you reopen the workspace. Project
selection works without an SDK. Building and running a project with the
Windows .NET SDK in WXE still needs verification.

---

### anyMail
**Email client**

| | |
|---|---|
| ID | `com.anyos.anymail` |
| Category | Internet |
| Capabilities | filesystem, network, display, dll, event, thread, pipe, shm, process |

anyMail handles multiple accounts in one window.
- **Protocols**: IMAP4rev1, POP3, SMTP with TLS/STARTTLS
- **Features**: Folder tree, message list grid, HTML message view, attachments
- **Contacts**: Address book with autocomplete in To/CC/BCC fields
- **Accounts**: Multi-account support, import/export

---

### anyzilla
**FTP client**

| | |
|---|---|
| ID | `com.anyos.anyzilla` |
| Category | Internet |
| Capabilities | filesystem, network, display, dll, event, thread, pipe, shm, process |

The FTP client displays local and remote files side by side.
- Site manager with saved server profiles
- PASV mode transfers
- Directory navigation with breadcrumb path
- Transfer queue and progress display

---

### Calculator
**Desktop calculator**

| | |
|---|---|
| ID | `com.anyos.calculator` |
| Category | Utilities |
| Capabilities | filesystem, dll, event, thread, pipe, shm |

macOS dark-themed calculator with:
- Numeric keypad, operator buttons (+, -, *, /)
- Scientific functions (sin, cos, sqrt, etc.)
- Expression evaluation engine
- Keyboard input support

---

### Clipboard Manager
**Clipboard history**

| | |
|---|---|
| ID | `com.anyos.clipman` |
| Category | Utilities |
| Capabilities | filesystem, dll, event, thread, pipe, shm |

Tracks clipboard history with:
- Configurable retention (number of entries, time limit)
- Search/filter through clipboard entries
- Click to re-copy any previous entry
- Persistent JSON storage per user (`/Users/<user>/clipman.json`)
- Timer-polled clipboard monitoring

---

### Clock
**Clock & timer widget**

| | |
|---|---|
| ID | `com.anyos.clock` |
| Category | Utilities |
| Capabilities | filesystem, display, dll, event, thread, pipe, shm |

Features:
- Analog clock face with hour/minute/second hands
- Countdown timer with preset buttons (1m, 5m, 15m, 30m, 1h)
- World clocks (multiple timezones)

---

### anyUI Demo
**Widget showcase**

| | |
|---|---|
| ID | `com.anyos.demo_anyui` |
| Category | Development |
| Capabilities | dll, event |

Interactive demonstration of all anyui controls:
- ScrollView, Expander, StackPanel
- ContextMenu, Tooltips
- Buttons, TextFields, CheckBoxes, RadioButtons
- DataGrid, TreeView, TabControl
- Sliders, ProgressBars, ColorPicker

Useful as a reference for widget usage patterns.

---

### Diagnostics
**System diagnostics**

| | |
|---|---|
| ID | `com.anyos.diagnostics` |
| Category | System |
| Capabilities | filesystem, display, system, process, pipe, event, dll, thread, shm, network |

System diagnostics tool for:
- UI performance benchmarks (event loop timing)
- System information display
- Hardware status monitoring

---

### Diff
**File comparison tool**

| | |
|---|---|
| ID | `com.anyos.diff` |
| Category | Productivity |
| Capabilities | filesystem, dll, event, thread, pipe, shm |

Compare files side by side.
- Color-coded lines: green (added), red (deleted), yellow (changed)
- Hunk navigation (previous/next change)
- Syntax highlighting
- Merge conflict resolution

---

### Font Viewer
**Font browser**

| | |
|---|---|
| ID | `com.anyos.font-viewer` |
| Category | Utilities |
| Capabilities | filesystem, dll, event, thread, pipe, shm |

Previews installed system fonts:
- Character sample display ("The quick brown fox...")
- Multiple size previews (12px, 18px, 24px, 36px, 48px)
- Font list from `/System/fonts/`
- Glyph grid view

---

### Forger
**Open world to build, mine and travel in**

| | |
|---|---|
| ID | `com.anyos.forger` |
| Category | Games |
| Capabilities | all |

The native anyOS app is version 1.0. For Windows, Linux, macOS and the
browser, download [Forger 0.5.21](https://github.com/brianmayclone/forger/releases/tag/v0.5.21).
The release also includes dedicated servers. In multiplayer, update the
host or server so rain fills newly dug trenches for all players.

An endless land with villages, weather and seasons, drawn through libgl
(OpenGL ES 2.0) on a graphics card or on the processor.
- An introduction shows somebody new how to look, walk, dig and build, one step at
  a time; Enter skips it. F1 or the pause menu lists all keys
- Buildings, trees and roofs of mines fall when nothing holds them
- Houses with doors, beds, tables, chairs and shelves, ladders, pickaxe
- Generators, power lines, cables, switches, lamps and gates
- Water rams that lift river water through pipes to fountains, also uphill
- Railway lines between far villages with stations, tunnels and viaducts; a train
  waits at the first one, the fourth stop is some twenty minutes away
- The bag has a search (Tab or a click) on every page, which also finds recipes by
  what they need, and shows all, only what is there or can be made, or only the
  rest. Names that are too long for their cell run through. Its edges can be pulled
  to another size, which is kept. A recipe tells in brackets how many of the thing
  are there already, and below the mouse what it takes and how much of that there is
- Steam engines, carriages and goods wagons on rails, rafts, carts and ships
  with sails that pull with a turning wind
- Pastures with fences, hay and ropes; sheep, cattle and hens give wool, milk
  and eggs. A fed male and female have young, which the mother carries for a while;
  coats are handed down from both parents. Wild animals pair in spring.
- Fire: wood, leaves, hay and dry grass burn, the wind drives the flames, rain and
  water put them out, and buildings turn to coal and come down. Campfires burn logs
  and grill fish on a spit. Fire steel lights them.
- Hunting: deer and boars hear steps, smell what the wind carries and see what moves
  before them, so one stalks slowly (hold C) and against the wind. Deer flee in leaps,
  a boar that was hit strikes back, and hooves leave prints in soft ground. The longer
  a bow is drawn the faster its arrow flies, in an arc. Arrows stick, can be picked up
  again and catch fire in a flame. Animals fall over and leave meat, hide and feathers.
- Air: mist over low ground on cool mornings, light that waves gather into shafts under
  water, and heat that shimmers over flames (with a 3D graphics card).
- Laboratory: a flask over a burner. Substances react by amount and heat: ore parts
  into iron and sulphur, sulphur and water give acid, ash or quicklime give lye, acid
  and lye become salt and get hot, too much at once boils over. The liquid shows its
  acidity by its colour. Products make fertilizer (a tree shoots up), soap, glass, and
  cheaper batteries, gates and rails. Acid eats stone and ore outside but leaves gold.
  The rules are simplified for play and are no instructions for a real bench.
- Research: a desk with sixteen topics. Each asks for samples and for things somebody
  has done, such as driving under steam, going deep or visiting villages.
- Power with limits: every source gives and every part needs some kilowatts. A line
  whose parts need more than it gets goes dark. A battery gives 4, a water wheel 14 and
  a generator 60 kW. A village connection takes what is left over, and with enough of
  it the lanterns of the village become electric lights.
- Coal power station: a boiler burns coal, lit with fire steel or a torch. The hollow
  right above it is the chimney, with walls on all four sides: twelve blocks give a full
  fire, none lets it smoulder, a lid puts it almost out. It needs water from a pump under
  power or a flowing fountain, and turbines, all within five blocks. One boiler gives up
  to 340 kW, a piece of coal lasts 40 seconds at full fire. Belts that pass it feed it,
  and goods wagons that stand beside a running belt tip their load onto it. A boiler
  without water loses its steam and its fire, but does not burst.
- High-speed train: power cars and express coaches on any rails, up to 160 km/h. They
  need an overhead wire: masts beside the track, at most 24 blocks apart, closer at
  curves, and a substation next to a cable with power, within eight blocks of a mast.
  The track wagon sets masts too when it is loaded with them. Trains only get what
  lamps and pumps leave over, and go slower with less. Without power the train
  stops. It brakes by itself before curves, the end of the track and other trains.
- Lighthouse: a lamp under power, 18 blocks above the water, 12 above the ground and
  close to wide water. At night its two beams go around, once in twelve seconds.
- Tokamak: sixteen vessels in a circle around a heart, eight magnet coils on them,
  coolers, heaters, pumps in water, turbines and a control panel, all within eight
  blocks. A still beside water collects heavy water, flask by flask. The coils carry
  their field only below 20 K, which takes minutes. Then gas and heating start it: above
  about 60 million degrees it burns by itself, and the heating goes off. It gives about
  3400 kW, enough for its own machines and many villages. Too much gas, warm coils or no
  water end it and wear the ring down; iron mends it. It never melts and does not shine.
- Nuclear plant: glowing stone lies deep in the rock, where a radiation counter finds
  it. Core, control panel, pumps in water, turbines and falling rods stand within five
  blocks of each other, inside a hull of concrete. Four pumps cool a core, it stays hot
  after a stop, and without water it melts, tears its hull open and radiates for good.
  Rules of a game, no model of a real plant.
- Building materials from the laboratory: burnt lime and clay give cement, which with
  sand and gravel makes concrete. It is poured wet, needs boards beneath it, and
  hardens in under a minute, slower in the cold. Hard concrete spans further than
  stone. Gold, iron and sulphur colour molten glass red, green and amber.
- Storms: gusts press on what stands open to the wind. Parts that reach far out and high
  thin walls creak for some seconds and tear off, now and then a tree falls. Short spans,
  corners, walls across and props hold. Villages stand, and without "Weather and seasons"
  nothing breaks.
- A storm front comes up from the side the wind blows from, hides the sun and makes the
  land dark, also in the distance. Rain and waves put out torches without a roof, fire steel lights them again. The sea gets rough: waves lift and tilt boats, also those at anchor
- High water: rain and melting snow raise rivers and lakes, dry summers lower them. High
  water runs faster and over low banks, walls and dams keep it out. No block changes.
- Snow lies on roofs, grows with every snowfall and slides off sloping roofs when it gets
  warm. Whoever stands below gets hurt a little.
- Exact view: with a 3D graphics card blocks can be drawn up to 200, 320 or 500 m, "Auto"
  follows the frame rate between 64 and 160 m. 500 m need up to 1.5 GB of graphics memory.
- Levels of detail: beyond the exact view the land up to about 600 m is made of the same
  blocks with the same materials, changes of players included. Its shape gets coarser in
  steps, and every step moves smoothly into the next. A thread of its own prepares it.
- Antialiasing: the settings show only what the graphics card can do, with a line about the
  effect. "Auto" takes TAA with a 3D graphics card and DLSS on NVIDIA RTX,
  and changes to FSR if the card stays below 40 pictures per second. In anyOS there
  are FXAA, TAA and FSR 1, which draws a smaller picture and makes it larger. On other
  systems and in browsers there are also SMAA and MSAA with 2, 4 or 8 samples
- Depth of field: the distance is a little soft, more so behind something close (with a
  3D graphics card, can be switched off)
- Fishing: shoals of trout, perch and pike in lakes, a rod that bends, a line that
  tears, and grilled fish as a meal
- Flowers: fourteen kinds, each in its own country, for example edelweiss in high
  mountains and irises at the shore. They can be picked, planted and multiplied with
  fertilizer. Two of them make dye, dyes mix, and dye colours wool. Worlds from before
  get flowers and nests by and by, never under or in something built
- Bees: wild nests at oaks and beehives of planks and hay. They fill up to three
  combs where flowers grow nearby and rest at night, in rain and in winter. A right
  click takes honey, which heals, and wax for candles. Without a burning campfire
  close by they sting. Wheat within ten blocks grows a quarter faster. They multiply:
  in spring a full hive divides into a free one within 14 blocks, and an insect net
  takes a swarm from a hive with two combs or more for a new one
- Small insects: butterflies, dragonflies and midges over water, moths at lamps and
  fireflies on summer nights, none in rain, storm or cold. Fish bite more often under
  midges. A net catches fireflies, three of them and a glass make a lantern. Crickets
  sing in the grass and fall silent when somebody comes near
- Plants: soil turned with the pickaxe, wheat that wants water, light and warmth,
  bread from the campfire, saplings that become trees, grass and woods that
  spread by themselves
- Diving: a breath lasts twelve seconds, home-made gear with a bottle four
  minutes, both can be seen, and without air the senses fade
- Villagers with trades: every village makes, uses up and lacks different goods,
  prices follow what is scarce, people tell what the next village needs, friends
  get better offers and broken houses are not forgotten at once
- Wild animals and night walkers
- Spiders: tarantulas come out of the ground at night, on grass and sand away from
  light and houses, but not in winter; in dark caves at any hour. Shy ones raise their
  legs as a warning, some get angry on their own. A blow throws a spider
  some five blocks back; where it lands it sheds its skin, larger and angry, up to
  three times. An arrow kills any of them at once, also a tame one.
  They moult: the empty skin can be taken, set up as a trophy or laid out as bait.
  A small one pulled ashore with the fishing rod becomes tame, follows, fights for its
  owner, eats meat and wears plates; from a large one the line pulls silk, and a line
  that tears makes it furious. In the flask, skin and lye give chitin, chitin and acid
  a gel for wounds. They make bandages, armour and plates for the own spider.
- Rivers that flow: they turn water wheels for power, and carry swimmers and
  things along; conveyor belts, also into goods wagons, and lifts that stop at
  every floor beside their shaft
- Old towers with a chamber below them and temples, with chests that open once;
  a drawn map (M) with the places friends and chests have told of
- Helpers that learn: they watch a player build and build the same elsewhere
  with the player's material, bring what the player digs for, get faster by
  practice and avoid places that hurt them
- Night walkers try four ways to attack and keep to what works in this world
- Games over the network: one hosts, others join. The connection is encrypted
  (`libs/libnoise`), and a name belongs to the key of the player who used it
  first
- A game opened from the pause has the same protection: number of players, a
  password, reachable over the internet only with one. The settings stay with
  the world (`worlds/ID/host.conf`), the password only as a hash. The invitation
  can be copied and pasted (Ctrl+V)
- Servers without a window: `Forger --server`. Settings are in
  `~/.forger/server.conf`, written at the first start: title, world, port,
  internet yes or no, password, players at once, connections from one address,
  waiting after wrong passwords, whether a new world gets the campaign
  (`story = yes`, or `--story` at the start), day length, how many
  percent of the players have to sleep for the night to pass, chat, greeting. A server that is
  open to the internet does not start without a password unless `open = yes`.
  `Forger --tell=ORDER` gives the running server an order: `stop`, `save`,
  `who`, `say TEXT`, `kick`, `ban`, `pardon`, `forget`, `trust` and `distrust`
  with a name
- Commands: `/` opens a line that lists what fits while you type. Tab completes,
  the arrow keys up and down bring back earlier commands. `/time 7:30` (or
  `morning`, `noon`, `evening`, `night`), `/season spring|summer|autumn|winter`,
  `/weather clear|cloudy|rain|storm`,
  `/tp X Z`, `/tp X Y Z`, `/tp NAME`, `/tp start`, `/tp volcano`, `/erupt`, `/give THING [COUNT] [NAME]`
  with the names of things in your language, and the orders of a server. Alone
  and as the host of a game you may use all of them. Guests may only use `/who`
  and `/help`, until the owner trusts them: `/trust NAME`, on a server without a
  window `Forger --tell=trust NAME`. Trust belongs to the key of a player, not
  to the name alone, and is kept in `names.txt` beside the world. `trust`,
  `distrust` and `stop` stay with the owner, and trusted players cannot send
  away or ban each other
- Type `/give ` to see item names. Type part of a localized or English name
  and press Tab to complete it. Without a player name the items go into your
  inventory. The count defaults to one
- The campaign with several players: one story for all, told by the host or a
  server. Everybody has talks and races of their own, answers count for all
- New worlds have volcanoes and, deep below them, lakes of lava. A volcano
  wakes up by itself about every twenty minutes, or with `/erupt`:
  it rumbles, fills its crater, throws glowing lumps and lets lava run down one
  side. Lava flows slowly, burns whoever is in it, lights what can burn and
  cools to basalt; water turns it to obsidian or basalt. Older worlds and the campaign keep
  their land and have none
- New worlds have caves of limestone that reach far and hang together: shafts,
  crevices, dripstone, ice in the north, lakes that run dry when somebody digs
  into them, flooded passages, crystals, old fireplaces with paintings, graves
  and the bones of bears. Bats, olms and blind fish live there. In some hollows
  the air is bad: torches go out, and the breath gets short. Limestone makes
  bricks, guano feeds plants
- Survival: whoever dies reads of what, and how often it has happened in this
  world, and comes back with a click or Enter. Everybody in the game reads it in
  the chat, in their own language. The number also stands above the health
- Worlds are saved with everything that stands and moves in them

Grown ground has slopes, not steps: hills, dunes and shores are smooth, rock
shows where it is too steep for soil or snow, and people, animals and falling
blocks rest on the slope. Loose stones roll down a hill until it gets level or
something stops them, sand and gravel slide until no side is steeper than one to
one and then lie in soft heaps, on land and on any floor. Sunlight behind coloured
glass takes its colour. What somebody digs or builds keeps the edges of
blocks. The heights come from `libs/libforger/src/relief.rs` alone, which the
picture, the feet and the physics all ask.

The game consists of two parts. `libs/libforger` is the core: the world and its
rules, creatures, trains, the campaign, and what game and server tell each other.
It has no window, picture, sound, file or network access and no system calls; time and a place
for notes come from the program (`outside.rs`). `apps/forger` is the program
around it: drawing, sound, menus, input, saving and the network connection. The game, its
server and the versions for other systems all use this one core.

In the campaign, M opens the map. Tasks appear beside it when space permits.
Esc closes the map and returns to the conversation. See the
[800 × 600 VM check on anyOS 0.6.7900](../tests/graphics/forger.md#campaign-map).

With weather enabled, rain collects in new outdoor excavations. A stone or
clay bed holds water longer than soil or sand. Cut an opening in the bank
to drain the water. Existing holes in older saves stay dry.
See [rainwater checks and limits](../tests/graphics/forger.md#rain-in-trenches)
for the native app on anyOS 0.6.7900.

[Guest checks and limits](../tests/graphics/forger.md#guest-checks-on-28-december-2026)
for Forger 1.0 on anyOS 0.5.7397 cover train scenes, saved worlds and water
reflections in an x86-64 VM. The Vulkan path remains unverified in this run
([#2303](https://github.com/brianmayclone/anyos/issues/2303)).

---

### FTP Settings
**FTP server configuration**

| | |
|---|---|
| ID | `com.anyos.ftp-settings` |
| Category | System |
| Capabilities | filesystem, dll, event, thread, pipe, process, system |

GUI for managing the ftpd daemon:
- Server port configuration
- Passive mode settings (PASV port range)
- Share directory management (add/remove/edit)
- User permission control (read/write per share)
- Allow or refuse connections (`services/ftpd/config/accept_connections`)

Settings are stored in confd under `services/ftpd/config`.

---

### GL Demo
**OpenGL ES 2.0 demo**

| | |
|---|---|
| ID | `com.anyos.gldemo` |
| Category | Development |
| Capabilities | dll, event |

3D graphics showcase using libgl:
- Gouraud-shaded geometry
- Textured cube and sphere with UV mapping
- Animated point lights with diffuse/specular
- Procedural texture generation
- Realtime rendering loop

---

### Icon Browser
**System icon viewer**

| | |
|---|---|
| ID | `com.anyos.iconview` |
| Category | Utilities |
| Capabilities | filesystem, dll, event |

Browse the system icon pack (`ico.pak`):
- Grid display of all available icons
- Filled and outline icon variants
- Search by icon name
- Color/theme filtering
- Icon name and size info on hover

---

### anyPage
**Writes documents with pages, tables and pictures**

| | |
|---|---|
| ID | `com.anyos.anypage` |
| Category | Productivity |

Opens and saves DOCX, ODT, RTF and text files, opens DOC and Pages files, opens and changes PDF files. Formats,
features and limits: [anypage.md](anypage.md).

---

### PDF Editor
**Reads and edits PDF files**

| | |
|---|---|
| ID | `com.anyos.pdf-editor` |
| Category | Productivity |

Features:
- Page overview, zoom, search, select and copy text, print
- Text, highlights, underlines, freehand drawing, shapes, pictures, notes and a signature. They are saved as standard PDF annotations and stay editable
- Move, rotate, insert and delete pages, add another PDF, save pages as a new file
- Fill in text fields, tick boxes, radio buttons and choices
- Correct a line of the page: choose a word, then **Edit text** or Enter
- Undo and redo for every change

Saving appends the changes to the file. Deleted content therefore stays in
the file until the pages are saved as a new file.

Limits: files with a password cannot be opened. Existing
text changes line by line and does not flow into the next line. Scripts in
forms do not run. A line above the page says
when something cannot be shown correctly.

The app builds on `libpdf`, `libpdfraster` and `libpdfedit`, see
[libpdf-api.md](libpdf-api.md).

---

### Image Viewer
**Multi-format image viewer**

| | |
|---|---|
| ID | `com.anyos.image-viewer` |
| Category | Graphics |
| Capabilities | filesystem, dll, event, thread, pipe, shm |

Supported formats: BMP, PNG, JPEG, GIF, ICO (via libimage)

Features:
- Pan with mouse drag
- Zoom with scroll wheel
- Fit-to-window / actual-size toggle
- File dialog for opening images
- Status bar with dimensions and zoom level

---

### anyOS Installer
**System installer**

| | |
|---|---|
| ID | `com.anyos.installer` |
| Category | System |
| Capabilities | filesystem, display, dll, event, thread, pipe, shm, process, system |

Installs anyOS to a disk partition. Only installation media carry it, as
`/install/Installer.app`; it is never copied to the installed system.
- Disk/partition selection
- FAT32 and exFAT filesystem support
- File copy with progress bar
- Bootloader installation
- Worker thread for non-blocking UI during install

---

### Keyboard
**On-screen keyboard viewer**

| | |
|---|---|
| ID | `com.anyos.keyboard` |
| Category | System |
| Capabilities | filesystem, display, dll, event, thread, pipe, shm |

Displays the current keyboard layout:
- Visual key representation matching physical layout
- Real-time key press highlighting (pressed keys light up)
- Layout switching support
- Modifier key state display (Shift, Ctrl, Alt, Super)

---

### Markdown Viewer
**Markdown renderer**

| | |
|---|---|
| ID | `com.anyos.mdview` |
| Category | Productivity |
| Capabilities | filesystem, dll, event, thread, pipe, shm |

Renders Markdown files with:
- Headers (H1-H6) with font size scaling
- Code blocks with syntax highlighting
- Blockquotes, lists (ordered/unordered)
- Bold, italic, inline code
- Links and images
- Source/preview toggle
- File open dialog

---

### anyCal
**Tables with formulas and charts**

| | |
|---|---|
| ID | `com.anyos.anycal` |
| Category | Productivity |
| Capabilities | filesystem, dll, event, thread, pipe, shm |

Opens XLSX, ODS, CSV and XLS files, saves XLSX, ODS and CSV. Keys, results and
limits: [anyCal](anycal.md).

---

### Minesweeper
**Classic puzzle game**

| | |
|---|---|
| ID | `com.anyos.minesweeper` |
| Category | Games |
| Capabilities | filesystem, dll, event, thread, pipe, shm |

Standard Minesweeper implementation:
- 9x9 grid with 10 mines
- Left-click to reveal, right-click to flag
- Flood-fill reveal for empty cells
- Mine counter and timer
- Win/lose detection with full board reveal

---

### Solitaire
**Klondike card game**

| | |
|---|---|
| ID | `com.anyos.solitaire` |
| Category | Games |

- Draw one or three cards, drag with the mouse, double-click puts a card away
- Only games that can be won, if you want. A solver tries every deal before it is dealt, in a thread of its own
- Undo without limit, a hint, and Finish once all cards are open
- Time, moves, points and statistics. A game stays when you close the window
- Keyboard: arrow keys and Enter move cards, Space draws, H shows a hint, F puts a card away
- The rules (`game.rs`) and the solver (`solver.rs`) know no window: `tests/solitaire.rs`

---

### Sudoku
**Number puzzle**

| | |
|---|---|
| ID | `com.anyos.sudoku` |
| Category | Games |

- Four levels. The level says which ways of solving a puzzle needs, not how many cells are free
- Every puzzle has exactly one solution. Puzzles are made on the computer, in a thread of their own
- Hints give the reason and show the cells that it is about
- Notes, mistakes on request, equal digits highlighted, undo, pause and statistics per level
- Keyboard: arrow keys, 1 to 9, Delete, N for notes, H for a hint, P for a pause
- The logic (`logic.rs`) and the maker (`puzzle.rs`) know no window: `tests/sudoku.rs`

---

### Notepad
**Text editor**

| | |
|---|---|
| ID | `com.anyos.notepad` |
| Category | Productivity |
| Capabilities | filesystem, dll, event, thread, pipe, shm |

Simple, lightweight text editor:
- Toolbar with New, Open, Save, Save As
- Status bar showing filename, cursor position (Ln/Col), encoding
- File open/save dialogs
- Unsaved changes detection
- Keyboard shortcuts (Ctrl+N, Ctrl+O, Ctrl+S)

---

### Notifications
**Notification history viewer**

| | |
|---|---|
| ID | `com.anyos.notifications` |
| Category | Utilities |
| Capabilities | filesystem, dll, event, thread, pipe, shm |

Displays notification history:
- List of past notifications (title, message, timestamp)
- Detail panel for selected notification
- Persistent JSON storage
- Clear all / clear individual entries
- Integrates with notifyd system daemon

---

### Paint
**Drawing application**

| | |
|---|---|
| ID | `com.anyos.paint` |
| Category | Graphics |
| Capabilities | filesystem, dll, event, thread, pipe, shm |

Canvas-based paint application:
- **Tools**: Pencil, brush, eraser, line, rectangle, ellipse, flood fill, text
- **Features**: Color picker with palette, adjustable brush size
- **File**: New canvas, open image, save as BMP/PNG
- **Edit**: Undo/redo stack
- Toolbar with tool icons and color selection

---

### Runner
**Application launcher**

| | |
|---|---|
| ID | `com.anyos.runner` |
| Category | System |
| Capabilities | filesystem, display, dll, event, thread, pipe, shm, process |

Quick-launch dialog for applications:
- Scans `/Applications/` for installed apps
- Autocomplete search field with fuzzy matching
- App icon display next to results
- Enter to launch selected app
- Lightweight overlay-style window

---

### Screenshot
**Screen capture tool**

| | |
|---|---|
| ID | `com.anyos.screenshot` |
| Category | Utilities |
| Capabilities | filesystem, display, dll, event, thread, pipe, shm |

Capture and save screenshots:
- Full screen capture
- Region selection (click and drag)
- PNG encoding via libimage
- Save dialog with default filename (timestamp)
- Clipboard copy option

---

### App Store
**Native anyOS software and Linux desktop apps**

| | |
|---|---|
| ID | `com.anyos.store` |
| Category | System |
| Capabilities | filesystem, network, display, dll, event, thread, pipe, process, shm |

Discover features selected apps, categories and a search field. Browse native
anyOS bundles and manage packages from `apkg`. Search Debian desktop apps by
name or package ID and inspect their LXE test status before installing. The
Store offers to set up LXE if needed. Visible desktop launchers appear directly
in Applications. See the [App Store guide](app-store.md) for catalog sources,
offline use and test coverage.

---

### Surf
**Web browser**

| | |
|---|---|
| ID | `com.anyos.surf` |
| Category | Internet |
| Capabilities | all |

Tabbed web browser:
- Pages with HTML, CSS and JavaScript (libwebview, libjs), HTTP/1.1 with TLS (libtls), WebSocket
- Address bar that also searches, with a choice of search engines
- Downloads with a save dialog and their progress in the toolbar
- Bookmarks, navigation and developer tools with a debugger (F12)

Known limits, tested in an anyOS guest: YouTube videos stop after about 50 seconds
without signing in, Google Search refuses Surf, and articles on bild.de stay
empty. WebGL, WebAssembly, IndexedDB and printing are missing. See [Surf](surf.md).

---

### Software Update
**Opens the updates in the settings**

| | |
|---|---|
| ID | `com.anyos.updater` |
| Category | System |
| Capabilities | dll, event, shm |

Starts Settings on the page that looks for updates of the system and installs
them, see [system updates](system-updates.md). It shows a message if Settings
cannot be opened.

Settings has one window per user. Starting it again, also with a page such as
`settings --update`, shows that page in the open window. Only a certificate
opened from Finder gets its own window.

---

### Texts
**Letters and other formatted texts**

| | |
|---|---|
| ID | `com.anyos.texts` |
| Category | Productivity |
| Capabilities | filesystem, dll, event, thread, pipe, shm, print |

Opens and saves RTF files, and plain text in the encoding it was in:
- Fonts, sizes, colours, alignment, lists, indents, spacing, links, PNG and JPEG pictures, tables
- Find and replace (Ctrl+F, Ctrl+H), number of words and characters
- Print and save as PDF
- Before it saves, it names the parts of a file that it cannot keep, such as headers, and offers to save a copy
- Links are not opened
- Limits: no table inside of another one, columns of a table cannot be added, pictures keep their size

What it reads and writes is in [librtf.md](librtf.md).

---

### Video Player
**MJV video player**

| | |
|---|---|
| ID | `com.anyos.video-player` |
| Category | Media |
| Capabilities | filesystem, audio, dll, event, thread, pipe, shm |

Plays MJV (Motion JPEG Video) files:
- Frame-by-frame JPEG decoding
- Playback controls (play, pause, stop)
- Progress bar with seek
- Loop toggle
- Audio playback support (via audio capability)

---

### VNC Settings
**VNC server configuration**

| | |
|---|---|
| ID | `com.anyos.vnc-settings` |
| Category | System |
| Capabilities | filesystem, dll, event, thread, pipe, process, system |

GUI for managing the vncd daemon:
- Allow or refuse connections (`services/vncd/config/accept_connections`)
- Port configuration (default: 5900)
- Password management
- Allowed user list
- Connection status display

---

### Web Manager
**HTTP server configuration**

| | |
|---|---|
| ID | `com.anyos.webmanager` |
| Category | Utilities |
| Capabilities | filesystem, dll, event, thread, pipe, process, system |

Manage the httpd web server:
- Virtual host / site management
- Document root configuration
- SSL/TLS certificate settings
- URL rewrite rules
- Server start/stop control
- Access log viewer

---

## Capabilities Reference

Each app declares required capabilities in its `Info.conf`. Missing capabilities cause the app to crash at launch.

| Capability | Description | Used by |
|---|---|---|
| `filesystem` | File system access (open, read, write, readdir) | Most apps |
| `network` | TCP/UDP socket access | Surf, anyMail, anyzilla, Diagnostics |
| `display` | Direct display/screen access | Clock, Screenshot, Installer, Runner, Keyboard |
| `dll` | Dynamic library loading (libanyui, librender, etc.) | All GUI apps |
| `event` | Event system (compositor events, input) | All GUI apps |
| `thread` | Thread creation (Thread::spawn_with_stack) | Most apps |
| `pipe` | Pipe IPC (compositor communication) | Most apps |
| `shm` | Shared memory (window surface buffers) | Most apps |
| `process` | Process management (spawn, kill) | anyOS Studio, Runner, Installer, Store |
| `system` | System-level operations (service control) | Diagnostics, FTP/VNC Settings, Web Manager, Installer |
| `audio` | Audio playback (AC97/HD Audio) | Video Player |

### Common Capability Sets

**Minimal** (demo apps):
```
capabilities=dll,event
```

**Standard** (most apps):
```
capabilities=filesystem,dll,event,thread,pipe,shm
```

**Network app**:
```
capabilities=filesystem,network,display,dll,event,thread,pipe,shm,process
```

**System tool**:
```
capabilities=filesystem,display,system,process,pipe,event,dll,thread,shm,network
```

---

## Info.conf Format

```ini
id=com.anyos.<appname>          # Reverse-domain identifier
name=<Display Name>             # Shown in dock, window title, app store
exec=<Executable Name>          # Binary name inside .app bundle
version=<version>               # Semantic version
category=<Category>             # One of: System, Utilities, Productivity, Internet,
                                #   Graphics, Development, Games, Media
capabilities=<cap1>,<cap2>,...  # Required permissions (comma-separated)
working_dir=bundle              # Optional: set CWD to app bundle directory
single_instance=true           # Optional: reuse the running app for this user
```

### Reopening a running app

Set `single_instance=true` on its own line in `Info.conf` for tools such as
App Store and Activity Monitor. The default is `false`. A second launch of
the same bundle path by the same user returns the live process ID and asks
the compositor to restore and focus its window. This also applies while the
first instance is starting. After exit, a new launch starts a new process.

The setting applies to launches of the `.app` bundle. Reopening does not
forward arguments, change the existing process environment, or attach
streams. Leave it disabled for document editors and other apps that need
each launch request to be handled separately. It is a desktop preference,
not a security boundary for direct execution of a binary.

---

## Building Apps

### Register in cmake/UserPrograms.cmake

```cmake
add_app(myapp ${CMAKE_SOURCE_DIR}/apps/myapp "My App")
```

Cargo finds every folder in `apps/` by itself. Copy `build.rs` from
[Minesweeper](../apps/minesweeper/build.rs), it names the linker script.

### Cargo.toml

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

### Info.conf

```ini
id=com.anyos.myapp
name=My App
exec=My App
version=1.0
category=Utilities
capabilities=filesystem,dll,event,thread,pipe,shm
```

### Icon

Place a 32x32 or 48x48 ICO file as `Icon.ico` in the app directory. The build system bundles it into the `.app` package automatically.
