# Video playback on the anyOS desktop

Use a populated x86-64 UEFI build with the Video Player application and
`ANYOS_VIDEO_FFMPEG=ON`. The normal build puts the decoder in
`sysroot/Libraries/Codecs/ffmpeg.so`. The host needs Python 3, Pillow, QEMU
with KVM, OVMF, `ffprobe` and `ffmpeg` with the MPEG-1, MPEG-2, libx264,
libx265 and lavfi testsrc2 components.

Run from the repository root. The default uses 90 frames of 640×360 video
at 30 fps. A second run tests the absence of the decoder. A third exercises
scaling from 1080p into a smaller desktop window.

```sh
python3 tests/graphics/video.py
python3 tests/graphics/video.py --without-provider
python3 tests/graphics/video.py --size 1920x1080 --frames 120 --max-dropped 2
```

Use `--build PATH`, `--qemu PROGRAM` and `--ovmf PATH` for alternative
build, QEMU and firmware locations. The source dimensions must be even
for YUV 4:2:0. Choose `--fps` from 24, 25, 30, 50 and 60, and give the
player at least one second of footage for the two screen captures.
`--max-dropped` sets the acceptable number of discarded frames **per clip**
and defaults to two. Host CPU contention can affect this measurement.

## What the runner checks

* FFmpeg produces video-only MPEG-1 and MPEG-2 program streams and H.264
  and HEVC MP4 files. Each encoder uses up to two consecutive B-frames.
  The runner asks ffprobe to count the decoded frames, verify the video
  codec and resolution, and confirm at least one B-frame in every clip.
* The runner copies the sysroot and packages the clips and a copy of the
  actual Video Player executable with short names. The files have no
  extension in the guest so the provider must recognize the containers.
  A new UEFI disk boots offline with four virtual CPUs, 2 GiB RAM, AHCI,
  standard VGA at 1024×768 and a private snapshot. The runner uses the
  regular desktop login and terminal to start `vtest --bench /v0` through
  `/v3`. It checks each player's own window, counters and exit status.
* For each successful playback, two PNG screenshots must contain saturated
  colours inside the fitted picture. The runner counts pixels whose
  luminance-weighted colour difference is at least 16 levels. More than
  0.1% of the interior and at least 31 pixels must change. The comparison
  excludes the title bar and playback controls. This samples visible
  motion and cannot independently verify every decoded frame.
* The player must report the input size and frame rate, decode the complete
  clip, and account for every frame as presented or dropped. The last
  presentation timestamp must fall within one frame of the expected value.
  The container duration may differ by two frames because MPEG program
  streams can report estimates. The guest playback clock allows the larger
  of 150 ms and 8% deviation. The host clock allows 25% plus up to 1.5 s
  for launch, loading and polling overhead on the upper bound.
* `--without-provider` removes the codec library only in the temporary
  sysroot. Each invocation must report
  `VIDEO_ERROR reason=unsupported or corrupt video`, exit cleanly and
  avoid opening a playback window. The serial log must agree with the
  expected presence or absence of the dynamic decoder load.
* A failed assertion, missing event, guest exception, panic, lock timeout,
  AHCI command timeout or GPU draw failure results in a nonzero exit code.

Each invocation prints a new `video-*` directory under the build directory.
It contains the four generated clips, encoder and image build logs, guest
serial output and `report.json`. Successful playback runs also keep the
two PNG screenshots for each codec. The private sysroot and disk are
removed after the test. The original build outputs remain unchanged.

For separate host tests of the presentation clock, frame reordering,
seeking and scaling, run the following commands.

```sh
rustc --edition 2021 --test tests/graphics/video_clock.rs -o build/video-clock
build/video-clock
rustc --edition 2021 --test tests/media/sound.rs -o build/media-sound
build/media-sound
```

The second test plays ten minutes of picture and sound with a sound device whose
clock is off by up to 1 percent. Both stay less than 50 ms apart. In the guest,
`--bench` prints the largest distance as `max_skew_ms`.
