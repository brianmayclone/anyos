# Everyday Debian applications in LXE

[App compatibility](../app-compatibility.md) · [LXE setup](README.md) · [Run a desktop app](cli.md#desktop-applications-in-finder)

Tested on 21 December 2026 using the x86-64 LXE image at `56a54035ddea`,
Debian 12 Bookworm, two KVM vCPUs, 6 GiB RAM and standard VGA at 1024 × 768.
Each group used a separate writable overlay. The tests installed packages
through LXE APT and launched apps with `lxe gui` as the unprivileged Linux
user. Some retests ran directly after installation, others after a reboot. No account or real user files were required.

We selected applications from the [Debian Popularity Contest](https://popcon.debian.org/)
that lacked a workflow in our compatibility table. Votes are reports of
regular use in the [package ranking](https://popcon.debian.org/by_vote)
retrieved on the test date. They help prioritize tests and do not measure
usage on anyOS.

## Verified runs

**All 50 applications installed, opened a window and completed
the selected task**. Each package counts once. ✓ means the named check passed, ✗ records a
reproduced failure and ? means that check is still inconclusive. The task
column applies only to the workflow described. A separate exit warning
does not invalidate a verified save or extraction.

| No. | Application package | Votes | Debian version | Install | Window | Task | Evidence and limitations |
| ---: | --- | ---: | --- | :---: | :---: | :---: | --- |
| 1 | mousepad | 5,336 | 0.5.10-2 | ✓ | ✓ | ✓ | Created a 20-byte file and reopened the edited copy with both lines visible. The false launcher failure after a successful exit was fixed in 2cc67a4a4 and retested. |
| 2 | geany | 2,033 | 1.38-1+b1 | ✓ | ✓ | ✓ | Read the Mousepad file, appended a line, saved and exited. Toolbar icons, tab and status messages were visible. |
| 3 | xarchiver | 4,583 | 1:0.5.4.20-2 | ✓ | ✓ | ✓ | Extracted a 32-byte TAR member using Ctrl+E. Its SHA-256 matched the input. The date column extended beyond the initial window. |
| 4 | evince | 23,003 | 43.1-2+deb12u1 | ✓ | ✓ | ✓ | Used Page Down and Page Up. Saw red, blue and red markers with the expected page numbers. |
| 5 | atril | 10,433 | 1.26.0-2+deb12u4 | ✓ | ✓ | ✓ | Ctrl+End and Ctrl+Home showed the correct PDF page labels and markers. |
| 6 | eog | 6,382 | 43.2-1 | ✓ | ✓ | ✓ | Right and Left switched blue → red → blue with 57,344 marker pixels per frame. Clean exit on retest after 2cc67a4a4. |
| 7 | ristretto | 3,747 | 0.12.4-1 | ✓ | ✓ | ✓ | Fixed missing thumbnails and two service prompts by installing Tumbler (4c6ef29da). Retest showed 54,776 image and 9,608 thumbnail marker pixels and successful navigation in both directions. |
| 8 | file-roller | 20,061 | 43.0-1 | ✓ | ✓ | ✓ | Opened a read-only TAR, chose Ctrl+E and extracted four files to /tmp. All sizes matched and three unchanged files matched host SHA-256. The Dock showed a placeholder icon. |
| 9 | gedit | 5,483 | 44.2-1 | ✓ | ✓ | ✓ | Saved and reopened übung, confirmed by cat. After d5af6ffb0 an unsuccessful search also completed without the former X11 Bell failure. After 482123770 the full status bar remains visible above the Dock. |
| 10 | pluma | 2,178 | 1.26.0-1+deb12u1 | ✓ | ✓ | ✓ | Used Save As to create a writable copy with the word test. Reopened and checked the file in the shell. |
| 11 | featherpad | 1,077 | 1.3.5-1 | ✓ | ✓ | ✓ | Typed test into a new empty document, saved and reopened the file. Verified its contents in the shell. |
| 12 | scite | 145 | 5.3.3-1 | ✓ | ✓ | ✓ | Saved and reopened a four-byte document containing test. Verified its contents in the shell. |
| 13 | lxterminal | 1,689 | 0.4.0-2 | ✓ | ✓ | ✓ | PTY setup fixed in 6032516e1. Ran echo 42, saw 42 and a fresh prompt, then exited cleanly. |
| 14 | xterm | 10,405 | 379-1 | ✓ | ✓ | ✓ | Ran echo 42 and read 42 in the terminal. The Dock showed a placeholder icon. In an anyOS 0.5.7397 VM, the [menu test](https://github.com/brianmayclone/anyos/issues/2461) first ended with a missing font. With the 0.5.7796 LXE build offering 12-point Latin-1, Ctrl+left-click opened the menu and echo 42 worked again after closing it. |
| 15 | sakura | 188 | 3.8.6-1 | ✓ | ✓ | ✓ | PTY setup fixed in 6032516e1. Ran echo 42, saw 42 and a fresh prompt, then exited cleanly. |
| 16 | xfce4-terminal | 12,428 | 1.0.4-1 | ✓ | ✓ | ✓ | PTY setup fixed in 6032516e1. Ran echo 42, saw 42 and a fresh prompt, then exited cleanly. |
| 17 | galculator | 1,081 | 2.1.4-1.2 | ✓ | ✓ | ✓ | Entered 7 × 6 and saw 42. |
| 18 | mate-calc | 1,287 | 1.26.0-1 | ✓ | ✓ | ✓ | Entered 7 × 6 and saw 42. |
| 19 | speedcrunch | 198 | 0.12.0-6 | ✓ | ✓ | ✓ | Entered 7 × 6 and saw 42. |
| 20 | qalculate-gtk | 412 | 4.5.1-1 | ✓ | ✓ | ✓ | First launch, delayed input and relaunch all returned 42 then 43 in the [startup test](../../tests/compat/linux_qalculate.py). The original crash remains unexplained (#1952). |
| 21 | gpicview | 764 | 0.2.5-3+b2 | ✓ | ✓ | ✓ | Switched red → blue → red with 57,344 marker pixels per image. |
| 22 | viewnior | 144 | 1.6-1+b3 | ✓ | ✓ | ✓ | Switched blue → red → blue with 57,286 marker pixels per image. |
| 23 | gthumb | 941 | 3:3.12.2-3+b1 | ✓ | ✓ | ✓ | The GStreamer startup stall cleared after 4edd22480. Opened both thumbnails and clicked blue → red → blue. Each full image showed 57,344 pixels of the selected color. |
| 24 | mupdf | 345 | 1.21.1+ds2-1+deb12u1 | ✓ | ✓ | ✓ | Page Down and Page Up showed red → blue → red with 35,523, 35,545 and 35,523 marker pixels. |
| 25 | xpdf | 637 | 3.04+git20220601-1+b2 | ✓ | ✓ | ✓ | Fixed nested windows, close-down mode and X_GrabKey. After 39f0fdf54, Page Down and Page Up showed red → blue → red with 31,532, 31,550 and 31,532 marker pixels. Toolbar and both page numbers were visible. |
| 26 | thunar | 20,373 | 4.18.4-1 | ✓ | ✓ | ✓ | Opened /tmp/demo and used F2 to rename file.txt to one.txt. PCManFM read the new name. |
| 27 | pcmanfm | 2,848 | 1.3.2-1 | ✓ | ✓ | ✓ | Renamed one.txt to two.txt in the rename dialog. Caja read the new name. |
| 28 | caja | 5,637 | 1.26.1-1+deb12u1 | ✓ | ✓ | ✓ | Renamed two.txt to three.txt in place. The extension remained intact. |
| 29 | xfe | 116 | 1.45-2 | ✓ | ✓ | ✓ | Nested windows fixed in 7925f6c19 and missing parent entry fixed in 90bf31d09. F2 renamed the only file from edit.txt to new.txt. A separate ls confirmed the change. |
| 30 | engrampa | 5,107 | 1.26.0-1+deb12u2 | ✓ | ✓ | ✓ | Extracted the TAR to /tmp/demo with Ctrl+E. The SHA-256 of note.txt matched the input. |
| 31 | nedit | 123 | 1:5.7-3 | ✓ | ✓ | ✓ | X11 drawing and grabs fixed in 48e8b390b, 39f0fdf54, 9093d6d0e and 6e3450d1b. Clicked in the editor, saved test with Ctrl+S, verified with cat and reopened the document. |
| 32 | sxiv | 148 | 26-1 | ✓ | ✓ | ✓ | Opened copies in /tmp. The n and p keys switched red → blue → red with 57,344 marker pixels. |
| 33 | qiv | 143 | 2.3.3-1 | ✓ | ✓ | ✓ | Space and Backspace switched blue → red → blue with 57,286 marker pixels. |
| 34 | geeqie | 879 | 1:2.0.1-8+b1 | ✓ | ✓ | ✓ | Opened /tmp copies and switched red → blue → red with 57,344 marker pixels. The original files in /opt showed broken-image symbols. |
| 35 | lximage-qt | 621 | 1.2.0-2 | ✓ | ✓ | ✓ | After a14da6420 a fresh installation showed the missing toolbar icons. A click on Next and a press of Left switched blue → red → blue with 57,344 marker pixels each. |
| 36 | qpdfview | 792 | 0.5.0+ds-2 | ✓ | ✓ | ✓ | Ctrl+End and Ctrl+Home showed red → blue → red with 35,777, 35,798 and 35,777 marker pixels. |
| 37 | zathura | 731 | 0.5.2-1 | ✓ | ✓ | ✓ | Shift+G and gg showed red → blue → red with 45,513, 45,560 and 45,513 marker pixels. |
| 38 | qterminal | 2,197 | 1.2.0-2 | ✓ | ✓ | ✓ | Ran echo 42 and saw 42 followed by a new shell prompt. After c0c1969a0 the Dock showed the QTerminal icon in a fresh installation. |
| 39 | rxvt-unicode | 723 | 9.30-2+b4 | ✓ | ✓ | ✓ | FONT and X_GrabButton issues fixed in cd3a11da7 and 9093d6d0e. On retest urxvt displayed 42 and a new prompt with no BadMatch error. |
| 40 | mate-terminal | 3,475 | 1.26.0-2 | ✓ | ✓ | ✓ | PTY setup fixed in 6032516e1. Ran echo 42 and saw 42 and a fresh prompt. After a successful shell exit MATE Terminal returned 255 in factory mode and 0 with `--disable-factory`, matching Linux in both cases. |
| 41 | kcalc | 6,105 | 4:22.12.3-1 | ✓ | ✓ | ✓ | Entered 7 × 6 using the main keyboard and saw 42. The keypad multiply key was ignored. |
| 42 | meld | 1,546 | 3.22.0-2 | ✓ | ✓ | ✓ | The tmpfs fix in 915973ada resolved multiprocessing.SemLock. Meld highlighted line one. Alt+Right transferred the change and the saved target matched the SHA-256 of the original. |
| 43 | diffuse | 79 | 0.7.7-1 | ✓ | ✓ | ✓ | Fixed missing distutils.util by installing python3-distutils alongside Diffuse (b6e77c671). On retest a two-pane comparison highlighted sample against the empty file on line one. |
| 44 | gucharmap | 609 | 1:15.0.2-1 | ✓ | ✓ | ✓ | Searched for euro sign and selected U+20AC. The copy field displayed €. Some other currency glyphs had placeholders. |
| 45 | putty | 491 | 0.78-2+deb12u2 | ✓ | ✓ | ✓ | Saved a localhost SSH profile named demo and loaded it after reopening the application. No server connection attempted. |
| 46 | filezilla | 2,092 | 3.63.0-1+deb12u3 | ✓ | ✓ | ✓ | Saved a localhost FTP profile with password storage disabled. Reopened Site Manager and verified the host, user and login mode. No connection attempted. |
| 47 | gnome-2048 | 747 | 3.38.2-3 | ✓ | ✓ | ✓ | Four arrow moves changed the board, combined two tiles into 4 and increased the score from 0 to 4. On retest after 482123770 six moves raised the score to 8, with the full board visible. |
| 48 | gnome-mines | 828 | 1:40.1-1 | ✓ | ✓ | ✓ | Selected an 8 × 8 board and clicked a tile. The board uncovered numbered squares and started the timer. |
| 49 | gnome-sudoku | 802 | 1:43.1-1 | ✓ | ✓ | ✓ | Started an easy puzzle and entered 7. A duplicate in the column was highlighted in red. After 482123770 all nine rows are clear of the Dock. Retest highlighted a duplicate 2 in a row. |
| 50 | ghex | 207 | 43.1-1 | ✓ | ✓ | ✓ | XInput2 startup failure fixed in 28d5c90d3. Selected the first byte by mouse, changed 73 to 53 in hex, saved via the toolbar and reopened. Both cat and the editor showed Sample. |

## Regression run

On 22 December 2026 [`linux_apps.py`](../../tests/compat/linux_apps.py)
repeated a short check with 67 applications at `e7578b872` and again with
the window management change `39bc81a29`: install through
LXE APT, open, watch for crashes and close. The guests used four KVM vCPUs,
standard VGA without 3D and 3 GiB or 8 GiB RAM. This does not repeat the
workflows above. A repeat with 4 GiB RAM after the timer change `4f5454e0d`
gave the same result.

| Result | Applications |
|---|---|
| Works (67) | Atril, Audacity, Blender, Caja, DB Browser for SQLite, Diffuse, Engrampa, Evince, Eye of GNOME, FeatherPad, feh, File Roller, FileZilla, Firefox ESR, galculator, Geany, gedit, Geeqie, GHex, GIMP, GNOME 2048, GNOME Character Map, GNOME Mines, GNOME Sudoku, Godot, GPicView, gThumb, Inkscape, KCalc, Kdenlive, KiCad, Krita, LibreOffice Calc, LibreOffice Writer, LXImage-Qt, LXTerminal, MATE Calculator, MATE Terminal, Meld, Minetest, Mousepad, MuPDF, NEdit, PCManFM, Pluma, PuTTY, Qalculate!, qiv, qpdfview, QTerminal, Ristretto, rxvt-unicode, Sakura, SciTE, SpeedCrunch, sxiv, Thunar, Thunderbird, Viewnior, Warzone 2100, Xarchiver, Xfce Terminal, Xfe, xloadimage, Xpdf, xterm, Zathura |
| Broken | None |

The helper that checks plug-ins for Audacity 3.2.4 crashes while it ends. The
same Debian package did so on Linux in three of three starts, so the test
accepts this one crash. The editor itself opens, responds and closes.

QTerminal asked for confirmation before closing. Godot, KiCad, Blender,
Kdenlive, Minetest and MATE Terminal closed without a crash report, but the
launcher returned status 1. Firefox, Thunderbird, Blender and LibreOffice now
fill the work area unscaled. [`store_lxe.py`](../../tests/compat/store_lxe.py)
installed LibreOffice Calc through App Store, then saved, reopened and
recalculated a sheet. Not covered: 3D acceleration, sound and
applications outside this list.

## VLC playback on AC97

An earlier test found the right pitch in a recorded tone. On 29 December 2026,
two fresh App Store installations of VLC 3.0.23-0+deb12u1 showed moving video
but [interrupted sound](https://github.com/brianmayclone/anyos/issues/2631).
Both guests ran anyOS 0.6.8375 with NVMe, four virtual CPUs, 4 GiB of RAM and
AC97. The same 24-second MP4 contained a 480×270 H.264 test pattern at 25 fps
and a 440 Hz tone encoded as AAC at 44.1 kHz.

FFmpeg `silencedetect=n=-60dB:d=0.03` found no gaps in the source. The table
counts only internal gaps in the 48 kHz stereo output captured by QEMU.
The capture durations do not measure elapsed video time.

| Run | Captured audio | Gaps | Total silence | Longest gap |
|---|---:|---:|---:|---:|
| Stop requested during playback | 19.375 s | 7 | 3.900 s | 711 ms |
| Playback left to finish | 18.883 s | 11 | 3.599 s | 739 ms |
| Audio only, playback left to finish | 16.516 s | 7 | 3.447 s | 757 ms |

The audio-only MP4 contained the same 1,035 AAC packets as the video, with
matching SHA-256 digests, presentation times and durations. The gaps therefore
also occurred without video decoding. VLC quit normally twice in this test.
QEMU reported six rate control resets during the audio-only run, two in the
first video run and none in the second. It reported “No medium found” when
the audio-only guest shut down.

The first run timed out on quit. In the second, the video reached at least
22.72 s. After playback, VLC quit, reopened and quit again with status 0.
QEMU reported “No medium found” during shutdown of the second guest.

A later test on the same day used 0.6.8685 with a development kernel. The
24-second MP4 had a tone that rises steadily, so that each part of a recording
shows its place in the source. In one session, QEMU wrote the recording to a
busy drive of the host. Both runs that were recorded there had gaps of up to
0.69 s and skipped parts of the tone, and the guest logged lock timeouts,
several of them for sound. In the next session, the recording was in memory.
Three runs in VLC and one of the WAV file in `play` had no gap and lost
nothing, and there was no lock timeout. This suggests that the recording of the
test itself can cause gaps. Record to memory in tests of sound. Other causes
are not excluded.
The separate [lock timeout investigation](https://github.com/brianmayclone/anyos/issues/2563)
recorded nine and five audio lock timeouts in the video runs and eleven in
the audio-only run. Their connection to
the gaps is unknown. The earlier playlist-only run logged three lock timeouts.

### Uncompressed audio control

VLC and the native `play` command played the same 24-second WAV file in
separate guests on the same NVMe image with AC97. The file contained a
440 Hz tone in 16-bit stereo PCM at 44.1 kHz. The same silence test found
no internal gap in the source or in the 25.782 s native recording. The
18.066 s VLC recording contained eight internal gaps totalling 2.804 s,
the longest 583 ms. Both VLC sessions exited normally.

These gaps also occurred without AAC decoding. The native recording ran
longer than the source, so its lack of gaps does not establish correct timing.
QEMU logged one rate control reset in the native run and none in the VLC run.
The VLC guest logged three audio lock timeouts.

VLC also played the 24-second stereo WAV used in the
native frequency sweep.
The tone rose from 400 to 1600 Hz. The source had no gaps. The 16.789 s
capture had eleven internal gaps totalling 3.236 s, the longest 658 ms.
Both channels matched. The capture had 11,853 rising zero crossings compared
with 24,000 in the source. Small sign changes before the tone made the first
crossing unreliable as a phase reference. The count alone cannot show where
audio went missing. VLC exited normally twice. The guest logged thirteen
audio lock timeouts. QEMU reported no rate control reset in this run.

### Where silence first appeared

Two private builds of `lxe-sound` added counters to the 440 Hz VLC test.
In the first run the device accepted all 1,116,000 frames offered at 48 kHz.
After each of two playback flushes, the count of quiet 10 ms blocks rose
by 67. The counter checked the left buffer after `device_play` returned
(absolute sample value at most 32). These snapshots do not locate the exact
edges of the two gaps in the recording (687 and 684 ms).

The second build also counted left samples with absolute value below 32
in incoming 16-bit PulseAudio packets, before writing the stream buffer.
The longest quiet run was one frame in the source and 30,155 frames in
packet arrival order (684 ms at 44.1 kHz). The same maximum occurred at
the resampler input. There were 16 playback flushes and no padding for
forward seeks. The device accepted all 664,320 frames offered. The 13.883 s
recording had eight internal gaps totalling 3.203 s, the longest 684 ms.

Packet order can differ from playback order across flushes. Quiet samples
already reached the server, but the counters cannot explain why the client
sent them or match each gap to a packet. Both runs also logged audio lock
timeouts, four and seven respectively. The cause remains open.

### Playback timing around flushes

A third private build logged 142 latency queries, seven flushes and 14
pause or resume commands for one 44.1 kHz stereo stream. Immediately before
each flush, the unread part of the stream held 45,940 to 76,888 frames
(1.042 to 1.743 s). The separate device delay in those replies ranged from
43 to 68 ms. Each flush reset the write position to the read position.
Together the seven flushes discarded 422,368 buffered frames, including
any silence. This count cannot be treated as missing source frames.

The server processed a pause after every flush. Six resumes followed
after 2 to 757 ms. No further resume appeared in the trace. The device
accepted all 920,640 output frames. The 19.200 s
capture contained eleven internal gaps totalling 3.633 s, the longest
685 ms. Four audio lock timeouts were logged. The command order does
not establish which timing information prompted a flush or which gaps
correspond to pauses.

### VLC's response to timing drift

A repeat with the same timing counters and verbose VLC logging identified
two silence insertions by the player. VLC first reported late playback and
flushed its buffers. After restarting output, it reported early playback
and played silence. The table pairs events in order. The capture used
48 kHz stereo with identical channels.

| Late by | Early by | Internal silence in capture |
|---:|---:|---:|
| 183.660 ms | 665.002 ms | 31,920 frames (665.000 ms) |
| 184.423 ms | 682.341 ms | 32,752 frames (682.333 ms) |

Both durations match within one capture frame. The 23.278 s recording
also ended with 58.750 ms of silence, excluded above. The server logged
two flushes discarding 93,680 buffered frames in total at 44.1 kHz.
The device accepted all 1,116,960 frames offered at 48 kHz. Neither the
client log nor the three audio lock timeout messages establish why the
timing drift began. The two insertions explain this run's internal gaps.
Other runs need their own client traces.

### Two runs without internal gaps

Two more guests used identical diagnostic binaries and the same 440 Hz
WAV. The server sampled the accepted and pending frame counts during
playback. It logged repeated pairs spanning at least 30 ms. The two
recordings lasted 24.053 and 24.060 s. Neither had an internal gap or a
playback flush. In both, the longest internal run below an absolute
sample value of 32 was one frame per channel.

In the first guest, six samples over 55 ms showed 208,800 frames accepted
and 3,183 pending. The longest interval between samples was 11.013 ms.
VLC reported playback 148.665 ms late and started upsampling. Three audio
lock timeouts failed the guest check despite continuous tone. The repeat
passed with no repeated pair spanning 30 ms and no logged spin timeout.
These controls show that a timeout alone does not predict an audible gap.
The timing drift remains unexplained.

### Rechecking a saved 440 Hz capture

Use the [native control's analyzer](../../tests/audio/continuous.py) on a
copy of the 48 kHz stereo WAV in a writable directory. Keep the matching
guest log beside it. From the repository root, pass both paths in order.
FFmpeg writes a new `.silence.log` beside the WAV.

```sh
PYTHONPATH=tests/audio python3 - capture.wav install.log <<'PYTHON'
import sys
from pathlib import Path
from continuous import analyze, guest_diagnostics

errors = guest_diagnostics(Path(sys.argv[2]).read_bytes())
print("Guest diagnostics", errors)
analyze(Path(sys.argv[1]), sweep=False)
if errors:
    raise SystemExit("Guest diagnostics failed")
PYTHON
```

For the 24 s tone, the analyzer rejects internal silence of at least
30 ms at −60 dB or a duration error over 30 ms after trimming edge silence.
It does not check pitch. Rechecking the last four captures rejected the
11-gap and two-gap runs. The two continuous captures passed the audio
check with active spans of 23.991500 and 24.000354 s. Only the latter
also passed guest diagnostics.

### Repeat with the supplied LXE programs

A fresh guest on the same 0.6.8375 image used the supplied LXE programs
and the original 440 Hz WAV. VLC installed through App Store, played the
file, quit, reopened and quit again. Both exits returned zero. The
24.061167 s recording passed the shared audio check with an active span
of 24.000354 s and no internal gaps. Guest diagnostics also passed.

The first 1,154,872 stereo PCM frames matched the entire second continuous
diagnostic recording byte for byte. The remaining 64 frames were zero.
The earlier run with the supplied programs had eight gaps on the same
input. The repeat shows that playback can succeed without instrumentation.
It does not establish a fix.

A separate fresh guest repeated the full H.264 and AAC test with the
same MP4 that previously produced eleven gaps. The video window showed
frame 252 at 10.080 s and frame 561 at 22.440 s. The 24.099104 s audio
capture had no internal gaps. Its active span was 24.011896 s. Both VLC
exits returned zero and guest diagnostics passed. The frame samples
show movement but do not measure audio and video synchronization.

The audio-only repeat used the same 1,035 AAC packets and timestamps.
The 24.182667 s capture contained no internal gaps. Its last 15,246
stereo frames (317.625 ms) were silent. The active span of 23.865042 s
fell 135 ms short of the 24 s target, outside the shared check's 30 ms
tolerance. Both VLC exits returned zero and guest diagnostics passed,
but the duration check failed. The recording alone cannot distinguish
a timing change from omitted audio.

The repeated 400 to 1600 Hz WAV sweep had a 24.000354 s active span
and no internal gaps. Both channels matched. The native control's phase
check failed with 24,002 rising crossings and a maximum error of 1.962769
cycles. The first two crossings (−2 to 1 and 0 to 2) preceded the first
sample with absolute value at least 32 at frame 17, counting from zero.

A separate calculation used the crossing from −9 to 58 at frames 16 and
17 as the reference. The remaining 24,000 crossings including that one
gave a maximum phase error of 0.011499 cycles, still above the 0.01 limit.
The original check was unchanged. These measurements do not establish
that VLC added two periods of sound or explain the shorter AAC playback.

A separate guest played the same 24 s frequency sweep generated at
48 kHz instead of 44.1 kHz. The unchanged phase check counted 24,000
rising crossings with a maximum error of 0.000113 cycles. The channels
matched, with no internal gaps. The last nonzero frame was at index
1,151,999 in both source and capture. The capture ended with 3,008
additional zero frames. Both exits returned zero and guest diagnostics
passed. This single comparison does not isolate the effect of resampling.

## Start check with more applications

On 23 and 24 December 2026 [`linux_apps.py`](../../tests/compat/linux_apps.py)
installed and opened 83 more Debian applications in KVM guests without 3D.
The test installs the package through LXE APT, waits for a window, looks for
crashes and closes the program. It does not open documents, play media or
connect to servers. The [compatibility page](../app-compatibility.md#linux-apps)
therefore leaves **Usable** open for nearly all of them.

- Celluloid was the only one of these that did not run. mpv draws into its window
  over a connection of its own, which `lxegui` can do since 30 December 2026.
- 15 programs opened, but had not ended when the time limit after the close
  command was over. A second check on 25 December 2026 found the reasons:
  - calibre, Code::Blocks, LibreOffice Draw and Impress, LMMS and MuseScore
    end after their first dialogs are closed. Tux Paint and wxMaxima ask a
    question first.
  - GnuCash stood at its splash screen, because installed files had the time of
    the installation instead of the time from their package. This is fixed for
    packages installed from now on. Reinstall GnuCash's packages if it still
    hangs.
  - VLC asked a question behind its main window. This is fixed.
  - Clementine stays in the menu bar. Remmina also keeps running, but shows no
    symbol there.
  - On 30 December 2026 OpenShot, LyX, wxMaxima, TeXstudio and GNOME System Monitor were
    used for real tasks. The compatibility page has the results.
  - The first message of TeXstudio says that LaTeX is missing. Install
    `texlive-latex-recommended` with it.
  - TeXstudio and Hydrogen show a message that does not close with Alt+F4. Use
    its buttons.
  - Chromium showed no window within 30 seconds once. In a later run its start
    page was there after ten seconds.

## Editors and archives

Install the three packages together. APT reported 117 new packages including
dependencies. The command took about 73 seconds including typing and the
package index download. This is a single observation for the entire group.

```sh
lxe apt install -y mousepad geany xarchiver
lxe ldconfig
```

1. On a fresh test system, run `lxe gui mousepad /tmp/sample.txt`. Type
   `hello from mousepad`, press Enter, Ctrl+S and Ctrl+Q.
2. Run `lxe gui geany /tmp/sample.txt`. Press Ctrl+End, type `geany saved`,
   press Enter, save and quit. Reopen in Mousepad to inspect both lines.
3. Close the editor. Create and open the archive with the commands below.
   In Xarchiver press Ctrl+E, leave the destination at `/tmp` and retain the
   full path. Confirm extraction and quit. The second `tmp` in the output
   path is the directory stored inside the archive.

```sh
lxe run --user /bin/tar -cf /tmp/test.tar /tmp/sample.txt
lxe gui xarchiver /tmp/test.tar
lxe run --user /usr/bin/sha256sum /tmp/sample.txt /tmp/tmp/sample.txt
```

Both files and an independently generated reference with LF endings had
SHA-256 `db5c117428c9eb88e0f9e39ec41745f80a5b6557de616a1cf8be9bf228106148`.

## Documents and images

The second installation loaded 327 new packages in about 151 seconds
including the command and index download. The guest used the two-page
[PDF fixture](../../tests/compat/windows_pdf.py) and the red and blue
[PPM fixtures](../../tests/compat/linux_gui.py). The TAR contained those
three files and a seven-byte text document used for the gedit check.

```sh
lxe apt install -y evince eog ristretto tumbler atril file-roller gedit
lxe ldconfig
```

Evince rendered 35,518 red pixels on page one, 35,534 blue pixels on
page two and the original red count after returning. Atril displayed
both full page labels and updated its page count. In the first Ristretto run the image
area changed between 44,748 red and 44,748 blue pixels after dismissing
the thumbnail prompts.
Installing Tumbler alongside Ristretto resolved both prompts. The Store
now requests it automatically for that workflow.

## Further checks

For each terminal, enter `echo 42` and check for both the output and
a new shell prompt. For calculators, enter 7 × 6 and compare the result with 42.
The file manager tests share a temporary directory with a single empty
text document. Rename it in each successive application to verify that
the change persists outside the window. All tests use disposable files.

Some retests use a private build of the LXE X11 launcher on the same
base disk. The relevant change is identified in each corrected row.
The VTE retest also used a private kernel build with Unix98 PTY packet
mode. The [PTY test](../../tests/compat/linux_ptmx.c) passed in the guest,
including control packets, partial reads and shared descriptor state.

The [MATE Terminal comparison](https://github.com/brianmayclone/anyos/issues/1951)
used the same Debian 1.26.0-2 executable under Linux with Xvfb and a private
D-Bus session. The default first instance returns 255 after a successful
shell exit in both environments. LXE preserves that status.
[Early input in Qalculate](https://github.com/brianmayclone/anyos/issues/1952)
previously caused a fault in `execute_expression`. On the 0.6.10572 LXE
image, the [regression test](../../tests/compat/linux_qalculate.py) sent `7*6` and Enter as soon as it saw the window creation
message on first launch and on relaunch. A control waited four seconds.
All three runs showed 42 for 7 × 6 and 43 for 75 − 32. The result digits
matched the directly entered values pixel for pixel. The program and its
launcher exited with status 0 each time. The log does not establish whether
Enter reached the application before its first paint.

The [GHex retest](https://github.com/brianmayclone/anyos/issues/1961)
used a writable copy of a seven-byte document containing `sample` and a
line feed. After reopening the modified document in GHex, Mousepad (GTK 3)
and FeatherPad (Qt) appended `hi` and `bc` respectively. A separate read
confirmed both edits. The [libXi probe](../../tests/compat/linux_x11_xi2.c)
passed under Linux and in LXE. See [input support](README.md#keyboard-and-pointer-input)
for the current XInput2 scope.

For [gThumb](https://github.com/brianmayclone/anyos/issues/1953) the
[pipe readiness test](../../tests/compat/linux_pipe_poll.c) verified that
reading a single byte from a full pipe does not promise another atomic
write. For Xfe the [directory test](../../tests/compat/linux_dir_dots.c)
verified both Linux directory ABIs with 24-byte reads and checked the
inode and type of each entry. Both tests passed on Linux and in LXE.
The guest used private kernels on the same baseline.

Meld was retested after the kernel gained regular-file hard links on
tmpfs. The [shared-memory probe](../../tests/compat/linux_shm_link.c)
passed both on Linux and in LXE. It checks inode identity, link counts,
shared mappings after unlink and named POSIX semaphores. The comparison
used a seven-byte document containing `sample` and a line feed, against
an empty text file. The editor reported identical files after the merge.

## Larger applications and games

These additional checks are separate from the 50 applications above.
The [LXE follow-up](https://github.com/brianmayclone/anyos/issues/1991)
used a private overlay of the x86-64 image at `ed7c0327fb4e`, four KVM
vCPUs, 6 GiB RAM and a 1024 × 768 desktop. Both Debian packages were
installed with `lxe apt install` and tested as an unprivileged user.

### Krita 5.1.5

Debian `krita` version `1:5.1.5+dfsg-2+deb12u1` passed the drawing and
save test. Open `lxe gui --user /usr/bin/krita` and allow the first launch
to populate the brush database. The test created a 2480 × 3508 RGB/alpha
document, drew a freehand line with a 40 px brush on the paint layer and
saved the two-layer document as `test.kra`. Closing the document and
opening it again from disk restored the stroke and both layers. Ctrl+Q
returned to the terminal. An independent check of the saved archive on
the offline test disk verified the ZIP checksums and counted 163,319
non-white pixels in its merged image.

### Warzone 2100 4.3.3

Debian `warzone2100` version `4.3.3-3` passed the Fast Play test with
software OpenGL and, after the texture fix below, VirGL. Use `--software`
instead of `--virgl` for the CPU renderer. Both tests disabled sound.

```sh
lxe gui --user --virgl /usr/games/warzone2100 --window --resolution=800x600 --gfxbackend=opengl --nosound
```

Choose **Tutorial → Fast Play**. The optional campaign videos were missing,
but the notification could be dismissed. Dragging a selection rectangle
around six tanks and clicking open ground moved all six units. Combat
effects were visible. Esc opened the pause menu and quitting returned to
the main menu. Exiting the game then returned to the terminal.

On the original image, the OpenGL 4.3 menu worked but two attempts to
load Fast Play ended with SIGSEGV. The VirGL bridge closed the connection
on a 1024 × 1024 BC7 texture upload. A private LXEGUI build with BC6H
and BC7 block transfers passed the same test and exited with status 0.
The [transfer regression test](../../tests/compat/virpipe.rs) also checks
small mip levels and non-multiple-of-four dimensions.

On 2026-12-25 the same package also ran with `--gfxbackend=vulkan` over the
[graphics service](../graphics-api.md) in a VM without a graphics card. The
driver library of the service was selected by hand. Fast Play showed terrain,
buildings and combat for about two minutes, and six tanks followed their
orders. Leaving the match and quitting the game returned to the terminal. A
second match ran for ten minutes with a clean picture and steady memory use.
There was no sound.

The game's own counter showed 5 to 10 pictures per second at 800 × 600 at the
start of Fast Play, 7.7 on average. With Debian's lavapipe driver it showed 2
to 4 in the same scene, 3.2 on average. These are three runs each, with five
readings per run, in a VM with four processors on a busy host. No graphics card
was involved.

Most of that time went into unpacking the BC7 textures of the game. Since the
service [keeps unpacked blocks](../graphics-api.md#programs-with-windows), three
runs in the same scene showed 36, 30 and 13 pictures per second on average, the
last one while the host had three times more work than processors. Debian's
driver showed 4 and 2 in the runs between them. The library was no longer
selected by hand.

### Blender 3.4.1

`lxe blender --setup` installed Debian `3.4.1+dfsg-2+b1` on a fresh
overlay of the same image. The [scene script](../../tests/compat/blender_scene.py)
saved a project and rendered a 480 × 320 PNG with six Cycles samples
on the guest CPU. Pixel checks on the saved PNG confirmed three
differently shaded faces of the cube.

The original graphical launch crashed during input discovery. LXEGUI
rejected the XInput 1 device-presence subscription. With the new
subscription handling in a private LXEGUI build, the editor reported
VirGL on AMD graphics with OpenGL 4.3 Core and Mesa 22.3.6.

To try the same edit, open a project with `lxe blender --virgl` followed
by its absolute Linux path. Select the cube, move the pointer into the
viewport, press S, 2 and Enter, then save with Ctrl+S. Scrolling zoomed
the viewport and dragging with the middle button rotated it. After
Ctrl+Q, reopening the saved project in a new Blender process verified
a scale of two on each axis. The llvmpipe editor also reopened this
project and exited normally. One separate llvmpipe launch with
`--factory-startup` and the test script printed `Blender quit` but
returned status 1. Cycles GPU rendering remains untested.
