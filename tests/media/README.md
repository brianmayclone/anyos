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
buffer sizes exceed the allocated capacities. The frame limit is 8 MiB. Isochronous endpoints, other host controllers
and nonzero alternate settings are unsupported.

## Native camera API

Declare `camera` in the bundle's `Info.conf`. The capability permits
posting a request on the foreground desktop. No camera permission is
persisted. Only the requesting thread in its original address space can
receive frames. A microphone grant cannot authorize a camera.

1. Call `anyos_std::camera::request()` once. The trusted desktop monitor
   names the requesting thread and displays its ID. It offers **Allow
   once** and **Deny**. The first compatible camera is selected.
2. Poll `camera::mode()` with a short sleep between calls until
   `Ok(Some(mode))`. The monitor must confirm its green camera indicator
   before the first transfer. Allocate at least `mode.frame_capacity` bytes.
3. On a worker thread that owns the request, call
   `camera::read(&mode, &mut buffer)`. Each call consumes a payload.
   `Ok(None)` means the frame is incomplete. Only the returned slice of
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

The synthetic VM validates the broker, syscall, library, control exchange
and payload assembly. Physical xHCI camera operation needs separate
hardware verification.
