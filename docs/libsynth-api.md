# libsynth

Sound effects and ambient noise without recordings. The crate is `no_std`,
knows nothing about the system and mixes to 48 kHz, 16-bit stereo, the format
of `anyos_std::audio`.

| Item | Purpose |
|------|---------|
| `Layer::noise(low, high, length, gain)` | Noise between two frequencies |
| `Layer::tone(wave, from, to, length, gain)` | Tone that glides from one pitch to another |
| `.after(s)`, `.swell(s)`, `.within(low, high)`, `.trembling(times, depth)` | Delay, attack, filter and vibrato of a layer |
| `Mixer::play(&[Layer], Place)` | Start a sound. `Place` holds volume, side (-1 left to 1 right) and speed |
| `Mixer::ambience(slot, Ambience, volume, side)` | Bring one of 8 endless noises slowly to a volume |
| `Mixer::render(&mut [i16])` | Mix the next samples, left and right alternating |

A sound is a constant list of layers:

```rust
const CLICK: [Layer; 2] = [
    Layer::noise(900.0, 6000.0, 0.03, 0.5),
    Layer::tone(Wave::Sine, 420.0, 260.0, 0.05, 0.4),
];
mixer.play(&CLICK, Place::HERE);
```

Keep about a tenth of a second queued: ask `audio_pending_frames`, render what
is missing and pass it to `audio_write`. At most 32 layers sound at once, then
the quietest one makes room. `tests/audio/synth.rs` checks the mixer.
