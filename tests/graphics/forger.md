# Forger and GL Demo

## Guest checks on 28 December 2026

[Forger #2303](https://github.com/brianmayclone/anyos/issues/2303) · Native app
1.0 (crate 0.1.0), x86-64 anyOS kernel 0.5.7397, VM image `8843abd6e97d`.
The guest ran the supplied binary and textures. These runs did not test an
installer or a physical device. Extra scenes require the `scenes` feature.

- `b18f036c41` ran the train after the footprint setup with `--train --prints`.
- `1c63c983a8` reopened a legacy world with 2,500 edits and kept a backup.
  It rejected a truncated file and a newer format without changing either.
  The separate save and reload check matched the original world state.
- With `91f45bdbe6`, the CPU path drew the showcase. On VirGL the default
  `--line` had no railway, and trees obscured the locomotive with
  `--land=2 --seed=42`. With `a041de39ce` both starts showed the locomotive
  and carriages. An explicit choice of land still takes precedence.
- `c54ed45818` drew the water wheel with `--land=3 --works`, a freezing lake
  with `--ice` and a pond with and without `--stage=100`. The river rose
  beside the fixed pond. The renderer selects one land reflection per frame.
  A second run offered Vulkan but reported Venus instance version zero and
  used VirGL. QEMU reported a control command error (0x10c, 0x1200) and
  stayed alive after shutdown until stopped manually. Vulkan reflections
  and the well remain unverified.
- After integration on `fb6117d000`, build `5dadba275e` passed eight VirGL
  checks on the same guest image. The standard build drew a fresh world.
  With scenes enabled, the train followed the footprint setup, the railway
  tour started with a visible train and seven views, the three save files
  gave the same results, and the river, ice and two pond views rendered.

## Campaign map

[Forger #2303](https://github.com/brianmayclone/anyos/issues/2303), native
app 1.0, build `1351a8ce1e`. In the x86-64 anyOS 0.6.7900 VM on
`22acbee0c433`, the software renderer drew a 400 × 300 scene under an
800 × 600 interface. Run `--showcase --story --fps-log --size=800x600`.
Open the map with M, close with M, open it again and press Esc.

The map left the Wood and bread task and five completion messages readable
on its right. The legend remained clear. Esc returned to Mara’s dialogue.

A second run used a 2048 × 1536 desktop with German text and the same
800 × 600 window. We launched the game at 100%, 150% and 200% in both
light and dark mode. For each of the six starts we captured the story,
pressed M to show the map and pressed Esc to return to the story. The
“Der letzte Zug” task and the “Nachbarn” completion message stayed to
the right of the map at all six settings. Esc restored the story panel.
These checks cover the game content inside the window.

The host test in `forger_places.rs` checks widths from 384 to 1600.
It also checks centring without a task panel.

### Map over a choice and with no open tasks

On 29 December 2026 we tested two synthetic starting positions in the
same guest version on a 1024 × 768 desktop. Build with `--features scenes`.
Use `--showcase --fps-log --size=800x600` and one of the following options
per launch. The software renderer reported `hw=0` and 400 × 300.

- `--story=coal` gives Mara the coal and leaves her question unanswered.
  Press M, then 1 while the map covers the question. Esc brought back
  both choices. Pressing 2 then selected the engine (“Die Lok”) and
  opened the empty house task (“Ein leeres Haus”).
- `--story=complete` marks all tasks done. Press M. The 384-pixel map
  started at x=208 in the 800-pixel window, leaving equal margins.
  With the task panel visible it started at x=136. The same 360 × 226
  area inside the map matched pixel for pixel in all three captures.
  In desktop coordinates, compare (198, 217) to (558, 443) before and
  after pressing 1 with (270, 217) to (630, 443) in the second launch.
  The right and bottom edges are exclusive.

These scenes exercise keyboard input and layout. They skip campaign
progression. Touch input remains untested.

The two map starts used the same executable and library listed in the
[software trench check](#software-trench-check). Both map starts reached
the frame log.

## Rain in trenches

[Forger #2537](https://github.com/brianmayclone/anyos/issues/2537) · Native app
1.0 (crate 0.1.0). Run the build with `scenes` in the guest using
`--showcase --fps-log --trench --hour=11`. Each trench is three blocks wide,
eight long and two deep. Compare the logged water counts and the pictures
at the start, halfway through and after both layers fill.

Use `--check-trench` in `forger_guest.py` with a scenes build to check
the first minute automatically. The runner captures the view after the first frame
report and takes pictures after the 30 and 60 second reports. It requires
21 samples at three-second intervals. The open trench must start dry,
reach 24 blocks and finish with 48 without losing water between samples.
The covered trench must stay dry at every sample. The check allows the
two layers to fill at different times across runs.

On 29 December 2026 the software run on LXE 0.6.8375
(`6fe6ecbe7f40`, scenes build `c8d18e2381f2`, libgl `b6507dfb0c5e`)
reached 24 blocks at 21 seconds and 48 at 39 seconds. All 21 covered
counts were zero. The three pictures showed the open trench dry, partly
filled and full. This run used a single local game.

On 28 December 2026, build `83f9fb3da4` ran under VirGL in the x86-64
anyOS 0.6.7900 VM based on `22acbee0c433`. The open trench held 0 water
blocks at the start, 24 at 21 seconds and 48 at 39 seconds. The trench
under glass stayed dry through 57 seconds. Screenshots showed both layers
in turn. This test used the supplied game binary and textures. It did
not cover an installer or a physical device.

The host tests in `forger_waters.rs`, `forger_fire.rs`, `forger_saves.rs`
and `forger_net.rs` check drainage, different beds, fire, submersion,
weather changes, save and reload, a guest already present and a late joiner.
The multiplayer test connects the server and clients in memory. The same
pit fills and dries on the same ticks with 1,199 distant unloaded digs.
Unloading a bank pauses the calculation until the bank returns.

A separate host test keeps all 1,200 pits loaded. At 60 steps per second,
four more pits receive water on each step. Rain stops halfway through
the five-second round. The last pit records 2.5 seconds of rain and five
seconds of loss on stone. A second test fills a closed 12 × 8 layer,
then extends it by one cell without opening the rim. All 97 cells drain
even as rain continues.

Only newly excavated ground participates. The simulation visits up to four
cells per step and considers up to 96 connected cells per layer. Larger
open areas drain. Water rises in whole blocks up to four deep. Frost
pauses the cycle. This does not add a walkable ice surface to a trench.

### Software trench check

On 29 December 2026 two fresh offline guests on `22acbee0c433`
(anyOS 0.6.7900, four vCPUs, 4 GiB) ran Forger `0b56d483b1` with
`scenes`. Use a 1024 × 768 desktop, `--software` and game options
`--showcase --fps-log --trench --hour=11 --size=800x600`.

| Input | SHA256 |
| --- | --- |
| Forger executable supplied to the overlay | `1eeccbc3c71d4412af09a6dd36dab6af017e5be71447a00eafedef0b8c119bf7` |
| `/Libraries/libgl.so` read from the base image | `cdfe836af85e3d9a1ddc4812d44a84175a82e663f7f1fa13121f2a6a712e3e01` |

Both runs regenerated materials, loaded libgl at `0x04ae5000` and
reported zero water blocks in each trench at 0 s. After the first draw
messages, two graphics workers in the first run and three in the second
reported signal 139, as did Forger. All reports gave `0x104448000` as
the instruction pointer. The first fault lines at 33,808 and 34,797 ms
of guest uptime contain interleaved output. Neither run reached the
first frame log. Neither run measured water levels beyond 0 s.
The earlier VirGL result used a different game build.

#### Fragment shader entry fault (#2611)

The same software run with `--pond` in place of `--trench` and a run
with both switches omitted also stopped at `0x104448000` before the
first frame log. The guests used VirtIO GPU `1af4:1050` without 3D.

Keeping the guest, trench, textures and executable above, we changed
only libgl. With the library from the 0.6.8350 trial, the first readable
fault at 40,947 ms had RIP and fault address `0x104448000`, error
`0x15` and page table entry `0x8000000111120067`. The page was present
with execution disabled.

A diagnostic build logged program 5's fragment shader at that exact
address with 47,032 bytes of code in a 65,536-byte allocation. At
41,188 ms the instruction fetch failed at offset zero, before crossing
a page boundary. No shader disposal was logged before the fault.

| libgl build | SHA256 |
| --- | --- |
| 0.6.8350 trial | `e70d77a93eb1c82027609a805e96798484feb26d17ab5b452687c1c63ef09727` |
| Diagnostic | `e43358d5e2966be411ca216e7384112b503ed9f544450c0e8f90d28266eb1c83` |
| Separate executable shader pages | `b6507dfb0c5ea32e5781f5b9a389b60a83ad0bef5dde60e423be5f6a7335e13c` |

With separate executable pages, Forger still regenerated materials.
The 47,032-byte fragment shader compiled. The first frame log showed 47 FPS at 400 × 300 with `hw=0`.
The guest produced 67 frame logs without a crash. The open trench held
24 water blocks at 24 s and 48 from 42 s through 72 s. All 25 samples
of the covered trench reported zero.

#### Release file comparison

We used fresh overlays of the same `22acbee0c433` base. We replaced
the kernel with the 0.6.8350 trial kernel and supplied all five trial
textures. We verified these inputs against the release manifest. Both
scenes read `materials.tex` successfully. The remaining system came
from the older guest, so this check does not cover booting the full ISO.

| Trial input | SHA256 |
| --- | --- |
| Kernel | `a447d2556ea7e8f8bcdf338207eff6e7b36f04b0650bff25259bf6419844d592` |
| Trial Forger executable | `1ef05f45e3d9df72221e2a037f664559128b987ce5756b69076befc277a54e79` |

For each row we changed only libgl from the trial version to the
separate code pages build above (libgl commit `01fb29d60260`).
Both libraries reported a 47,032-byte fragment shader.

| Forger and options | Trial libgl | Updated libgl |
| --- | --- | --- |
| Scenes executable with the trench options above | Instruction fetch failed at `0x101648000` before the first frame log | 70 frame logs. The open trench held 24 water blocks at 21 s and 48 from 42 s through 72 s. All 25 covered samples were zero. |
| Trial executable with `--showcase --fps-log --hour=11 --size=800x600` | Instruction fetch failed at `0x101848000` before the first frame log | 16 frame logs and a visible shoreline with the game controls. |

Both updated runs used software rendering at 400 × 300. Each reported
0 FPS once after rendering one frame in more than a second. The trench
run took 1,498 ms for that frame and reported 47 FPS next. The shoreline
run took 1,410 ms and then reported 44, 58, 57 and 54 FPS. The cause
of these delays remains open.

#### Shared guest 0.6.8375

We repeated the trench pair on the newer shared LXE base
`6fe6ecbe7f40` with its own kernel, the same scenes executable and
the same five texture hashes as the trial. Both runs loaded
`materials.tex`. With the base libgl (SHA256
`c2b8d0491e71b7468da015ec27bba7df1cbd0c26f10d8ca88136859b5a423196`),
three reports showed signal 139 at `0x101648000` before the first
frame log. Replacing only libgl with the same updated build produced
71 software frame logs. The open trench reached 24 water blocks at 21 s
and held 48 from 42 s through 72 s. All 25 covered samples were zero.

## Fast and Balanced on the CPU (#2303)

On 29 December 2026 we ran the same riverside view in two fresh overlays
of LXE guest 0.6.8375 (`6fe6ecbe7f40`, VirtIO GPU `1af4:1050`). Both
used the five base textures, libgl from #2611 (SHA256
`b6507dfb0c5ea32e5781f5b9a389b60a83ad0bef5dde60e423be5f6a7335e13c`)
and the same Forger build with the `scenes` feature (SHA256
`3cd987a8eec74783acecb10d7f906e5a0f75de7826fd3b882190fccdb0ecb58c`).

Run `tests/graphics/forger_guest.py` with `--software --series 5 --seconds 7`
and `--options "--showcase --fps-log --seed=164 --hour=11 --size=800x600"`.
For the second run add `--quality=fast` inside the options string. Check
`fog_dist` in the first draw report to distinguish the presets. Both
used software rendering (`hw=0`) at 400×300 in the 800×600 window.

| Preset | fog_dist | Frames | Elapsed (ms) | Mean FPS | Intervals below 30 FPS | Longest frame (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Balanced (default) | 38 | 1,662 | 43,481 | 38.22 | 6 of 40 | 2,115 |
| Fast | 26 | 2,022 | 40,431 | 50.01 | 1 of 40 | 392 |

Each mean divides total frames by total elapsed seconds across all 40
game reports. Balanced includes one frame in 2,004 ms logged as 0 FPS.
The desktop reported stalls of 2,032 and 1,950 ms during the two longest
Balanced intervals. Fast averaged above the 30 FPS target but dropped to
28 frames in 1,062 ms in one interval. One run per preset with a stationary
camera leaves sustained performance during movement and the effect of
host load open.

### Walking at the river

Use the same overlays and inputs as above with `--software --check-fast-walk`
in place of the series and options arguments. This check selects Fast and
sets `--quiet=20`. After the first frame report it sends W, S, W and S for
2.3 seconds each at five-second intervals. It uses only the 20 buffered
game reports between the quiet markers and takes the picture afterwards.
The check requires movement of more than half a block in both directions
on the same horizontal axis. It reports slow intervals without imposing a
frame rate threshold on shared hosts.

On 29 December 2026 the player reached Z −9.20, returned to 0.45, reached
−9.32 and returned to 0.29. Of 19 consecutive position changes, 11 exceeded
half a block along Z. The guest rendered 900 frames in 20,159 ms, averaging
44.65 FPS including pauses between keys. The longest frame took 67 ms.
One interval fell just below 30 FPS with 30 frames in 1,002 ms. This
short walk leaves sustained performance across other terrain open. The
stationary runs above kept logging enabled, so the timings also differ in
how the guest handled serial output.

### Open-world tour

With the same seven input files and LXE base, use
`--software --check-fast-tour` instead of the walk. This selects Fast,
seed 164, hour 11 and `--land=1 --tour --quiet=40`. The camera jumps to a
stop every four seconds. The check requires at least three distinct X/Z
positions. Both Fast checks verify elapsed times against consecutive
timestamps starting with the warm-up report and check each integer FPS
value against the frame count and duration.

On 29 December 2026 the software path (`hw=0`, 400×300) recorded nine
distinct horizontal positions. We compared the X/Z pair at the end of
each interval with the preceding report, including the warm-up position
for the first comparison. Only the 40 buffered intervals count toward FPS.

| X/Z compared with previous report | Intervals | Frames | Elapsed (ms) | Mean FPS | Longest frame (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Changed | 10 | 578 | 10,068 | 57.41 | 44 |
| Unchanged | 30 | 1,701 | 30,228 | 56.27 | 61 |
| All | 40 | 2,279 | 40,296 | 56.56 | 61 |

The lowest interval reported 39 FPS. Individual frames took up to 61 ms,
so the interval rates alone cannot establish smooth frame pacing. The
final screenshot shows a village. The coordinates do not identify the
region at every stop or isolate the cost of loading terrain.

## Host checks

Run these standalone tests from the repository root. They use the actual GLSL parser, lowering pass, software interpreter, TGSI emitter and game rules.

```sh
set -eu
d=$(mktemp -d)
for name in forger forger_visuals gpu_shaders shader_execution gl_framebuffer
do
    rustc --edition 2021 -O --test "tests/graphics/$name.rs" -o "$d/$name"
    "$d/$name" --nocapture > "$d/$name.log" 2>&1 || { cat "$d/$name.log"; exit 1; }
    cat "$d/$name.log"
done
```

`tests/graphics/forger_host.sh` runs these and the tests of the drivers at the same time.

## Guest checks

`forger_put.sh` builds the game, libgl, libanyui and the VirGL driver from this tree and prints the options that place them into a guest based on the shared image. `forger_guest.py` plays, takes pictures and reports the frame rate of three views:

```sh
export ANYOS_BASE_ROOT=<folder of the shared image> ANYOS_BUILDSYSTEM=<folder with anyld and anyelf>
python3 tests/graphics/forger_guest.py --host-gpu nvidia $(tests/graphics/forger_put.sh) --output build/forger/run
```

If the shared image has an older kernel than the driver needs, `--flat-kernel` places a flat
one (`objcopy -O binary`) into this guest only.

`--series N` takes N pictures in a row, `--options "--showcase --fps-log --hour=16 --day=60"` starts at four in the afternoon with a day per minute, and `--torches` places torches near the start. `--app /Applications/anyBench.app` checks another program with the same libraries.

The game in the image has the scenes `--train`, `--express`, `--story` with its first chapters, `--wagon` and `--last-rail`. All others, and the helpers that bring guests or reload worlds, are only there when Forger is built with `--features scenes`, as `forger_put.sh` does.

Add `--check-scene-order --series 1 --seconds 6` to the guest command to test a build with `scenes`. It starts Forger with `--train --prints`. The snow walk must set up first even though it appears last on the command line. The test checks the setup messages and a later engine report to confirm that the train controls playback.

More scenes: `--year` shows the weather of a year, `--ruin` lets a tower collapse, `--workshop` shows circuits and glass, `--reload` saves a world and compares it after loading (`[forger/reload] same=true`), `--land=1 --tour` visits the regions, a village, a temple and a tower of the open world. `--season=0..3`, `--weather=0..3`, `--seed=` and `--hour=` set the start. `--craft` steers a raft, `--cart` a cart, `--talk` and `--tasks` show villagers and the tasks of a new game, and `--reload-at=N` saves and loads in the middle of a scene. `--by-hand` leaves the steering to `--keys` of the guest test: `--keys NAME click:X:Y` moves the mouse there, clicks and takes a picture, `rclick` is the right button. A second game with `--join=127.0.0.1 --passenger` rides along with a host started with `--host`. With `--audio` the guest test records `sound.wav`. `--quiet=25` switches the log of the system off for 25 seconds, keeps the frame rates of that time and prints them afterwards. Only such numbers count, because the log slows the guest down. Without a 3D card `--fps-log` also prints `[forger/phases]`, the time of every pass.

`FORGER_MAP=map.ppm` lets the host test `forger_land` draw a map of the land. Worlds keep the number of the generator that made them (`land` in the save), saves without it use the first one.

The serial line `high quality picture on the graphics card, ready=true` shows that the scene goes through the textures of `render/post.rs`: occlusion, light shafts, glow, tone curve and smoothing. Without it the game uses the simple picture. The frame rate cannot exceed 62, the timer of the game sets this limit.

Build an image containing the current apps, compositor, libanyui, libphysics, libgl and matching video driver. Restart the guest after changing the image. Keep the serial output for the whole run. The GPU label means a guest graphics driver is serving OpenGL commands. VirGL can use a software host renderer such as Mesa llvmpipe. Identify both renderers when reporting results.

### Forger

```sh
/Applications/Forger.app --showcase --fps-log
```

The showcase starts a temporary world with seed 164, supplies, shadows and water reflections enabled. It never saves changes. Add `--software` to exercise the guest CPU renderer. Serial samples tagged `[forger/fps]` include elapsed time, frame count, renderer and internal resolution. Compare runs at the same camera angle after the chunks have loaded. The viewing distance adapts to frame rate.
On a CPU renderer, **Normal** uses half resolution on each axis for the scene. The HUD stays at the canvas resolution. Select **Hoch** for a native-resolution CPU comparison.

| Input | Expected result |
| --- | --- |
| Click inside the scene, then move the mouse | Capture the pointer and rotate the camera continuously across the screen edge. Arrow keys also rotate. |
| W, A, S, D | Move relative to the camera. The player stops on key release and on focus loss. |
| Space | Jump on solid ground or swim up. C descends in water. |
| G | Toggle flight in building mode. F or Space climbs, C descends. |
| E | Open the backpack and pause simulation. Press E again to resume with pointer capture. |
| 1 through 9 | Select a quick slot. In the backpack click a material to assign it to that slot. On the recipe pages the right button assigns what a recipe makes, once there is some in the bag. The wheel cycles through occupied slots while playing. |
| Hold left button | Strike the block under the crosshair. Look away to cancel. A completed strike adds the material to inventory. |
| Right button | Place the selected material against the targeted face. Trying to build inside the player leaves the stack unchanged. |
| Esc | Close an open backpack or release the pointer. Esc with a free pointer returns to the menu. |
| Alt+Enter | Switch to fullscreen and back. Check the crosshair and inventory hit targets after both transitions. |

With all nine quick slots occupied, obtain a pickaxe. Open the backpack, select a slot and click the pickaxe in supplies. Close the backpack and right-click a clear grass or dirt block. It should turn into a field. Check that the displaced stack is still in supplies and the pickaxe can till another block. Select a different slot and check that mining still uses the pickaxe.

In the backpack, craft one log into four planks, two stones into two bricks, three sand into glass, or two planks into a torch. A craft must consume the exact input and produce the exact output. Place the torch, then verify its narrow stem and illuminated tip. Check that the selected stack decreases by one.

The client and server share the world snapshot and compact block encoding in `libs/libforger/src/snapshot.rs`. The app converts snapshots and the world index to JSON in `save/format.rs`. Only `save.rs` chooses paths, keeps the original before upgrading an older save, and asks `files` to replace a file. The host test `forger_saves` covers the old block list, format 2, backups and rejected files. Set `WORLDS` to a comma-separated list of additional saves to exercise them in memory.

Launch without `--showcase` for the persistent world test. Create a named world with **Überleben** enabled. Verify empty initial supplies, gravity, fall damage, health recovery on land and the air meter underwater. A rescue returns the player to the starting area and retains the inventory. Mine two blocks and move beyond several chunk boundaries. Return to the hole, save via Esc and reopen the same world. Check the edits, position, mode and inventory. Older saves without a mode load in building mode.

#### World format checks

Forger expects a JSON object. A missing `format` field identifies a
legacy world. If present, its parsed numeric value must equal a supported
version. The host test also covers `1.0` and `2e0`, checks that only legacy
worlds get an original copy and verifies that rejected inputs leave no
extra files.

Use a disposable guest overlay for this check. The `scenes` build tries
to save each world it opens. Put one synthetic `world.json` per ID under
`/.forger/worlds/<id>/` in the test guest and run
`--showcase --fps-log --open=wide,part,empty,zero,array,newer,two,alt04`.
Use `{"format":4294967298,"seed":42,"blocks":"-3,68,2,1;"}` for `wide`.
Replace the version with `2.5`, `null`, `0`, `3` and `2` for `part`, `empty`,
`zero`, `newer` and `two` respectively. Use `[]` for `array` and a legacy
world with an unversioned list of block edits for `alt04`.

On 29 December 2026 two fresh LXE overlays of `6fe6ecbe7f40` (0.6.8375,
software graphics) used identical world files, textures and libgl. Before
#2634, Forger opened and rewrote the first five inputs. After the change
it refused all five. Both builds refused version 3. In each rejected
case the guest compared the original file with the bytes read back after
the save attempt and reported `opened=false` and `untouched=true`.
Both builds opened and saved version 2 and the unversioned world.
The latter had 2,500 block edits and a byte-identical backup. All seven
host tests passed, including an exact comparison of the 2,500 edits after
saving and reloading in memory.

A third overlay ran `--open=one,one,two,two,alt04,alt04` in one process.
For `one`, use version 1 with a single entry in `modifications` at
`(-3,68,2)` with block ID 1. Both versions 1 and 2 retained that edit
(hash `a5389620`). The legacy world retained 2,500 edits (hash
`9e7b5e45`) and an inventory total of 558. For version 1 and the unversioned
world, `copy=true` on first open compares the backup with the original
bytes. On reopening, `copy=false` compares that backup with the converted
file. The host test separately verifies preservation of the first backup.

#### Legacy world backups

Before converting a format 1 world, Forger writes `world.format1.json`
and reads it back. A previous backup can differ from the current save.
Forger accepts it if it still loads in the original format. If the path
is blocked or the backup cannot be read as a legacy world, loading stops
before the game receives a writable snapshot.

To reproduce #2638, use separate copies of the `one` fixture above. At
the backup path put a directory containing a file, an empty file, a file
ending after `{"format":1,"seed":` or an earlier valid world. Include a
world without a backup and a format 2 control. Use `--showcase --fps-log`
with `--open=` and a comma-separated list of the IDs. Repeat each blocked
ID twice to check that retrying still leaves the original bytes intact.

On 29 December 2026 the original build on LXE 0.6.8375
(`6fe6ecbe7f40`, software graphics) rewrote the 69-byte world as 4,925
bytes when a directory blocked its backup. In a fresh overlay with the
updated build, both attempts left all 69 bytes unchanged. The empty
and truncated backup cases also returned `opened=false untouched=true`
on both attempts. With a free backup path, the first save kept an exact
copy and the converted world reopened with edit hash `a5389620`. The
earlier valid backup and format 2 controls both allowed saving.

All ten host tests passed. They separately checked that the earlier
backup stayed byte-identical, that a write failure allowed a later retry
and that a read error after writing prevented conversion. The guest cases
used prepared files and directories. They did not simulate a power loss
or concurrent writers.

For a keyboard check, list two copies of the legacy world in
`worlds/index.json`. Block the backup path of the first with a directory
and leave the second free. On the same guest and build, starting with
`--fps-log --size=800x600`, Enter opened **Worlds** and three Tab presses
selected the first world. Two presses of Enter each produced a backup
error in the log. The list stayed open with “The world could not be
loaded.” Down selected the second world. The message remained visible
until Enter opened that world and the **Look around** tutorial appeared.
This checks recovery by choosing another world in the same process.

A separate guest on the same base checked recovery of the **same world**.
For ID `short`, place the 19-byte truncated backup above beside the
69-byte format 1 world. Run `--showcase --fps-log --open=short,short`.
Both attempts left all 69 bytes unchanged. After Alt+F4 (exit 0), move
the truncated backup aside in the guest and repeat the command.

The second process kept a byte-identical copy before conversion and
reopened the 4,921-byte save. Both successful reads reported one edit
with hash `a5389620`. On the second read, `copy=false` compares the
original backup with the converted save. This test used one VM session
and an explicit rename. Forger did not remove the damaged backup.

The separate Forger port at `ef848931c532` imported the complete anyOS
source selection from `5439f8562811` with `tools/fetch_anyos.py --from`.
The port's file adapter returns `std::io::Result`, so its missing-file
check uses `ErrorKind::NotFound`. Both offline checks passed with warnings.

```sh
cargo check --offline --locked --target x86_64-unknown-linux-gnu -p forger -p forger_server
cargo check --offline --locked --target wasm32-wasip1-threads -p forger --no-default-features --features native
```

The keyboard test ran on anyOS. The Linux client and WebAssembly checks
cover compilation only.

#### Linux server backup and restart

Build the same imported tree with `cargo build --offline --locked --target
x86_64-unknown-linux-gnu -p forger_server`. In the private test copy we
restricted the platform adapter to loopback and disabled broadcasts.
The three save and file modules matched the compilation checks above.

Give each case a fresh home and index one world named `Fixture`. Start
`forger-server --world=Fixture --port=25479` twice per home, keeping
the files between starts. For each successful start, send `--after=1
--tell=save` and then `--after=1 --tell=stop` from the same home.

On 29 December 2026 both starts exited 1 for each of five format 1
backup failures. The backup path held a directory with a sentinel, a
32-byte prefix, an empty file or a file with mode 000. In the fifth case
the path was free but the world directory had mode 0555. Each attempt
left the 69-byte source and existing backup contents intact. The separate
format 4294967298 case also exited 1 twice and kept all 53 bytes.

With a free writable path the server kept an exact copy of the format 1
world. With a valid earlier backup (seed 72) it preserved that copy while
converting the seed 71 world. The format 2 control created no backup.
All six successful starts exited 0. Each saved world contained the
format 2 edit `-3,68,2,1;` and matched its own first save byte for byte
after the second stop. These were separate processes on one host.

#### Terrain, trees and ground cover

The showcase generates two 512×512 atlases at startup, with tiles
of 64×64 texels each. Both atlases occupy 2 MiB in total before any
driver copies. The color atlas contains layered blades, leaf veins,
bark, end grain, soil and sand. Relief comes from a separate height
field. Central differences wrap inside the same tile. The normal atlas
encodes tangent-space normals in RGB and a tint mask in alpha. The
color atlas uses spare alpha on natural materials to soften fine
contrast in the distance. Both the block shader and reflection shader
inset tile coordinates by half a texel for linear filtering.

The mesher shapes the corners of neighboring leaf blocks together,
also across chunks. A free-standing column of three to ten logs rooted in
grass or snow with leaves above it draws as a tapered trunk with three branches.
The branch tips and grass are visual details. Walking, block selection,
saved edits and water rays continue to use the original voxel grid.
Remove the top leaves to check that the trunk returns to block faces.
Cover grass with another block, then mine it to check that the same
tuft reappears. Grass detail is omitted in the shadow pass and beyond
30 blocks from a chunk center.

Each chunk stores its terrain in vertical layers followed by crowns and
trunks, grass and finally water. The renderer tests each layer's bounding
box against all six camera or light clip planes and submits a single
contiguous range per visible chunk and pass. Look down from above a
cave, descend through its entrance and look up again. No walls should
vanish as the camera pitch changes. The first draw log reports the
visible chunk and vertex counts.

The shared terrain fragment program is in
`libs/libgl/src/rasterizer/terrain.glsl`. The software renderer uses a
specialized implementation for this exact source and interpolator order.
The single-threaded and parallel paths share the same shading code.
`shader_execution` compares 84 sample configurations with the GLSL
interpreter, allowing one code value per 8-bit channel. Cases include
explicit and tiled UVs, partial shadows, relief, tint and fog.

#### Water reflections

The **RT** toggle enables secondary rays in the water fragment shader.
On enable, check the serial log for `driver fragment shader` or
`CPU fragment shader`. A failed shader link or missing terrain texture
disables the toggle and leaves the plain water pass active.
The current NVIDIA, AMD and VirGL interfaces expose no callable hardware
ray-tracing pipeline. `libgpu::Adapter::capabilities().hardware_ray_tracing`
therefore remains false. Even on a host with dedicated RT units, `hw=1`
reports a guest graphics driver. Verify the host renderer independently.

The trace uses a 128 × 32 × 128 volume starting one block above sea level.
The 32 horizontal slices form a 128 × 4096 RGBA8 texture (2 MiB). Each
occupied voxel stores two tile indices for the exposed side and underside.
Empty cells encode the largest aligned empty cube around them within a
16³ tile. For each probe the shader advances to the nearest forward exit
plane. This skips empty stretches while preserving one-block posts, gaps,
trunks under leaf canopies, and the undersides of bridges. On a hit, the
entry plane gives the face normal and the coordinates in the same texture
atlas as the block renderer. Turning on **Shadow** also allows a visibility
ray from a lit reflected face toward the sun. A blocker removes direct
illumination while leaving ambient light in the reflection.

The traversal is bounded to 32 blocks and 16 probes for the reflection,
with up to eight additional probes for sunlight. Running out of probes
or leaving the local volume gives sky or unoccluded sunlight. Dense
geometry can therefore lose distant detail. Glass and leaves are solid
reflectors, thin torches are omitted, and submerged terrain uses the
existing water pass. Only the water surface emits reflection rays.
Changing a block under a canopy invalidates the volume even if the top
of the canopy is unchanged. The RT switch skips the volume upload and
ray queries when turned off.

Look across the water toward a sunlit bank. Place a post at the water's
edge, extend a bridge over the water, and verify that the gap beneath
the bridge still shows the bank. Toggle **Shadow** and **RT** separately.
The `forger_visuals` test checks all 8,192 voxels of a synthetic chunk
against an independent empty-cube reference. The `shader_execution` tests
run the actual GLSL and voxel encoder in the interpreter, including a
shadow cast by an overhanging block, its removal, a shallow corner
crossing and a bottom-face hit. Small errors in the interpolated height
can put a water fragment just below the volume. The shader snaps the
height back to the horizontal water plane, and a regression exercises
values on both sides of that plane.

The compiler reuses expression temporaries at statement boundaries.
TGSI reciprocal reads one component, so the emitter swizzles and divides
each axis independently. The voxel texture stores the reciprocal cube
size in its blue channel to avoid repeated division in the traversal.
The `gpu_shaders` test checks sampler assignments and verifies the TGSI
text still fits a single VirtIO Submit3D transaction.

#### Recorded showcase on a shared RTX 5090

The KVM guest used VirGL with a shared NVIDIA EGL context. Run
`python3 tests/graphics/shared_gpu.py --host-gpu nvidia --forger --capture-fps 60`
on a host with permission to share the selected render node. The GPU run
linked all five programs, including the reflection shader, and reported
`water reflections via driver fragment shader`. The timing samples below
cover the 15-second recording after initial chunk streaming.

| Rendering mode | Samples | Median FPS | Range |
| --- | ---: | ---: | ---: |
| 800×600 window, forest and voxel traversal | 8 | 61.5 | 60–62 |
| 1024×768 fullscreen, forest and voxel traversal | 7 | 62 | 61–62 |
| 800×600 window, voxel traversal before forest changes | 8 | 62 | 61–62 |
| 1024×768 fullscreen, voxel traversal before forest changes | 7 | 61 | 61–62 |
| 800×600 window, earlier height field | 8 | 62 | 60–62 |
| 1024×768 fullscreen, earlier height field | 7 | 62 | 60–62 |

The recorder sampled the shared framebuffer at 60 Hz. The forest run
had 847 changes across 900 frames with six late samples. Before the
forest changes the voxel run had 864 changes with two late samples.
The earlier height field capture
had 861 changes with five late samples. Each run used the game's 16 ms
timer. These measurements do not establish display latency, peak speed
or dedicated ray-tracing throughput.

With the same forest mesh and initial camera, the old draw selection
would submit 104,022 vertices. The new ranges submit 51,294 vertices,
a 50.7% reduction. The earlier log counted 143,694 candidates before
applying the direction test. Run `showcase_visibility_compares_the_same_mesh_and_camera`
in `forger_visuals` to reproduce the comparison. The new guest log
confirmed the same 51,294 vertices across ten chunks.

An earlier run of the same voxel code, concurrent with a software-rendering
guest, failed the FPS check. Its last sample after the return to windowed
mode counted one frame in 1,575 ms, rounded down to zero FPS. The cause
remains open. A completed recording alone is insufficient to pass this
check.

A separate four-vCPU guest using standard VGA and `--software` reported
`water reflections via CPU fragment shader`. The first forest build
measured 6–7 FPS at 400×300 internally and 4–5 FPS at 512×384 after
the fullscreen transition. With the new CPU terrain path and visibility
tests, the five window samples were 11, 10, 15, 14 and 15 FPS. The
fullscreen samples were 14, 8, 9 and 8 FPS. The first interval spans
the switch in resolution. Host load and adaptive viewing distance can
affect both comparisons.

### GL Demo

Enable FPS logging and record the `[gldemo/fps]` samples. Drag left to orbit and right to zoom. Verify both zoom buttons and the Boing button. Toggle RT to see floor reflections of the bouncing objects. Disable Shadow while RT remains enabled and check that reflections remain. Re-enable shadows, toggle HW off and on if available, then enter and leave fullscreen. Check for continued serial samples, valid full-frame content and responsive controls.

RT computes one analytical reflection per floor fragment in the active shader backend. It intersects the oriented cube and ellipsoids derived from the exact animated model transforms of the soft bodies. Five depth samples filter the shadows. The VirGL compiler emits nested TGSI branches around guarded operations, including texture samples and ray intersections. The shader regression checks that shrinking the horizontal axis changes a reflected hit into a miss.

## Shared ray and shader checks

Run the shader checks above and the isolated library tests from the repository root.

```sh
export RUSTUP_TOOLCHAIN=nightly-2026-06-11
root="$PWD"
d=$(mktemp -d)
(cd /tmp && cargo test --release --locked --target-dir "$d/target" --manifest-path "$root/libs/libgpu/Cargo.toml" --lib) >"$d/libgpu.log" 2>&1
```

For the guest check, boot x86-64 anyOS with QEMU/KVM, four vCPUs, 2 GiB and 1024×768 virtio-vga-gl via SDL on Xvfb with Mesa llvmpipe. Run `gpuinfo --test`. The renderer first compares a 32×24 transformed ellipsoid against the CPU implementation and falls back on failure. The diagnostic then compares every pixel of two 96×64 renders. On this run both used `FragmentShader`, with zero mismatches in 6,144 pixels each (one RGB level of tolerance), including 316 ellipsoid hits.

With the same configuration, GL Demo logged 62 FPS in ten consecutive one-second samples after enabling RT with shadows. `/Applications/Forger.app --showcase --fps-log` logged 54–62 FPS over nine samples at 800×600. Both reported `hw=1`, which confirms guest 3D dispatch. Mesa executed the work on the host CPU. The demo has a 16 ms frame cap, so these checks establish functionality only. The separate RTX 5090 run above covers Forger on a shared physical GPU. Dedicated ray-tracing units remain untested.

## Timing the software shader

After building the host checks above, run the optional timing comparison.

```sh
"$d/shader_execution" --ignored --nocapture > "$d/benchmark.log" 2>&1
cat "$d/benchmark.log"
```

The test evaluates one floor fragment from the real demo, with ray tracing and shadows disabled. It compares the same compiled program with and without skipping inactive branches, using seven groups of 20,000 invocations per case. One x86-64 host run measured medians of 873 and 202 ns per fragment respectively. This isolates interpreter work. Whole-frame timings also depend on the driver, geometry, texture filtering and presentation.

For a guest comparison, the four-vCPU test with the GL Demo at 520×460 and VirGL backed by llvmpipe logged 47–48 FPS through the final sequence of button presses. The same guest switched to the CPU shader and back, entered 1024×768 fullscreen, and returned to the window. The CPU-only Forger showcase with shadows and reflections reached 6 FPS at native 800×600 in one run. With a 400×300 internal scene and an 800×600 HUD it ranged from 8 to 15 FPS during a separate run. Concurrent workloads varied, so these short samples are useful for smoke checks only. Direct hardware drivers need separate validation.

## Villages, workbench and tasks

`--showcase --land=1 --seed=42 --village` stands at the well of a village, one
house has a hole that its people close again. `--talk --tasks` speaks to
somebody every five seconds, first the question, then the swap, with the tasks
of a new game in the corner. `forger_life` covers the day of the people, mending
and swapping, `forger_net` the same for guests of a server.

`forger_market` checks the rules of `life/market.rs`: stocks settle, what is
brought gets cheap and dear again, nobody gets rich by swapping in one village,
friends get more, rumours name a village where the goods are worth more, and
broken houses make people refuse for a while. In the guest,
`--showcase --land=2 --seed=42 --talk --tasks --reload-at=28` swaps at a station
village and compares the markets after loading (`[forger/reload] markets same=true`).

`forger_machines` hangs a wheel into a river, runs belts around a corner and
rides a lift, `forger_net` does the last as a guest. `--showcase --land=3
--seed=42 --works --reload-at=35` builds a yard with all of it beside a river
(`forger: works running=14`, `[forger/reload] lifts ...` has the same heights
twice). All 256 numbers of cells are in use now, the next block needs wider cells.

`forger_finds` walks from the gate of every old tower to its chest, looks for the
hidden room, opens chests once and follows charts; `forger_net` does so as a
guest. New worlds have land 3 for this, `forger_land` pins the sums of the older
ones. `--showcase --land=3 --seed=42 --crypt --reload-at=46` shows a tower, its
chamber, the chest and the map (`[forger/reload] charts same=true`).

`--front` looks to where a storm front comes up, breaks and stays. `--ice`
lets a lake freeze over, cuts a hole and breaks through in the thaw. `--burrow`
goes down a pit into a tunnel, by day alone and with a torch, and ends at a
shore. `--hillside` digs into slopes, stands close to the wall and looks along
it, where only rock may be seen. `--story=flock` shows sheep and wolves, `--story=glass` a house of glass
in winter and the mail train. `--peaks`
shows distant mountains for eight seconds each at noon, with a low sun in the
south and in the north, at night, before a front and in the storm. `--ship
--weather=3` sails in rough water. The rules have host tests: the front and the
waves in `forger_waters`, rafts on waves in `forger_craft`, the shadows of
mountains in `forger_distant`, people who meet in a village in `forger_life`.

`--anchor --weather=3` leaves the ship at once: the log line `forger: at anchor`
must show it heave and tilt, its deck is dry and its torches go out in the rain.
Rules in `physics/mooring.rs` (blocks for the world, seen on the waves) and
`sim/torches.rs`, tests in `forger_craft` and `forger_torches`.
`--showcase --land=1 --seed=42 --craft` builds a raft on the nearest open water,
sails it in bends for twenty seconds and gets off. `--ship` does the same with
a mast and nine sails along the keel behind a sheet across the course: the cloth
of one sheet bellies out as one, to lee, and the ship leans. `forger_craft` covers rafts
and carts: floating, steering, climbing a block, mooring and what is refused.
`forger_net` lets two guests ride together.

`--showcase --wagon` couples a track wagon before the engine in the campaign's
first station and lays the old line while it drives; the log names place, speed
and rails left. `--story=2` plays the second chapter from its first task on,
`--story=ride` only its last one. `--story=3` plays the third chapter,
`--story=water`, `--story=houses` and `--story=storm` begin at the river, at the
new houses and before the storm, which comes sooner there. `--cast` shows the
main persons beside each other. All of them but the last need nothing else: the scene makes a
campaign world. `--story=errands` plays side tasks: pages in old places, a yard, a school, a raft and the diary. `--story=fire` burns a forest and puts it out with buckets. `--story=express` drives the high-speed train of the campaign under its wire and against the clock. `--story=mine` digs three people out of a buried mine. `--story=debts` carries salt past guards at night, caught once and unseen after that. `--story=wolfhunt`, `--story=sheep` and `--story=meat` follow the prints of the wolves and go one of the three ways each. `--story=shed` digs out the second engine and starts the race. `--story=plant` goes through the ruin in the
fog, reads its diaries and answers the question after them. `--story=stone` shuts the old
core in, waits for the fog to lift and closes a leak. `--story=flood` builds a dam before the lower houses and
lives through the flood with the power line held, `--story=dam` with the houses held. `--story=sun` lights the ring of the last
chapter, gives two towns their power and tells the end, `--story=meters` and `--story=tower` answer
the last question in the other ways;
then a village grows. `--story=light --hour=22` plays the fourth: five villages have
light, a mast falls out of sight, the gap is closed, and at night Levin comes to
saw another one and is caught. Goods come from nowhere there, the people and the rules do not.
`forger_train` covers the wagon's laying, slopes, supply and stops,
`forger_land` joins the stops of twelve campaign lands, `forger_story` checks
that somebody always tells of the main task, on every way through the decisions.
`forger_flood` covers the
lower houses, what makes a dam tight, the bridge that goes and the room for towns.
`forger_homes` covers what makes a house fit to live in, `forger_machines` the
water ram, its height and its pipes, `forger_life` that a storm sends people home.

`--showcase --train` lays a ring of rails with a hill and a siding around a
lake, stokes a steam engine and drives it round, first from the cab, then seen
from outside. `forger_train` covers laying, slopes, switches, coupling, coal and
derailing, `forger_net` a guest who drives and another one who rides along.

`--showcase --hull` walks against a coach and rides along on its roof, with the
place beside or above it in the log every second.

## Houses, mines and power lines

`--showcase --home` builds a furnished house, a generator with a line of
masts and a mine with a chamber, and visits them one after the other.
`--stop=7` begins in the chamber, where the props are taken away and the roof
comes down. `--backpack` and `--crafting` open the pages of the supplies.

`forger_home` checks the rules without a window: things of several cells are
put down and taken away as a whole, ladders fall with their last wall, a
generator feeds a lamp over masts until its coal is gone, one battery feeds
64 cells of cable, and grown rock comes down over a dug room that is too wide.
Rock reaches two blocks from a wall or a prop, earth one. It crumbles for
about two seconds first, and a prop put up in that time holds it.

## Keeping animals

`--showcase --farm` shows a pasture with a shed, hay, grown animals and young
ones, and one that is tied to the fence. With `--reload-at=6` the herd is saved
and loaded, the log compares food, wool, age and ropes before and after.

`--showcase --gate` calls a helper out of that pasture through its shut gate and
prints every second where it is and whether the gate is open.

`forger_farm` checks the rules: a fence holds everybody and an open gate lets
them out, a rope pulls and holds over an edge, hungry animals walk to a bale and
eat a quarter of it, only who eats gives wool, milk and eggs, a fed pair
gets young after the mother carried them, coats come from both parents, the young
follow their mother, wild animals pair only in spring, and a farm waits while nobody is near. `forger_net` lets a guest
feed, lead and shear.

Seen in anyOS over VirGL: ram, cock and bull, three coats, a calf. 30 to 57 frames
a second at 800x600 while the computer was busy with other work. Not seen in a
picture: a birth.

## Fishing

`--showcase --land=2 --seed=42 --fishing` stands at a lake and fishes with the
calls a player makes: throw, wait for the bite, strike, reel in and let go in
time. `--by-hand` leaves the rod to the mouse.

## Plants

`--showcase --land=2 --seed=42 --garden` shows wheat in all its stages, small
trees and bare earth, and lets everything grow fourteen times as fast. The rules
are in `forger_plants.rs`. Checked in anyOS over VirGL: 43 to 57 frames a second
at 800x600. Not checked: sowing with the mouse, and a field seen by a guest.

## Flowers, bees and insects

`forger_insects.rs` checks the rules: where flowers and nests are, dyes, how bees gather,
divide, sting and help wheat, when each insect flies, and what a net catches.
`--showcase --land=6 --seed=42 --meadow` shows all flowers, hives and a nest,
`--meadow=night` the fireflies and lanterns, and `--meadow=bare` the same place without
flowers and insects, to compare.

Checked in anyOS on 28 December 2026 over VirGL with Mesa on the processor: the pictures at
noon and at night. Without a 3D card, on a busy host at 400x300, `--meadow` had 7 to 8
frames a second and so had `--meadow=bare`; drawing the land near the eye took longer
with the dense beds. Not checked: a shared graphics card, the sounds, the net and the
honey with a mouse, and a guest.

## Tokamak

`forger_tokamak.rs` checks the rules alone: cooling, lighting, the balance after the
heating goes off, warm coils, too much gas, a worn wall. `forger_ring.rs` builds a
whole one with `demo/ring_yard.rs`: it starts with borrowed power and then feeds its own
coolers and pumps; heaters draw only what somebody asks for; a gap ends it; iron
mends it; a still drips. `forger_net.rs` lets a guest steer one.
`--showcase --ring` cools, lights and overloads one in anyOS.

## The whole way

`forger_way.rs` begins with bare hands and ends with a burning Tokamak, only with the
rules of the game: it digs tunnels through the real land and takes the ores they show,
fills real flasks, finishes all sixteen topics, runs a reactor for 40 quiet minutes and
lights the ring. It fails if something cannot be had. It also adds up the time: 22 hours
of pure work without looking around, building nicely or getting lost. Two things are
reckoned and not played: riding (10 blocks a second) and the power the villages take.

Reactor and Tokamak are also built block by block at the nearest flat shore, with wet
concrete on forms and water that comes by a ditch. Water never rises above the lake, so
the ditch has to lie at its surface. `--way --land=3 --seed=42` shows the same in the
guest, only faster.

## Diving

`--showcase --land=2 --seed=42 --dive` goes below with gear, looks at the diver
from outside and then takes the gear away until the senses fade. The rules are
in `forger_diving.rs`. Checked in anyOS over VirGL: 39 to 60 frames a second at
800x600. Not checked: another player who dives, and the sound by ear.

`forger_angling` checks the rules: fish never leave the water, keep together and
flee, the float flies onto the water or comes back from the land, who misses the
bite loses the fish, twelve fish of each kind are landed by reeling with patience
(ten of twelve here) and torn off by pulling without a pause. `forger_net` lets a
guest catch a fish in the lake of the host.

In anyOS over VirGL the scene has 60 to 62 frames per second at 800x600. Without
a graphics card (400x300 inside) it is a heavy view: 25 to 34, most of the time for the
water itself.

## Railway lines

`--showcase --land=2 --seed=42 --line` shows the first station, a viaduct and a
tunnel. The opening view looks along the platform at the locomotive.
`--journey` gets on the waiting train and drives east. The log shows position,
speed, steam and whether the land ahead is loaded.

Without `--land`, the three railway scenes `--line`, `--portal` and `--journey`
use the current world generator. An explicit land number still wins. Use
`forger_guest.py --check-line --series 1 --seconds 3` with a scenes build to
check that the default tour finds a train and at least three views.

`--fresh` makes a world like the start page does and opens it.

`forger_line` follows the rails of twelve worlds over four stops without a gap
or a step, compares them with the land as made, and lets the waiting train drive
to the fourth stop, with a rest at every water tank: about 22 minutes.
`forger_land` keeps sums of the two older ways of making land, they must never
change.

## Fire

`--showcase --land=2 --seed=42 --blaze --hour=20` sets a wooden hut on fire,
`--camp` instead shows a campfire with a fish on its spit from close by.

`forger_fire` checks the rules: only what is fuel burns, and only with air; fire
runs with the wind; rain ends what lies under the sky and nothing under a roof;
water beside it ends it; charges go off; the number of burning cells is limited.
A campfire eats one log after the other, turns to ashes, grills, and lights hay
that stands beside it.

## Death

`forger.rs` checks that nobody dies twice and that the dead are not hurt or
healed, `forger_net.rs` that all others read who has died of what, that creatures
leave the dead alone and that a guest who left while dead comes back at the first
place. `forger_saves.rs` checks that the number of deaths and a death that was not
confirmed yet are saved. By hand: a saved world with `survival` and `y` 170 begins
with a fall; the text, the line in the chat and the number have to appear, and
Enter or a click leads back to the first place.

## The own hands at work

`--showcase --hands --hour=11` (requires `scenes`) digs one block again and again
from the same place, six seconds each, resting for the first of them: dirt with
bare hands, a log with the axe, stone with the pickaxe, stone broken off after a
moment, log and stone in turns, stone in a tunnel with the nose to the wall, and a
log with bare hands. Then it begins anew. Each part is announced in the output.

`forger_swing.rs` checks which tool belongs to which material, that the last blow
breaks the block at every frame rate, that breaking off strikes nothing, that one
tool goes down before the next comes up, and that nothing reaches into a wall.

## Volcanoes and lava

`--showcase --volcano --hour=16` (requires `scenes`) flies to the nearest volcano
and wakes it: rumbling, the eruption from above, the side on which lava runs down,
the view from afar and a lake of lava below. On a slow machine the scene makes
extra steps, so it stays with the clock.

`forger_volcano` checks where volcanoes stand and what they are made of,
`forger_lava` how lava flows, cools, burns and meets water, and a whole eruption.
`forger_net.rs` checks that a guest goes to a volcano and sees it erupt.

### Detached lava (#2653)

With `scenes`, run `--showcase --fps-log --spill --hour=17 --size=800x600`.
At two seconds three individual lava blocks drop into stepped channels.
Water borders the last channel. Check the sum of `liquid` and `basalt`
in every spill report from that point onward. It should stay at three
through cooling. The advance is the furthest horizontal displacement
across the channels, in blocks.

In the original simulation the very first step turned one falling block
into two and a stack of three into four. Four host cases now count lava
and basalt at each of 450 steps. They cover a staircase, a stack meeting
water, cutting a channel and isolating a pocket on an active slope.
The stack must produce exactly one hiss. The existing steam effect
requires at least 20 spray units per burst.

This is a whole-block model. Natural lakes and craters remain sources.
Supply links and time left before hardening are local to the running
simulation. Saves retain block changes.

On anyOS 0.6.8375 (6fe6ecbe7f40, software rendering with libgl from
01fb29d60260), all 25 samples from 2 through 80 seconds accounted for
three blocks. The first basalt appeared next to water at 7 seconds.
The furthest drop advanced eight blocks by 8 seconds. The first reports
with two and three basalt blocks came at 35 and 50 seconds respectively.
The snapshots show the deposits. They do not resolve the steam burst.

## Hunting

`--showcase --hunt` stands before a herd of deer and boars, draws the bow with the
calls of a player and shoots the nearest deer. `--tracks` instead lets them run away
from close by, their prints stay in grass and earth.

`forger_hunt.rs` checks without a window: how close somebody gets who runs or creeps,
against or with the wind and in rain, that a deer flees and a boar strikes back, the
arc of an arrow by how far the bow was drawn, that it burns after a flame, sticks and
is found again, and that it stays in an animal that falls. `forger_net.rs` checks that
a guest shoots only with bow and arrow and sees the arrow where the host has it.

## Spiders

`--showcase --spiders` lines up a tame, a warning, two angry spiders of different size,
one that moults and one with plates, next to two empty skins, and turns them every three
seconds. `--spiders=night --hour=23` leaves them alone at night, with the fishing rod in
the hand of the player. With `--reload` the tame one has to be the same after loading.
`--lure=small` throws the line at a small spider and tames it, `--lure=large` pulls silk
off a large one.

`forger_spider.rs` checks without a window: where and when they come, also by day in caves
but not in the light, the warning, how far a blow throws one and that it grows where it lands, the arrow, moulting, the rod with small
and large ones and a torn line, what a tame one does, bait, and armour. `forger_lab.rs`
covers chitin and gel, `forger_net.rs` what a guest sees of a spider.

## Caves in limestone

Lands since version 7 have them; older lands and the campaign keep every block they had.
`--showcase --karst` visits the kinds of finds one after the other, each for 24 seconds:
a lake, a siphon, crystals, a fireplace with paintings, a grave, a den with bones and a
hollow with bad air. `--karst=lake` (or `siphon`, `crystals`, `hearth`, `grave`, `den`,
`gas`) stays with one. A renderer in software needs most of that time to build the walls;
until then the sky is seen through them.

`forger_karst.rs` checks without a window: that lands 0 to 4 are the same block for block,
that chunks do not depend on the order they are made in, how much of the ground is hollow,
that every kind of find exists and stays in its square, that no lake leaks and that a
tapped one runs dry, torches in bad air, dripstone that falls with its ceiling, what lies
in graves, bats, and olms and fish that stay in their lake. `gpu_shaders.rs` keeps the
water shader below 64 KiB: with reflections only 16 bytes are left.

In 512 x 512 blocks (seeds 42 and 77777) one system now reaches from side to side with 55
to 62 % of all hollow space. In land 4 the largest had 3 to 5 %.

## Laboratory

`--showcase --lab` shows three flasks in a wooden room, opens the page of the middle
one after 12 seconds and pours acid into lye, and after 24 seconds uses acid on a gold
ore and fertilizer on grass outside.

`forger_lab.rs` checks every reaction, its heat, what boils over and what does not,
that nothing comes from nothing, and what acid and fertilizer do. `forger_net.rs`
checks that a guest works at the bench of the host with own supplies only.

`forger_lab` also covers cement, coloured glass, the hardening of concrete and how
far it reaches. `--casting` pours a bridge over boards and takes them away once it
is hard, `--rolling` lets stones loose above a steep slope. Both were watched in
anyOS over VirGL, the concrete scene also without a 3D card. Mixing and pouring by
hand and guests in a shared game are not checked yet.

`forger_physics` pours heaps of sand and gravel and opens a bin, `forger_relief`
checks their shape on land, floors and bridges. `--sandbox` shows both, `--chapel
--hour=8:20` a hall with the morning sun behind coloured windows. Coloured light
needs a graphics card.

The small texture atlas has 16 by 8 places, 64 points each. On graphics cards every
material is a layer of a texture array with 512 points and all its smaller levels,
colours as BC7 and slopes as BC5. `textures/blocks.rs` packs them at build time, a few
seconds for all. `forger_visuals` unpacks them by the published layout and compares
them with the painted ones: 35 dB for the worst material, 54 dB in the mean.

## Start

The build paints all materials once (`tools/forger-textures`) and puts them into
`Forger.app/textures`, about 53 MB. `materials.rs` reads them in a thread. The game
begins with the levels from 64 points down and takes the large ones over in parts of
3 MB per picture (`render/layers.rs`). A card or driver without arrays, BC7 or BC5
gets tiles of 256 points in one picture, which the game paints itself. Every file carries a sum of the sources that painted it. A file that is
missing, cut off or of other sources is painted in the game instead.

`splash.rs` shows the start picture as soon as the window is there. It goes away
once the large tiles are in place, after 1.3 seconds at the earliest and about 4 at
the latest. `forger_guest.py --loading 9` takes pictures of it, which slows the guest
down, so times come from a run without. The log tells how long every file took and
when the menu was ready. `forger_visuals` checks files, start picture and sparks.

## Mist, light under water and heat

`render/air.rs` decides what hangs in the air, `FS_MIST`, `FS_BEAMS` and `FS_PICTURE`
draw it on graphics cards:

- `--fishing --hour=6:40 --season=2`: mist over low ground and water at sunrise. It is
  thickest in autumn and gone by half past nine.
- `--fishing --dive --hour=11`: shafts of light below the surface, the view sways.
- `--blaze --hour=10`: air over flames bends what is behind it.

`--express=built` makes the overhead line, the substation, the generators and the train from the bag and puts every part down with the right button before the ride begins.

`shader_jit` runs 3000 random programs with nested branches through the compiler for the processor and through the interpreter. Both have to leave the same values.

`shader_execution` checks that `dot`, `length` and `normalize` of two components never
read the rest of a register. One undefined component had made whole pictures black.

## Sloping land

`forger_relief` checks the heights: neighbours meet without a gap, dug or
built columns keep their edges, feet go up and down a slope but not through a
wall, and animals stand on it. In anyOS over VirGL (800x600, a busy computer)
the tour of the open world ran at 34 to 62 frames a second. Walking, digging
and placing blocks on a slope by keyboard and mouse were checked there too.
Without a 3D card (400x300) the same tour ran at 37 to 50 frames after
`render/shade.rs` began to limit how often the processor draws the shadows
(before, one drawing took up to 150 ms while land was loading). The burning hut
ran at 37 to 57, a lake that fills the picture at 25 to 28, below the goal of 30. A world with 2925 changed
blocks was the same after saving and loading. The first click only takes the mouse, so a
test by hand starts with `click`; `hold MS` keeps the button down to dig.

`forger_physics` lets blocks go on open hillsides: a stone came 9 blocks far
on a gentle hill and 12 on a steep one, up to 9 blocks a second fast, and sand
stayed where it fell. `forger_visuals` checks the round cactus and its arms.

Where two materials meet, `mesh/ground.rs` tells the shader the second one and
its share at every corner, and noise draws the border. `forger_visuals` checks
that both sides see the same share and that no floor, ceiling or wall of a cave
looks out of a slope. The processor renderer still shows straight borders.

`--showcase --prints` walks through snow and looks back at the own prints. They
are dents in the shade of their rim, left and right in turn. `forger_life` checks
who leaves them where and how long they stay.

`--showcase --litter` throws tools and small blocks on the ground. They have to
lie on a side, tools on their broad one, and `forger_physics` checks the same on
level ground and on a slope.

## Leaves

`mesh/foliage.rs` makes the single leaves of a chunk, `render/foliage.rs` keeps
them for the chunks around the eye and draws a part of them that grows with
nearness. They throw no shadow. `--bare` leaves them out, to compare what they cost.

## Water as a mirror

`render/mirror.rs` draws the land and everything that moves once more upside
down, at half the size and up to 112 blocks away. `render/plane.rs` turns the
view over at the height of the nearest water in view and lays the near plane
into it, so the ground of the lake is cut off without a test per pixel. Water
at another height mirrors only the sky. Without a graphics card and with ray
tracing the older way in `FS_REFLECT` is used. To look at it:
`--fishing --land=3 --seed=42 --hour=10` and `--pond`.

## Learning helpers and night walkers

`tests/graphics/forger_learn.rs` checks the rules of `life/learn`: a building
that was watched is built again elsewhere, turned towards the look of the
master, with exactly the blocks taken from the supplies; missing material is
named; practice makes faster up to a limit; the helper brings what the master
digs for and leaves alone what somebody built; ways lead around places that
hurt; the choice of tactics follows what works and changes when that changes.

`--showcase --apprentice` shows it: a tower is built, the helper looks on and
builds it once more. `[forger/apprentice]` prints its order, load and practice.
With `--reload-at=45` the world is saved and loaded, `learnt same=true` means
that nothing was forgotten.

`--showcase --portraits` holds the helper and a night walker in front of the
player, from three sides, carrying, walking and standing.

## Research, power and the reactor

`forger_reactor.rs` checks the rules of a core and of the topics alone,
`forger_plant.rs` a whole plant in the world: it starts with a generator and
then feeds its own pumps; with a cut line it melts, and with falling rods it
does not; a line that has to give too much goes dark; a village gets electric
lanterns and loses them; glowing stone shows itself beside a mine; every deed a
topic asks for can be done. `forger_net.rs` lets a guest study and steer.

`forger_steam.rs` checks coal power stations: draught, a dry boiler, a lid on the
chimney, two boilers on three turbines, a belt and a goods wagon that bring coal.
`--showcase --coal --land=3 --seed=42` shows one. Measured in anyOS over VirGL on an
RTX card at 1600x900: medians of 46 to 61 pictures a second by day and at night.

`forger_express.rs` checks electric trains: no power, no ride; the wire from mast to
mast and around a curve; masts from the track wagon; what a weak line leaves over, two
substations on one line; braking before curves and the end of the track.
`--showcase --express --land=3 --seed=42` drives one along the first miles of the old
line. Measured in anyOS over VirGL on an RTX card at 1600x900: medians of 43 to 51
pictures a second by day.

`--showcase --story=cape --hour=22` shows a lighthouse at night and somebody who fishes
through the ice in winter; `forger_angling.rs` lands the fish from there.

`--showcase --plant` runs a plant from its start to the meltdown, with the
pages of panel and desk. Measured in anyOS over VirGL on an RTX card at
800x600: 58 to 62 pictures a second, 46 while the page of the desk opened. With
`--reload-at=34` the running core and the research were the same after saving
and loading. `--showcase --grid --land=3 --seed=42 --hour=22` shows a village
with electric lanterns. `--open=ID` goes on with a saved world.

## Servers

`forger_access` checks who may come in (players at once, connections and calls
from one address, waiting after wrong passwords, names that belong to a key,
bans), `forger_rules` the settings file. `noise_host.sh` runs the tests of
`libs/libnoise`, also against the independent implementation `snow`, and
`forger_gate`: right and wrong passwords, a false server, other versions,
garbage. In anyOS: `--company --join=127.0.0.1 --password=Eikdal1903` starts a
server with a password and joins it; any other password is turned away.
`forger_retry` checks when a guest calls again after a broken connection. In
anyOS: `--outage --join=127.0.0.1` kills the server after 26 seconds and starts
it again five seconds later. The guest has to come back without help.

Run `forger_guest.py --software --check-outage` with a scenes build in
a fresh overlay. The test sends no input between the two connections.
It checks that both servers accept the same player name on port 25733
and that the client reports an in-game frame interval after the second
join. The server process stops abruptly in this scenario. An orderly
shutdown returns the guest to the title menu instead.

On 29 December 2026 both Outage servers accepted the same guest in an
offline LXE VM (0.6.8375, `6fe6ecbe7f40`, software rendering, scenes
build `c8d18e2381f2`, libgl `b6507dfb0c5e`). After the second join the
client showed “Connected again.” The in-game flag stayed set during
the interruption, so the frame reports alone cannot confirm a connection.
All four host tests in `forger_retry.rs` passed. This run checks loopback
recovery only. It does not check recovery of unsaved changes.

`--crowd=14 --join=127.0.0.1 --password=Eikdal1903` starts a server and
fourteen guests over real connections. They walk, write, break off in the
middle and come back. Every ten seconds the log tells how many came, broke off
and stayed away, and the longest turn of the server.

`--night --host --hour=22 --day=2400` opens a room with two beds. A guest comes
over a real connection, lies down, gets up, and later both sleep until morning.

`forger_net` also reads commands (`/time`, `/weather`, `/tp`, `/give`) and carries
them out for guests, `forger_access` checks who is trusted, `forger_orders` the
orders. That the server only stores what a guest asks, until somebody with the
door looks at the rank, is part of `forger_net`.

## Opening a world from the pause

`forger_rules` checks what the page may set: the internet only with a password,
the password never in the file, nothing opened if it could not be hashed.
`forger_bag` checks the supplies in windows from 640x480 to 3840x2160: every cell
can be reached and clicked where it is drawn, and the slots below stay free.

In anyOS (VirGL, 27 December 2026), played by keyboard: a campaign was opened for
16 players with a password and the internet switched on; three programs without a
window joined with that password, and one was sent away. An invitation
was copied, and pasted on the page for joining. Not tried: a real connection over
the internet, two separate computers.

`--visitors` starts three guests who keep trying to join this computer. In
`forger_guest.py`, `wait MS` waits between keys; a key held for N ms keeps the
next one back for twice as long.

## Campaign with several players

`forger_crew.rs` checks the rules: everybody gets the letter, two guests bring
parts of the same task, one answer counts for all, leaving takes only the own
part, and damaged messages are refused. `forger_saves.rs` writes a world with
animals, research, flasks, a reactor, a boiler, a tokamak and a lift, reads it
as a server does and writes it again: both files have to be the same.

In anyOS, `--together --join=127.0.0.1` starts a server with the campaign and
joins it as a guest. The guest walks to Jorin and brings ore and coal, the task
is done and the next one begins. Then the server gets the order to stop, and a
second one has to open the same port and know the tasks that are done.

On 29 December 2026 a single offline LXE guest (0.6.8375, `6fe6ecbe7f40`,
software rendering, scenes build `c8d18e2381f2`, libgl `b6507dfb0c5e`)
ran this check with `--showcase --fps-log --size=800x600` added. The
first Eikdal server started with one completed task. The guest reported
60 coal at 21 seconds and zero at 24 seconds. The screen showed
“Task done: An engine without rails” and listed “Below the ground”.

The first server saved and exited with status 0. The next server opened
Eikdal on the same port (25733) and reported two completed tasks in
chapter 1. This verifies the count after a server process restart.
The client returned to the title menu with “The server is closing.”
No second join was observed in that run.

A fresh guest with the same seven input hashes repeated the scenario.
Once the second server was serving Eikdal, we opened **Play together**
from the title menu (Down twice, Enter), pressed Tab, typed `127.0.0.1`
and pressed Enter. Both servers logged a join under the same player name.
The first client report after rejoining (96 s) had no story yet. At
99, 102 and 105 seconds the three open tasks matched the list at 24 and
51 seconds, as did the player position and zero coal. The screen showed
**Wood and bread**, **Below the ground** and **The great fish**. Escape
opened the pause menu and confirmed guest status. The client stayed
running throughout. This checks manual rejoining over loopback.

`--measure=20` plays 20 seconds once the world has had 5 to load, tells who drew
the pictures, how many a second and the longest one, and ends by itself, with
code 1 where the processor drew them.
