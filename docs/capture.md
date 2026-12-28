# Recording: microphone, camera, screen and the sound of the system

How a picture or a sound gets from a device into a program, and who decides about it.

## Purpose and limits

A program can only record while the user of the desktop allows it. anyOS asks each
time and shows a mark in the menu bar as long as a recording runs. This is the same for programs
of anyOS and for those of [other systems](architecture.md#programs-from-other-systems).

| | Microphone | Sound of the system | Camera | Screen |
|---|---|---|---|---|
| anyOS | yes | no | yes | yes |
| LXE · Linux | yes | yes | no ([#961](https://github.com/brianmayclone/anyos/issues/961)) | whole screen, no single windows ([#2367](https://github.com/brianmayclone/anyos/issues/2367)) |
| WXE · Windows | yes, WASAPI only | yes, WASAPI loopback | no | no |
| MXE · macOS | yes, programs with AppKit | no | no | no |
| AXE · Android | yes | no | yes | no |

A virtual machine in AVM can use the microphone as well.

The kernel delivers sound as 48 kHz, stereo, 16 bit. Everything else is converted in the
layer.

## Parts

| Part | Task |
|---|---|
| [`kernel/src/syscall/handlers/capture.rs`](../kernel/src/syscall/handlers/capture.rs) | Requests and consent, reading sound and camera pictures |
| [`kernel/src/syscall/handlers/capture/screen.rs`](../kernel/src/syscall/handlers/capture/screen.rs) | Reading the screen |
| [`kernel/src/syscall/handlers/capture/linux.rs`](../kernel/src/syscall/handlers/capture/linux.rs) | Rules for Linux programs on the desktop of the administrator |
| [`drivers/audio`](../drivers/audio), [`drivers/usb/xhci`](../drivers/usb/xhci) | Microphones and line inputs, USB microphones and cameras |
| [`audiomon`](../system/compositor/audiomon) | Asks the user, shows the mark, ends a recording |
| `audio`, `camera`, `screen_record` in [`anyos_std`](../libs/stdlib/src) | Interface for programs of anyOS |
| [`bin/lxe/linux/sound`](../bin/lxe/linux/sound) | Sound of Linux programs |
| [`x11/record.rs`](../bin/lxegui/src/x11/record.rs) in `lxegui` | Screen for Linux programs |
| [`core_audio_capture.h`](../libs/libwxecore/win32/core_audio_capture.h) | WASAPI for Windows programs |
| [`microphone.rs`](../bin/mxe/src/microphone.rs) in `mxe` | Microphone for macOS programs |
| [`microphone.rs`](../bin/axe/src/microphone.rs), [`camera.rs`](../bin/axe/src/camera.rs) in `axe` | Microphone and camera for Android apps |

## The way of a picture and of a sound

1. A thread of the program asks for a source. The kernel notes the request. Nothing is
   opened yet.
2. `audiomon` finds the request and asks the user. Without an answer the request ends
   after 30 seconds.
3. After **Allow once** the kernel opens the source for this one thread.
4. The thread reads. A **microphone** fills a ring in the kernel, and each read copies the next
   part. The **sound of the system** comes from the mixer, before the master volume, and only
   what the device has already played. The **camera** gives whole pictures in its own format.
   The **screen** is copied as it is at that moment.
5. The recording ends when the program stops it, the thread ends, the user ends it in the menu,
   signs out or unplugs the device. A recording that nobody reads ends after 5 seconds.

Microphone, camera, screen and sound of the system have one place each. A video with sound
therefore asks twice, and a second program has to wait until the place is free.

## Who may do what

- A program needs the capability for its source: `audio`, `camera` or `display`. This only
  permits the question, never the recording.
- Only the user who is signed in at the desktop is asked, and only for own programs.
- On the desktop of the administrator, Linux programs may ask for the microphone and the sound
  of the system, not for the screen.
- Only `audiomon`, started by the compositor for this session, can pass on the answer.
- **The screen is only read after a question.** The exceptions are Screenshot and the servers
  for VNC and RDP. They have a call of their own, `capture_screen`, and a fixed list in the kernel.

## Rules for changes

- A layer never decides about consent and never keeps an answer. It passes the request on.
- The mark must be visible before the first sound or picture reaches the program.
- After a refusal or the end, the program gets silence or an error, never old data.
- Nothing is opened to find out whether a device exists.
- The numbers of the commands differ between the layers. Change them only together:
  [`audio_ctl`](../tests/audio/README.md#aufnahmefreigabe) for anyOS, `linux/mod.rs` and `windows/mod.rs` in
  `kernel/src/syscall`.
- Conversions belong into the layer, because each interface has its own rules for them.

## Tests

No test uses a real microphone or camera.

| Test | Covers |
|---|---|
| KUnit | Rules for requests, consent and Linux programs |
| [`tests/audio/capture.rs`](../tests/audio/capture.rs), [guide](../tests/audio/README.md) | Microphone for programs of anyOS, the protocol with `audiomon` |
| [`tests/media/camera.rs`](../tests/media/camera.rs), [guide](../tests/media/README.md) | Camera |
| [`screen_record.py`](../tests/compat/screen_record.py) | Screen for Linux programs: refuse, allow, end |
| [`linux_microphone_root.py`](../tests/compat/linux_microphone_root.py) | Microphone for Linux programs on the desktop of the administrator |
| [`build-pe-wasapi-capture.sh`](../tests/compat/build-pe-wasapi-capture.sh) | WASAPI, with `LOOPBACK=1` for the sound of the system |
| [`mxe_record.py`](../tests/compat/mxe_record.py) | Microphone for macOS programs |
