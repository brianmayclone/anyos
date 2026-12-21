# AVM playback

A firmware-booted guest sees **AVM Speakers** as a USB Audio Class 1 device. Allow audio for AVM when anyOS prompts for permissions. Select the device as the playback output in the guest if it is not already the default. Windows Server installations can have the Windows Audio service stopped. Start it inside the guest before playback.

The guest streams 48 kHz stereo signed 16-bit PCM over a full-speed isochronous OUT endpoint. The AVM process submits the samples to the anyOS mixer. Adjust volume in the guest or use the AVM stream in the anyOS mixer. Each VM has its own process. There is no microphone, physical USB assignment or external codec dependency in this playback path.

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

## Validation

Debian 13.8 Xfce and Windows Server 2022 Standard Evaluation with Desktop Experience booted from installed AVM disks. Debian used `speaker-test`. Windows played the generated WAV from the temporary data DVD after starting Windows Audio. The AC'97 capture of the outer anyOS VM passed the channel order check in both runs.

| Guest | Left 100 ms blocks near 440 Hz | Right 100 ms blocks near 440 Hz |
| --- | ---: | ---: |
| Debian | 29 | 29 |
| Windows Server | 29 | 28 |

These counts describe the recording at the anyOS output. Blocks spanning a tone boundary may fall outside the frequency tolerance. The test did not include listening through physical speakers.
