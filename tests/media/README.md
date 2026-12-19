# Passive USB media discovery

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
mode per interface and direction and opens no endpoints. Camera streaming
and microphone recording require separate transport and permission support.

The same host tests also cover the UVC streaming probe and frame assembler.
The transport must pass one complete UVC payload transfer at a time and
call `discard` on loss. The fixtures check fixed frame intervals, negotiated
buffer limits, split MJPEG, YUY2 byte counts, corrupt headers, device errors
and recovery at a frame ID change. No live endpoint or capture grant is
created by these tests. The probe and assembler still need integration with
an authorized USB stream before applications can receive frames.
