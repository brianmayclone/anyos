# Tests of AXE

Tests of the parts that apps use, most of them small apps or programs of their own. Build them
in a folder outside the repository. They run in the unpacked Android tree of a build
(`build/axe-tree/tree`), on the host in a sandbox without network or in a guest.

`cargo test` in `libs/libaxe` checks the packages, the catalogs and Orbit. The
[desktop test](../compat/axe_guest.py) plays Orbit in a guest:

```sh
python3 tests/compat/axe_guest.py --image build/anyos-uefi.img --output build/axe/orbit
```

To test Dock restore as well, pass `--dock-x 722` if Orbit's icon is
centered at (722, 726) on the 1024×768 desktop. Adjust the x coordinate
for a different set of pinned apps. The test minimizes the window after
the first hit, clicks the icon and checks the score bar and planet motion
in two screenshots after restoration.

### Drawing inside a smaller view (#2897)

Run the host case in `layers-host/ViewBoundsTest.java` with its header commands.
Install the `viewbounds` test app on AXE and check for `VIEW_BOUNDS_OK`.
It compares the canvas with a nested view, including a smaller application clip,
restoration of the enclosing view, a resize and a request for a partial redraw.

In Fossify Calendar 1.12.2 on the 420 × 629 desktop window, select December
2026 with Sunday as the first day of the week. Add an all-day event on the
30th. Check that the sixth row is visible. Click the event and then the date,
returning to the month after each. Both must open December 30 with the event.
Click the Wednesday one row below and check January 6, 2027.

### Orbit launch timing (#2789)

In the coordinated quiet window, use the same test checkout for both
systems. Put the installed guest images and the per-run output directories
on tmpfs. Set `IMAGE` to an installed image with the Android tree already
unpacked and `OUT` to a new directory for each run. Run through the team
queue with a visible VM label.

```sh
TMPDIR=/dev/shm python3 tests/compat/axe_guest.py --image "$IMAGE" --output "$OUT" --measure-start
```

Record the exact system commits, image and Orbit APK hashes, and use
matching firmware, 2 vCPUs, memory, display and prepared state. Alternate
0.6.8798 and main for at least three pairs, each in a fresh snapshot.
Keep failures in the results. Do not mix first-time extraction with
prepared starts.

`AXE_START_NS` measures host time from receipt of the AXE spawn marker
through the complete `AXE_WINDOW_READY 420x629` line. The first copied
frame may be empty. This metric excludes typing the command and does
not measure time to interaction. Serial reads can batch output. Markers
in the same read are unmeasurable. The observer records monotonic time
before disk writes and ignores boots before the test command. Orbit
must bind, move, register a hit and close successfully before the
runner prints a sample.

### Games on 0.6.8350 (#2218)

Separate guests based on the installation from `20e7df3e93` used a
standard account (UID 1000). All four games reported `AXE_WINDOW_CLOSED 0`.
Unciv opened at 984×553 and the other three at 420×629.

* Offline, `axe play` reported `AXE_PREPARED`. The planet moved and a
  pointer hit lit the first score bar. A second offline run minimized
  Orbit after the first hit and restored it from the Dock. The first
  score bar stayed lit after restoration. Two subsequent screenshots
  showed the planet moving from (530, 224) to (356, 137) in desktop
  coordinates. The log showed one `AXE_WINDOW_READY` and one
  `AXE_WINDOW_CLOSED 0`.
* The Store installed Feudal Tactics 1.5.5. After the player conquered
  a tile and ended the turn, the tutorial asked the player to select
  their kingdom again. The log also contained four `SPIN TIMEOUT` messages
  for network locks (219, 185, 180 and 175 ms). Play continued.
  After an offline cold boot, the same user ran
  `axe open de.sesu8642.feudaltactics`. The game logged
  `GameController loading latest autosave`. Before any in-game click,
  the island and “Your turn – select a kingdom.” prompt were visible
  again. The tutorial dialog from the end of the previous run was absent.
  The test did not complete another turn.
* The Store provided Shattered Pixel Dungeon 4.0.4. Selecting the warrior
  and continuing past the sewers introduction opened the first room with
  the movement prompt. The test closed the window there. Four network lock
  timeouts (178, 217, 188 and 175 ms) appeared in the log.
  In a second guest, the room layout differed. Tapping the red book
  moved the warrior from the stairs to the book. The game confirmed the pickup
  of the Tome of Dungeon Mastery and highlighted the journal
  button. This happened on the first tap. The log recorded one 177 ms
  timeout on `PRIMARY_WIFI`.
  After an offline cold boot from the second run, the same user opened
  the game with `axe open com.shatteredpixel.shatteredpixeldungeon`.
  Enter the Dungeon led to Choose Your Hero. The test stopped before
  selecting a hero. An offline comparison of the two disk images found
  matching SHA-256 hashes for each of `game1/game.dat` (3214 bytes),
  `game1/depth1.dat` (1911 bytes) and `journal.dat` (363 bytes).
  All three files decoded as JSON on both disks. Whether the game can
  resume the saved room remains unverified.
  On another offline boot from the same original disk, confirming the
  warrior opened the sewers introduction again. The game wrote a second
  slot, `game2`. Its `game.dat` (3206 bytes) and `depth1.dat` (1821 bytes)
  decoded as JSON and differed from their counterparts in `game1`.
  Both files in `game1` still matched their original SHA-256 hashes.
* The Store installed Unciv 5.0.9. Quickstart opened the English tutorial
  as Persia in 4000 BC. The map showed two idle units on turn zero.
  The test ended before the first move.
  In a separate game as France, selecting Skip turn for the warrior
  selected the settler and reduced the idle count from two to one.
  After Next unit, the game showed “2 skipping” and offered Next turn.
  The counter still read zero. The log recorded a 183 ms timeout on
  the network lock before the Store published the launcher.
  In a third game as Arabia, clicking Next turn with both units skipping
  advanced the counter from turn 0 (4000 BC) to turn 1 (3940 BC).
  Both screenshots taken after the click showed two idle units and the
  warrior selected. The log recorded five timeouts on `PRIMARY_WIFI`
  (212, 181, 185, 177 and 180 ms).
  After a cold boot without external networking, the same user ran
  `axe open com.unciv.app` and selected Resume. Arabia was still on
  turn 1 in 3940 BC, with two idle units and the warrior selected.
  A tutorial dialog about happiness covered part of the map. The smiley
  counter showed 0 where it had shown 12 before closing. The test ended
  at this dialog without playing another turn.
  A repeat offline boot from the same save continued past the dialog.
  With both units skipping, the display still read 0 (12/335) on turn 1.
  Selecting Next turn advanced Arabia to turn 2 (3880 BC). Both units
  were idle again and the display read 12 (24/335). This checks the
  displayed values only. The reason for the temporary zero is unknown.

### Store removal on 0.6.8350 (#2218)

The [Aegis test](../compat/store_axe.py) uses Pillow on the English
1024×768 desktop. Removal updates one search result. The test checks
that installation changes the action for the same title and that removal
restores the original title and Get button. It ignores the icon because
the Store can replace a placeholder after the search.

On `20e7df3e93` a standard user (UID 1000) installed Aegis Authenticator
3.4.3, reached Welcome and closed the window with status 0. The Store
reported successful removal. The log showed one 179 ms timeout on
`PRIMARY_WIFI`. The Store run recorded `AXE_CACHE_STORED` for Aegis.

