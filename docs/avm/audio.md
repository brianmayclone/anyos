# AVM sound

A firmware-booted guest sees **AVM Speakers** as a USB Audio Class 1 device. Allow audio for AVM when anyOS prompts for permissions. Select the device as the playback output in the guest if it is not already the default. Windows Server installations can have the Windows Audio service stopped. Start it inside the guest before playback.

The guest streams 48 kHz stereo signed 16-bit PCM over a full-speed isochronous OUT endpoint. The AVM process submits the samples to the anyOS mixer. Each VM has its own process. No USB device of the computer and no external codec takes part.

## Volume

**Volume** under *Sound* in the settings of a machine is how loud it starts, in a profile `volume=0` to `volume=100`. AVM sets it in the mixer of anyOS with the first sound. While the machine runs, change it under *Settings*, *Sound*, *Applications*. The volume inside the guest is independent of both.

## Microphone

**Microphone** under *Sound* gives the machine a microphone, in a profile `microphone=yes`. It is off unless you turn it on. The guest then sees one USB device called **AVM Sound** with speakers and a microphone, 48 kHz stereo.

anyOS asks each time a guest starts to record, and shows that it records. Until you allow it, the guest hears silence. After a refusal, or if nobody answers, the machine hears silence until it is started again, so that a guest cannot ask over and over. Guests try out the microphone for a moment when they start. AVM therefore asks only after 0.3 seconds of recording. Pauses of up to a second belong to the same recording.

If the guest reads too slowly, AVM leaves out the oldest sound once more than 100 ms wait. Nothing of one recording gets into the next one.

## Test a guest

For Debian, run the following in a terminal.

```sh
cat /proc/asound/cards
speaker-test -t sine -f 440 -l 1 -c 2
```

For Windows Server, check the endpoints and start the audio service if needed from an elevated guest PowerShell.

```powershell
Get-PnpDevice -PresentOnly -Class Media,AudioEndpoint
Start-Service AudioSrv
```

To test an identical signal in either guest, generate the test file outside the VM.

```sh
python3 tests/compat/avm/speaker.py generate Tone.wav
```

Copy the file to the anyOS desktop and drag it onto the VM. Confirm the temporary data DVD. In a Windows guest with the DVD at drive D, run

```powershell
(New-Object Media.SoundPlayer 'D:\Tone.wav').PlaySync()
```

The left channel should play 440 Hz for three seconds, followed by three seconds on the right. Use a low listening volume. For a test with an outer anyOS VM, set the compatibility harness's `audio_capture` path to record the AC'97 output. After stopping the outer VM, inspect the recording.

```sh
python3 tests/compat/avm/speaker.py check speaker.wav
```

The check requires at least two seconds per channel in 100 ms blocks with the expected frequency and channel order. It does not measure end-to-end latency or certify glitch-free output on a physical sound card.

## Measure gaps

A test machine that runs in QEMU stops at each access to its sound card while QEMU writes a picture of the screen, 50 to 140 ms on a busy computer. Recordings then have gaps that the guest did not cause. Take no pictures during a measurement and make sure that nothing else does. On 26 December 2026 the same 12 seconds of `speaker-test` in Fedora had no gaps in both runs without pictures, and 4 and 10 gaps with one picture about every 0.2 seconds.

For the microphone, `session.py start … --microphone FOLDER` in `tests/compat/avm` provides one that hears a synthetic tone. No device of the computer is used. It delivers up to 1.4 times too fast, so a recording in the guest has jumps. Its output in `FOLDER/played.raw` is too fast as well and does not show gaps of the guest.

## Validation

On 26 December 2026 Fedora 45 recorded 20 seconds with `arecord`. From the permission on, the file had no silent sample gap and both channels were right. A refused recording was silent, and the next one did not ask again. The volume of 48 percent from the settings appeared in the mixer of anyOS. Windows Server 2022 installed *AVM Sound* by itself and listed the microphone and the speakers. A recording in Windows has not been tried.

Playback in Windows Server 2022 is not free of gaps. Of two plays of a 15 second tone the first had one gap of 2.7 ms and the second about 280, and a run of 72 seconds had 1691, mostly 2.7 ms each. In that run the guest delivered roughly 700 to 880 of 1000 packets per second and the queue ran empty. The computer was busy, and a preview stopped the test machine for 50 to 140 ms twice per second. Whether that explains all of it is open until a run without the preview.

Debian 13.8 Xfce and Windows Server 2022 Standard Evaluation with Desktop Experience booted from installed AVM disks. Debian used `speaker-test`. Windows played the generated WAV from the temporary data DVD after starting Windows Audio. The AC'97 capture of the outer anyOS VM passed the channel order check in both runs.

| Guest | Left 100 ms blocks near 440 Hz | Right 100 ms blocks near 440 Hz |
| --- | ---: | ---: |
| Debian | 29 | 29 |
| Windows Server | 29 | 28 |

These counts describe the recording at the anyOS output. Blocks spanning a tone boundary may fall outside the frequency tolerance. The test did not include listening through physical speakers.
