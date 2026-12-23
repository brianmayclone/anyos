// SPDX-License-Identifier: MIT
//! Way of the sound from the microphones to the converter that records them.
//!
//! The recording converters of most codecs sit behind a mixer or selector to
//! which every socket is joined, with all inputs muted. Follow the connections
//! the codec reports and let exactly one source through.

use super::hda_route::*;

/// Sources to remember: built-in microphone, front and rear socket, line in
const SOURCES: usize = 4;
const INPUT_PIN: u32 = 0x20;
const GET_AMP: u32 = 0xB2000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Source {
    BuiltIn,
    Socket,
    Line,
}

#[derive(Clone, Copy)]
struct Input {
    pin: u16,
    source: Source,
    caps: u32,
    detect: bool,
    path: Path,
}

/// Amplifier that carries the recording level
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Gain {
    nid: u16,
    select: u32,
    steps: u32,
    /// Setting without amplification
    neutral: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct Microphones {
    inputs: [Option<Input>; SOURCES],
    gain: Gain,
    active: usize,
    level: u32,
}

fn sources(codec: &mut impl Codec, widgets: core::ops::Range<u16>) -> [Option<(u16, Source, u32, bool)>; SOURCES] {
    let mut found = [None; SOURCES];
    let mut count = 0;
    for pin in widgets {
        if count == SOURCES {
            break;
        }
        let Some(widget) = param(codec, pin, WIDGET) else { continue };
        if kind_of(widget) != SOCKET {
            continue;
        }
        let (Some(config), Some(caps)) = (codec.command(pin, GET_CONFIG), param(codec, pin, PIN))
        else {
            continue;
        };
        if config >> 30 == 1 || caps & 0x20 == 0 {
            continue;
        }
        let source = match (config >> 20 & 15, config >> 30) {
            (10, 2 | 3) => Source::BuiltIn,
            (10, _) => Source::Socket,
            (8, _) => Source::Line,
            _ => continue,
        };
        let detect = source != Source::BuiltIn && caps & 4 != 0 && config & 0x100 == 0;
        found[count] = Some((pin, source, caps, detect));
        count += 1;
    }
    found
}

/// The amplifier nearest to the converter that can be silenced.
fn gain(codec: &mut impl Codec, group: u16, path: &Path) -> Option<Gain> {
    let steps = &path.0[..path.1 - 1];
    steps.iter().enumerate().find_map(|(at, step)| {
        let mut usable = |kind, select| {
            let source = if step.widget & OWN_AMP != 0 { step.nid } else { group };
            let amp = param(codec, source, kind)?;
            let steps = amp >> 8 & 0x7f;
            (steps != 0 && amp >> 31 != 0).then_some(Gain {
                nid: step.nid,
                select,
                steps,
                neutral: (amp & 0x7f).min(steps),
            })
        };
        if at > 0 && step.widget & HAS_OUTPUT_AMP != 0 {
            if let Some(gain) = usable(OUTPUT_AMP, OUTPUT) {
                return Some(gain);
            }
        }
        // The amplifier of a converter has no index.
        let index = if at == 0 { 0 } else { step.index };
        (step.widget & HAS_INPUT_AMP != 0 && index < 16)
            .then(|| usable(INPUT_AMP, INPUT | index << 8))?
    })
}

/// Look for a converter that reaches a microphone. Only its level is set, no
/// source is opened yet.
pub(crate) fn find(
    codec: &mut impl Codec,
    group: u16,
    widgets: core::ops::Range<u16>,
) -> Option<Microphones> {
    let sources = sources(codec, widgets.clone());
    let mut best: Option<(usize, Microphones)> = None;
    for adc in widgets {
        let Some(widget) = param(codec, adc, WIDGET) else { continue };
        if kind_of(widget) != RECORDER || widget & DIGITAL != 0 {
            continue;
        }
        let mut inputs = [None; SOURCES];
        let mut count = 0;
        for &(pin, source, caps, detect) in sources.iter().flatten() {
            if let Some(path) = find_path(codec, adc, |nid, _| nid == pin) {
                inputs[count] = Some(Input { pin, source, caps, detect, path });
                count += 1;
            }
        }
        if count == 0 || best.as_ref().is_some_and(|(most, _)| *most >= count) {
            continue;
        }
        let Some(gain) = inputs.iter().flatten().find_map(|input| gain(codec, group, &input.path))
        else {
            continue;
        };
        best = Some((count, Microphones { inputs, gain, active: 0, level: gain.neutral }));
    }
    let found = best?.1;
    found.write(codec, found.level)?;
    Some(found)
}

fn plugged(codec: &mut impl Codec, input: &Input) -> bool {
    if !input.detect {
        return false;
    }
    if input.caps & 2 != 0 {
        codec.command(input.pin, SET_SENSE);
    }
    codec.command(input.pin, GET_SENSE).is_some_and(|sense| sense >> 31 != 0)
}

impl Microphones {
    /// A plugged microphone goes first, then the built-in one.
    fn choose(&self, codec: &mut impl Codec) -> usize {
        let mut best = (0, 0);
        for (at, input) in self.inputs.iter().enumerate() {
            let Some(input) = input else { continue };
            let worth = match (input.source, plugged(codec, input)) {
                (Source::Socket, true) => 5,
                (Source::BuiltIn, _) => 4,
                (Source::Line, true) => 3,
                (Source::Socket, false) => 2,
                (Source::Line, false) => 1,
            };
            if worth > best.1 {
                best = (at, worth);
            }
        }
        best.0
    }

    pub(crate) fn source(&self) -> Source {
        self.inputs[self.active].map_or(Source::BuiltIn, |input| input.source)
    }

    /// Open the way of the best source and join the converter to stream `tag`.
    pub(crate) fn start(&mut self, codec: &mut impl Codec, group: u16, format: u16, tag: u8) -> Option<()> {
        self.active = self.choose(codec);
        let input = self.inputs[self.active]?;
        self.gain = gain(codec, group, &input.path)?;
        let opened = self.open(codec, group, &input, format, tag);
        if opened.is_none() {
            self.stop(codec);
        }
        opened
    }

    fn open(&self, codec: &mut impl Codec, group: u16, input: &Input, format: u16, tag: u8) -> Option<()> {
        let steps = &input.path.0[..input.path.1];
        for (at, step) in steps.iter().enumerate() {
            if step.widget & HAS_POWER != 0 {
                power(codec, step.nid)?;
            }
            let kind = kind_of(step.widget);
            if matches!(kind, RECORDER | SELECTOR) && step.inputs > 1 {
                codec.command(step.nid, SET_SELECT | step.index)?;
                if codec.command(step.nid, GET_SELECT)? & 0xff != step.index {
                    return None;
                }
            }
            if step.widget & HAS_INPUT_AMP != 0 {
                match kind {
                    RECORDER => {
                        open(codec, group, step, INPUT, INPUT_AMP)?;
                    }
                    SOCKET => {
                        // Microphones on a wire need up to 20 dB more. Digital
                        // ones and line inputs have no supply and need none.
                        let source = if step.widget & OWN_AMP != 0 { step.nid } else { group };
                        let amp = param(codec, source, INPUT_AMP)?;
                        let wanted = if input.source == Source::Line || bias(input.caps) == 0 {
                            0
                        } else {
                            80 / ((amp >> 16 & 0x7f) + 1)
                        };
                        let boost = ((amp & 0x7f) + wanted).min(amp >> 8 & 0x7f);
                        codec.command(step.nid, SET_AMP | INPUT | boost)?;
                    }
                    _ => {
                        if step.index > 15 {
                            return None;
                        }
                        for other in (0..step.inputs.min(16)).filter(|&other| other != step.index) {
                            codec.command(step.nid, SET_AMP | INPUT | other << 8 | MUTE)?;
                        }
                        open(codec, group, step, INPUT | step.index << 8, INPUT_AMP)?;
                    }
                }
            }
            // The output amplifier of a pin belongs to its headphones.
            if step.widget & HAS_OUTPUT_AMP != 0 && at > 0 && kind != SOCKET {
                open(codec, group, step, OUTPUT, OUTPUT_AMP)?;
            }
        }
        self.write(codec, self.level)?;
        let adc = steps.first()?.nid;
        codec.command(adc, SET_FORMAT | u32::from(format))?;
        codec.command(adc, SET_STREAM | u32::from(tag) << 4)?;
        if codec.command(adc, GET_FORMAT)? & 0xffff != u32::from(format)
            || codec.command(adc, GET_STREAM)? & 0xff != u32::from(tag) << 4
        {
            return None;
        }
        let supply = if input.source == Source::Line { 0 } else { bias(input.caps) };
        codec.command(input.pin, SET_PIN | INPUT_PIN | supply)?;
        (codec.command(input.pin, GET_PIN)? & INPUT_PIN != 0).then_some(())
    }

    /// Close the source again, so that no socket stays live unnoticed.
    pub(crate) fn stop(&self, codec: &mut impl Codec) {
        let Some(input) = &self.inputs[self.active] else { return };
        codec.command(input.path.0[0].nid, SET_STREAM);
        codec.command(input.pin, SET_PIN);
    }

    fn write(&self, codec: &mut impl Codec, value: u32) -> Option<()> {
        let value = if value & MUTE != 0 { MUTE } else { value.min(self.gain.steps) };
        codec.command(self.gain.nid, SET_AMP | self.gain.select | value).map(|_| ())
    }

    /// Set and read the recording level from 0 (silent) to 100.
    pub(crate) fn level(&mut self, codec: &mut impl Codec, level: Option<u8>) -> Option<u8> {
        let steps = self.gain.steps;
        if let Some(level) = level {
            let value = match level.min(100) {
                0 => MUTE,
                level => ((u32::from(level) - 1) * steps + 49) / 99,
            };
            self.write(codec, value)?;
            self.level = value;
        }
        let output = if self.gain.select & 0x8000 != 0 { 0x8000 } else { 0 };
        let read = codec.command(self.gain.nid, GET_AMP | output | self.gain.select >> 8 & 15)?;
        if read > 255 || read & 0x7f > steps {
            return None;
        }
        Some(if read & MUTE != 0 { 0 } else { 1 + ((read * 99 + steps / 2) / steps) as u8 })
    }
}

/// Supply voltage for the microphone: 80 percent, otherwise 50
fn bias(caps: u32) -> u32 {
    match caps >> 8 & 0xff {
        v if v & 0x10 != 0 => 4,
        v if v & 0x02 != 0 => 1,
        _ => 0,
    }
}