A separate cold boot from the disk after removal used the same account
with external networking disabled. `axe install com.beemdevelopment.aegis`
reported `AXE_CACHE_HIT` and `AXE_FINDER_PUBLISHED` without a package
download. `axe open com.beemdevelopment.aegis` showed Welcome again and
the window closed with status 0. Neither run tested vault setup.

### 2FAS first launch on 0.6.8350 (#2218)

A standard user (UID 1000) installed 2FAS Auth 6.1.0 from the Store on
`20e7df3e93`. On this guest microG asked about receiving messages before
the first 2FAS page. Choose “Don't allow” in that dialog before advancing
through the introduction. On the Backup page, choosing “I'll take the
risk, no backup” opened “Add first service”.

The guest logged two 420×629 windows and two `AXE_WINDOW_CLOSED 0` events.
One 198 ms `PRIMARY_WIFI` timeout preceded package registration. This
run stopped at the empty service list. It did not repeat the earlier
[manual pairing test](../../docs/axe/2fas.md) or test persistence.

After a cold boot without external networking, the same user ran
`axe open com.twofasapp`. The app returned to “Add first service”
without any input in the app. The 420×629 content area was identical
in screenshots taken 20 and 30 seconds after `AXE_WINDOW_READY`.
The window closed with `AXE_WINDOW_CLOSED 0`. The list was empty
throughout, so this test covers only completion of the introduction.

### VLC 3.7.2 stream selection on 0.6.8350 (#2566)

The two 30-second MP4 files both put `moov` before `mdat`. Their video
tracks use a 1/12288 time base at 12 frames per second. Compare the
following output for each file, excluding file offsets because the
second file was remuxed. All 360 H.264 packets matched, including their
payload hashes, timestamps, durations, sizes and flags.

```sh
ffprobe -v error -select_streams v -show_packets -show_data_hash sha256 \
  -show_entries packet=pts,dts,duration,size,flags,data_hash -of compact "$file"
```

