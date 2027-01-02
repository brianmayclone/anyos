# Everyday Windows apps on anyOS

[Compatibility list](../app-compatibility.md) · [Test queue](https://github.com/brianmayclone/anyos/issues/1948)

These tests use Windows x64 applications in WXE on anyOS. A portable
application can demonstrate a working task without testing its installer.
The results below distinguish the two paths.

## Tested applications

| # | Application and version | Installation | Launch | Task and result | Visible limitations |
|---:|---|---|---|---|---|
| 1 | SumatraPDF 3.5.2 | Portable EXE | Yes | Passed 4 of 4 page checks in a two-page PDF using Page Down, Home and End. | Blank toolbar area. |
| 2 | 7-Zip 26.06 | EXE installed to `C:\7-Zip`. The MSI was rejected. | CLI, GUI worker and File Manager opened. | File Manager, CLI and GUI worker each packed and extracted a 15-byte file. All three outputs matched exactly. | File Manager needed a restart to show the new archive. A close-time exception and incomplete dialogs remain. |
| 3 | Notepad++ 8.9.9.1 | Portable ZIP, all 221 files matched, including bundled plug-ins. | Yes | Typed two lines, saved with Ctrl+S, closed with Ctrl+W and reopened with Ctrl+O. A separate reader verified all 15 bytes including both CRLF line endings. | The menu and toolbar were missing in the earlier run. Both appeared in the anyOS 0.6.7900 VM. The [bundled Converter](portable-apps.md#notepad-converter) converted `ABC` to `414243` and back after restarting Notepad++ (#786). |
| 4 | PuTTY 0.85 | Portable EXE | Yes | Typed a local host label, switched from Session to Bell and back with the mouse. The label persisted. | Since then a Telnet session to a test server worked: colors, frame characters, typing, scrolling and the question before closing. Saved sessions are listed. SSH is untested. |
| 5 | VLC 3.0.24 | Portable ZIP | Yes | Played a local H.264 video with AAC sound. The picture moved, and the sound card recorded the tone without a gap. Pause, seeking, playlist, full screen, the file dialog and a second start work. | A thin white edge stays at the bottom of the window. In full screen the controls do not appear. |
| 7 | FileZilla 3.72.1 | Stopped at the license page. Tested the x64 ZIP separately. | Yes | Opened a six-file folder with `--local=C:/data`. Ctrl+F and `match2` left only match2.txt. Removing the 2 showed match1.txt and match2.txt. Exit 0. | No server connection tested. On `8843abd6e97d` the loader stopped before the window. Retested with [the ncrypt.dll fix](https://github.com/brianmayclone/anyos/issues/2499) in WXE. |
| 10 | IrfanView 4.76 | German x64 setup originally exited 0 without installing. On offline base 5647ae911d with Win64 dialog resources and a hidden wizard tab control, setup opened directly to the welcome page with version 4.76 (64 bit), three shortcuts checked, current user selected and `C:\Program Files\IrfanView` as destination. Escape prompted “Installation beenden?”. Installation and launch remain unverified (#2506). English ZIP tested separately. | Yes | Opened a two-color BMP with O, rotated with R, saved with S and reopened the 1,073-byte JPEG. The yellow corner moved from top left to top right. Measured 320 × 180 before and 180 × 320 after. | The forward-slash command line left the viewer empty. Save As appended .jpg to copy.bmp. |
| 14 | jq 1.8.2 | Portable EXE | Yes | Extracted the array `[12, 30, 50]` from a local JSON file with `.prices`. Exit 0. | Console only. A separate filter file is still under test. |
| 25 | gVim 9.2.1563 | Portable ZIP | Yes | Declined OLE registration, typed two lines, saved with `:w`, edited, saved again, reloaded with `:e` and exited with `:q` (exit 0). An independent disk reader confirmed all 12 bytes including both CRLF pairs. | The text area and status line work. Menu and toolbar are incomplete. OLE type library registration remains unsupported. |
| 36 | paint.net 5.2.1 | On 0.6.9436, a personal administrator account opened the x64 setup from Downloads in Finder twice. Both runs reported “Cannot secure output file” and exited with 1 during extraction ([#2972](https://github.com/brianmayclone/anyos/issues/2972)). | No | The earlier portable x64 test stopped before the canvas (0x8007047E). No shape or PNG. | On the earlier 19041 profile both programs required Windows 10 21H2 or later and setup exited with 1150 ([#2508](https://github.com/brianmayclone/anyos/issues/2508)). The 9436 default is 19045. Neither new setup run showed the version warning. |
| 47 | SQLite CLI 3.55.0 | Portable ZIP | Yes | Ran a local SQL script using `-init`. Inserted three rows and verified count 3 and sum 92. Exit 0. | Console only. Persistence after restart untested. |
| 11 | WinMerge 2.16.60.2 | Portable ZIP | Yes | Compared two text files, copied one difference to the other side and saved. | Dark area behind the tabs, black current line. The [folder comparison](portable-apps.md#winmerge-folder-comparison) showed the differing file twice after the list header fix (#2560). Copying from this view remains untested. |
| 42 | Media Player Classic Home Cinema 2.8.7 | [Setup](https://github.com/brianmayclone/anyos/issues/2391) previously raised C06D007F after choosing English. On 0.7.11207 the setup of the x64 edition completed and created its shortcuts. Launching from the last page failed with "CallSpawnServer: Unexpected response" (fixed later in 2b0a1a864d, not repeated with this setup). Removal was not followed to the end. Tested the ZIP separately. | Yes | Requested playback of a silent 320 × 180 AVI (60 uncompressed frames at 5 fps). After Play the video area still showed the same logo in three captures. | The controls open and close. WXE reported the DirectShow FilterGraph class as unregistered. In the installed player on 0.7.11207, Browse and Quick Open end with "Encountered an improper argument", OK in the Open window stays disabled with a path typed in, and an MP4 given on the command line does not play. |
| 44 | HandBrakeCLI 1.12.0 | Portable ZIP | Console | Converted a short video with sound to MKV with x264. | The graphical edition is untested. |
| 46 | DB Browser for SQLite 3.13.1 | Portable ZIP | Yes | Created a database with one table through the save dialog. SQLite on the host read it. | Three warnings at the start, letters cut off at the bottom. |
| – | Inkscape 1.4.4 | The EXE installer completed with exit 0 on a longer run. The first run ended during extraction. | CLI, [portable editor](#inkscape-144-portable-editor) and [installed editor](#inkscape-144-installed-editor) verified | Used `select-all` and `transform-translate:40,0` on an SVG with one rectangle. Saved a new SVG. A new process reopened the file with `--query-all` and reported `90,70,110,60` instead of `50,70,110,60`. The PNG in Image Viewer contained 6,600 blue pixels. | In the earlier test the installed editor read the SVG, warned about surface size and GetDC, then exited with 0xC0000005. The 7z build showed the welcome pages, then a blank new document and std::bad_alloc (exit 3). |
| – | Notepad3 7.26.602.1 | Portable ZIP | Yes | Opened, changed and saved a text file. | Black background behind some pictures of the tool bar, empty status bar. |
| – | Audacity 4.0.2 | 64-bit 7z archive, unpacked with 7-Zip for Windows | Yes | Went through the welcome pages without an account, created a tone of 30 seconds, saved the project through the save dialog and exported a WAV file: 440 Hz at the chosen level. A second guest opened the project and played it. The recorded sound had no gaps. Closed with exit 0 both times. | Menus stand in a white rectangle instead of a soft shadow. Recording, effects, MP3 and the online account are untested. |
| – | Krita 6.0.5 | 64-bit ZIP archive, unpacked with 7-Zip for Windows | Yes | Painted on a new picture, saved it as KRA and PNG and opened it again. | Animation, plug-ins and a pen are untested. |
| 24 | Geany 2.1 | NSIS setup, silent (`/S`) | Yes | Typed text, copied and pasted it, saved, closed and reopened a file with colors and the list of symbols. Starts from its icon on the desktop. | Italic text is shown upright. Once, a part of the text stayed white after a jump to the end, until the next page. |
| – | KeePassXC 2.8.0 | Portable ZIP | Yes | Created a database, added an entry, saved and closed it, twice in a row. The password opened it again. | There is no Windows Hello, and the program says that it cannot keep its window out of screenshots. |

### Inkscape 1.4.4 portable editor

On 1 January 2027 the Windows x64 7z build opened a 300 × 200 SVG on
the offline desktop as root (clean base `5647ae911d`). Ctrl+A selected
a blue rectangle. Shift+Right moved it 20 SVG units to the right and
Ctrl+S saved the file. A second process opened the saved drawing.
The left edge moved from screen column 131 to 171 at the displayed zoom.
Ctrl+N opened a blank document. Closing it returned to the edited drawing.
Both processes exited with status 0.

After sync and guest shutdown, the 1,085-byte SVG contained one blue
rectangle at (70, 70), originally (50, 70), still 110 × 60.

On a fresh overlay, launching without a file and clicking **Time to Draw**
and **New Document** opened a window titled “New document 1”. The first
capture about 14 seconds after the click still showed a dark interior.
The next capture 18 seconds later showed the white page and toolbars.
Alt+F4 closed the editor with status 0. The terminal showed GTK and GDK
assertions and a widget allocation warning (width −1, height 137).
The earlier `std::bad_alloc` did not recur in this run.

### Inkscape 1.4.4 installed editor

On the same clean base, the official x64 EXE installer initially failed
to create its plug-in directory (exit 2). With WXE built from
`e3d8270898`, the same installer reached **Completing Inkscape Setup**
using the defaults. The guest stopped with that page still open, so this
run has no installer exit code.

After a cold boot on each of two overlays, the editor in
`C:\Program Files\Inkscape\bin` opened the rectangle SVG, moved the
rectangle, saved it and reopened it in a second process. Ctrl+N opened
a blank document. All four editor processes exited with status 0.
The final run's 1,085-byte SVG matched the portable result byte for byte.
The [earlier crash](https://github.com/brianmayclone/anyos/issues/2505)
did not recur. These offline root tests do not identify which change
affected the original failure.

## Additional applications and games

| Application | Package | Tested interaction | Limits |
|---|---|---|---|
| [Minetest 5.5.1](https://github.com/brianmayclone/anyos/issues/1512) | Win64 ZIP with Minetest Game | Started with `--go --world C:/test/worlds/check --gameid minetest --name Tester`. Joined over loopback. F5 showed Z changing from −448.0 to −440.8 with W, then X from −192.0 to −188.8 with D. Exit 0. | A missing world directory returned 0 without starting the game. This run supplied `world.mt`. A [later menu test](#minetest-551-for-windows-x64) let Minetest create it. Mouse input caused abrupt camera turns. A [separate run with sound](#minetest-audio-on-windows-x64) captured output through WASAPI. |
| [SuperTuxKart 1.5](https://github.com/brianmayclone/anyos/issues/1512) | Setup reached the license. Used the x64 program from the ZIP. | Started a solo race with `--race-now --track=lighthouse --laps=1 --numkarts=1`. Pressed Up to cross the start line and Up with Right to steer. The road and map position changed and Esc paused the race. | AMD VirGL, OpenGL 4.3. No full lap, sound or multiplayer test. |
| [OpenTTD 16.0](https://github.com/brianmayclone/anyos/issues/1991) | Win64 ZIP and OpenGFX 7.1 | Generated a 256 × 256 temperate world, zoomed out, selected railway construction and built track. With the default font, Nanford Transport spent £90 and the simulation advanced to 11 January 1950. A separate sprite-font run also completed the task. | The [save and reload test](#openttd-save-and-reload) used sprite fonts and the Win32 video driver. Audio disabled. Multiplayer and longer sessions untested. |
| Godot 4.8 | Win64 portable editor | Opened the project manager and the import dialog. With the working directory set to the project, opened `main.tscn`, switched to 2D and selected the Label node. The Inspector displayed its text. | Missing toolbar icons, a blank alignment menu and shader compilation errors. Ctrl+S did not visibly clear the modified flag. Saving and reopening remain unverified. |
| [Age of Empires III Trial](https://github.com/brianmayclone/anyos/issues/1989) | Win32 InstallShield setup | Express setup finished with exit 0 and the installed game started. Changed the resolution and raised the details in the options. In the campaign mission "The Old Coot", skipped the opening scene with Escape, selected units with a drag box, destroyed an enemy trading post and fought defending units. Sound was recorded. On VirGL with a GeForce RTX 5090 the fight ran at 88 to 137 FPS at 1024 × 768 and 52 to 83 FPS at 1920 × 1080. A later run used the Direct3D 9 provider from the image at 1920 × 1080 with the offered details on high: 60 to 72 FPS while about 20 units attacked the post, 44 to 82 FPS in the village and while jumping across the map, and 21 to 25 FPS in the main menu. | Virtual machine only. The setup progress page lacks its artwork. Larger battles, saving and multiplayer untested. |
| [Crysis single-player demo](https://github.com/brianmayclone/anyos/issues/2222) | Win32, original setup program and files laid out by hand | The setup program finished with exit 0. It also installed the Visual C++ 2005 runtime and DirectX. The installed game went through its main menu into the first level at 1920 × 1080 on VirGL with a GeForce RTX 5090. Three minutes of swimming, walking and looking around ran at a median of 38 FPS, mostly between 24 and 44, with one drop to 14. A quick save with F5 was written and sound was recorded. From files laid out by hand, started the first level at 1920 × 1080 on VirGL with a GeForce RTX 5090. Skipped the opening scene, swam to the beach, walked, looked around and fired. Completed the first objective, wrote a quick save with F5 and loaded an earlier checkpoint after a restart. Sound was recorded. The beach ran mostly at 30 to 48 FPS, with drops to 17, on four virtual CPUs of a busy host. | The setup program shows no pages of its own. It cannot add the game to the Windows Firewall and asks whether to go on. The frame rate drops to single digits while the level loads. The frame rates were measured with an Intel vendor string. On processors that report AMD the demo uses 3DNow!, which anyOS [emulates](pe32.md#3dnow). The first level loads that way, its frame rate is unmeasured. Virtual machine only, later parts of the level untested. |
| [Battlefield 2 demo](https://github.com/brianmayclone/anyos/issues/2285) | Win32 InstallShield setup of June 2005 | Opened the setup in the Finder on an NVMe disk and installed the game with its DirectX files. PunkBuster and GameSpy Arcade were declined. The setup created two entries in the app launcher. Started from there, joined Gulf of Oman against bots, walked, looked around, fired and reloaded. Sound was recorded. Left through the menu with exit 0, started again and stayed in the game for 21 minutes across three rounds. Free memory fell by 30 MB in that time and came back after leaving. With the picture drawn by the processor, the counter of the game showed 37.5 FPS, on average 25.5. | Virtual machine without a graphics card and without a network. In the last minutes the player waited in the spawn menu while the bots went on. Some titles of the setup are clipped and its licence text starts at the end. On the second candidate of the next release (0.4.5306) the whole way was repeated on a fresh NVMe installation with the FAT32 stick plugged in at power-on: the setup ended with exit 0 and put an icon on the desktop, and the game started from there and from the app launcher. On VirGL with an RTX 5090 at 1920×1080 and default details, two runs on a busy host averaged 42 and 54 FPS, with drops to 15. BF2ServerLauncher.exe (MFC 7) lists the mod and the map and starts the dedicated server, which opens its own console window. The game on the same computer found that server under Join Local, joined and played. The round itself waits for a second player, which is the default of the server. |
| [Endless Sky 0.11.4](https://github.com/brianmayclone/anyos/issues/2538) | Official Windows x64 ZIP | In an offline anyOS 0.6.7900 VM (`22acbee0c433`, 1280 × 800 desktop), ran `wxe setup` then `wxe run --status` on `Endless Sky.exe`. The game called the unresolved `__p__acmdln` import and exited with status 139 after a null read. | No menu appeared in this run. See the [retest with a newer WXE build](#endless-sky-0114-for-windows-x64). |
| [Mines 20261129.8291b01](https://github.com/brianmayclone/anyos/issues/2550) | [Portable Win64 executable](https://www.chiark.greenend.org.uk/~sgtatham/puzzles/mines.exe) | Offline anyOS 0.6.7900 VM (`22acbee0c433`, 1280 × 800, WXE GDI). Ran `wxe setup` then `wxe run --status` on `mines.exe`. Left-clicking the centre revealed numbered cells. Right-clicking row 3, column 3 placed a flag. Used Game → Save to write `trial.sav` (325 bytes). Restarted to a covered board and reopened the file through Game → Load. The 9 × 9 grid and flag matched the saved image pixel for pixel. U removed the flag and R restored it. Both sessions exited with status 0 via Alt+F4. | Compared the grid only, excluding the clock. WXE called a stub for `GetMenuItemRect`. The unresolved `_wassert` import had no recorded call. Sound and frame rate were not measured. |
| [Fifteen 20261129.8291b01](https://github.com/brianmayclone/anyos/issues/2547) | [Portable Win64 executable](https://www.chiark.greenend.org.uk/~sgtatham/puzzles/fifteen.exe) | Offline anyOS 0.6.7900 VM (`22acbee0c433`, 1280 × 800, WXE GDI). Ran `wxe setup` then `wxe run --status` on `fifteen.exe`. Left and Up moved two tiles. U restored the one-move board and R restored the two-move board. Ctrl+S solved the puzzle. In a separate run, used Game → Save after four moves to write `trial.sav` (297 bytes). Relaunched to a different board, then selected the file with the mouse in Game → Load. The board matched the saved image pixel for pixel. U and R changed the move count from 4 to 3 and back to 4. Both launches ended with status 0 via Alt+F4. | WXE called a stub for `GetMenuItemRect`. The unresolved `_wassert` import had no recorded call. Sound and frame rate were not measured. |
| [ClassiCube 1.4.0](https://github.com/brianmayclone/anyos/issues/1406) | Win64 ZIP | [Direct single-player launch](#classicube-140) rendered a textured world, accepted mouse and keyboard input and reloaded a saved level. | The [launcher comparison](#classicube-launcher-on-anyos-068375) reached single-player with updated WXE. Multiplayer untested. |
| [The Powder Toy 100.1.400](https://github.com/brianmayclone/anyos/issues/2584) | Standalone Win64 executable | [Paused and resumed a simulation](#the-powder-toy-1001400), then saved and reloaded dust after a restart. | No audio samples. Both open commands lack the executable path. Shell launch untested. |

### Xonotic 0.8.6 on software VirGL

For [#1453](https://github.com/brianmayclone/anyos/issues/1453) we used
fresh offline overlays of anyOS 0.6.8685 (`5ba6077909d8`) with WXE from
`da3eccdccc04`, four virtual CPUs and 4 GiB of RAM. We extracted 25 files
from the official ZIP, including the Win64 binaries and data packages
except the separate music package. The selected entries passed ZIP CRC
checks. We did not verify the full archive.

After `wxe setup` we ran the following command in the guest.

```sh
wxe run --status /System/var/wxe/drive_c/xon/xonotic.exe -window -width 640 -height 480 -nosound -nojoy +name Tester +cl_allow_uid2name 0 +cl_allow_uidranking 0 +cl_showfps 1 +bot_number 3 +gametype dm +map warfare
```

In earlier attempts the statistics prompt blocked play, timed inputs
arrived during loading, and Escape led to spectator mode. In the final
run we waited for **Join** in the Warfare deathmatch dialog and pressed
Enter. The game reported that Tester was playing alongside three bots.
Holding W for 1.4 seconds moved the view down the corridor. With the
left mouse button held, ammunition fell from 15 to 13 and then 12.
Escape opened the game menu and Alt+F4 returned to the terminal with
exit status 0. The terminal reported failures reading and writing player
statistics in this offline guest.

A horizontal PS/2 input of 60 units left both corridor lights within
one pixel of their earlier horizontal bounds. This sample does not
establish camera control. The kernel reported two waits of 195 and
188 ms at `PRIMARY_WIFI`. The longest desktop stall was 1.997 seconds.
The relationship between these observations is unknown. This run
did not measure frame rate or audio.

We repeated the camera check on a fresh overlay with the same WXE,
replacing `+bot_number 3` with `+bot_number 0 +r_speeds 1`. After joining
we selected QEMU mouse 2 and sampled the corridor after five seconds.
We sent horizontal moves of +60, +60, −60 and −60, then eight moves of
+100 and eight of −100. We spaced moves within each burst by 130 ms
and took a picture two seconds after each of the six groups.

In the 1024×768 captures we counted pixels with all RGB channels above
200. The ceiling light and two wall lights initially occupied x ranges
685–717, 609–615 and 786–792. Each horizontal boundary stayed within
one pixel of its initial value through all six groups and four more
seconds at rest. Holding W for 1.3 seconds brought the player into a
different part of the corridor. Escape opened the menu and Alt+F4
returned status 0. No sustained turn was visible at the sample times.
We did not trace mouse delivery inside the game or motion between samples.

#### Xonotic camera with updated WXE input

We rebuilt WXE from `50e0903ac086` including the relative mouse changes
in `d64248d746`. We replaced only WXE in the earlier 0.6.8685 setup
and repeated the six groups of horizontal moves on a fresh offline
overlay. The game reported that Tester was playing. The spawn differed
from the previous run, so we measured three lights in this view and
read the direction vector from the game's `r_speeds` display.

Across the initial sample, six input groups and final idle sample,
the horizontal direction varied between (−0.707, +0.707) and
(−0.708, +0.706). The vertical component stayed at 0.000. The three
lights initially covered x=504–538, 687–689 and 720–724 with the
same RGB threshold as above. Each boundary shifted by at most one
pixel. Holding W for 1.3 seconds changed the scene and left no hits
in any of the three rectangles. We used half-open rectangles from
(480, 398) to (562, 427), (670, 526) to (704, 554) and (711, 526)
to (738, 554) in the 1024×768 captures.

The guest cursor log showed (500, 390) at rest and (523, 390) by
the end of the last burst. These sparse samples show guest pointer
movement. Delivery to Xonotic remains unverified. No sustained turn
was visible. The process exited with status 0. The guest
reported one 194 ms spin timeout and three desktop stalls of up to
1.084 seconds.

#### Xonotic click and keyboard controls

We repeated the zero-bot test with the same WXE on another fresh
offline overlay. We added `+exec viewprobe.cfg` before `+map warfare`.
The local test configuration bound J to `+right`, K to `+left`, I to
`vid_mouse 0` and U to `vid_mouse 1`. The console initially reported
`vid_mouse` as 1. Echo markers confirmed execution of both toggle
commands during play.

Starting at (500, 390), we sent absolute pointer positions with x
values 600, 700, 600 and 500 at y=390. We repeated this after a left
click and again after pressing I and U. Finally we selected QEMU
mouse 2 and sent horizontal moves of +100, +100, −100 and −100.
We took a screenshot two seconds after each move.

All four sequences gave the same horizontal direction readings from
`r_speeds`. The first three samples showed (0.000, 1.000) and the
last showed (−0.001, 1.000). For each step we compared the pixels
with all channels above 120 in the half-open rectangle (773, 584)
to (945, 592). The masks matched across the four sequences, with
445 pixels in the first three steps and 422 in the fourth. Guest
cursor samples included both (500, 390) and (600, 390).

Holding J and then K for 400 ms each changed the direction to
(0.962, −0.272) and then (−0.096, 0.995). Keyboard turning worked.
Neither the click nor toggling mouse input restored sustained mouse
turning. The samples cannot establish which motion events reached the
game. The process exited with status 0 after Alt+F4. Seven desktop
stalls reached up to 735 ms.

Both camera checks predate the raw mouse input change in `0e070485d0`.
Repeat the same controls with a matching WXE, kernel and window helper
before drawing conclusions about the current build.

#### Xonotic sound on Warfare

On another fresh overlay we repeated the zero-bot run with the same
25 files and WXE build. We replaced `-nosound` with `+bgmvolume 0` and
captured AC97 output. Xonotic reported two channels at 48 kHz with
16 bits per sample. After joining we stood still for five seconds,
pressed the left mouse button twice for 250 ms each and waited three
seconds after each release. After four more seconds at rest we held W
for 1.3 seconds. The view moved forward, Escape opened the menu and
Alt+F4 returned status 0.

The recording contained 5,164,872 stereo frames. The channels differed
in 1,108,573 frames. We decoded `sound/weapons/shotgun_fire.ogg` from
the data package with FFmpeg at 48 kHz stereo. For each channel we slid
the first 4,800 samples over each capture interval and took the maximum
dot product divided by both vector lengths. We used the WAV file size
at each screenshot to approximate the interval boundaries.

| Interval | Best start frame on both channels (zero-based) | Left | Right |
| --- | ---: | ---: | ---: |
| First click | 4,269,722 | 0.999566 | 0.999335 |
| Second click | 4,428,826 | 0.867109 | 0.805020 |

The same search scored below 0.18 on both channels during each rest
interval. The first 100 ms matched more strongly than the complete
two-second effect, which scored 0.217–0.395 across the four comparisons.
QEMU logged six rate-control resets and the guest reported four spin
timeouts of 198–423 ms. We have no evidence linking these to the lower
scores. This verifies the shot onsets in guest output. Uninterrupted
playback, speaker output and repeatable frame times remain unverified.

### SuperTuxKart 1.5 on software VirGL

For [#1452](https://github.com/brianmayclone/anyos/issues/1452) we used
two fresh offline overlays of anyOS 0.6.8685 (`5ba6077909d8`) with WXE
from `da3eccdccc04`, four virtual CPUs and 4 GiB of RAM. We extracted
`data` and `build-x86_64/bin` from the official Windows ZIP, skipping
OGG and PDB files. All 5,480 selected files passed their ZIP CRC checks.
We did not verify the full archive or run the installer.

After `wxe setup` we ran `supertuxkart.exe` with `--windowed
--screensize=800x600 --no-sound --disable-polling --render-driver=gl`.
In the second guest, clicking **No** at the Internet prompt brought up
**Offline Account** with an empty local name. We closed the form without
creating an account. Each race started in a separate process with
`--race-now --track=lighthouse --laps=1 --numkarts=1`.

Both karts crossed the line with Up and turned with Up and Right. In
the second run the left edge of the red minimap marker moved from
x=448 to 508 and then 526 in the captured frame. We counted pixels
with red above 220 and both green and blue below 40 in the rectangle
from (410, 615) through (571, 719), inclusive. The first run still
showed the race four seconds after a short Escape press. In the second,
holding Escape for 500 ms showed **Paused** in two samples six seconds
apart. A second press returned to the track. All four processes exited
with status 0 after Alt+F4.

The kernel reported waits of 210 ms in the first guest and 190 and
180 ms in the second at the `PRIMARY_WIFI` lock. Desktop stalls reached
5.917 and 3.548 seconds respectively. The cause remains open. These runs
do not establish smooth playback, sound, a complete lap or multiplayer.

#### SuperTuxKart collision sounds

We repeated the second run on a fresh overlay with the same WXE and
removed `--no-sound`. We added 13 CRC-checked OGG files from `data/sfx`
in the same ZIP. Their stems were `car_accel`, `car_revup`, `crash`,
`crash2`, `crash3`, `engine_large`, `engine_small`, `horn`, `nitro`,
`plopp`, `pre_start_race`, `skid` and `start_race`. Music remained absent.

The offline form appeared again. In the race, Up for 2.5 seconds and
Up with Right for 1.8 seconds moved the marker from x=448 to 480 and
then 506. The kart reached the fence. Pause hid the marker in both
samples and resuming restored it at 506. Both processes exited with
status 0.

OpenAL Soft selected WASAPI. The 48 kHz, 16-bit AC97 recording had
5,750,934 frames with identical channels. All 59,528 nonzero frames
fell between the forward and steering screenshots, using WAV file
sizes at capture time. Peak magnitude was 762. We decoded the effects
with FFmpeg to mono at 48 kHz and computed the dot product divided by
both vector lengths at each offset below.

| Effect | Start frame (zero-based) | First 100 ms | Whole effect |
| --- | ---: | ---: | ---: |
| crash2 | 4,694,947 | 0.995 | 0.994 |
| crash | 4,768,163 | 0.821 | 0.692 |
| crash | 4,797,667 | 0.999 | 0.898 |
| crash3 | 4,826,819 | 0.997 | 0.995 |

This confirms collision sounds. The recording was silent through
initial acceleration. The game's option help says that `--race-now`
skips the countdown and music, so this run cannot test start signals.
The game reported missing files for omitted
effects and music, warned about positional playback of stereo `car_revup`
and logged five throttling warnings at a queue size of 44. The guest
reported five spin timeouts and a desktop stall of 5.168 seconds.

#### SuperTuxKart effect loading control

We repeated the audio test on a fresh offline overlay with the same
binaries, flags and input sequence. Of the 13 original effects, 12
appear in the 53 entries in `data/sfx/sfx.xml`. The extra file is
`car_accel.ogg`. In a separate test directory we filled the remaining
41 paths with copies of one silent mono Vorbis file generated from
250 ms of silence at 44.1 kHz. We left the XML unchanged and omitted
music again. This diagnostic run does not cover the full distribution.

The log contained no `Could not load sound effect` messages, down from
93 occurrences. Both processes selected WASAPI and exited with status 0.
The AC97 capture remained silent through the first acceleration sample
(frame 4,836,341 exclusive). The first nonzero frame was 4,877,938.
Of 6,019,684 frames, 3,444 differed between channels. Comparing the
channel mean to the first 100 ms of each effect as above gave scores
of 0.999, 0.920, 0.997 and 0.999 for `crash`, `crash2`, `crash3` and
`crash` at offsets 4,877,929, 4,903,529, 4,979,945 and 5,169,097.

The marker moved from x=448 to 501 and then 524. Both samples after
the first Escape still showed the track at x=528. Only the sample
after the second Escape showed **Paused**. This run did not confirm
resume. The guest reported five spin timeouts and four desktop stalls
of up to 3.957 seconds. The five queue throttling warnings and the
warning about stereo `car_revup` persisted. Resolving the missing effect
paths alone did not restore engine audio during initial acceleration.

#### SuperTuxKart with the countdown enabled

On a fresh overlay we repeated the original 13-effect test without
placeholders. The only command change was replacing `--race-now` with
`--no-start-screen`. Both skip the menu. The latter keeps the countdown.
Music files remained absent. The marker moved from x=448 to 492 and
520, disappeared in both pause samples and returned at 528. Both
processes exited with status 0.

The 48 kHz AC97 recording contained 5,847,239 frames. We averaged the
channels and compared the first 100 ms of each mono reference as above.
The first three offsets are roughly one second apart. Both countdown
effects share some signal, so we compared both at each offset.

| Frame | `pre_start_race` | `start_race` |
| ---: | ---: | ---: |
| 3,753,415 | 0.966 | 0.531 |
| 3,808,945 | 0.653 | 0.356 |
| 3,861,799 | 0.120 | 0.627 |

During steering, `engine_large` scored 0.787 at frame 4,910,879 and
`engine_small` scored 0.123 there. The left channel contained 279,813
nonzero samples during initial acceleration, zero between the two
pause captures and 283,077 between the second pause capture and the
resumed race. Peak magnitudes were 1,947, 0 and 2,167 respectively.

The same partial effects set therefore supported countdown and driving
audio. The skipped countdown explains the missing start cues in the
earlier runs. The guest logged 13 spin timeouts and seven desktop
stalls of up to 4.189 seconds. This test does not establish smooth
playback, music support or performance.

#### SuperTuxKart engine startup order

For a direct audio test use `--no-start-screen`. We launched Lighthouse
three times in one fresh offline guest with the 13 original effects
and no placeholders. We skipped the separate menu process and changed
only the start flag between races. In each process we sampled five
seconds at rest and then held Up for 2.5 seconds, sampling again six
seconds after key-down. The table counts nonzero 48 kHz samples per
channel. Both channels gave the same counts in these intervals.

| Start flag | At rest | After Up | Marker x | Exit |
| --- | ---: | ---: | --- | ---: |
| `--race-now` | 0 | 0 | 448 → 492 | 0 |
| `--no-start-screen` | 245,684 | 292,832 | 448 → 509 | 0 |
| `--race-now` | 0 | 0 | 448 → 495 | 0 |

All three processes opened stereo float output at 48 kHz and each
logged two OpenAL Soft `WaitForSingleObjectEx` timeouts (0x102).
The guest logged seven spin timeouts and eight desktop stalls of up
to 4.056 seconds. The middle kart reached the fence after accelerating.
Audio was already present while it stood on the grid.

The SuperTuxKart 1.5 source suggests a game-side explanation.
[World reset](https://github.com/supertuxkart/stk-code/blob/1fb491f507216c5d181ccd85f29ff08eca003827/src/modes/world.cpp#L369-L377)
resets the race state before resetting each kart. The
[fast path](https://github.com/supertuxkart/stk-code/blob/1fb491f507216c5d181ccd85f29ff08eca003827/src/modes/world_status.cpp#L90-L102)
requests engine playback during the first step and enters the music
phase. [Kart reset](https://github.com/supertuxkart/stk-code/blob/1fb491f507216c5d181ccd85f29ff08eca003827/src/karts/kart.cpp#L421-L422)
then stops the engine sound. Normal starts reach the
[ready phase](https://github.com/supertuxkart/stk-code/blob/1fb491f507216c5d181ccd85f29ff08eca003827/src/modes/world_status.cpp#L319-L326)
which calls the engine starter after reset. The fast path skips that
phase. This order fits the captures. We did not trace individual
OpenAL calls in the Windows executable.

#### SuperTuxKart loop timing

We ran two separate processes in one fresh offline guest on the same
0.6.8685 base with WXE `da3eccdccc04`, four virtual CPUs, 4 GiB and
software VirGL. We used the 13-effect directory with sound disabled.
Both processes drove Tux automatically and exited with status 0.

```sh
wxe run --status /System/var/wxe/drive_c/stk/build-x86_64/bin/supertuxkart.exe --windowed --screensize=800x600 --disable-polling --render-driver=gl --no-sound --track=lighthouse --numkarts=1 --seed=1452 --profile-time=18 --fps-debug --log=0
```

After syncing and stopping the guest we read `stdout.log.1` and
`stdout.log` from the game's `config-0.10` directory under the roaming
profile. They contained 467 and 492 complete timing records. Kernel
output interrupted some serial lines, so we used only the files.
For race times from 1 second inclusive to 17 seconds exclusive, we
converted each logged `dt` to milliseconds and took the median and
nearest-rank 95th percentile. We divided the sample count by the sum
of the intervals in seconds to get the loop rate.

| Run | Samples | Median (ms) | P95 (ms) | Maximum (ms) | Over 50 ms | Loops/s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 322 | 61.258 | 122.340 | 185.815 | 281 | 14.34 |
| 2 | 337 | 52.966 | 98.694 | 345.449 | 195 | 16.51 |

The [main loop](https://github.com/supertuxkart/stk-code/blob/1fb491f507216c5d181ccd85f29ff08eca003827/src/main_loop.cpp#L279-L311)
logs elapsed time before limiting the offline simulation step. The
[profile counter](https://github.com/supertuxkart/stk-code/blob/1fb491f507216c5d181ccd85f29ff08eca003827/src/modes/profile_world.cpp#L151-L160)
advances on physics updates and reached 2,765 in both runs. Neither
measurement counts images presented by the compositor. The guest
reported three spin timeouts and eight desktop stalls across both
processes and startup. Logging and host load may affect timings.

Two prior attempts yielded no race samples. One failed during terminal
setup and the other reached the harness timeout while reading tracks.

### ClassiCube launcher on anyOS 0.6.8375

On 29 December 2026 we repeated the [ClassiCube 1.4.0](#classicube-140)
launcher check on clean `6fe6ecbe7f40` (#1406, #2609). We used four
fresh offline overlays with four vCPUs, 4 GiB and a 1280 × 800 desktop.
For each WXE build we tested the default font and `gui-fontname=Inter`
separately. After `wxe setup` we launched the game twice per overlay
without command-line options and dismissed the font prompts.

We read back SHA-256 hashes before boot. Only WXE differed among the
21 files checked in each pair. The ClassiCube executable and all 19
graphics files matched.

| WXE SHA-256 | First and second launch with either font |
| --- | --- |
| `452857bffe85b9ede550ac9f5fa1b363bee962cdbe6e4d75d23eada01927ff04` | All 246,330 pixels in the launcher sample were RGB (30, 30, 30). |
| `beb35fdc839cff7fddecf34a94a3e120bfb91fda6fc3ddef18ed631b94a05c40` | The launcher asked whether to download 19.57 MB of missing resources. Both Yes and No were visible. |

For each font the 630 × 391 area starting at screen position (320, 205)
matched pixel for pixel across the two launches. All eight processes
exited with status 0 after Alt+F4. The earlier WXE prototype
`8e1c02294826` on 0.6.8213 showed the same prompt with matching pixels
for each font. We did not trace the launcher's internal drawing calls.

In another fresh 0.6.8375 overlay with WXE 0.6.8378 (`beb35fdc839c`)
and Inter, we selected **No**. The launcher showed **Singleplayer**,
**Direct connect** and **Options**. The update check displayed **Check
failed** while offline. The menu area matched at five and eleven seconds
after the click. We closed the launcher with Alt+F4 (exit 0).

In a separate run with the same files and Inter, we selected **No**
and clicked **Singleplayer**. A second ClassiCube process opened a
textured world at 854 × 480. Holding W moved the player down a slope
and changed the last position coordinate from 64 to 60. Escape opened
the game menu. Alt+F4 closed the game process (exit 0) and returned to
the launcher. We did not record an exit status for that launcher.
No account or resource download was needed. This comparison did not
test multiplayer, audio or saved games.

#### Single-player audio and exit checks

A further offline run used the same 21 file hashes and Inter. The
launcher could not find `audio/default.zip`. After we declined the
download and selected **Singleplayer**, the game opened
`audio/classicube.zip`. The in-game `/client gpuinfo` command showed
64-bit Direct3D 9, softpipe and a 24-bit depth buffer. Alt+F4 returned
to the launcher and a second Alt+F4 returned to the terminal. The game
and launcher both exited with status 0.

The launcher-only run above recorded zero audio frames. The full run
recorded 25,703 stereo frames at 48 kHz with a peak absolute sample of
2,529 in signed 16-bit PCM. We sampled the size of the VM's WAV file
after each action, before the recorder closed.

| Observation | Bytes on disk |
| --- | ---: |
| Launcher menu | 0 |
| World open and after eight seconds idle | 28,672 |
| After holding W for 1.55 seconds | 77,824 |
| After seven seconds idle, S for 1.55 seconds and another seven seconds idle | 77,824 |
| After pressing Space and again after closing the launcher | 102,400 |

Each increase contained nonzero samples. The recording covers the whole
guest and writes may be buffered. These observations cannot identify
individual effects, establish exact playback timing or verify speaker output.

#### Matching the captured ClassiCube effects

For [#1421](https://github.com/brianmayclone/anyos/issues/1421) we compared
the recording above with the local `audio/classicube.zip` (SHA-256 prefix
`13562a712d1c`). Its 59 mono WAV files contain 31 distinct files by hash.
Both recorded channels were identical. We converted the 32 kHz effects to
48 kHz by linear interpolation, advancing two thirds of a source frame
per output frame and carrying the fractional remainder between effects.
The second match starts one third of a source frame into the effect.
The score is the dot product divided by the product of the two signal
norms, using one recorded channel and the full resampled effect.

| First frame (zero-based) | Frames compared | Matching effect | Score |
| ---: | ---: | --- | ---: |
| 0 | 7,037 | Grass 1 | 0.999972 |
| 7,165 | 7,036 | Grass 1 | 0.999971 |
| 14,329 | 5,559 | Gravel 1 | 0.999992 |
| 20,016 | 5,559 | Gravel 1 | 0.999992 |

Each match was followed by 128 silent frames. Together they account for
all 25,703 frames. The two gravel segments were byte-identical. For each
material the `step_` and `dig_` files were also byte-identical, so the
recording identifies the game sounds but cannot distinguish a footstep
from breaking a block. This comparison uses the earlier 0.6.8375 guest.

To check the same sequence locally, supply the guest recording and the
game's effect archive.

```sh
python3 tests/audio/effects.py sound.wav classicube.zip --gap 128 \
    step_grass1.wav step_grass1.wav step_gravel1.wav step_gravel1.wav
```

The check requires identical channels, a score of at least 0.9999 per
effect and 128 silent frames after each effect, including the last.
The sequence must cover the whole recording. The score is independent
of positive gain, so it cannot verify playback volume. Swapping the
first and third effects or changing the gap to 127 or 129 frames failed
the check on this recording.

### ClassiCube on the 0.6.8685 release candidate

We launched ClassiCube 1.4.0 with Inter on the clean offline image
(`5ba6077909d8`) using its supplied WXE and window helper (#1406).
We declined the download and selected **Singleplayer**. The game
opened a textured world. Holding W for 1.55 seconds moved the player
underwater and the last position coordinate changed from 64 to 58.
Escape opened the game menu. Alt+F4 returned to the launcher, which
showed **Check failed** for the offline update check. The game process
exited with status 0. We did not measure the launcher's exit status,
audio or frame rate in this run.

We repeated the offline check in a fresh guest with the same game,
WXE and window helper hashes. The first Alt+F4 closed the game
(process 5092) and revealed the launcher. The second closed the
launcher (process 5084) and returned to the terminal. Both processes
exited with status 0. The terminal then ran another command successfully.

In another offline guest, we started the game directly with
`--singleplayer` and saved a level as `maps/trial.cw` (65,407 bytes).
After restarting the game we saw grass and stone. We selected
**trial.cw** in **Load level** and pressed Escape. The water and islands
returned. The 190×21 position display matched the pre-save capture
pixel for pixel and differed from the new game's starting position.
The larger landscape sample differed from the pre-save image. Both
processes exited with status 0. We did not reboot the guest or check
every block in the level.

We also saved a separate world underwater at (64, 30, 60), closed the
game, ran `sync` and shut down the guest. After a cold boot of the same
overlay, the new game opened on grass. Loading **trial.cw** restored
the underwater view and the displayed coordinates. The 736 white pixels
in the position display occupied the same locations as before saving.
After a second clean shutdown we compared the file with the copy read
after the first shutdown. Both reads yielded 71,381 bytes with the same
SHA-256 digest. Both game processes and both shutdowns returned 0.
We did not test sudden power loss.

Before saving in each of these two direct launches, we pressed F11 to
switch from an 854×480 window to full screen at 1280×800 and back.
In both runs the crosshair had 16 white pixels in the window, 48 in
full screen and 16 on return. The position text moved with the view.
Relative to its own 190×21 area, its white pixels matched across all
three captures in each run. These snapshots do not show the first frame
after either switch.

#### ClassiCube block comparison after a cold boot

In another offline run on stock 0.6.8685 we saved `trial.cw`, closed the
game, ran `sync` and shut down. After booting the same overlay we loaded
the level and saved it under a second name. Both game processes and both
shutdowns returned 0. The host check exited 1 because it expected
`copy.cw`. The dialog retained the original name and appended the typed
text. We read `trialcopy.cw` from the stopped guest disk using the name
in the file-open log.

The original 68,653-byte file was byte-identical across shutdowns.
The second save was 68,694 bytes. Both ClassicWorld files decoded to
128 × 64 × 128 blocks and a spawn point of (64, 34, 61). Only the UUID
and block array differed among the decoded top-level fields.

Of 1,048,576 blocks, 1,048,407 matched. At height 0, 132 still lava
blocks changed to stone. At height 3, 37 still water blocks changed to
stone. Every changed block had the opposite liquid directly beside or
above it in the first save. We used the game's [block IDs](https://github.com/ClassiCube/ClassiCube/blob/1.4.0/src/BlockID.h)
and [coordinate order](https://github.com/ClassiCube/ClassiCube/blob/1.4.0/src/World.h).
These changes are consistent with [fluid propagation](https://github.com/ClassiCube/ClassiCube/blob/1.4.0/src/BlockPhysics.c#L326-L400).
We did not trace individual simulation updates.

To repeat the [block comparison](../../tests/compat/windows_classicworld.py)
on the host, run the following command on copies of the two saves.

```sh
python3 tests/compat/windows_classicworld.py trial.cw trialcopy.cw
```

The probe accepts gzip ClassicWorld files with one 8-bit block array
and at most 64 MiB uncompressed per file. It compares block IDs and the
encoded values of the other root fields, ignoring gzip headers and root
field order. Exit 0 means equal, 1 means different and 2 means the files
could not be compared. Even changes next to another fluid count as
differences. The two reads of the original returned 0 and the second
save compared with the original returned 1.

#### ClassiCube mouse movement across Alt+Tab

We tested #2705 offline on the same clean 0.6.8685 image, with the
original WXE and window helper. Starting through the launcher brought
the launcher forward on Alt+Tab. We used `--singleplayer` directly for
the terminal comparison. Returning to the game showed its pause menu.
We pressed Escape before repeating the motion test.

On a 1280×800 desktop we selected QEMU's relative PS/2 mouse. Each
step sent eight horizontal movements of 100 units each. We took one
capture at rest and one after each step, going right four steps, left
four and right once. We compared successive 660×285 crops starting at
(300, 245), counting pixels where any RGB channel changed by more than
32. The counts measure visible changes, including scene animation.

In the first direct run we moved left and then right in the terminal.
After returning, the four rightward steps changed no pixels above that
threshold. The first two leftward steps changed 62,144 and 59,173 pixels.
The next two changed none and the last rightward step changed 64,638.
Even before switching, the first rightward step changed 84,671 pixels
and the next three changed only 3, 5 and 9.

In a second direct run we recorded the compositor's pointer reports
after each movement in the terminal. The pointer reached x=0 and x=1279
and returned to x=639. Both game sequences started at (639, 404).
The first rightward step changed 95,695 pixels before switching, and
the next three changed none above the threshold. On return all four
rightward steps changed none. The first two leftward steps changed
129,278 and 131,098 pixels. The final rightward step changed 145,258.

Both direct game processes exited with status 0. Turning was limited
even before Alt+Tab. The game still turned after switching directions on
return, so this does not reproduce the complete loss of motion in the
synthetic pointer-lock test. We did not record ClassiCube's raw input
or establish whether it requested the same lock.

We repeated the second direct run once in a separate overlay with only
WXE replaced by the combined pointer test build (`da3eccdccc04`, SHA-256
prefix `eef53927f6e4`). The game and window helper hashes were unchanged.
The compositor reported the same five pointer positions. Before switching,
only the first of four rightward steps exceeded the threshold. On return
none did. The first two leftward steps changed 83,775 and 79,099 pixels,
the next two changed none above the threshold, and the final rightward
step changed 76,335. The process exited with status 0. Turning remained
limited in this trial. The runs used different generated landscapes.

#### ClassiCube mouse input paths

For #2711 we checked the Win64 executable used above against the ZIP
entry byte for byte (EXE SHA-256 prefix `d86e236cfc8f`). It imports
`ClipCursor`, `GetCursorPos`, `SetCursorPos` and `ShowCursor` directly.
It also checks two function pointers for Raw Input. The initial options
file set only `gui-fontname=Inter`.

* `win-raw-input` defaults to enabled. With both functions available,
  the game requests mouse usage page 1, usage 2 and `RIDEV_INPUTSINK`
  for its window. Its `WM_INPUT` handler calls `GetRawInputData`.
* If Raw Input is unavailable, disabled or registration fails, the update
  routine computes movement from successive pointer positions. Both paths
  call the centering routine, which sets and reads the pointer position.
* `win-grab-cursor` defaults to disabled. The game checks this separate
  option before clipping the pointer to the window.

The four earlier guest logs showed the options file opening but left the
input path unresolved. We repeated the offline test on clean 0.6.8685
with only WXE replaced by a diagnostic build based on `da3eccdccc04`
(SHA-256 prefix `dedf5e425c6a`). ClassiCube was the only PE program
observed and exited with status 0. The trace confirmed successful mouse
registration with `RIDEV_INPUTSINK` and 43 `RID_INPUT` reads. It also
recorded `SetCursorPos` with the pointer hidden and unclipped. There
was no `ClipCursor` request marker.

We grouped serial records by when the host received them. The first
rightward step before Alt+Tab had four horizontal deltas of +100. After
return it had −300 followed by three +100 values. Their sum was zero
and no pixels changed above the threshold. In both sequences the next
three rightward steps had no read markers. The first two leftward steps
had sums of −560 and −200, the next two had no read markers, and the
last rightward step had a sum of +521. After return that last step
changed 85,462 pixels.

Serial delivery can lag and the markers carry no process ID. A missing
marker says nothing about the value of a delta. In the combined build,
`raw_event` uses differences between physical positions when relative
motion is absent. Repeated positions at an edge could therefore explain
the limit. The trace does not show the physical position at each read
or establish where movement was lost.

#### ClassiCube turning with the pointer correction

We repeated the same single-player sequence once on clean 0.6.8685
(`5ba6077909d8`) with the experimental WXE build `ab8c00e310f8` (SHA-256
prefix). The game and window helper matched the combined build test.
The game started with the pointer at (640, 400). After Alt+Tab the pointer
reached x=0 and x=1279 in the terminal and returned to (639, 400).
We switched back and pressed Escape to resume.

All nine steps changed the view both before and after the switch.
Each changed between 54,035 and 70,355 of 188,100 pixels by more than
32 in at least one RGB channel. To check the return path we compared
views after equal net movement. Step 0 is the still frame before each
sequence of four rightward steps, four leftward steps and one rightward
step. Counts below use the same threshold.

| Sequence | 3 vs 5 | 2 vs 6 | 1 vs 7 | 0 vs 8 | 1 vs 9 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Before Alt+Tab | 4 | 0 | 5 | 3 | 5 |
| After resuming | 0 | 2 | 0 | 6 | 0 |

The 704 white pixels in the position display stayed in the same places
through both sequences. Pressing W changed 252 pixels in that mask.
The game exited with status 0. The earlier turning limit did not recur
in this run. The generated landscape differed from the previous trial.
These comparisons measure visible changes only. This build supplied no
Raw Input trace, and we did not measure camera angles.

We repeated the test with the first relative packet correction
(`7947a3444bc7`, WXE SHA-256 prefix `e2812d53ded0`). The guest base,
game and window helper hashes were unchanged. The five pointer samples
matched the preceding run. All 18 steps changed between 71,658 and
93,486 pixels. In the table's column order the return pairs differed
by 0, 5, 4, 19 and 12 pixels before switching, then 3, 0, 5, 9 and 5
after resuming. No pixel exceeded the threshold between the last view
before switching and the first view after resuming. All 704 white
position pixels stayed fixed until W changed 424 pixels in the mask.
The game exited with status 0. This run checks continued turning but
does not establish the order of the first relative and absolute events.

### Offline Win64 games on anyOS 0.6.8213

On 29 December 2026 we used separate offline VM overlays with four
virtual CPUs, 4 GiB of RAM and a 1280 × 800 desktop. The kernel and WXE
came from `74d217130575`. We added the Direct3D 11, Direct3D 12 and Vulkan
packages from `3c4ba1bc25`. Before boot we checked SHA-256 hashes of
the eight DLLs, three package IDs and the original `d3d9.dll`, `opengl32.dll`
and `wxe_gallium_wgl.dll` in the guest filesystem. Each test started with
`wxe setup` and used `wxe run --status`. Restarts below were new game
processes in the same VM. Both games ran without accounts. Frame rates
are readings from the games' own displays. We did not measure display
refresh or verify hardware acceleration.

#### ClassiCube 1.4.0

We extracted the [official Win64 ZIP](https://www.classicube.net/download/)
(build `38206c309`, [#1406](https://github.com/brianmayclone/anyos/issues/1406)).
Starting the launcher showed a font cache prompt followed by warnings
about using the built-in font. The 640 × 400 window stayed dark after
we dismissed the warnings. Alt+F4 returned status 0.

We compared two launches per overlay, one overlay with default settings
and one with `gui-fontname=Inter` in `options.txt`. Both first launches
listed Inter in the font cache. The three fallback warnings seen with
default settings disappeared with Inter. The launcher menu still did
not appear. After dismissing the prompts, all 246,330 pixels in a
630 × 391 area inside the window were RGB (30, 30, 30) on both launches
of both configurations. All four processes exited with status 0.
The cause of the blank window remains open.

Running `ClassiCube.exe --singleplayer` directly opened a textured world
at 854 × 480. Clicking removed a block from a tree trunk. W moved the
player under the remaining trunk, mouse motion changed the view and
Escape opened the game menu. F11 switched to 1280 × 800 and back.
Separate snapshots showed 5 fps in the window and 3 fps in full screen.
In a separate single-player run, `/client gpuinfo` reported 64-bit
Direct3D 9, the software adapter `softpipe` and a 24-bit depth buffer.
The processing mode label **Hardware** does not imply a physical GPU.
The [Win64 Direct3D 9 implementation](directx.md#direct3d-9-fixed-function-rendering)
uses WGL. Of 40,352 samples for `ClassiCube.exe` in the first single-player
run, 38,458 were in `wxe_gallium_wgl.dll`. VirGL was unavailable.

In another run we saved `maps/trial.cw` (73,697 bytes) at (64, 30, 59).
After Alt+F4 and a fresh launch, the player stood among trees.
Selecting the file in **Load level** restored the stone and dirt hollow.
Escape dismissed the list and the position again read (64, 30, 59).
Both processes exited with status 0.

The game reported missing `audio/default.zip` and `texpacks/default.zip`.
We used only the files supplied in the ZIP and downloaded no extra assets.
The VM audio recording contained a brief signal. We did not verify its
source or playback quality. The unresolved `waveOutGetErrorTextA` import
had no recorded call. The [separate WinMM test](https://github.com/brianmayclone/anyos/issues/2594)
does not establish a cause for the dark launcher window.

#### The Powder Toy 100.1.400

We placed the [standalone Win64 executable](https://github.com/The-Powder-Toy/The-Powder-Toy/releases/tag/v100.1.400)
on the guest disk ([#2584](https://github.com/brianmayclone/anyos/issues/2584)).
The help screen offered to install the game. We confirmed the prompt
and saw “Installation completed”. In a fresh offline guest we checked
`HKCU\Software\Classes` before installation and after quitting the game.
The previously absent `.cps` and `.stm` keys now pointed to `PowderToySave`.
The default values under `PowderToySave\shell\open\command` and
`ptsave\shell\open\command` both started with `"" ddir`. The data directory
and the respective arguments `"file://%1"` and `"%1"` were present, but
the executable path was empty.

A second fresh guest reproduced both empty paths. Both installations
created a 206-byte `The Powder Toy.lnk` in the Start menu. In the second
guest, a separate process loaded the shortcut with `IPersistFile::Load`,
but `IShellLinkW::GetPath` returned `S_FALSE` (1). We did not launch the
shortcut or open a file through the shell.

The [game's path lookup](https://github.com/The-Powder-Toy/The-Powder-Toy/blob/v100.1.400/src/common/platform/Windows.cpp#L199-L216)
starts with a one-character buffer for `GetModuleFileNameW` and retries
on `ERROR_INSUFFICIENT_BUFFER`. We did not trace that call in the game.
We launched the original executable directly for the gameplay tests.

In the 629 × 424 window, dragging the mouse drew dust. Space paused
the simulation. A line drawn while paused fell apart when we pressed
Space again. The counter showed 59.64 to 60.00 fps in four snapshots.
With the simulation paused, we held Ctrl and clicked Save to write
`trial.cps` (626 bytes). After restarting we held Ctrl and clicked Open,
then selected the thumbnail. The dust line matched the saved image
pixel for pixel in the rectangle from (506, 240) to (647, 361), excluding
the right and bottom edges. Both processes exited with status 0.

In the save run, 39 of 6,355 samples for `powder.exe` were in
`wxe-d3d11.dll` and 332 in `wxe-vulkan.dll`. The VM recording contained
no audio samples.

Alt+Enter left the window in place. Starting with `kiosk:1` hid the
desktop and centered the simulation with black margins. We drew dust
in that mode and exited with Alt+F4 (status 0).

### Battlefield 2 demo single-player check

On 29 December 2026 we ran the 32-bit demo (1.0.2446.12) offline on
anyOS 0.6.8375 (`6fe6ecbe7f40`) with WXE and wxeui 0.6.8610
(`78d2cda691`). We copied the installed demo directory and put the
installer's `d3dx9_24.dll` and `d3dx9_25.dll` beside `BF2.exe` in a
fresh overlay. We launched the executable directly at 1024×768 with
software VirGL. The guest had no network adapter.

We chose **Play Singleplayer**, loaded **Gulf of Oman**, selected a spawn
point and entered the round. After walking forward, the distance marker
changed from 162 to 159 metres. Firing took the magazine from 30 to 27.
Reloading restored 30 and reduced the reserve from six magazines to five.
Escape returned to the menu. After **Quit → Yes**, process 15988 exited
with status 0. The capture script marked the run as failed because it
treated any process exit during capture as an error.

We repeated the run in a fresh overlay with the same six file hashes
for the game executable, renderer, two D3DX libraries and WXE pair.
The revised script rejected early exits and required status 0 from
the original game process after confirming **Quit**. It passed with
process 12388. We again moved and fired, reducing the magazine from
30 to 27. The next capture showed a respawn countdown of 13 after a
team kill, so only the first run confirmed reloading.

An earlier attempt stopped when QEMU did not provide a screenshot.
We captured the private virtual display directly for the menu and play
runs. This check covers a short round. It does not retest installation,
audio, hardware rendering, frame rate or multiplayer (#2285).

### Battlefield 2 demo on the 0.6.8685 release candidate

We repeated the offline check on `5ba6077909d8` with the supplied WXE
and window helper (#2285). The demo executable, renderer and both D3DX
libraries matched the earlier test. We used software VirGL at 1024×768.

Two preliminary host jobs ended with status 143. One stopped after the
first game launch. In the other, the first game exited with status 0
after a team kill and the host job stopped during relaunch. In a separate
attempt, pressing Escape after **Map loaded** left **Instant Battle**
and **Disconnect** visible at the last capture. The script timed out
without confirming spawn selection.

In a fresh guest we clicked **Join Game** on both launches, using the
local **defaultPlayer** profile on relaunch. We entered **Gulf of Oman**
twice. In each round, walking reduced the distance marker from 162 to
153 metres. Firing reduced the magazine from 30 to 27. Reloading restored
30 and reduced the reserve from six to five. Both game processes exited
with status 0 after **Quit → Yes**. This covered two starts in the same
guest session. We did not retest installation, audio or hardware rendering.

### Battlefield 2 demo installer on 0.6.8685

We started the original 32-bit demo installer (#2285) in fresh offline
overlays of `5ba6077909d8` with the supplied WXE, two vCPUs and standard
VGA at 1024×768. The installer read back from the guest filesystem matched
the original SHA-256 digest. The earlier **Gulf of Oman** runs used an
existing installation.

The Windows XP compatibility notice stayed visible through 90 seconds
without input. In subsequent runs, Enter dismissed the notice and advanced
past the welcome page. On the setup type page, **Complete** was selected.
After one more Enter, three captures matched the screen before the
keypress byte for byte. Their file timestamps were 3.8, 16.5 and 42.2
seconds after the reference capture.

We compared the setup type page across four fresh guests. Before input,
the 497×384 region starting at (261, 167) was pixel-identical in all
four captures. The only screen differences were in the top right corner
outside the dialog. After Enter the region still showed the setup type
page. In three other guests a click at (621, 526) on **Next** produced
the same destination page, pixel for pixel in that region.

The Enter log contains two 495×354 `wxeui` windows with a compositor
`first_present`. The second has no recorded exit. In all three click
logs the second helper exited with status 0 before a third window of
that size presented. The helper's parent matched the second installer
launch. These records do not identify keyboard focus or show whether
the wizard received Enter.

We kept the suggested destination and program folder. One preliminary
script stopped before clicking through the program folder because the
text caret changed between captures.

The final run reached **EA Tools End User License** with **I do not
accept** selected and **Next** disabled. We stopped without accepting
the terms. This check covers navigation up to that page. It does not
establish installation completion or an installer exit code.

Each of the seven logs contains two PE32 launches of `bf2demo.exe`.
A thread reported a write fault at `bf2demo.exe+0xa12d`. A different
thread, the launch thread of the second process, then reported a null
read at `ikernel.dll+0x3d743`. The kernel [logs the fault](../../kernel/src/syscall/windows/faults.rs)
before attempting to deliver it to the application.

In every log the second process subsequently reported error 1400 for
[ScreenToClient](../../libs/libwxeui/src/lib.rs) (service `0x013d`).
A newly started `wxeui` helper then presented a 432×126 window. Six
logs recorded the helper exiting with status 1 and named the second
process as both parent and waiter. That status belongs to the helper.
The seventh log lacks a matching helper exit. The wizard remained
responsive in the final run. We cannot identify the exception handlers
or explain the difference between Enter and the mouse click.

#### Enter with a focused radio button

For an isolated control, run
`bash tests/compat/build-pe-focus.sh dialog32.exe dialog64.exe dialog`
and launch both programs under WXE. The [probe](../../tests/compat/windows_dialog_enter.c)
gives focus to a checked radio button and provides a separate default
button with command ID 42 through `DM_GETDEFID`. It passes a synthetic
Enter key-down directly to `IsDialogMessageA` and `IsDialogMessageW`.
Each route must send exactly one `WM_COMMAND` with that ID and button
handle, none while the button is disabled and one after re-enabling it.
The radio button must stay checked.

Both programs exited 0 in a clean offline 0.6.8685 guest. We corrected
the probe's declaration of the return value of `RegisterClassW` to a
16-bit atom and reran both programs on a fresh overlay of the same
base. The rebuilt PE32+ and PE32 programs again exited 0. This control
bypasses the keyboard queue and uses a custom host window. It does
not establish how the installer selected its default command or
processed Enter.

#### Enter through the keyboard queue

Build the same window with
`bash tests/compat/build-pe-focus.sh key32.exe key64.exe dialog-key`.
Run each executable separately. After each of `DIALOG_READY_A` and
`DIALOG_READY_W`, wait 650 ms and send one Return press (QEMU
`sendkey ret 50`). Both passes use `PeekMessageW` with removal. Only
the call to `IsDialogMessageA` or `IsDialogMessageW` changes. Messages
left unhandled go through `TranslateMessage` and `DispatchMessageW`.

The probe records Return down and up for 750 ms starting at the first
observed Return message. It checks focus and the radio mark at both
ends. For A, bit 0 flags an incomplete or misordered pair and bit 1
flags a failed default command check. W uses bits 2 and 3. Success
requires one command 42 from the Next button and a handled key-down.
On Return down the probe checks the handler result, command count,
ID and sender immediately after calling `IsDialogMessage`. It also
checks the count, ID and sender at the end of each pass. The early
keyboard-only builds could count a command received before the call.
Starting with the first build that included `dialog-post`, both modes
also check that the count is zero immediately before the call.

An early probe stopped on the first unexpected key-up (exit 75 on
both architectures). In a fresh offline 0.6.8685 guest with the full
observation window, both direct controls exited 0 and both keyboard
tests exited 15. Each pass saw only Return up at the host window.
PE32 A saw no command. The other three passes saw commands that
failed the Next check, without identifying their senders.

A fresh run with sender logging reproduced exits 0 for both direct
controls and 15 for both keyboard tests. On both architectures the A
pass saw only `UP_HOST` and no command. In the W pass the host received
one `WM_COMMAND` with ID 43 and the radio handle before `UP_HOST`.
Neither pass saw Return down, so neither exercised the immediate
post-call check. There was no Next command. A always ran first in this
test, so this difference cannot be attributed to the API variant.

For #2740 we reversed just the loop order in a separate build
(`for (int wide = 1; wide >= 0; --wide)`) and sent Return after W
and then A. The fresh offline guest used the same 0.6.8685 base.
Both direct controls again exited 0 and both keyboard tests exited 15.
The table shows the command observed in each pass of the two runs
with sender logging. Each radio command carried ID 43 and the radio
handle, and preceded Return up at the host.

| Architecture | Order | First pass | Second pass |
| --- | --- | --- | --- |
| PE32+ | A then W | none | radio |
| PE32 | A then W | none | radio |
| PE32+ | W then A | radio | radio |
| PE32 | W then A | none | radio |

All eight passes saw Return up at the host without Return down or
a Next command. Both A and W could produce a radio command. Neither
the API variant nor the position in the sequence alone predicts
the observed command across these runs.

The 0.6.8685 sources offer a possible explanation. The native
[radio button](../../libs/libanyui/src/controls/radio_button.rs)
returns `CHANGED` for Enter. This consumes the press and requests a
change notification. The [key loop](../../libs/libanyui/src/event_loop/keys.rs)
forwards unhandled presses to the window. For button type 9,
[WXE UI](../../bin/wxeui/src/controls.rs) posts a command for the
checked radio on a change notification. The probe observes the Windows
side only. It cannot establish the native callback sequence or the
cause of the setup screen staying unchanged.

#### Posted Return as a control for #2740

Run `bash tests/compat/build-pe-focus.sh post32.exe post64.exe dialog-post`
and launch each executable without typing. This mode posts Return down
and up to the checked radio with `PostMessageW`. It uses the same
message loop and checks as `dialog-key`. This exercises removal from
the queue and dispatch without going through native key handling.
Both modes require zero commands immediately before the Return down
call to `IsDialogMessage`, then one command with ID 42 from the Next
handle on return and still just that one at the end of the pass.

The first offline 0.6.8685 run with posted input had no separate
startup interval. All four posted passes showed
`DOWN_RADIO`, one `DIALOG_CLICK_NEXT` and `UP_RADIO` in that order.
PE32+ exited 0. PE32 exited 1 because the A pass also saw `UP_HOST`
after `UP_RADIO`. The extra release failed the key sequence check
even though the command checks passed. Its origin is unknown. Both
direct controls exited 0 and both keyboard tests exited 15.

The revised probe records startup messages for 750 ms before
`DIALOG_READY_A`. Keep that interval separate from the two passes.
The key sequence check accepts either host or radio as a target.
Inspect the down and up markers to verify the exact recipient.

On a fresh offline 0.6.8685 overlay with that startup interval,
both posted tests saw one `UP_HOST` before `DIALOG_READY_A`. Neither
keyboard test saw a startup Return. The following results were the
same on PE32 and PE32+ for both A and W.

| Input | Observations during each pass | Exit per program |
| --- | --- | --- |
| Direct | Default command checks passed, including disabled and re-enabled states | 0 |
| Posted | Radio down, exactly one Next command (42, Next handle), radio up | 0 |
| QEMU Return | One radio command (43, radio handle), host up, no down or Next | 15 |

The combined run failed on both keyboard tests. The posted pair
reached the radio through the same message pump and triggered the
default command exactly once per pass. The difference is specific
to how input reached this probe. The startup releases do not identify
the source of the extra release in the earlier run.

#### Forwarding Enter from a radio button (#2740)

In two fresh offline 0.6.8685 guests we compared the same eight
executables. The second overlay replaced only WXE UI and libanyui.
WXE UI opted into [forwarding Enter](../libanyui/anyui-api.md#radiobutton)
for both radio styles. The test used a checked auto radio button.
The application still decides the default action via its dialog loop.

| Test | Stock exit PE32+ / PE32 | Modified exit PE32+ / PE32 |
| --- | --- | --- |
| Direct Return | 0 / 0 | 0 / 0 |
| Posted Return | 0 / 0 | 0 / 0 |
| Keyboard Return | 15 / 15 | 0 / 0 |
| Keyboard Space, separate probe | 5 / 5 | 5 / 5 |

For both A and W, keyboard Return previously produced a radio command
and a host key-up. After the change the host saw Return down, exactly
one command 42 from the Next handle and Return up. The radio retained
focus and remained checked. Posted Return still targeted the radio.

For Space, both builds produced exactly one command 43 from the radio
and a host key-up per pass. The separate probe also required a queued
key-down, which was absent on both builds. Bits 0 and 2 therefore
remained set and the combined run failed. This comparison does not
cover the installer or the manual radio style.

#### Native radio control and compatibility (#2740)

Build with `bash tests/compat/build-native-lock-keys.sh radioctl radio`.
Run `radioctl legacy` with the original 0.6.8685 library and `radioctl`
with the new library. After the window opens, wait three seconds and
press Enter then Space three times, at least 300 ms between keys.
The [native probe](../../tests/compat/native_radio_enter.rs) clears
the selection before each key and checks focus, selection, checked
callbacks and Enter delivery to the window.

The same executable exited 0 in both offline guests. With the original
library the optional setter returned false and all six presses selected
the radio. With the new library, only the middle Enter reached the
window, exactly once, leaving the radio unchecked. Disabling forwarding
restored selection on Enter. Space selected the radio once in each
phase. This test ran without WXE.

The 0.6.8685 test library exported all 358 previous names plus
`anyui_radiobutton_set_pass_enter`. Applying the source change to
0.6.8787 in a separate Git index preserved its 360 names in order and
appended the same export. Only 0.6.8685 was tested in the guest.

#### Space on a focused radio button (#2747)

Microsoft's [keyboard focus documentation](https://learn.microsoft.com/en-us/windows/win32/inputdev/about-keyboard-input#keyboard-focus-and-activation)
describes keyboard messages going to the window with focus. The
[button message reference](https://learn.microsoft.com/en-us/windows/win32/controls/button-messages)
describes the Space key-down as pressing the button. We therefore
check the target of both transitions separately from the action.
For this probe one activation means a single `BN_CLICKED` notification
through `WM_COMMAND` with ID 43 and the radio handle, with no second
command. The radio starts checked, so its final state alone cannot
prove activation.

The native radio consumes Space and requests a change callback. The
anyUI key loop forwards unhandled presses to the window and forwards
releases separately. In the two WXE runs above the command reached
the parent exactly once per pass, but the queue showed only a release
at the host. This is a comparison with the documented input model.
No native Windows run was performed.

Build the stricter check with
`bash tests/compat/build-pe-focus.sh space32.exe space64.exe dialog-space`.
Run each executable and send one Space (`sendkey spc 50`) 650 ms after
each ready marker, A then W. The 750 ms observation window begins at
the first observed Space transition or command. Bits 0 and 2 check
the down/up sequence and radio target for A and W respectively.
Bits 1 and 3 check the command count, ID and sender.

On a fresh 0.6.8685 overlay with the private Enter change, both
Space programs saw a host Return release during startup, before A.
In each of the four measured passes the parent received exactly one
radio command, then the pump saw Space up at the host. There was no
Space down and no Next command. Both programs exited 5. All six
rebuilt Enter controls exited 0 in the same guest. The combined run
therefore still failed the Space delivery checks.

In a discarded experiment the WXE window host explicitly targeted
both Space transitions at the radio handle in the surface queue.
On the same base with the same eight programs, all six Enter tests
passed. Each Space pass still reported exactly one radio command,
but neither key transition appeared in the application's message
loop. Both Space programs exited 5.

The [native control creation path](../../kernel/src/syscall/windows/ui/controls.rs)
returns before registering a custom child class for a native button.
The [surface reader](../../kernel/src/syscall/windows/ui/messages.rs)
requires a registered child owned by the window's thread for an
explicit key target. That explains why the explicit target is unsuitable.
The experiment did not trace individual events inside the kernel.

The revised WXEUI forwards the Space press consumed by a native radio
through the same window queue as the release. The native change callback
still sends the command. When WXE reads each transition, it checks the
current focus, owning thread and window hierarchy before redirecting
Space to a radio button. A change of focus between the two reads can
therefore change the recipient.

On another clean 0.6.8685 overlay we kept the eight programs and the
Enter version of libanyui, replacing only WXE and WXEUI relative to
the first Space run. All eleven files matched their host hashes.
Both Space exits changed from 5 to 0. For A and W at both widths the
pump saw down at the radio, exactly one command from radio 43, then
up at the radio. Neither a second command nor a Next action appeared
in the 750 ms observation window. Startup Return releases were counted
separately. All six Enter controls still exited 0. This covers steady
focus on the automatic radio in the probe. It does not establish
manual radio behavior, installer behavior or parity with native Windows.

The separate `dialog-manual` mode uses `BS_RADIOBUTTON`. Send one
Space at each ready marker, twice for A and twice for W. For each
interface the program clears the mark before the first press and sets
it before the second. It checks `BM_GETCHECK` before input, inside the
radio command handler and after pumping messages for 750 ms.

On a private 0.6.8685 overlay with the focus changes through #2767,
both widths passed all eight manual presses in total. Each produced
one command from radio 43 between key down and key up at the radio.
The mark matched the application's setting at all three checks.
The two automatic radio programs and six Enter controls also exited
0. This test did not inspect the rendered mark between checks or
compare against native Windows.

The `dialog-group` mode places four automatic radios in three
`WS_GROUP` groups in creation order. Before each A and W pass, the
two outer radios and the first radio in the middle pair are checked.
The second radio of the pair has focus. Press Space once at each
ready marker.

On the same private configuration all four passes across both widths
changed the middle pair from checked/clear to clear/checked. The
outer radios remained checked. The program read all four marks before
the press, inside the single command from radio 43 and after the
750 ms observation window. Both group programs and the ten controls
exited 0. No mouse or arrow-key input was exercised.

#### Arrow keys in automatic radio groups (#2780)

The `dialog-arrows` probe offers `WM_KEYDOWN` directly to
`IsDialogMessageA/W` on PE32 and PE32+. Three automatic radio buttons
form the middle group, with a checked radio on either side in separate
groups. Right and Left move between adjacent buttons. Down wraps from
last to first and Up from first to last.

On the private 0.6.8685 overlay with the focus changes through #2767,
`GetNextDlgGroupItem` returned the expected target in all 16 cases.
The dialog left focus and selection off target and sent no command.
PE32+ reported the messages handled (exit 28), while PE32 returned
unhandled (exit 30).

With only WXE replaced, the same binaries exited 0. The extended probe
repeated these moves with nonconsecutive IDs and skipped a disabled
middle button. Across both probes all 36 moves reached the expected
focus and selection, preserved the outer marks and produced exactly one
`BN_CLICKED` with the target handle and ID. Four singleton cases and
four controls requesting `DLGC_WANTARROWS` kept focus and selection
without a command. All twelve Enter and Space controls also passed.

The follow-up on the same runtime used the guest message queue.
Build with `dialog-arrows-key` for automatic radios and
`dialog-arrows-manual` for manual ones. At successive ready markers
press Right, Left, Down, Up, Right, Left and Right, once through for A
and again for W. Each case resets focus and selection. The probe passes
the original message to the dialog and checks for extra commands over
750 ms from the first arrow transition.

All four queued programs and both direct controls exited 0. Across the
queued runs the parent window received 48 down/up pairs. Twenty moves
in automatic groups changed selection and produced one matching command
each. Twenty moves in manual groups changed focus while preserving the
original marks without a command. Eight singleton cases stayed put.

For the last Right press in each pass a subclass requested arrows via
`WM_GETDLGCODE`. All eight pairs targeted the radio. The dialog handled
the message and the subclass counted exactly one Right key down per
case. Focus and selection stayed unchanged without a command.

The `dialog-arrows-label` mode inserts a `STATIC` caption between the
first two radios of the middle group in creation order. For each A/W
pass, press Right and Left with the caption enabled, then Right and
Left with it disabled. With the caption hidden, repeat the seven
keys above. The probe checks visibility and enabled state separately.

On the same runtime, both widths exited 0. In eight approaches to the
visible, enabled caption, `GetNextDlgGroupItem` returned the caption.
The original radio kept focus and selection without a command. With
the caption disabled or hidden, all sixteen corresponding moves reached
the adjacent radio and produced one matching command each. The hidden
caption runs also passed wraparound, disabled peer, singleton and
reserved arrow checks. These results cover a static caption only.
Other mixed groups and installer behavior remain untested.

#### Returning to the selected radio with Tab (#2784)

The `dialog-arrows-tab` probe checks the five `WS_TABSTOP` bits and
calls `GetNextDlgTabItem` from the two neighboring groups, forward
from the first and backward from the last. It also offers a forward
Tab directly to `IsDialogMessageA/W`. Each arrow case sets up its own
starting selection and focus.

On a private 0.6.8685 overlay with #2780 the initial checks passed.
After Right moved selection to the second radio, both searches, the
style check and the combined Tab check failed. The separate Left case
passed. PE32+ and PE32 both exited 224.

Updating the automatic radio's tab stop on `BM_SETCHECK` in the PE
window data and WXEUI fixed both direct probes. With queued input,
PE32 still handled all twelve Tab presses without reaching the
selected radio. Marks and command counts were correct. PE32 now
uses the focused child as the starting point for Tab addressed to
the dialog, as it already does for arrows.

For `dialog-arrows-tab-key`, send Tab from the first group and
Shift+Tab from the last, initially and after each of Right and Left.
Then send Down, Up, Right, Left and Right as in the arrow probe.
Repeat for W. The host recorded the QEMU key combinations. The guest
checked the resulting focus, selection and command count.

The final run passed all 24 returns, twelve in each direction across
both widths and both API variants. All six programs exited 0, including
the two direct probes and the manual radio arrow controls. The queued
programs also verified arrow delivery to subclasses requesting it.
The test did not sample Shift state independently or check tab stops
after mouse, Space or mnemonic activation.

#### Returning to an automatic radio selected with Space (#2787)

The `dialog-arrows-tab-space` probe adds a step after the initial
Tab and Shift+Tab checks in each A/W pass. Move focus to the second
radio in the middle group while the first is still checked. Send
Space, Tab and Shift+Tab, then continue with the arrow cases above.
The two outside groups keep their own selected radios and tab stops.

With #2784 on the private 0.6.8685 overlay, all four Space presses
selected the requested radio and sent one command each with its ID
and handle. The five-style check and both tab searches failed after
each Space. All eight subsequent Tab presses were handled and kept
the selection without a new command, but focus missed the selection.
The other 24 Tab checks passed. Both programs exited 224.

WXEUI now updates tab stops together with automatic radio selection.
When WXE receives the native click, it updates the cached styles for
automatic radios between the same group boundaries before delivering
the command. This step uses sibling creation order within the thread
and direct parent. It sends no additional notification.

The original PE32+ and PE32 programs both passed on the same base
with the same kernel and libanyui. Two more builds also checked all
five style bits inside the Space command handler. All four handler
checks passed between key down and key up. Each of the eight Space
cases received exactly one command with the expected sender and ID.
All 64 Tab returns passed, including 16 after Space. All four programs
exited 0. Mouse clicks, mnemonics and reuse of destroyed window slots
were outside this run.

A separate run paired `dialog-arrows-tab-alt` with the Space test on
the same runtime. Only the second radio in the middle group has the
caption `&Choice`. Leave focus on the checked first radio and send
Alt+C in place of Space. The probe pumps messages for another 750 ms
after the first command and checks for duplicates. It does not require
the guest to receive the individual keys of the shortcut.

Across PE32+ and PE32 with A/W, all four shortcuts moved focus and
selection to ID 27. Each delivered one command with the expected
handle and all five tab stops correct inside the handler. Both Tab
directions returned to the new selection. The four Space controls
also passed. All four programs exited 0 on the private 0.6.8685 base.

#### Releasing native focus on PE32+ (#2766)

A private 0.6.8685 clean overlay combined the radio changes above
with the kernel and WXEUI focus handling from #2726. Each test pressed
Space on the selected radio, on its parent, back on the radio and
after `SetFocus(NULL)`. With NULL, PE32+ reported no focus but still
sent command 43 between the parent's key down and key up. It exited
32. PE32 exited 0. Both parent controls passed.

The PE32+ wrapper forwards the release when the default surface for
the thread still reports the control being left. This avoids clearing
another surface just because it was created more recently. The host
must support clearing focus as in #2726. This first test used one top-level
window per thread.

Changing only WXE for the same pair of tests gave two exits of 0.
Two more tests repeated the NULL call and restored focus to the radio.
They also exited 0. Across the four programs each of ten focused
presses produced one command from radio 43. All eight parent or NULL
passes showed both key transitions on the parent and no command in
three seconds. The NULL check permits no key messages at all, so the
observed pairs were also checked in the log.

#### Focus with a newer hidden helper (#2767)

On the #2766 overlay we created a second, hidden top-level window on
the same thread before focusing the original radio. PE32 reported
NULL before the first Space press even though the radio was checked
(exit 91). PE32+ initially reported the radio and its checked state,
but Space still activated it after two NULL calls (exit 32). Both
single-window controls passed.

For focus queries and releases with a zero target the kernel now
prefers the calling thread's visible foreground window. During
activation it can use the sole visible window. If neither rule
identifies a window, it prefers the last live surface that handled
a focus request on the thread, including a release. The final fallback
is the newest live surface. With none left, the call returns zero.
An explicit handle still selects its own surface. Pointer history
does not decide keyboard focus.

We repeated the four programs with the same WXE, WXEUI and libanyui
on clean 0.6.8685, changing the private kernel with #2726 to include
this selection rule. All four exited 0. Both helper cases started
with the radio focused and checked. Across the four programs the
twelve focused presses each produced one radio command between down
and up. All eight parent or cleared-focus presses reached the host
without a command. Each program also restored focus after clearing
it twice.

Two additional programs activated the second visible window, then
the first, then the second again. Both widths verified the foreground
handle at each step. After clearing focus in the first window, the
second still reported its own radio on return. Both exited 0. These
tests used one GUI thread.

A separate run used two GUI threads in one process, each with a
visible window, a radio and a newer hidden helper. The worker brought
its window to the foreground. The owner checked the foreground handle,
cleared its own focus and restored it. The worker still reported its
own radio. It then cleared its focus. The owner still reported its
radio and the worker still reported NULL. Events ordered these checks.
Both widths verified worker exit 37 and exited 0. Neither thread
attached its input queue or passed the other thread's handle to
SetFocus. This run did not exercise the fallback for a thread with
several visible windows and no foreground window.

A further test gave the foreground to another GUI thread. The original
thread had either two visible top-level windows or only hidden windows.
In both cases it focused a radio before creating a newer hidden helper.
The test checked visibility separately in each variant. An earlier
build accidentally produced identical executables for the two layouts
and was excluded.

Before remembering the last surface both layouts failed the same way. PE32+ reported the
radio from GetFocus and as the previous focus returned by SetFocus(NULL).
PE32 reported NULL for both. Both widths then reported NULL, but after
destroying the helper the original radio reappeared as the focus.
The exits were 8 on PE32+ and 11 on PE32. The foreground thread kept
its own radio until it cleared its own focus.

With the revised kernel and the same four executables, both widths
reported the original radio before clearing focus and returned it
as the previous focus. Focus stayed NULL after the helper was destroyed.
All four exited 0. The eight earlier control programs also exited 0
in the same guest. We did not force a concurrent window close during
a focus request.

### OpenTTD save and reload

On 29 December 2026 we tested the portable Windows x64 build of OpenTTD
16.0 with OpenGFX 7.1 in an offline anyOS 0.6.7900 VM (`22acbee0c433`,
four virtual CPUs, 4 GiB, standard VGA). We verified the eleven WXE
graphics package files from `3c4ba1bc25` in the guest filesystem before
boot. The game used the Win32 video driver at 800×600 with sound and
music disabled.

The first run stopped at a warning that OpenTTD could not load
`OpenTTD-Small.ttf`. We did not dismiss it. On a fresh overlay we set
`prefer_sprite_font = true` under `[misc]` in `openttd.cfg`. We generated
a map with `-G 317 -g`, entered `save railcheck` in the game console and
saw the save confirmation. The file contained 78,744 bytes.

We entered `quit` and started a new process with
`-g c:/ttd/save/railcheck.sav` in the same VM. It opened the file and
showed the same terrain. The simulation advanced from 29 January to
17 February 1950 after loading. Both game processes exited with status 0.

In an initial cold boot attempt, the capture before typing showed the
map without the console. The next capture showed the tree tools and a
second viewport. The log contained no mention of `railcheck.sav`.
The [offline reader](../../tests/compat/guest_files.py) found no such
file on the stopped overlay, although the executable, OpenGFX archive
and configuration matched their input files byte for byte. This attempt
did not establish that the game received a save command.

For the retry we checked the console heading before typing. In the
1024×768 screen capture, the 244×55 region at (110, 133) matched the
successful same-session reference exactly. In the failed attempt its
mean absolute differences were 34.6 red, 71.6 green and 22.9 blue on
a scale of 0–255. The script required each mean to be below 2.

We repeated the test on a fresh persistent overlay with the same settings.
OpenTTD saved 78,644 bytes and exited with status 0. We ran `sync` and
shut down the guest. The next boot stopped at a mistyped terminal command
before launching OpenTTD. On the following boot, without copying files
back into the overlay, the game opened `railcheck.sav` and displayed the
same landscape. The date advanced from 26 January to 13 February 1950.
The game and guest both exited with status 0. This run covers a synced
shutdown. We did not test power loss.

### OpenTTD startup with private font files

On 29 December 2026 we compared two WXE builds on fresh overlays of the
same offline anyOS 0.6.7900 guest described above (#2588). Both runs used
OpenTTD 16.0 Win64, OpenGFX 7.1, the Win32 video driver at 800×600 and
`-G 317 -g` with sound and music disabled. We left `prefer_sprite_font`
unset. We read back the executable, configuration, OpenGFX archive,
Small font and eleven graphics package files from each overlay and
verified that their SHA-256 hashes matched.

With WXE 0.6.8354 (`7e9b3df123`), OpenTTD reported that it could not
load `OpenTTD-Sans.ttf` for the medium font. The warning was still visible
at 45 seconds. We left it open. This was a different file from the Small
font in the earlier run.

With WXE 0.6.8357 (`08c605c276`), the log recorded successful opens of
the Sans, Small and Serif files. At 45 seconds the map was visible and
the game showed 20 January 1950. We stopped both VMs after the startup
check. This comparison does not identify which font drew the text.

In another fresh VM with WXE 0.6.8357 and the same default font settings,
we pressed A and dragged across the map to build track. We saved
`railcheck.sav` (79,144 bytes), quit and opened the file in a new game
process on the same guest. The track and £99,370 balance were visible
again. A 268×67 pixel area around the track differed from the original
terrain and matched the saved view exactly at 10 and 25 seconds after
relaunch. Both processes exited with status 0. The separate cold boot
test above used sprite fonts.

### OpenTTD release check on anyOS 0.6.8375

We repeated the track construction test in two fresh offline VMs on
`6fe6ecbe7f40` with the default font settings, OpenGFX 7.1, map seed 317,
Win32 video at 800×600 and audio disabled (#1991). The first used WXE
0.6.8606 (`ba3368a78f`) with the base image's window helper. The second
used both WXE and its window helper from 0.6.8610 (`78d2cda691`).
The saves were 79,148 and 78,996 bytes respectively. Each game reopened
its own save in a new process on the same VM. All four processes exited 0.

The strict image check failed in both runs. The 268×67 track area matched
the saved view at 10 seconds after relaunch. At 25 seconds the track was
still visible, with 200 pixels changed in a 19×42 area around a tree.
The two runs produced identical RGB hashes at each corresponding step
before construction, at save and at both reload observations.

In a separate cold boot check with the same 0.6.8610 pair and default
font settings, we built track, saved 78,252 bytes and quit. We ran
`sync`, shut down the guest and booted the same overlay again. The game
opened the save and showed the track and £99,370 balance. We clicked
Pause after the first capture. The game still showed 27 January 1950
and **PAUSED** after a further 15 seconds. The track and balance areas
matched the saved view both before and after pausing. Both game processes
and both shutdowns returned 0. This test covers a clean shutdown only.

### OpenTTD cold boot on the 0.6.8685 release candidate

On the clean candidate image (`5ba6077909d8`) we kept the supplied WXE
and window helper. The game, OpenGFX, small font and configuration
matched the previous cold boot check (#1991). An initial attempt ended
after WXE setup, before the game started. The cause remains unknown.

On a fresh offline overlay we built track, saved 79,172 bytes and quit.
After `sync` and a clean shutdown we booted the same overlay and reopened
the save. The track and £99,370 balance matched the saved image before
and after pausing. The final capture still showed **PAUSED** and
27 January 1950 after another 15 seconds. Both game processes and both
shutdowns returned 0. Audio was disabled. Power loss was not tested.

#### Comparing the two OpenTTD cold boots

We compared the full 800×600 RGB client area starting at screen position
(108, 53) in the two cold boot tests above. Each run loaded its own save.
All 480,000 pixels matched between runs at the first reload capture.
After pausing, 377 pixels differed between runs. Within each run the
entire client area stayed identical from the first paused capture to
the final capture 15 seconds later.

The save console covered part of the map. We therefore compared the
bottom 400 rows (screen rows 253–652) at save and first reload. On
0.6.8685 all 320,000 pixels matched. On the earlier guest with WXE
0.6.8610, 909 pixels changed outside the track sample. These image
comparisons cannot establish byte equality of the save files or
explain the differences between runs.

### Loading a puzzle with the keyboard

In separate offline runs of Fifteen and Mines 20261129.8291b01 on
anyOS 0.6.7900 (`22acbee0c433`), typing `trial.sav` and pressing Enter
saved the game. After restarting each game, the **Game → Load** dialog
showed a list without a filename field. Typing the same name and pressing
Enter left the dialog open with no selection.

In both games, Tab moved focus through the controls and back to the file
list. In the test folder with two files, repeating Tab followed by Down
twelve times highlighted `trial.sav`. Enter restored the saved board
pixel for pixel. Selecting the file with the mouse and pressing Enter
also worked.

In another Mines run, clicks based on the visible numbers cleared a
9 × 9 board. The game displayed **COMPLETED!** and marked all ten mines.
Pressing N started a new round with a covered board.

## Steam game checks on 28 December 2026

The two runs below used Steam downloads from that day in four-core virtual
machines. Both used Direct3D 11 over Vulkan on an RTX 5090 at 1920 × 1080.
Kernel logging was enabled. The frame rates describe those runs only.

Earlier launch logs for both games identify the guest kernel as anyOS
0.5.7316. The later gameplay records describe development builds with
system files from around 0.5.7324 and experimental kernel and WXE changes.
The exact kernel and WXE revisions for the timed runs and the Steam build
IDs were not recorded. These measurements do not establish compatibility
with the 0.6.7867 release.

### Bad Company 2

[Battlefield: Bad Company 2](https://github.com/brianmayclone/anyos/issues/2463)
installed through Steam and launched from the library twice. In Operation
Aurora the player moved, crouched, aimed, was spotted and continued from
a checkpoint. Sound worked and the resolution could be changed in the menu.
With high graphics settings and a build running on the host, gameplay
reached 48–97 fps and cutscenes 97–171 fps. Multiplayer was untested.

### Slaps And Beans

[Bud Spencer & Terence Hill: Slaps And Beans](https://github.com/brianmayclone/anyos/issues/2464)
installed through Steam and launched repeatedly. The player chose a
character, finished the first fight using the keyboard and opened the
pause menu. Sound worked. The observed 72–198 fps range includes both
the fight and cutscenes. Saving, controllers and two-player mode were
untested. The game was uninstalled afterwards.

## Slaps And Beans 2

On 28 December 2026, [Steam app 2142330](https://github.com/brianmayclone/anyos/issues/2548),
build 13173943, ran offline in WXE. The anyOS 0.6.7941 development VM
used the kernel and WXE from `6bd942b9b9`, four virtual CPUs and 4 GiB
of RAM. Each run started the preinstalled `SnB2.exe` directly on a
disposable disk overlay at 1024 × 768.

- With VirGL and llvmpipe on the host, two launches reached the main
  menu with audio output.
- With Vulkan over Venus on a GeForce RTX 5090, keyboard input selected
  the difficulty, level and character. The opening sequence continued
  from the raft to the beach. Escape opened the pause menu and Alt+F4
  returned exit code 0. The virtual sound device recorded audio output.
- On a fresh overlay with the same Venus configuration, only the top left
  320 × 240 pixels of the game appeared on the 1024 × 768 desktop. The
  scene continued to animate, but the menu choices remained outside the
  visible area at 70, 105 and 145 seconds after launch.

Two more Venus runs reached the vehicle with the raised hood beyond the beach. One displayed
the text `Keyboard_Switch` in place of a key icon in the tutorial. In the
other, the player marker moved from Bud to Terence and the computer took
over Bud. After quitting and starting the game again on the same overlay,
the main menu offered Story Mode. Enter opened the level selection with
Village available. Both launches ended with exit code 0.

In a longer offline run on the same RTX 5090, Space dismissed the
character switch prompt. Keyboard input moved the characters and
switched control during combat by the water. The player score increased
from 280 to 560 and then 800. The health bars changed, enemies fell and
play continued to the hut. Escape opened the pause menu. This time WXE
did not report an exit status within eight seconds of Alt+F4.

In a separate run, Alt+F4 from the pause menu by the vehicle returned
exit code 0. After restarting on the same overlay, selecting Village
in Story Mode and choosing a character, the level loaded from the
opening raft scene. The second launch also ended with exit code 0.

Saving and resuming at a checkpoint remain unverified. Sampling changes
in a screen region did not establish the rendered frame rate. The tests
did not cover installation through Steam or cloud saves.

## Retests

### Minetest 5.5.1 for Windows x64

On 29 December 2026 we extracted the Win64 ZIP to `C:/test` in a fresh
offline 0.6.8685 guest (`5ba6077909d8`, software VirGL, 4 GiB, four vCPUs).
We selected OpenGL at 854 × 480 with sound and shaders disabled. We ran
`wxe setup` and launched `bin/minetest.exe` without arguments. In the
**Start Game** tab we chose **New**, typed `trial`, pressed Enter and
selected **Play Game**. We stopped the first session during media loading.
After sync, the stopped overlay held a 200-byte `world.mt` with
`gameid = minetest`, a 3,511-byte `map_meta.txt` and a 12,288-byte
SQLite map. Minetest created all three files.

After booting the same overlay again, we launched the game with
`--go --world C:/test/worlds/trial --gameid minetest --name Tester`.
The server logged a join from 127.0.0.1. F5 showed Z increasing from
192.0 to 199.1 after W and X from 0.0 to 4.0 after D. Pitch read 89.5°
in all three samples, leaving the view pointed at the sky. Both processes
exited with status 0. After sync the map occupied 1,900,544 bytes.
The two metadata files retained their original hashes.

In separate direct launches, a missing world path, the absent default
world and an empty directory all returned 0 with error messages before
play. Check the join and the coordinates even when the process succeeds.

For the [pointer comparison](ui.md#pointer-of-games) we booted two fresh
overlays of the same base. Each received the same ZIP contents, settings,
pointer probes and the two metadata files from `trial`. Neither received
the database or player data. Only the second configuration replaced WXE
with the build from `199ff00537`. The stationary and moving hidden-pointer
probes exited with 56 and 60 on the original build and both returned 0
on the replacement. Both builds reported two raw steps of (+10, 0).
After each step the replacement reported (430, 331) through both
`WM_MOUSEMOVE` and `GetCursorPos`, then (420, 331) after recentering.
Showing the pointer restored (434, 309).

Both game sessions joined over loopback at (0, 3.5, 192) and exited with
status 0. We sampled F5 two seconds after each absolute pointer event.

| Desktop target | Original yaw / pitch | Updated yaw / pitch |
|---|---|---|
| Before motion and at (508, 396) | 0° / 89.5° | 0° / 0° |
| (508, 406) | 0° / −14.5° | 0° / −4.2° |
| (518, 396) | 244° / −16.5° | 358° / −2.2° |
| (508, 396) and five seconds later | 238° / −16.5° | 0° / −2.2° |

Yaw returned to its starting value with the replacement. Pitch retained
a −2.2° offset. This comparison covers small movements inside the window.
Direct3D 9 and sustained turning at the screen edge remain untested here.

#### Minetest audio on Windows x64

We repeated the direct launch in a fresh offline 0.6.8685 overlay with
the original WXE, the same ZIP, `world.mt` and `map_meta.txt` from
`trial`. We set `enable_sound = true` and captured AC97 output with
the QEMU WAV backend. OpenAL Soft selected WASAPI and reported stereo
Float32 at 48 kHz. During device opening it warned twice about an
unexpected `PROPVARIANT` type of 0. The game joined over loopback and
exited with status 0.

The WAV contains 4,649,749 stereo frames of 16-bit PCM at 48 kHz.
The two channels match sample for sample. We used the file size at
each screenshot to divide the capture into intervals. Output buffering
limits the precision of these boundaries.

| Interval ending at screenshot | F5 position (X, Y, Z) | Absolute peak per channel | Nonzero frames |
|---|---|---:|---:|
| World visible to F5 | 0, 3.5, 192 | 0 | 0 |
| W held for 1.8 s, then 3 s rest | 0, 0.5, 199.2 | 1,619 | 196,284 |
| D held for 1.55 s, then 3 s rest | 4, 0, 199.2 | 1,803 | 154,363 |
| S held for 1.8 s, then 3 s rest | 4, −0.6, 194.5 | 1,627 | 165,976 |
| Escape to pause | — | 0 | 0 |

An earlier interval during loading also contained audio. The capture
establishes guest output during movement. The player entered water,
so these readings alone cannot identify footsteps or other effects.
Spatial separation and physical speaker output remain untested.

### Endless Sky 0.11.4 for Windows x64

The [initial run](https://github.com/brianmayclone/anyos/issues/2538)
exited with status 139. On a fresh overlay of the same offline anyOS
0.6.7900 VM (`22acbee0c433`, 1280 × 800), only `/System/bin/wxe` changed
to build 0.6.7955 (`b8ed8eb7e944`). After `wxe setup`, the same
`wxe run --status` command reached the main menu with **New Pilot**.
The executable resolved both `__p__acmdln` and `_ismbblead`. Only the
first had a recorded call to a missing function in the initial run.
WXE loaded `opengl32.dll` and sampled `wxe_gallium_wgl.dll`. VirGL
was unavailable.

With the same WXE build on another fresh overlay, mouse and keyboard
input created a pilot, advanced the opening conversation and opened the
shipyard on New Boston. Alt+F4 returned status 0. The guest wrote a
61,341-byte save file. The VM audio capture contained a signal in seven
one-second blocks. Audio quality and frame rate were not measured.

A further run bought a shuttle for 338,000 credits and advanced the
conversation on New Boston. After restarting the game, the menu showed
the same pilot, ship and balance of 142,000 credits. Both processes
exited with status 0. The game logged 37 warnings about skipped `uuid`
attributes on reload, including the shuttle and missions. This test
does not establish that all save data survived.

In a separate session, the shuttle departed New Boston and the navigation
tutorial appeared in space. On the next launch, **Enter Ship** returned
to New Boston with the shuttle and the balance from before departure.
The game logged 31 warnings about `uuid` attributes in that session.
Both launches ended with status 0.

#### Directory error on restart

In a [later offline test](https://github.com/brianmayclone/anyos/issues/2561),
the shuttle departed and the game exited with status 0.
On the second launch, Endless Sky displayed a file system error while
iterating over directories. It reported a missing file or directory
without identifying the path. The test stopped at the error dialog
before the main menu. The WXE log records file opens but omits the
search paths used by the C runtime in this run.

The VM discarded its temporary writes on exit. An offline comparison
of the unchanged starting disk against the extracted ZIP matched all
120 directories under `C:\sky` (including the root) and all 7,418 files
(422,084,282 bytes). This does not establish which entries the game saw
at the time of the error.

We repeated the test ten times, each time starting the game twice in
one VM on a fresh writable copy of the same disk. All ten first launches
exited with status 0. Eight second launches reached **Enter Ship** and
exited with status 0. In runs 5 and 10 the second launch stopped at the
same directory error before the menu.

A second series used the same starting disk, WXE build and inputs in
ten more VMs. All ten first launches exited with status 0. Nine second
launches reached **Enter Ship** and exited with status 0. The tenth
stopped before the menu. The directory iterator reported “Domain error”
instead of “No such file or directory”.

Across the two series, 3 of 20 second launches stopped at a directory
error. After each VM stopped, we compared the game directory with the
extracted ZIP. All 20 copies matched, including the three that showed
an error. Neither message identified the failing path. The cause
remains unknown.

#### Restart comparison on anyOS 0.6.8213

We ran 20 more pairs on a clean image with kernel and WXE from
`74d217130575`. Each pair used a fresh overlay with the same game
files and test pilot profile. We ran `wxe setup` before the first
launch in each VM. The controls used copies of an existing disk with
WXE already set up. Both series used the same keyboard and mouse inputs.

| VM and WXE | First launches with exit 0 | Restarts reaching **Enter Ship** with exit 0 | Restarts with a directory error |
| --- | ---: | ---: | ---: |
| 0.6.7900 with WXE `b8ed8eb7e944` | 20/20 | 17/20 | 3/20 |
| 0.6.8213 with WXE `74d217130575` | 20/20 | 20/20 | 0/20 |

We checked the **Enter Ship** button in each successful restart image
and matched the exit status to the game process. All 20 game directories
on 0.6.8213 matched the extracted ZIP after shutdown. Each VM log recorded
two mappings of `opengl32.dll`. WXE samples for all 40 launches on
0.6.8213 included `wxe_gallium_wgl.dll`. VirGL was unavailable.

The SHA-256 checksums of both OpenGL files differed between images.
The newer image also lacked the optional Direct3D 11, Direct3D 12
and Vulkan DLLs present in the older image. This comparison cannot
isolate the effect of the [CRT search changes](https://github.com/brianmayclone/anyos/issues/2562).

#### Display updates during flight

Two runs used the same saved pilot, WXE build, four virtual CPUs and
4 GiB of RAM without VirGL. QEMU traced `virtio_gpu_cmd_res_flush`
requests. Only rectangles covering the entire display counted. Neither
idle desktop produced a full-screen request in six seconds.

| Display | Main menu | Drifting | After thrust |
|---|---:|---:|---:|
| 1280 × 800 | 34 in 8.00 s | 25 in 8.00 s | 23 in 8.00 s |
| 1024 × 768 | 45 in 8.24 s | 45 in 8.00 s | 45 in 8.00 s |

In flight the guest requested about 2.9–3.1 full-screen updates per second
at 1280 × 800 and 5.6 at 1024 × 768. These short samples do not establish
how many distinct frames the game rendered.

#### Missing pilot save identifiers

For [issue #2553](https://github.com/brianmayclone/anyos/issues/2553),
a separate run used the same game, VM and WXE build. After the game
exited with status 0, the save was inspected read-only before loading it.
All 42 `uuid` lines in the 67,902-byte file contained
36 zero bytes in place of a UUID string. The identifiers were already
missing on disk.

Loading that save in a temporary VM snapshot produced exactly 42 warnings
about skipped `uuid` attributes. Each warning matched one of the 42 line
numbers in the file. The menu showed the pilot, shuttle and 142,000
credits, and **Enter Ship** reopened the conversation on New Boston.
The original disk overlay had the same SHA-256 checksum before and after
the test. This does not verify mission progress or saved references
between objects.

A second snapshot of the same save produced the same 42 warnings on the
same lines. After finishing the conversation and departing New Boston,
the pilot dismissed the navigation tutorial. The Left and Right keys
turned the shuttle in opposite directions. Holding Up twice produced
visible engine thrust each time. The game exited with status 0.

In a separate snapshot, the pilot accepted a passenger after talking
to James. **Player Info → Missions** showed **Passenger to New Greenland**
before departure. After departure, quitting and restarting the game,
the same entry appeared under **Your current missions** on New Boston.
The initial load produced 42 warnings about `uuid` attributes and the
new save produced 41 on reload. Both processes exited with status 0.
This confirms that the assignment stayed on the list. The identity of
the underlying mission object remains unverified.

#### Passenger flight to New Greenland

In a separate run, the pilot accepted the passenger on New Boston and
selected Arcturus on the map. After closing the navigation tutorial,
holding J for 1.5 seconds engaged the jump autopilot. The shuttle
arrived in Arcturus with 136,994 credits. Holding L for 1.2 seconds
started the landing on New Greenland. James paid 10,000 credits. The
balance showed 146,994 credits during the arrival dialogue and after
it closed. The game exited with status 0.

After shutdown, a read-only check of the 94,799-byte pilot save found
Arcturus, New Greenland and 146,994 credits. There was no restart
between acceptance and delivery.

We then booted a temporary snapshot of that disk on anyOS 0.6.7900
with WXE `b8ed8eb7e944`. After **Enter Ship**, the game showed the
shuttle landed on New Greenland in Arcturus with 146,994 credits.
The game exited with status 0 and the source disk checksum stayed
unchanged. The log still showed 59 warnings on `uuid` lines. This
confirms the saved location and payment only. Object references
remain unverified.

#### UUID conversion probe

The [UUID conversion in Endless Sky 0.11.4](https://github.com/endless-sky/endless-sky/blob/v0.11.4/source/EsUuid.cpp#L75-L77)
passes the text to [its UTF-8 helper](https://github.com/endless-sky/endless-sky/blob/v0.11.4/source/text/Utf8.cpp#L51-L63).
For a 36-character UUID, the helper requests 36 output bytes and ignores
the return value. With an input length of −1, [WideCharToMultiByte](https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-widechartomultibyte)
needs 37 bytes including the terminator.

A separate Win64 probe on a clean anyOS 0.6.7900 VM (`22acbee0c433`,
WXE `b8ed8eb7e944`) obtained 36 ASCII characters from `UuidCreate`
and `UuidToStringW`. The UTF-8 size query returned 37 for input length
−1. The probe then converted the same UUID three ways.

| Input length | Output capacity in bytes | Return value | Result |
|---:|---:|---:|---|
| −1 | 36 | 0 | Error 122. The 36 prefilled zero bytes remained unchanged. |
| −1 | 37 | 37 | Exact UUID followed by a null terminator. |
| 36 | 36 | 36 | Exact UUID without a terminator. |

The probe wrote the first 36 bytes of each result, closed the file and
read back all 108 bytes unchanged after reopening it. It exited with
status 0. The short buffer reproduced the pattern in the save. The
conversion inside the running game was not traced.

### 28 December 2026

The checks of the seven programs linked here used anyOS 0.5.7397 (`8843abd6e97d`) offline
at 1024 × 768. Each installer and extracted archive had a separate guest
overlay. Desktop programs and setup used standard VGA. The games ran on AMD VirGL.
We stopped at license prompts. FileZilla was retested with WXE from
`9a50afc161` and the [provider import test](../../tests/compat/build-pe-ncrypt.sh).
Both games used the baseline including `0f27c30db0`. The earlier exception
during [GNU cleanup](../../tests/compat/windows_gnu_cleanup.cpp) did not
recur in either run.

The [FileZilla](https://filezilla-project.org/download.php?type=client&show_all=1)
downloads matched the publisher's SHA-512. We checked SHA-256 for
[Inkscape](https://inkscape.org/release/inkscape-1.4.4/windows/64-bit/),
[IrfanView](https://www.irfanview.com/64bit.htm),
[paint.net](https://github.com/paintdotnet/release/releases/tag/v5.2.1),
[MPC-HC](https://github.com/clsid2/mpc-hc/releases/tag/2.8.7) and
[SuperTuxKart](https://github.com/supertuxkart/stk-code/releases/tag/1.5)
against the project pages or their release metadata.
For [Minetest 5.5.1](https://github.com/luanti-org/luanti/releases/tag/5.5.1)
there was no release digest. Two downloads of the Win64 ZIP had the same
SHA-256, `9be48fb4126312b0d8fd048d1ab06d59b3109f6fe037fcd5ab65b99507e68a5f`.

### Earlier checks

- **Godot 4.8** previously stopped at window creation. The retest used
  Vulkan 1.3.269 with Forward Mobile on Virtio-GPU Venus (GeForce RTX
  5090) and dummy audio. Starting from the editor folder with `--path`
  led to the project manager. Starting in the project folder opened the
  editor. The scene tree and 2D canvas responded to mouse input.

- **7-Zip** initially failed before the setup window. The installer now
  reaches completion. [7zFM](https://github.com/brianmayclone/anyos/issues/1954)
  first showed a blank client area. After toolbar registration and deferred
  list-view text retrieval, it showed all seven toolbar icons and all five
  filenames. Clicking a row and using **Add** then opened the archive dialog.
  The first attempt failed at the final rename. With the new move API,
  the 121-byte archive appeared on reopening the folder. **Extract** created
  the correct file in a subdirectory. A separate reader verified the archive
  with libarchive and checked all 15 extracted bytes on the guest disk.
- **PuTTY** initially showed no configuration window. ANSI dialogs, custom
  classes and tree selection notifications now make the configuration
  panels accessible. [Edit notifications](https://github.com/brianmayclone/anyos/issues/1955)
  fixed a subsequent loss of text when changing panels. The protocol
  dropdown now displays a selection.
- **Notepad++** initially called unresolved common-control ordinals 410
  and 411 during startup. The ordinal and named subclass APIs now agree.
  Saving and reopening two lines still passed with all 15 bytes verified.
  [The missing menu and toolbar](https://github.com/brianmayclone/anyos/issues/1957)
  are still visible issues.
- **VLC** needed a series of corrections: address waits, the old C library as
  MinGW programs use it, a video window that belongs to another thread, the
  coordinates of `WINDOWPLACEMENT`, and embedded windows in full screen. The
  sound had gaps until the sound threads got a higher priority than the picture.
- **jq** initially repeated an unresolved `fgets` call while reading JSON.
  The same input now produces the expected three array elements.

## 7-Zip 25.01 x64 File Manager

On 29 December 2026 the [offline test](../../tests/compat/windows_7zip_close.py)
installed the supplied `7z2501-x64.exe` with `/S` in a clean anyOS 0.6.8685
guest (`5ba6077909d8`). The installer exited with status 0. File Manager
displayed its toolbar and four root entries. Alt+F4 closed it with status 0.
A second launch in the same guest showed the same window and also exited
with status 0 on Alt+F4. Neither run logged the [breakpoint reported on
older systems](https://github.com/brianmayclone/anyos/issues/2415).

This leaves the original cause open. The test covered a fresh EXE install
only. It did not upgrade a system, run the MSI or create an archive.

## Candidates awaiting this round

These are planned checks. Each application occupies one position regardless
of package format, edition or architecture. Versions and test results are
recorded above once the application has been exercised.

| # | Application | Planned task |
|---:|---|---|
| 6 | WinSCP | Browse a local directory in the file manager. |
| 8 | KeePass | Create and reopen a disposable database with fictitious entries. |
| 9 | Greenshot | Capture a region and save it as PNG. |
| 12 | PeaZip | Create and extract an archive. |
| 13 | Bandizip | Inspect and test a sample ZIP. |
| 15 | Everything | Search an explicitly indexed test directory. |
| 16 | Double Commander | Copy a file between two panes. |
| 17 | FreeCommander | Rename a local text document. |
| 18 | Total Commander | Compare a pair of sample files. |
| 19 | Q-Dir | Navigate separate folders in adjacent panels. |
| 20 | FreeFileSync | Preview changes between two test directories. |
| 21 | Notepad2 | Edit and reopen a UTF-8 document. |
| 22 | CMake | Configure a minimal project and generate a build file. |
| 23 | AkelPad | Open a document and edit two lines. |
| 26 | Emacs | Create a text file and reopen it. |
| 27 | Zim | Create a notebook and follow a link. |
| 28 | AbiWord | Edit and save a formatted document. |
| 29 | FocusWriter | Save and reopen a document. |
| 30 | PDF-XChange Editor | Open a PDF and zoom into a page. |
| 31 | Foxit PDF Reader | Jump to a page and search text. |
| 32 | MuPDF | Display a PDF and switch pages. |
| 33 | XnView MP | Browse a test folder and resize an image. |
| 34 | FastStone Image Viewer | Crop an image and save a copy. |
| 35 | JPEGView | Open images and step to the next file. |
| 37 | Pinta | Draw a line and export an image. |
| 38 | ShareX | Save a local screenshot with uploads disabled. |
| 39 | Audacity | Generate a tone and export a WAV. |
| 40 | foobar2000 | Play a local audio file and pause. |
| 41 | AIMP | Open a playlist and seek in a track. |
| 43 | mpv | Open a video and pause playback. |
| 45 | Graphviz | Render a local graph to SVG. |
| 48 | HxD | Edit one byte in a scratch file. |
| 49 | ExifTool | Read the dimensions and metadata of a local image. |
| 50 | WinDirStat | Scan a test folder and inspect its treemap. |

## Reproducing the checks

Use a private overlay of the shared x86-64 UEFI image. This round used
`56a54035ddea` with four virtual CPUs, 6 GiB RAM and a 1024 × 768 display.
The source disk remains read-only. The applications are supplied separately.
The Notepad++ and 7-Zip setup tests additionally used the kernel from
`72a539dfd`. The 7-Zip setup test used WXE from `8a0c78ea4`.
The PuTTY retest included WXE, the UI bridge and the kernel through
`5af19341e`. The jq retest included `240bab44a`.
The File Manager retest used the installed binaries and `27edab039`.

- [PDF navigation](../../tests/compat/windows_pdf.py) checks the initial
  page and each subsequent keyboard action against red and blue page markers.
- [Archive round trip](../../tests/compat/windows_archive.py) with
  `--default-threads` checks the Unicode path `Grüße Welt.txt` and the seven
  UTF-8 bytes of its contents with an independent Win64 reader.

See the [portable app test guide](portable-apps.md) for prerequisites.

## Runtime checks on 28 December 2026

These small test programs ran in an x86-64 VM with anyOS 0.5.7397
(`8843abd6e97d`). They used the WXE runtime from that image. They cover
individual Windows calls and do not change any application's installation
or usability rating.

| Probe source | Observed result and limits |
|---|---|
| [PE32 exception filter](../../tests/compat/windows_noncontinuable32.c), `1408e42477`, #49 | The filter ran once in the expected process. The process ended with the noncontinuable exception status 0xC0000025. |
| [Winsock](../../tests/compat/windows_winsock32.c), `7d9772f25a` and `7630132927`, #1230 and #1236 | PE32 UDP with explicit provider information and a refused TCP connection in the exception set passed separately and together. The x64 adapter test returned 88 with and without the new cases. |
| [Version record](../../tests/compat/windows_runtime.c), `93dc9ecb76`, #1182 | The basic Unicode version record matched the extended record through byte 276. Both words after the buffer stayed unchanged. |
| [Glyph outlines](../../tests/compat/windows_dwrite.h), `397b64f921`, #1251 | The isolated check rejected unsupported scaling. |
| [Direct2D and GDI](../../tests/compat/windows_d2d.h), `e2e9a5703e` and `66a1737bab`, #1222 and #1266 | Bitmap readback matched the expected DPI and crop coordinates. The clipped glyph and drawing-state checks passed. |
| [File picker](../../tests/compat/windows_open_dialog.h), `2407264749`, #1243 | After a single file selection, the shell item rejected an explicit bind context and allowed binding without one. The separate multiple-selection check returned 31. |

The integrated runs stopped earlier in the security descriptor and DirectWrite
checks with codes 268 and 232 respectively. The version and graphics results
above come from running the individual checks separately.

### Repeat on anyOS 0.6.7900

Two offline guests used the WXE runtime from `22acbee0c433` and the same
individual probes as above. The PE32 filter ran once in the expected
process and reported status `0xC0000025`. Both PE32 Winsock cases passed
separately and together. The x64 adapter check still returned 88 with
and without the added tests. The four isolated version, outline, clipping
and bitmap checks returned zero.

The single-file probe first returned 15 before it reached stream binding.
The dialog started with the **All** filter. Explicitly choosing **Text**
and opening the 13-byte test file passed. The shell item rejected an
explicit bind context with `E_NOTIMPL` and a null stream. Opening the
stream without a context returned the expected bytes.

A third offline guest compared the full file picker probe before and
after `541113475d` (#1219, #1243). The probe had cleared
`FOS_ALLOWMULTISELECT` for the single-file dialog and left it cleared
when requesting two files. With the same Ctrl-click sequence, the old
probe selected only the second file and exited with 31. After the probe
enabled multiple selection again, both text files remained selected.
The item array, enumeration and stream checks passed with exit status 0.
The WXE runtime was unchanged.

### Win64 Open dialog on anyOS 0.6.9171

On 30 December 2026 the [Open probe](../../tests/compat/windows_open_dialog.h)
passed in the clean offline guest `a71286e53c96` (#1219, #1243).
Cancelling left both result APIs empty. The same dialog then selected
`zzx.txt` with the Text filter and finally both files with Ctrl-click.
The probe verified each path and its distinct contents (11 and 13 bytes).

After dialog reuse and release, the original single selection still
provided two independent streams. Both remained readable after the shell
items were released. An explicit binding context returned `E_NOTIMPL`.
Neither the parent directory nor an unsupported interface yielded a stream.

### PE32 Winsock on anyOS 0.6.9171

On 30 December 2026 the full [32-bit Winsock probe](../../tests/compat/windows_winsock32.c)
exited with zero in the clean guest `a71286e53c96`. The test used IPv4
loopback with external networking disabled.

- **#1230** — `WSASocketA` and `WSASocketW` each rejected an unsupported
  provider catalog with error 10045. With the default provider the two
  sockets exchanged a four-byte UDP payload and verified its contents.
- **#1236** — A nonblocking TCP connection to a bound port without a
  listener appeared only in `exceptfds`. The write set was empty and
  `SO_ERROR` returned 10061. The probe also checked successful transfers,
  a read timeout and rejection of a closed socket.

### Four isolated Win64 checks on anyOS 0.6.9171

On 30 December 2026 the stock WXE runtime in the clean x86-64 guest
`a71286e53c96` ran four modes of a PE32+ test program in separate
processes. All four exited with zero. These checks cover individual API
calls. The complete runtime and graphics suites were outside this run.

| Check | Result |
|---|---|
| [GetVersionExW](../../tests/compat/windows_runtime.c) (#1182) | The prefilled 276-byte record matched the 284-byte record in every shared field after the size. All 128 service pack characters were zero and both trailing guard words were intact. |
| [GetGlyphOutlineW](../../tests/compat/windows_dwrite.h) (#1251) | Doubling the horizontal scale with a valid glyph and grayscale format returned GDI_ERROR. The identity transform produced matching character and glyph-index masks. |
| [ExtTextOut](../../tests/compat/windows_d2d.h) (#1266) | ANSI and Unicode draws matched two independent TextOutW draws outside the previous clip. Both glyphs changed pixels. The selected font, bitmap, colors, alignment and background mode survived clipping. |
| [DrawImage](../../tests/compat/windows_d2d.h) (#1222) | A 192 DPI bitmap drawn on a 96 DPI target passed full and cropped draws with an offset. Direct3D readback matched all nine expected pixels, including the untouched background. |

### Win64 multiple selection and file contents

The [Open probe](../../tests/compat/windows_open_dialog.h) now checks
each path returned by the item enumerator against its own file contents
(#1219, #1243). The two items may arrive in either order. The probe
rejects duplicate or unexpected paths, a wrong length or a changed byte.

On the clean offline 0.6.8375 guest (`6fe6ecbe7f40`, four vCPUs, 4 GiB),
the probe cancelled the first dialog and opened `zzx.txt` with the Text
filter in the second. In the third dialog, Ctrl-click selected both files.
The probe read `second file` from `/Desktop/zza.txt` and `original text`
from `/Desktop/zzx.txt` and exited with 0.

In a separate negative control the same executable read `second filX`
from `zza.txt` (still 11 bytes). The guest recorded exit 40 for the byte
mismatch. The private harness then timed out because it required a zero
shell exit. Both the probe and its shell command had already exited.

### Win64 streams after dialog reuse

A separate run on the same clean build kept both results of the single
selection of `zzx.txt` (#1219, #1243). The probe reused the dialog for
multiple selection and released it before binding two input streams.
One came from `GetResult`, the other from the original `GetResults` array.
The probe released both shell items before reading.

The first stream returned 5 bytes and then 8. At EOF a one-byte read
returned `S_FALSE`, reported zero bytes and left the destination byte
untouched. The second stream still returned all 13 bytes from the start.
Both streams and a separate `ReadFile` returned `original text` in
independent buffers.

The [Save probe](../../tests/compat/windows_save_dialog.h) ran first
in that guest. It cancelled once and accepted the suggested name on the
second attempt. The destination remained absent. Both probes exited 0.
The Save check covers destination selection only.

### Win64 adapter check with and without a gateway (#1306)

In an isolated anyOS 0.6.7900 VM (`22acbee0c433`, QEMU user networking
with `restrict=on`), DHCP supplied an IPv4 address. The native
`net::get_config` call reported a zero gateway and DNS address immediately
before and after the Win64 check. `GetAdaptersAddresses` returned unicast
and prefix entries and no DNS or gateway entries. The test expects all
four entries, which explains exit 88 in this configuration.

A separate overlay used a static IPv4 profile with synthetic gateway and
DNS addresses. Both fields were present in the native configuration.
The same two unmodified Win64 test binaries that returned 88 under
DHCP both exited with 0. No WXE or kernel change was required. This
checks the records returned to the caller. It does not establish that
a DNS server or router is reachable.

To reproduce the positive case, keep the loopback entry and replace
the DHCP stanza in a private overlay's `/System/etc/network/interfaces`
with the following before booting the guest.

```text
iface eth0 static
  address 192.0.2.15
  netmask 255.255.255.0
  gateway 192.0.2.2
  dns 192.0.2.3
```
