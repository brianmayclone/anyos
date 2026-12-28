# USB media discovery and camera access

```sh
rustc --edition 2021 --test tests/media/usb.rs -o build/usb-media-test
build/usb-media-test
```

The synthetic configuration descriptors exercise UVC MJPEG, uncompressed
YUY2, USB Audio 1.0 PCM input and output, alternate settings, feedback
endpoints, bounds and truncation. No test starts a camera or microphone.

The guest can verify enumeration without real media devices. Give a private
anyOS overlay an emulated xHCI controller and an output-only USB audio
device with a null sink.

```sh
-device qemu-xhci,id=usbx -audiodev none,id=silent \
-device usb-audio,bus=usbx.0,id=audio1,audiodev=silent
```

Open Settings → Devices and verify a single USB audio output reporting
48 kHz, stereo and 16 bits. Remove it with the monitor command
`device_del audio1` and wait for the row to disappear. USB media discovery
reads the existing configuration snapshot only. It reports a representative
mode per interface and direction and opens no endpoints. See the [audio
tests](../audio/README.md) for the HDA microphone path.

The same host tests also cover the UVC streaming probe and frame assembler.
The transport must pass one complete UVC payload transfer at a time and
call `discard` on loss. The fixtures check fixed frame intervals, negotiated
buffer limits, split MJPEG, YUY2 byte counts, corrupt headers, device errors
and recovery at a frame ID change. No live endpoint or capture grant is
created by the host tests.

The xHCI bulk adapter uses an alternate-zero input endpoint with a
negotiated payload limit of 4096 bytes. Tests simulate GET_LEN, SET_CUR,
GET_CUR and COMMIT including rejection before COMMIT if the negotiated
buffer sizes exceed the allocated capacities. The frame limit is 8 MiB.

Isochronous high-speed cameras, as built into most laptops, switch to the
smallest alternate setting that carries the negotiated payload, with up to
three packets of 1024 bytes per microframe. A kernel worker collects the
packets every 4 ms and keeps the newest complete image, so a program that is
busy with one image does not damage the next. An image with a lost packet is
dropped as a whole. Isochronous cameras on full speed and SuperSpeed and other
host controllers are unsupported.

## Native camera API

Declare `camera` in the bundle's `Info.conf`. The capability permits
posting a request on the foreground desktop. No camera permission is
persisted. Only the requesting thread in its original address space can
receive frames. A microphone grant cannot authorize a camera.

1. `anyos_std::camera::available()` tells whether there is a camera, and its
   size, without asking or opening it. Call `camera::request()` once. The trusted desktop monitor
   names the file of the program that asks, with its folder if
   administrators have not installed it. It offers **Allow once** and
   **Deny**. The first compatible camera is selected.
2. Poll `camera::mode()` with a short sleep between calls until
   `Ok(Some(mode))`. The monitor must confirm its green camera indicator
   before the first transfer. Allocate at least `mode.frame_capacity` bytes.
3. On a worker thread that owns the request, call
   `camera::read(&mode, &mut buffer)`. `Ok(None)` means that no new frame
   is complete, sleep for a few milliseconds then. Only the returned slice of
   `Ok(Some(frame))` contains valid bytes. Check the mode before decoding.
4. Call `camera::stop()` when finished. **Stop camera**, logout,
   disconnection on the next transfer and owner or monitor exit revoke
   access. Treat `Error::Unavailable` as terminal. Do not retry until a
   user asks again. A new USB attachment requires fresh approval.

One broker slot currently serves both audio and camera requests. A second
request is rejected while the slot is busy. Pending requests expire after
30 seconds and approved requests after 5 seconds of inactivity when polled.
No USB camera is needed for audio and no audio hardware is needed for the
camera indicator. LXE, WXE and AXE bridges are separate work.

## Isolated VM fixture

Use a private kernel build with `--cfg anyos_test_uvc` appended to its Rust
flags. This replaces the camera selector with a synthetic source and must
never be used for distributed images. Boot a private overlay with this
kernel, the matching compositor and audiomon, and `tests/media/camera.rs`
built as a native guest command using the normal user linker script.
Use no physical USB passthrough. Launch the probe as a standard user.

- Without audio hardware choose **Allow once**. Verify the green camera
  icon and the activity panel. The probe checks every byte of alternating
  32 × 16 YUY2 frames assembled from four payloads each. **Stop camera**
  must end the loop and the probe must report `closed=true`.
- With emulated HDA and a null backend choose **Deny**. Expect
  `verified=0 closed=true`. No frame reaches the caller.
- Rebuild without the fixture flag and boot without a camera. The initial
  request must fail and the camera indicator must remain hidden.

## Emulated USB camera

[usb_camera.py](../drivers/usb_camera.py) attaches a camera with isochronous
settings to QEMU over usbredir and needs no special kernel. Build
[camera_usb.rs](camera_usb.rs) as a native guest command, choose **Allow once**
and compare its last line. It checks every byte for ten seconds. Its argument
is the time in milliseconds that it is busy after each image.

- `camera_usb 10`: close to 300 images, `bad=0`, hardly any skipped.
- `camera_usb 10 sound` with a 1 kHz tone as in the
  [audio test](../audio/README.md): anyOS asks twice, the images stay as above
  and `rising` is close to a thousand per second. Stopping one of the two in
  the sound menu must leave the other running.
- `camera_usb 100`: fewer images, `bad=0`, the others counted as skipped.
- With `usb_camera.py --lose 500`, `bad=0` and damaged images skipped.
- A second run must work like the first. The camera logs `stream off` when the
  program ends.

The synthetic VM validates the broker, syscall, library, control exchange
and payload assembly. Physical xHCI camera operation needs separate
hardware verification.