With a standard account, VLC logged these events in order on the
[paired clips](../../docs/app-compatibility.md#android-apps).

| Launch | Track selection and playback |
|---|---|
| More → Streams, HTTP, video only | VLC found the video track but initially skipped it. It reported EOF and removed the MP4 demuxer before `VideoPlayerActivity` started. No video decoder appeared in the log. |
| More → Streams, HTTP, silent AAC | VLC also skipped video initially. It opened the audio decoder, started `VideoPlayerActivity`, then opened the video decoder and displayed video. |
| Local file via `axe open-with`, either clip | `VideoPlayerActivity` started before the MP4 demuxer added the video track. Both runs showed advancing frames with `avcodec` and `gles2`. |

Both HTTP requests returned 206. The initial skipped track alone cannot
predict the result. The launch method changed with the source, so these
runs do not isolate the cause. Audio output was not measured.

## Free app catalogs

`libs/libaxe/src/source.rs` lists the sources: F-Droid, IzzyOnDroid, Guardian
Project, KDE and Molly. All use the
[F-Droid format](https://f-droid.org/en/docs/All_our_APIs/). The certificate
that signs a catalog is pinned there. Before adding a source, compare its
certificate with the page of the project, not only with the downloaded file.

A catalog counts only with a valid signature of the pinned certificate over
entry.jar and with the digest named there. An older catalog than the stored one
is refused. An app comes from the first source that has it, but an installed app
is only updated by its own publisher. If a source cannot be reached, its last
verified catalog stays in use. Keep all test downloads outside the checkout.

Run the offline host test with a matching snapshot of one source and, if
wanted, one of its packages. It tries the keys of the other sources, changes
every byte of the signed file and checks the package with a wrong identity.

```sh
sh tests/axe/test_fdroid.sh izzy "$out/entry.jar" "$out/index-v2.json"
sh tests/axe/test_fdroid.sh fdroid "$out/entry.jar" "$out/index-v2.json" \
    com.beemdevelopment.aegis "$out/com.beemdevelopment.aegis_82.apk"
```

In an online guest run

```sh
axe catalog
axe install com.beemdevelopment.aegis
axe open com.beemdevelopment.aegis
# Close the application before removing it.
axe remove com.beemdevelopment.aegis
```

The account owns its repository under `.axe-store` in its configured home.
Root uses `/System/axe/store`. The Store reads atomically replaced catalog.tsv
and icons.tsv. Run `axe catalog-cache` to recheck cached metadata offline.
Listed are apps for Android 14 or earlier that support x86-64 or contain no
native libraries, or ARM64 ones that AXE translates.

## 2FAS package and saved accounts

2FAS has an independent address, size, SHA-256 and signing certificate pinned in AXE. The last
field of its row in the catalog is `upstream`.

```sh
sh tests/axe/test_fdroid.sh --upstream "$out/TwoFas-6.1.0-41.apk"
```

`saved/pack.py FROM TO` makes the archive that the first versions of AXE sealed, from the data
folder of an app that ran on the host. Put it as `axe-import` into the empty data folder of a
new run: the app has to show the same accounts, the log says `AXE_IMPORTED`, and the archive is
gone. An archive that was cut short must end the app and stay where it is.

## edit

Adds a line to a text file of the user. Start it and pick a file in Documents, then open
the same file with it from the Finder: each time the log shows `EDIT_DONE good`, no line
with `FAILED`, and the Finder shows the file with the new lines. The first start also
saves `Music/of the app.wav`. Open that with the app too: `EDIT_DONE good song`, listed 1.
For another account the files do not exist.

## ARM64 translators

`scripts/build_a64.py OUT` builds the library. `arm64/check.sh` tests it,
with QEMU as the reference; its first lines name the arguments. `SEED` and
`COUNT` choose other and more random instructions. `arm64/cache.py` is part of
it and tests the file with kept translations. `arm64/compare.py` runs one
benchmark on x86-64 and ARM64, compares the times and stops at a wrong result.

## Bridge for ARM64 libraries

`bridge/guest.cpp` is built for ARM64, `bridge/host.cpp` for x86-64 Android.
The host program loads `libaxebridge.so` like ART does, then the guest
library. Run it inside an unpacked Android tree:
`host guest.so [GROUP]`. It checks variable arguments, files, callbacks,
threads, `setjmp`, rounding modes, changed code, signals and `dlopen`, and
measures both directions of a call. Entries for native callers have to lie in a loaded
library, or libraries of Android refuse to call them.

Build `guest.cpp` a second time with `-DRUNTIME` and the same file name in another
folder. It then counts as a library of Go and answers faults itself.

`bridge/program.cpp` is an ARM64 program. `axe-arm64 PROGRAM PROGRAM PROGRAM`, with
`libaxe.so` preloaded, starts it, and it starts itself through `execve`, `execv`, `execvp`,
`posix_spawn` and `posix_spawnp`. Then it forks 400 times while three threads create
and run new code at places in memory that change hands. At last four threads run a function
that changes 500 times, and each has to get every version. It ends with `all ok`.

## Textures of phones

`unpack_textures.sh MESA GENERATED` lets the shaders of `runtime/venus` unpack random blocks
of ETC2, EAC and ASTC and compares every texel with Mesa's own decoders. It needs the patched
source of Mesa and its build folder, runs on the processor and ends with `PASS`.

## Display that stays on

`awake` keeps the display on like a player of films, a tap pauses it. Start QEMU with the
table [panel.asl](../power/panel.asl) and `-device isa-debugcon,iobase=0x402`, which writes `d`
when the display goes dark. Choose one minute in **Settings**, **Power**. While the app plays
in front, the display stays on. It goes dark a minute after pausing, minimizing, locking the
computer, closing the app and `killall axe`.

The key W holds a wake lock that is never given back, like a download that hangs. For this
part also load [battery.asl](../power/battery.asl), choose one minute for the display and for
sleep on battery, and build `axe` with a shorter `LONGEST_MS` in `src/session/awake.rs`, for
example three minutes. Pause, then press W: the display goes dark after a minute, the computer
sleeps one minute after the limit and not before. Without the app it sleeps after one minute.

## Windows of the shared services

`partner` is a small app that opens windows of microG and shows what comes back.
It needs no account. Build it like the other test apps and sign it: the services
refuse a package without a signature. Expected: **Settings** opens in a window of
its own, and closing that window gives `result 2 0`. **Again and again** ends
with a fourth `result 4 0` and no window left. **Not for apps** is refused.

Accounts are tested without network and only with invented names. The services
keep them in `axe-accounts.json` in their data folder, for example
`[{"name":"test@example.invalid","type":"com.google","password":"invented"}]`.
Expected: **Which accounts?** names none before the choice. After **Choose an
account** it names only the chosen one and says that it keeps its password. The
app lists the right `ACCOUNT_MANAGER`, which must not help: the log says
`bound false` or `the keeper refuses`, never `FAILED`. **Add account** opens the
sign-in page. Its **Cancel** leads back to the choice, or without any account to
`result 1 0`.

**Messages** asks for push messages, which always ends with an error without
network. What counts is the log of the services: `AXE_CREATOR
org.anyos.test.partner`. **Messages for nobody** passes a request that no app
made: `AXE_CREATOR null`, and microG refuses it. Both lines only come after the
question was answered with **Allow**.

**Choose in Android's list** opens the list that belongs to Android itself, with the same result. Without the services
it gives `result 6 0`.

The question comes once for each app. After **Don't Allow** the app gets an error,
also the next time, without a question. If you close the window instead, anyOS asks
again next time.

**Message to itself** needs a network and registers the test machine at Google with
a new device number, without an account. Use a throw-away machine. The app then
sends an empty web push to its own address. Expected on the first try: `registered`,
maybe `refused 410` for some seconds, `sent 201`, and at last
`push com.google.android.c2dm.intent.RECEIVE`.

Then open and close another app that uses the services and has a long package
description, such as 2FAS, and send a message again. It must arrive, too: answers
of more than 16 KiB between processes once got lost there, and the services hung.

For a message to the closed app, the app leaves two lines in its private file
`later.txt`: the address and the authorization, valid for one hour. Close the app and send
an empty `POST` to `https://fcm.googleapis.com/fcm/send/` and the address, with the headers
`TTL: 600`, `Urgency: high` and `Authorization`. Expected: `AXE_WAKE org.anyos.test.partner`,
a notification with the name of the app, no window, and `AXE_WAKE_ENDED` about 15
seconds later. The app also tries to open its window, which must not work. Open the app
while it still runs this way: its window appears as usual. The same after restarting
anyOS and signing in, without opening any Android app. After `axe messages off` no
message arrives, and `axe messages on` brings them back.

**Three notifications** shows three banners on top of each other. A click on one of
them brings the window to the front, and the app says `clicked` with the text of exactly
that one. Check it with the display at 100 and 200 %. Banners that run out or belong to
other programs do nothing, nor does the close sign of a banner. A click on the
notification of the closed app opens the app with `clicked It came through the
internet`, while it still runs without a window.

## Isolated processes

`isolate.cpp` builds the view of an app, starts an isolated process in it and tries to
get out: files, other processes, signals, memory, descriptors, mounts, network and the
graphics card. Build it with `g++ -std=c++20 -O2 -static tests/axe/isolate.cpp` and start it as a normal user, in
anyOS with `lxe run`. It ends with `all ok`. Systems that forbid user namespaces, such as
Ubuntu by default, cannot run it.

## Files and folders of the user

`folders/` is a small app. Package `Main.java` with its manifest and sign it with any
key. At the first start choose an empty folder: the app creates, writes, renames, reads and
deletes in it and tries to leave it. Start it again: it still has the folder, gives it
back, then saves one file and opens the same one. The window shows whether all checks passed.

## AAC playback and recording

Run `sh tests/axe/sounds/sounds.sh ASSETS` with an empty assets directory.
Package the four files uncompressed with the manifest and activity in `sounds/`.
Run the app in an anyOS guest with audio and keep its serial log for one run.
After the app shows **Passed**, copy all five M4A files from its cache into
a directory named `recordings`, keeping their original names. Check the
log and files on the host with FFmpeg's `ffprobe` installed.

```sh
python3 tests/axe/sounds/check.py verify.log recordings
```

The directory check verifies the AAC-LC profile, sample rate, channel count,
duration, packet count and increasing packet timestamps in every file.
The mono case requests HE-AAC but saves AAC-LC. For older runs that kept
only that file, pass `44100-1.m4a` instead of the directory. This checks
the guest log for all five cases and the saved packets for mono only.

### ISO regression check for Codec2

On anyOS 0.6.7943 in QEMU, opening the first AAC track in Sound test 1
stopped the process with status 134. Codec2 tried to load the omitted AMR
decoder while enumerating components. The same file played with `play`.

On a fresh installation of 0.6.7945 in QEMU, the local APK passed both on
first launch and after a cold start. The emulated audio output contained
440 Hz on the left and 880 Hz on the right. After the cold start, all five
files contained AAC-LC and strictly increasing packet timestamps. The tests
used generated samples and the local administrator account. They do not
exercise microphone permission or physical recording hardware.

On a fresh 0.6.8350 installation from `20e7df3e93`, the administrator
installed Sound test locally. Its window showed “Passed”. The first
run's final log check failed because the default boot log lacked
`AXE_UNPACKED`. On a verbose cold boot the installed Android identifier,
both Codec2 libraries and the eight markers matched the build. The guest
reported zero failures and all five exported AAC-LC files passed the
timestamp checks. In 100 ms windows the emulated output had 440 Hz on
the left and 880 Hz on the right for a total of 6.0 s on the first run
and 6.4 s after the cold boot. Both runs used synthetic audio.

The first boot logged one `SPIN TIMEOUT` (178 ms) and the cold boot
logged two (189 and 187 ms). The lock address mapped to
`drivers::network::NET` in this kernel. Both tests continued. The cause
remains open.

For the build without AMR, AVC and HEVC, compare the installed
`libcodec2_vndk.so` in both `system/lib64` and
`apex/com.android.media.swcodec/lib64` with the packaged copies. The latter
directory must have eight `.so.disabled` markers and neither the marked
libraries nor their XML entries. Keep the AAC encoder and decoder enabled.

### Camera access from the Store, Finder and Dock (#2556)

Use a standard account and an emulated USB camera with a known test image.
Install Fossify Camera Beta 1.5.0 from the Store. In a separate snapshot,
deny the initial app permissions and verify that no app window opens.
On the original test disk, open from the Store and grant the app permissions.
Check the separate camera prompt for `org.fossify.camera` and choose
**Allow once**. Pin the app with **Keep in Dock**, close its window and
wait for `AXE_WINDOW_CLOSED 0` before reopening it from the pinned icon.
Repeat from Finder. Each start must ask for camera access again and show
the test image only after approval.

On the 0.6.7945 VM with the Store and AXE from `409b675006`, the Store
and Dock both started the same `Camera.app` in the standard account.
Closing with the window button ended the first stream after 470 frames.
The Dock started a new instance and the second stream ended after 326
frames. Both showed the QR image. A separate Store and Finder comparison
also passed. An earlier Alt+F4 attempt did not close the window and was
excluded from the restart check. No real camera or saved capture was tested.

### Audio Recorder from the Store (#2556)

On a 0.6.7945 VM, install Audio Recorder 2.6.0 with
`axe install com.dimowner.audiorecorder` as a standard user. Use separate
overlays of that installation and the same simulated 1 kHz line input.
Open from the Store in both runs. The original Store launched AXE directly.
The timer advanced, but the system denied `audio_ctl` and no line input
prompt appeared. We did not inspect a saved file from that run.

With only the Store and AXE binaries from `43dc21cc12` substituted,
sessionhost launched `Audio Recorder.app`. After the initial app permission
dialog, starting a recording displayed a separate line input prompt.
Choose **Allow once**, stop and save. We decoded the resulting 11.35 s
M4A file from the stopped VM. It contained stereo AAC-LC at 44.1 kHz.
The first two full seconds were silent. In the eight full seconds starting
at 3 s, the strongest frequency in each channel was 999–1001 Hz.
The test used simulated input throughout.

### Opening an app with an older permission list (#2556)

In the same standard account setup on 0.6.7945 with Store and AXE from
`43dc21cc12`, we kept the current Audio Recorder 2.6.0 launcher and
removed only `network,audio,camera` from the capabilities in `Info.conf`
to reproduce the older entry. Opening it from the Store logged one
`AXE_ENTRY_RENEWED`, one app permission request and one `AXE_WINDOW_READY`,
in that order. Recording prompted separately for line input.

After shutdown the launcher matched the system copy and all three
capabilities were back in the entry. The 11.77 s stereo AAC-LC file at
44.1 kHz started with three seconds of silence. Both channels contained
the simulated 1 kHz tone in the next eight full seconds.

### Opening an APK from the older Store layout (#2556)

On a separate 0.6.7945 overlay with Store and AXE from `43dc21cc12`,
we moved Audio Recorder 2.6.0's bundle and registration aside for UID
1000. We moved its current APK to `~/.axe-store/<hash>.apk`, using the
SHA-256 of the package ID as the lowercase hexadecimal filename stem.
Opening the app in the Store published one Finder entry before the app
permission request. After approval, the app opened and asked separately
for line input. The restored launcher matched the system copy.

The 11.87 s stereo AAC-LC recording at 44.1 kHz contained three seconds
of silence followed by eight full seconds of simulated tone on both
channels (1,000–1,002 Hz). This exercise covered the older file layout
only. We did not upgrade a historical installation or import account data.

### Repairing an older launcher (#2556)

Use another overlay of the same Audio Recorder installation and the
same Store and AXE binaries from `43dc21cc12`. Keep the original
`Info.conf`. Substitute a 43,410-byte copy of `Launch` from an earlier
local build for the current 43,416-byte launcher. The Store showed one
reinstallation message and did not open the app. Running
`axe launch com.dimowner.audiorecorder` returned status 2.

We put a synthetic marker in the app data folder and created a directory
named `Launch.part` beside the old launcher. With that path occupied,
`axe install com.dimowner.audiorecorder` returned status 1 before writing.
The old launcher still measured 43,410 bytes. The test did not interrupt a write in progress.

After moving the directory aside, the same install command restored the
launcher without removing the app. The Store opened the app again and it
saved a 13.10 s stereo AAC-LC recording with the simulated 1 kHz tone.
On the stopped disk the marker was intact and the shortcut's launcher
matched the system copy byte for byte.

We cold-booted a new overlay of that repaired installation and opened
Audio Recorder from the Store again. One app window opened showing the
previous 13 s recording. There was no second entry renewal or app
permission prompt. Starting another recording prompted for line input
again. We stopped at that prompt.

In another overlay we appended a second, conflicting
`axe_package=com.example.other` line to the installed bundle's
`Info.conf`. The Store showed one reinstall message. Its helper and
a separate `axe launch com.dimowner.audiorecorder` both reported
`AXE_ENTRY_INVALID` and exited with status 2. Neither attempt produced
an app permission prompt or opened an app window. We did not attempt
a reinstall with this conflicting entry.

In a separate overlay we tested three symbolic links, one at a time.
We replaced the app folder, then its `Info.conf`, each with a link to
the saved original. For the third test we moved the folder out of
Applications and linked to it as
`Audio Recorder (com.dimowner.audiorecorder).app`.
In all three cases `axe launch` returned 2 and `axe install` returned 1.
The Applications folder still contained just one entry and the app data
marker still read `retained` after each attempt.

We also moved the entire Audio Recorder bundle out of Applications
while keeping the installed APK and its registration. The Store showed
one reinstall message. The launch helper and a separate CLI launch both
exited with status 2. After adding a test file to the app data folder,
we ran `axe install com.dimowner.audiorecorder` for the same version.
The Store then opened the app. An offline check confirmed that the
new launcher matched the system copy and the test file was intact.
The 10.29 s stereo AAC-LC file at 44.1 kHz started with two seconds of
silence. Both channels contained the simulated tone in the next eight
full seconds (1,000–1,002 Hz).

For the name collision test we moved the original bundle aside and
created a synthetic `Audio Recorder.app` with `id=org.example.other`
and `exec=Other`. The file `Other` contained only a test marker.
Reinstalling the same version with `axe install` created
`Audio Recorder (com.dimowner.audiorecorder).app` with the expected
package ID, version 2.6.0 and `exec=Launch`. The original name still
held the synthetic entry with its metadata and marker intact. The
recorder's app data marker also survived. We did not open either
entry in this test.

### Recording decisions for installed apps

Use a fresh installation from the release ISO. Record the ISO checksum,
guest version, package versions and the source of each installation. Use a
simulated microphone with a 1 kHz tone. Keep the two recordings separate.

1. Install Audio Recorder from the Store and Open Camera from a local APK.
   Keep both windows open. Allow the camera in Open Camera and deny the
   microphone in Audio Recorder. Check the name and package in each prompt.
   A denied recording must contain no tone.
2. Allow the microphone in Audio Recorder. Request it from Open Camera
   while it is in use. The second app must receive no samples from the first.
   End the recording host while it is recording. The indicator must clear.
   Start a video in Open Camera and check that its own prompt appears.
   Allow it and verify the 1 kHz tone in the saved audio track.
3. Try updating a running app. Its package must stay in place until the app
   closes. Repeat the update after closing the app. Restart the guest and check
   the new version and earlier recordings. Reverse the decisions, keeping
   both hosts alive. Repeat with an administrator and an ordinary account.
4. In a disposable installation, replace the base APK with a different
   signed test version without updating the installation record. Opening
   the app must fail before its code runs. Repeat from a clean installation
   with a missing or changed split APK. Verify that no compilation from an
   earlier version is mounted with the new files.

In the 0.6.7945 VM, the administrator installed Audio Recorder 2.6.0
from the Store and Open Camera 1.57.1 from a local APK. With the simulated
camera active, denying line input produced 9.87 seconds of silence.
After a cold boot, approving the request produced a 9.73 second file.
Both channels were silent for the first three seconds and carried the
1 kHz test tone after approval. Both files used stereo AAC-LC at 44.1 kHz.

In a separate run, pressing Ctrl+C in Audio Recorder’s terminal tab
during recording removed its input indicator. Open Camera retained camera
access. After closing the error dialog and restarting Audio Recorder,
anyOS asked for line input again. The waveform resumed after approval.
This run did not establish which process exited or test two apps
requesting the same input.

To check host termination separately, run only Audio Recorder in the
test account. During an approved recording, use `ps` in a second tab of
the same terminal. Identify the single `axe` thread with both `enter`
and `microphone` as direct children. Run `kill` with that host thread ID.

In the 0.6.7945 VM the terminal confirmed termination. Six seconds later
its session list contained only Terminal and `ps`. The recording indicator
had cleared. On restart, Audio Recorder 2.6.0 requested line input again.
After approval the app showed a waveform and saved a nine-second recording.
This check used simulated input and did not measure the release latency.

On a disposable copy of the 0.6.7945 VM, the administrator tested the
previously working single-APK Sound test (`org.anyos.test.sounds`).
Adding Open Camera 1.57.1 as an unexpected first part (`.apk.1`) made AXE
reject the package as damaged or incomplete. We moved that part aside
and substituted the same Open Camera APK for the base file without
changing the installation record. AXE reported that the app had changed
and requested reinstallation. Neither attempt opened the app.

On the same disposable VM we installed the Flicky Bee 1.3 split package
(`org.lettucepie.flickybee`, base and two parts). Moving the first part
aside prevented a start with “File missing”. Putting a copy of the second
part in its place instead gave “This package is damaged or incomplete.”
These tests did not cover an update with the same package name.

## Media collection

`media/` is a small app too. Build `paths.c` as `lib/ABI/libpaths.so`, once for x86-64 and
once for ARM64, and package it with `Main.java` and `Other.java`. It saves, finds, renames and deletes a
picture, announces a file and then looks for music of the user. With songs in the home
folder and permission given, it also reads one by address, by path and from native code, and
checks that it cannot change or delete it. The window shows `Passed`, the log ends with
`MEDIA_TEST failures=0`. Open a song with it too, once without permission for music and once
with a song that is in the home folder, and with a file from its own `Music`: it has a path and is in the collection once, also for a
second process of the app. Start it once more after a run in which it saw songs of the user but
opened none: their folder has to stay closed.

## Drag and drop

`drag/` has a red and a green field. Drag the red one onto the green one, then across it and
beside it. The green field says `Passed 1`, then `Passed 2`. The log shows the events after
`DRAG_TEST`.

`share/` shares one file without an extension, two files, or a text, and removes the files as soon as
it is active again. The dialog must suggest `letter.txt`, `first.txt` and `second.txt`, each saved file
has 3145735 bytes, and refusing the first of two files must not show a second dialog.

## Layers and shaders

`layers/` draws a recorded layer and a shader straight into its window, reads the window back
with `PixelCopy` and draws into a surface with the graphics driver. The log must end with
`LAYER_TEST_OK`. Without `Layers.java`, `screens.cpp` and `copies.cpp` the app ends at its first
picture.

## The page in front

`front/` opens a second page and closes it again. `onTopResumedActivityChanged` has to arrive in the
order of Android, also right after the start. The log must end with `FRONT_TEST_OK`. Some apps stay
empty until this message comes.

## Language and look of an app

`look/` chooses German on its first page and the dark look on the second. Both pages have to start
anew with it, also the one behind. The log ends with `LOOK_TEST_OK`. The next start must say
`LOOK_TEST_KEPT`, after which the app goes back to what the system says.

## Sound effects

`effects/` plays a quiet tone and measures the output. The equalizer has to lower it by more than
8 dB, switching it off has to bring it back, and the loudness enhancer has to raise it by about
10 dB. The log ends with `EFFECTS_TEST_OK`.

## Names of the Internet

`names.cpp` lets eight threads ask for the same name at once, 300 times. Android's C library then uses memory that
it has already given back. The replacement in `bin/axe/runtime/native/names.cpp` lets one thread ask at a time. Build
the test with the NDK and run it in the unpacked Android tree with `libaxe.so` preloaded, as its first lines
describe. It ends with `NAMES_OK`, without the library with a fault.

## Apps that behave badly

- `insist/` asks for a permission after every refusal, forever. The log says after five seconds how
  often it asked: about a dozen times is `INSIST_TEST_OK`, without the brake it is more than 40000.
- `clumsy/` closes itself and throws an error while it cleans up. It has to end with code 0 and
  without a message.
- `vpn/` asks for a VPN. The answer is no, a message says why, and the app goes on: `VPN_TEST_OK`.

## OpenGL ES and Vulkan on the same renderer (#2323)

Use the software model of the [graphics service](../../docs/graphics-api.md#with-a-driver-that-is-made-for-windows).
Build the Android probe with the shaders from `tests/graphics/vulkan_probe/build.sh`.
Use the Android NDK root here. The driver build uses its LLVM bin directory.

```sh
bash tests/graphics/vulkan_probe/build-android.sh "$PROBE" "$NDK" "$OUT/apk"
python3 tests/compat/windows_graphics_service.py --disk "$IMAGE" --kernel "$KERNEL" \
  --service "$SERVICE" --driver "$SOFTWARE_DLL" --as-card "$MODEL_DLL" \
  --android "$OUT/apk/Orbit.apk" --android-venus "$VENUS" --output "$OUT/card"
```

Use a clean UEFI image with AXE and WXE, the graphics service executable,
the software Vulkan DLL and the shim built from `tests/compat/windows_vulkan_as_card.c`.
If the base predates the graphics worker, also pass `--wxe "$WXE"` from the
matching kernel build. An absent worker export invalidates both tests.
The guest unpacks Android by playing Orbit. It replaces Orbit and, optionally,
`vulkan.venus.so` in the disposable overlay. Omit `--android-venus` to test
the driver shipped with the image. Repeat in a fresh output directory with
`--broken` in place of `--as-card "$MODEL_DLL"` to test failure at startup.

For a third run, omit both `--as-card` and `--broken`. This leaves a working
Windows CPU driver in the service. Check that the service loads llvmpipe
and that Android uses local Lavapipe without taking a worker. This case
requires a graphics service that distinguishes CPU drivers from cards.

Check `android.log` and `verify.log`. ANGLE draws four quadrants into a 16 × 8
EGL pbuffer. The app compares all RGBA pixels before doing 20 compute and
triangle passes through the Vulkan loader. Both APIs must report the same
device. The card model must use Venus and start more service workers.
With the broken driver the app must use local Lavapipe without starting
more Windows workers. All three runs must close the window with status zero.
These tests do not cover hot removal or measure hardware performance.

## Many threads with Vulkan

`rings/` runs `tests/graphics/many_threads.c` in an app. Build `rings.c` as `lib/x86_64/librings.so`
with `square.comp.h` as in `tests/graphics/vulkan_probe/build.sh`. In anyOS with a graphics card a
program gets a limited number of command rings, and the threads beyond that share one. The log ends
with `MANY THREADS PASS`.

## Terminals

`terminal/` runs the shell of Android in a terminal: the answer, the size of the window, Ctrl+C and the
end of the shell have to be right. Expected: `TERMINAL_OK`. Build `terminal.c` as
`lib/x86_64/libterminal.so`. It runs in anyOS only, as the launcher makes the terminals.

## Questions to the services

`asks/` calls every method of every Android service that takes simple values or a listener, about 3400.
A service may refuse or know nothing, but no question may end in an exception that apps do not expect, in a wait
of more than three seconds or in the end of the process. Expected: `ASKS_TEST_OK`. `SYSTEM` in `Main.java`
lists what only programs of the system ask.

`uses/` does more than 50 things that many apps do, such as asking for contacts, encrypting with a key of the system,
drawing a PDF or opening a page of the settings. Expected: `USES_TEST_OK`. A step fails with an exception or
if it takes longer than six seconds.

## Web pages and videos

`canvas/` shows a web page that draws in six ways and reads the window back. Four of them have to appear:
`CANVAS_OK`. The other two are known gaps.

`pictures/` fills a buffer in each of the two formats of decoders and cameras with four colors and
has a shader read them through Vulkan. Before that it checks that a picture whose rows are longer than it is
wide comes without the rest: `PICTURES_OK`. `corners.comp` is built with `glslc
--target-env=vulkan1.1 -mfmt=c` into the array `corners_comp` in `corners.comp.h`.

## Downloads and certificates

`loads/` has a small web server and loads from it with `DownloadManager`: a file, a file that has moved,
to a chosen place, after an interruption, one that is missing, and one that is removed meanwhile.
Then it asks for a certificate of the device, and there is none. The log ends with `LOADS_TEST_OK`.
It needs no Internet. Two messages offer to save a copy.

## Restarts

`tests/axe/restarts` ends like an app with its own report of errors: it asks for a page in another
process and kills itself, after four seconds or when its window closes. After four seconds the
report has to appear in the same window (`report shown`) and close with it. If the window closes
earlier, the app has to end at once, without a new start.

## Upgrades from public 0.4 installation media

For 0.4.1426 the 148,258,816-byte public ISO matched both SHA256SUMS
and the release asset digest. It booted from a BIOS CD and installed on
a blank 24 GiB SATA disk. The installed system started from an MBR
partition without a `/System/version` file. The 0.6.7945 installer
recognized it and completed the upgrade on a private overlay.

The BIOS cold boot reached the 0.6.7945 desktop. The serial login check
timed out because its expected message was absent. We checked the
stopped disks read-only instead. The synthetic 2FAS and microG files in
the administrator account matched byte for byte before and after the
upgrade. The installed Android version matched the full manifest header.
We did not migrate real accounts or open either app.

The 0.4.2870 public ISO matched SHA256SUMS and the release asset
digest. On a blank virtual NVMe disk its installer reported an I/O
timeout while partitioning and said it restored the original sectors.
This happened before the upgrade. A fresh UEFI installation on a
24 GiB SATA disk succeeded. After adding the two synthetic files on
0.4.2870, we upgraded a private overlay and cold-booted 0.6.7945.
Android unpacked in 31,333 ms. Both marker strings and the complete
Android version header matched. We did not open either app.

The public 0.4.2991 ISO matched SHA256SUMS and the release asset
digest. We installed it on a blank 24 GiB UEFI/SATA guest disk and
checked both synthetic markers before upgrading a private overlay.
On the first cold boot of 0.6.7945, Android unpacked in 16,066 ms.
Both markers and the full Android version header matched. This
checked file retention only. Neither app was opened.

For the following UEFI tests, we checked the public ISO against
SHA256SUMS and the release asset digest, then installed it on a blank
24 GiB NVMe disk. We checked both synthetic files before upgrading a
private overlay to 0.6.7945 and again after the first cold boot.
The checks cover file retention and the complete Android version line.
They do not cover account migration or app startup.

| Starting version | Android identifier | 2FAS file | microG file | Unpack time |
| --- | --- | --- | --- | --- |
| 0.4.4709 | Matched | Preserved | Preserved | 15,806 ms |
| 0.4.4792 | Matched | Preserved | Preserved | 6,531 ms |
| 0.4.4850 | Matched | Preserved | Preserved | 12,214 ms |

## Android files after an ISO upgrade

On private VM disks, upgrade each previous installation and cold boot the
result. Check the system version and compare the entire first line of
`/System/share/axe/android.list` with `/System/var/lxe/rootfs/opt/axe/version`.
Keep a distinct synthetic file in each of the test account's 2FAS and microG
data folders and compare their contents after unpacking.

Both upgrades from 0.5.7570 and 0.6.7867 to 0.6.7945 passed these checks.
The files survived in the administrator's test account. The test did not
exercise an app import or migrate real accounts. For interrupted unpacking
and insufficient space, see [the separate recovery tests](../compat/axe_unpack.py).

We also upgraded 0.6.7867 to the 0.6.8350 ISO built from `20e7df3e93`
with Android part `16739345d7c59ed3eca95400`. On the first cold boot
in a 4 GiB VM with an NVMe disk, AXE unpacked 670 MB in 32,660 ms.
The upgrade log showed one unpack and no `SPIN TIMEOUT`. The installed
version matched the full Android manifest header. Both
synthetic files retained their contents. This checks file preservation
only. We did not open either app or migrate an account.

A separate upgrade from 0.5.7570 to 0.6.7945 left 512 MiB free on the
exFAT volume before the first start. AXE reported a shortfall of 291 MiB.
After freeing 1 GiB, running `axe unpack` manually installed the expected
version. Both test files matched before and after the retry. This run did
not test automatic recovery.

After an upgrade from 0.6.7867 to 0.6.7945, we stopped the VM during
the first unpack. The log showed 38 file writes in `axe.new`, including
`enter`, before AXE wrote the version marker. The disk passed
`qemu-img check`. On the next cold boot AXE unpacked 670 MB automatically
in 12,836 ms. The full version identifier and both test files matched.
We did not interrupt the ISO installer or the directory switch.

Three more VMs used the same upgrade from 0.5.7570 to 0.6.7945 and
started with 512 MiB free. After the first failed request, we freed
1 GiB and ran `sync`. Each VM took a different recovery path.

- A cold boot unpacked Android automatically in 7,219 ms.
- After 16 seconds, `axe window org.example.spacecheck` triggered
  unpacking in 5,471 ms without another space warning.
- Retrying immediately with the same command still reported 292 MB
  missing. The background unpack then completed in 10,593 ms. The
  message was stale. On this build the launcher reads the old failure
  after two seconds while the service can defer a retry for 15 seconds.

The command used a synthetic package name to request the runtime.
These checks measured unpacking and did not verify an app launch.

### Retrying after a space warning with the corrected service (#2554)

We repeated the 0.5.7570 to 0.6.7945 VM upgrade with 512 MiB free, using
`lxed` built as 0.6.7948 and the updated German catalogue. We used the
same synthetic launch request as above. The times below start at the
previous unpacker's launch. The service still delays retries for 15 seconds.

- After freeing 1 GiB, we requested Android again at 10,165 ms. The
  window showed “Android wird eingerichtet 0 %”. The service unpacked
  670 MB in 12,760 ms without another space warning or a manual command.
- With the disk still full, we retried at 7,739 ms. The next unpacker
  measured the shortfall again before the window reported
  “Für Android-Apps ist nicht genug Platz. Es fehlen 292 MB.”
- In a separate VM we freed 1 GiB and started the unpacker manually.
  A second request reached the service while extraction was in progress.
  The probe read 970 progress samples while the request was pending.
  The manual unpacker finished in 22,986 ms.

### Archive rejection on one retry (#2558)

In a separate run of the corrected service, the German progress message
appeared after space was freed. During extraction, AXE rejected
`android-14.tar.xz` and stopped. The guest log did not distinguish a
length mismatch from a checksum mismatch. The failure occurred with the
dark theme at 200% scale. There is no evidence that the theme caused it.

After shutdown, all 23 archive lengths and SHA-256 checksums on that
guest disk matched the manifest. Part 14 contained 4,527,056 bytes.
A cold boot on a new overlay of the same disk, with unchanged programs,
unpacked 670 MB in 39,134 ms. The Android version line and both test files
matched. The cause of the original rejection remains open.

#### Diagnostic runs during desktop startup

Two private overlays of the 0.5.7570 upgrade to 0.6.7945 used the
corrected service and an instrumented unpacker. Starting with 512 MiB
free, we freed 1 GiB before reboot so extraction could start. The unpacker
started its workers as the desktop session started. After the first output bytes, it removed a second 1 GiB filler
file. All four workers were still active when removal finished.

After successful extraction, four readers checked all 23 archive lengths
and checksums for 200 rounds in total while two writers ran concurrently.

| Guest RAM | Filler removal | Archive checks passed | Writes | Retries |
| --- | --- | --- | --- | --- |
| 4 GiB | After Desktop launched | 4,600 / 4,600 | 7,410 | 0 |
| 2 GiB | Between Dock and Desktop launch | 4,600 / 4,600 | 7,314 | 0 |

Both boots logged a restored scale of 200% before displayd applied the
monitor layout. The desktop screenshots then showed 100% scaling (#2565).
These results cover concurrent I/O during sign-in. They do not establish
that the desktop stayed at 200%. An earlier 2 GiB boot already reported
100% during startup and was excluded from the load test.

The two runs exercised an additional timing condition. In the original failure,
file removal had already finished before extraction started.

We repeated the two diagnostic runs with 200% saved for the individual
monitor as well. In both VMs the Dock reported a logical size of 512 × 384
on a 1024 × 768 display. Desktop screenshots after sign-in confirmed the
larger controls. All four unpack workers were active when the second 1 GiB
file was removed. The 4 GiB VM completed 4,600 checks alongside 6,631 writes.
The 2 GiB VM completed 4,600 checks alongside 6,736 writes. Neither run
needed a second read.

#### One fresh read after an archive failure (#2558)

The following checks used AXE 0.6.8212 and lxed 0.6.7948 on the
0.6.7900 LXE VM. Run [axe_unpack.py](../compat/axe_unpack.py) on private
overlays with the matching programs and a new output directory. Select
the cases below with repeated `--case` options.

| Case | Result with 4 GiB RAM |
| --- | --- |
| `checksum` | Changing one byte kept the length at 164 bytes. Both reads failed verification. Each failure triggered a second calculation on the same buffer. The previous launcher remained in place. |
| `overlong` | Appending 256 KiB made the file 262,308 bytes long. Each read stopped at byte count 165. AXE rejected the file and kept the previous launcher. The same check passed with 2 GiB RAM. |
| `damaged` | Each unpack request read the truncated file twice, receiving 5 of 164 bytes each time. The saved files survived. |
| `incomplete` | AXE replaced the incomplete staging tree from a valid archive. The version and launcher matched and a second unpack preserved the launcher. |

`AXE_UNPACK_RETRY` marks the single new read per failed part in one
unpack request. In `AXE_UNPACK_RECHECK`, `first_difference=None` means
the two reads returned identical bytes. Check `verified` separately.
Only a fresh read matching both the expected length and checksum can
recover the operation.

The nine [host tests](part.rs) also simulate a transient failure followed
by a valid read. The VM tests did not reproduce that transient failure.

### Additional public ISO upgrades (#2218)

Each row uses the cold boot and file checks described above. The target
was the unmodified 0.6.7945 ISO. The identifier check covers the entire
Android version line. The two files contain synthetic data.

| Starting version | Cold boot | Android identifier | 2FAS file | microG file | Unpack time |
| --- | --- | --- | --- | --- | --- |
| 0.5.7339 | Passed | Matched | Preserved | Preserved | 6,821 ms |
| 0.5.6915 | Passed | Matched | Preserved | Preserved | 18,697 ms |
| 0.5.6893 | Passed | Matched | Preserved | Preserved | 28,534 ms |
| 0.5.6640 | Passed | Matched | Preserved | Preserved | 62,464 ms |
| 0.5.6435 | Passed | Matched | Preserved | Preserved | 9,937 ms |
| 0.5.6143 | Passed | Matched | Preserved | Preserved | 20,326 ms |
| 0.5.5874 | Passed | Matched | Preserved | Preserved | 37,601 ms |
| 0.5.5768 | Passed | Matched | Preserved | Preserved | 13,691 ms |

## own

An app keeps files in Pictures, Download and DCIM. In anyOS they have to be in
`/Users/NAME/Pictures`, `Downloads` and `Pictures/DCIM`. Put a file
`Downloads/taken.txt` there first: it stays as it is, the one of the app is
called `taken (1).txt`. The first start ends with `OWN_DONE FIRST good`, its
second process with `OWN_DONE OTHER good`. Then delete
`Pictures/Own/user deletes this.txt`, write `newer` into `Pictures/Own/old.txt`
and open the app again. After `OWN_ASK` allow the pictures: `OWN_DONE SECOND good`.
The lines with `speed` tell how long 500 small files take.

Before the first start there also have to be files as the update leaves them:

    Pictures/of-user.png                      any picture, one of the user
    Pictures/Own files/of-before.png          any picture
    Downloads/Own files/7-before.txt          a line that starts with `before`

and in the store of the account (`~/.axe-store/apps`, for the administrator
`/System/axe/store/apps`) the record `org.anyos.test.own.files`, with a tab
between name and place:

    AXE-FILES-1
    0/Pictures/Before/of-before.png	Pictures/Own files/of-before.png
    downloads/7-before.txt	Downloads/Own files/7-before.txt

### Clipboard (#2868)

Build and sign the small app in [clipboard](clipboard) with the test key.
Use a fresh offline desktop with the English UI at 1024×768. Open the APK
in Finder and install it. When the input field appears in the upright
window, run [axe_clipboard.exercise](../compat/axe_clipboard.py) with the
guest and its QMP socket. It uses Surf's address field as a text source
and never navigates. Keep the screenshots private.

Check the counter after focusing the app, selecting, pasting, clearing
the app clipboard and pasting again. Expect 0, 0, 1, 1, 2. Compare the
two pasted fields with the selected sample in Surf. Replay the pixel
comparisons with `python3 tests/compat/axe_clipboard.py OUTPUT`. They
check for changes and identical repeated text. Read the actual digits
and sample separately. This covers one Android activity in one process.

For the UTF-8 limit, start the fixture fresh and run
`axe_clipboard.exercise_large(guest)`. It sends Ctrl+C and Ctrl+V twice.
First the fixture copies exactly 1 MiB, including ñ and a supplementary
character. Then it attempts to replace the first character with €,
increasing the UTF-8 size by one byte. After each copy it clears the
Android clipboard and checks that it is empty. Each paste must bring back
the entire original string from the desktop. Expect `AXE_CLIP` messages
in order with `1 cleared`, `2 restored`, `3 cleared`, `4 restored`.

## Local APKs on an offline desktop

On 1 January 2027 the x86-64 LXE image at `5647ae911dbe` ran on a fresh
NVMe overlay with four CPUs, 6 GiB of RAM and no network adapter. This was
a technical check with the root account. The Store and personal accounts
were outside its scope.

Check each APK against the F-Droid metadata before placing it in
`/Users/Shared` in the overlay. Run `axe install-local /Users/Shared/app0.apk`
for the first package and repeat with the next file number. Confirm
installation in the dialog. Check the package in `AXE_LOCAL_SAVED` and
`AXE_BIND`, inspect the window after `AXE_WINDOW_READY`, then close it and
check for `AXE_WINDOW_CLOSED 0` before proceeding.

| File | Package | Version | APK SHA-256 prefix | First screen |
|---|---|---|---|---|
| app0.apk | com.ezpnix.writeon | 1.8 | 42029e49b64a | Terms of service, left unaccepted |
| app1.apk | com.nickspatties.timeclock | 1.0.1 | 6b3b19d49bea | Clock with a blank task |
| app2.apk | com.serwylo.lexica | 3.13.1 | 255d26352ab1 | New Game, English (US), Sprint |

All three opened at 420 × 629 and closed with status 0.

A second run on a fresh overlay used the same packages. In Time Clock,
enter `sample`, press **Start**, wait for the counter to advance, press
**Stop** and open **List**. The counter and the entry for `sample` both
showed 00:00:05. In Lexica, **New Game** opened a 4 × 4 board. The
countdown advanced from 2:54 to 2:52 and the word count stayed at 0/276.
The test did not submit a word or verify scoring.

A separate fresh overlay of the same image used the same offline procedure.
Each window reached 420 × 629 and closed with status 0. For Ching Machine,
the window displayed an application error. The package contains
`assets/www/index.html`, but the test did not establish how the app maps
its local URL to this file.

| File | Package | Version | APK SHA-256 prefix | First screen |
|---|---|---|---|---|
| app0.apk | felixwiemuth.lincal | 1.3.1 | 8193977ebc4c | Welcome dialog |
| app1.apk | io.github.dlbeswick.kreuungching | 1.19 | f92585044655 | WebView error for `https://localhost/index.html` |
| app2.apk | com.orgzlyrevived | 1.26.0 | 784dbc823a0a | What's New dialog |

In an offline UID 1000 guest based on the same image, LinCal displayed
its change log after the welcome dialog. Closing the change log and
pressing **+** opened **Add Calendar**. Enter dismissed the file warning.
The calendar path was still empty. The window closed with status 0.

The guest used the development AXE Java archive and WebView service
with their matching `libfont.so`. With the base font library the same
service could not start because `font_system_count` was missing. With
the matching library, the [WebView text test](webview-text/README.md)
also passed in both app processes. The second process drew the PNG and
JPEG with 900 and 1,200 colored pixels respectively.

In a separate offline test with UID 1000 on the same base, we installed
Orgzly Revived 1.26.0 with a development AXE Java archive and WebView
service. Dismiss **What's New**, close the navigation drawer and choose
**+** in **Notebooks**. Enter `sample`, confirm, open that notebook and
choose **+**. Enter `example` in **Title** and press Enter. The notebook
listed `example` and showed **Note created**. The app closed with status 0.
The subsequent WebView test in this guest failed during service startup.
The Orgzly check only covered the notebook and note list.

## Android archive decoding (#3159)

Run the host checks with Rust and the `xz` command on PATH. The optional
last check needs the original Android archives from an x86-64 build.

```sh
rustc --edition 2021 -O --test tests/axe/xz.rs -o build/axe-xz
build/axe-xz
AXE_ARCHIVES=build/sysroot/System/share/axe build/axe-xz --ignored --nocapture android_parts
```

The last check streams each archive with AXE's 16 MiB dictionary limit,
reads through the end of the stream and compares every byte with `xz -dc`.
The timer includes copying the decoded bytes. It excludes reading the
archive, running the reference decoder and comparing the results.

In a fresh guest, record `AXE_UNPACKED` separately. It includes the
parallel workers, package checks and filesystem writes. After that marker,
use [axe_start.py](../compat/axe_start.py) with the serial receive times
of a single Orbit launch. Verify motion, a hit and a clean exit with
[axe_guest.py](../compat/axe_guest.py). The time to the first app window
excludes preparing the environment.

For #3159, an optimized host binary read all 23 compressed parts into
memory before timing. Each pass consumed the stream in 1 MiB chunks
without copying them to a second buffer. The original and revised decoders
each returned 704,593,920 bytes per pass. The run order was old/new,
new/old, old/new. The original took 10,509, 10,646 and 10,310 ms.
The revision took 8,296, 8,256 and 8,279 ms. The median fell by 21%.
These are decoder timings. They exclude the work of installing the files.

### Write volume and scheduling during setup (#3159)

Four fresh NVMe overlays of LXE base `5647ae911dbe` used 4 vCPUs, 6 GiB
of RAM and the same UI library. The launchers had identical temporary
counters around each worker's `File::write` call. Rows are in run order.
Setup is the guest's `AXE_UNPACKED` time. Decode and write are sums of
elapsed milliseconds across four workers and can overlap. Orbit is the
separate launch after setup, rounded to milliseconds.

| Decoder | Setup ms | Decode ms | Write ms | Ready | Running | Blocked | Orbit ms |
|---|---:|---:|---:|---:|---:|---:|---:|
| Revised | 8634 | 16084 | 5543 | 246 | 90 | 156 | 886 |
| Original | 10027 | 21355 | 3526 | 228 | 46 | 129 | 1072 |
| Original | 6620 | 15625 | 2954 | 91 | 21 | 113 | 740 |
| Revised | 5266 | 11653 | 2721 | 108 | 28 | 67 | 598 |

The file count, write count, bytes returned and short write count matched
for each of the 23 archives across all runs. Each run created 1,983 regular
files and issued 5,643 writes for 702,795,544 bytes with zero short writes.
The larger host total includes tar headers and padding. Orbit moved, counted
a hit and closed with status 0 in every guest.

The coordinator sampled thread states after 10 ms sleeps. It kept only
workers still in the same write when the snapshot finished, discarding
86 observations that crossed a call boundary. Of 1,323 retained samples,
673 were ready for a CPU, 465 blocked and 185 running. Longer calls are
more likely to be sampled. These counts show waiting inside the measured
intervals. They cannot assign exact wait durations or identify the cause
of a block. Kernel work and physical device traffic were not measured.

The revised decoder had higher summed write time in one pair and lower
in the other. Setup finished sooner in both pairs, but an earlier pair
without thread sampling took 6,651 ms with the original and 6,766 ms with
the revision. Guest load varied, so no fixed setup speedup follows.
