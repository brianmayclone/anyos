// SPDX-License-Identifier: MIT
//! Way of the sound through an HDA codec, from the converter to the sockets.
//!
//! Notebook codecs often join a pin directly to a converter. The codecs on
//! most mainboards put a mixer or selector between them, whose inputs start
//! muted. Follow the connections the codec reports, open that way only and
//! give every speaker, line output and headphone socket the same stream.
//! Display audio has only digital converters and yields no route, so that it
//! cannot take the place of the sound card.

use super::intel_cavs::connections;

/// Send one verb to the selected codec and return its answer.
pub(crate) trait Codec {
    fn command(&mut self, nid: u16, verb: u32) -> Option<u32>;
    fn wait(&mut self, microseconds: u64);
}

pub(super) const GET_PARAM: u32 = 0xF0000;
pub(super) const GET_CONNECTIONS: u32 = 0xF0200;
pub(super) const GET_SELECT: u32 = 0xF0100;
pub(super) const SET_SELECT: u32 = 0x70100;
pub(super) const GET_POWER: u32 = 0xF0500;
pub(super) const SET_POWER: u32 = 0x70500;
pub(super) const GET_FORMAT: u32 = 0xA0000;
pub(super) const SET_FORMAT: u32 = 0x20000;
pub(super) const GET_STREAM: u32 = 0xF0600;
pub(super) const SET_STREAM: u32 = 0x70600;
pub(super) const GET_PIN: u32 = 0xF0700;
pub(super) const SET_PIN: u32 = 0x70700;
pub(super) const GET_SENSE: u32 = 0xF0900;
pub(super) const SET_SENSE: u32 = 0x70900;
pub(super) const GET_EAPD: u32 = 0xF0C00;
pub(super) const SET_EAPD: u32 = 0x70C00;
pub(super) const GET_CONFIG: u32 = 0xF1C00;
pub(super) const SET_AMP: u32 = 0x30000;

pub(super) const WIDGET: u32 = 0x09;
pub(super) const PIN: u32 = 0x0C;
pub(super) const INPUT_AMP: u32 = 0x0D;
pub(super) const CONNECTION_COUNT: u32 = 0x0E;
pub(super) const OUTPUT_AMP: u32 = 0x12;

/// Report the advertised D0/D3 pair only. This does not establish that
/// streams, commands or the codec route are ready for a power transition.
/// A missing reply leaves the command ring unsafe for subsequent verbs.
/// An invalid but consumed response only makes the capabilities unknown.
pub(crate) fn idle_support(codec: &mut impl Codec, group: u16) -> Result<Option<(u32, bool)>, ()> {
    if !(1..=127).contains(&group) {
        return Ok(None);
    }
    let states = codec.command(group, GET_PARAM | 0x0f).ok_or(())?;
    // D0..D3cold plus S3D3cold, clock stop and enhanced power states.
    if states & !0xe000_001f != 0 {
        return Ok(None);
    }
    let required = (1 << 0) | (1 << 3);
    Ok(Some((states, states & required == required)))
}

// Widget capabilities
pub(super) const HAS_INPUT_AMP: u32 = 1 << 1;
pub(super) const HAS_OUTPUT_AMP: u32 = 1 << 2;
pub(super) const OWN_AMP: u32 = 1 << 3;
pub(super) const DIGITAL: u32 = 1 << 9;
pub(super) const HAS_POWER: u32 = 1 << 10;

// Widget types
pub(super) const CONVERTER: u32 = 0;
pub(super) const RECORDER: u32 = 1;
pub(super) const MIXER: u32 = 2;
pub(super) const SELECTOR: u32 = 3;
pub(super) const SOCKET: u32 = 4;

pub(super) const MUTE: u32 = 0x80;
pub(super) const OUTPUT: u32 = 0xB000; // output amplifier, left and right
pub(super) const INPUT: u32 = 0x7000; // input amplifier, left and right

pub(crate) const DEPTH: usize = 6;
pub(crate) const PINS: usize = 8;
/// A broken connection list must not keep the search going.
const VISITS: u32 = 200;
/// Volume 1 to 100 spans this range, in quarter decibels.
const RANGE: u32 = 160;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Speaker,
    Line,
    Headphone,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Volume {
    nid: u16,
    select: u32,
    top: u32,
    bottom: u32,
    mute: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Socket {
    pub(crate) pin: u16,
    pub(crate) kind: Kind,
    pub(crate) dac: u16,
    detect: bool,
    trigger: bool,
    plugged: bool,
    speaker_muted: Option<bool>,
    volume: Option<Volume>,
}

#[derive(Clone, Copy)]
pub(crate) struct Route {
    sockets: [Option<Socket>; PINS],
}

#[derive(Clone, Copy)]
pub(super) struct Step {
    pub(super) nid: u16,
    pub(super) widget: u32,
    pub(super) index: u32,
    pub(super) inputs: u32,
}

pub(super) type Path = ([Step; DEPTH], usize);

pub(super) fn param(codec: &mut impl Codec, nid: u16, id: u32) -> Option<u32> {
    codec.command(nid, GET_PARAM | id)
}

pub(super) fn kind_of(widget: u32) -> u32 {
    widget >> 20 & 15
}

/// A way from `nid` against the signal to a node that `source` accepts by its
/// number and widget capabilities.
fn search(
    codec: &mut impl Codec,
    nid: u16,
    limit: usize,
    visits: &mut u32,
    path: &mut Path,
    source: &impl Fn(u16, u32) -> bool,
) -> bool {
    if *visits == 0 {
        return false;
    }
    *visits -= 1;
    let Some(widget) = param(codec, nid, WIDGET) else { return false };
    let at = path.1;
    let step = Step { nid, widget, index: 0, inputs: 0 };
    if at > 0 && source(nid, widget) {
        path.0[at] = step;
        path.1 = at + 1;
        return true;
    }
    if at > 0 && !matches!(kind_of(widget), MIXER | SELECTOR)
        || widget & DIGITAL != 0
        || at + 1 >= limit
    {
        return false;
    }
    let Some(length) = param(codec, nid, CONNECTION_COUNT) else { return false };
    let mut nodes = [0; 256];
    let Some(list) = connections(length, |at| codec.command(nid, GET_CONNECTIONS | at), &mut nodes)
    else {
        return false;
    };
    for (index, &next) in list.iter().enumerate() {
        if next == 0 {
            continue;
        }
        path.0[at] = Step { index: index as u32, inputs: list.len() as u32, ..step };
        path.1 = at + 1;
        if search(codec, u16::from(next), limit, visits, path, source) {
            return true;
        }
    }
    path.1 = at;
    false
}

/// The shortest such way.
pub(super) fn find_path(
    codec: &mut impl Codec,
    nid: u16,
    source: impl Fn(u16, u32) -> bool,
) -> Option<Path> {
    let none = Step { nid: 0, widget: 0, index: 0, inputs: 0 };
    for limit in 2..=DEPTH {
        let mut path = ([none; DEPTH], 0);
        if search(codec, nid, limit, &mut { VISITS }, &mut path, &source) {
            return Some(path);
        }
    }
    None
}

pub(crate) fn power(codec: &mut impl Codec, nid: u16) -> Option<()> {
    codec.command(nid, SET_POWER)?;
    // Codecs of notebooks may need more than 20 ms after the link has started.
    for _ in 0..100 {
        // Requested and actual state are both D0
        if codec.command(nid, GET_POWER)? & 0xff == 0 {
            return Some(());
        }
        codec.wait(1000);
    }
    None
}

/// Open one amplifier at 0 dB. Returns it as volume control if it has steps.
pub(super) fn open(
    codec: &mut impl Codec,
    group: u16,
    step: &Step,
    select: u32,
    kind: u32,
) -> Option<Option<Volume>> {
    let source = if step.widget & OWN_AMP != 0 { step.nid } else { group };
    let amp = param(codec, source, kind)?;
    let steps = amp >> 8 & 0x7f;
    let top = (amp & 0x7f).min(steps);
    codec.command(step.nid, SET_AMP | select | top)?;
    if top == 0 {
        return Some(None);
    }
    let size = (amp >> 16 & 0x7f) + 1;
    Some(Some(Volume {
        nid: step.nid,
        select,
        top,
        bottom: top - top.min(RANGE / size),
        mute: amp >> 31 != 0,
    }))
}

/// Open the way of one pin. The volume control nearest to the converter wins.
fn configure(
    codec: &mut impl Codec,
    group: u16,
    path: &Path,
    kind: Kind,
    format: u16,
    tag: u8,
) -> Option<Option<Volume>> {
    let steps = &path.0[..path.1];
    let mut volume = None;
    for step in steps {
        if step.widget & HAS_POWER != 0 {
            power(codec, step.nid)?;
        }
        let kind = kind_of(step.widget);
        if matches!(kind, SOCKET | SELECTOR) && step.inputs > 1 {
            codec.command(step.nid, SET_SELECT | step.index)?;
            if codec.command(step.nid, GET_SELECT)? & 0xff != step.index {
                return None;
            }
        }
        if step.widget & HAS_OUTPUT_AMP != 0 {
            volume = open(codec, group, step, OUTPUT, OUTPUT_AMP)?.or(volume);
        }
        // The input amplifier of a pin belongs to its microphone.
        if step.widget & HAS_INPUT_AMP != 0 && matches!(kind, MIXER | SELECTOR) {
            // Amplifier verbs address sixteen inputs.
            if step.index > 15 {
                return None;
            }
            for other in (0..step.inputs.min(16)).filter(|&other| other != step.index) {
                codec.command(step.nid, SET_AMP | INPUT | other << 8 | MUTE)?;
            }
            volume = open(codec, group, step, INPUT | step.index << 8, INPUT_AMP)?.or(volume);
        }
    }
    let dac = steps.last()?.nid;
    codec.command(dac, SET_FORMAT | u32::from(format))?;
    codec.command(dac, SET_STREAM | u32::from(tag) << 4)?;
    if codec.command(dac, GET_FORMAT)? & 0xffff != u32::from(format)
        || codec.command(dac, GET_STREAM)? & 0xff != u32::from(tag) << 4
    {
        return None;
    }
    let pin = steps.first()?.nid;
    codec.command(pin, SET_PIN | drive(kind))?;
    if codec.command(pin, GET_PIN)? & 0x40 == 0 {
        return None;
    }
    if param(codec, pin, PIN)? & 1 << 16 != 0 {
        let amplifier = codec.command(pin, GET_EAPD)? & 0xff | 2;
        codec.command(pin, SET_EAPD | amplifier)?;
        if codec.command(pin, GET_EAPD)? & 2 == 0 {
            return None;
        }
    }
    Some(volume)
}

fn analog(_: u16, widget: u32) -> bool {
    kind_of(widget) == CONVERTER && widget & DIGITAL == 0
}

fn drive(kind: Kind) -> u32 {
    if kind == Kind::Headphone { 0xC0 } else { 0x40 }
}

/// Find and open every analog output of the function group `group`.
pub(crate) fn build(
    codec: &mut impl Codec,
    group: u16,
    widgets: core::ops::Range<u16>,
    format: u16,
    tag: u8,
) -> Option<Route> {
    let mut found = [None; PINS];
    let mut count = 0;
    for pin in widgets {
        let Some(widget) = param(codec, pin, WIDGET) else { continue };
        if kind_of(widget) != SOCKET || widget & DIGITAL != 0 {
            continue;
        }
        let (Some(config), Some(caps)) = (codec.command(pin, GET_CONFIG), param(codec, pin, PIN))
        else {
            continue;
        };
        // Nothing is wired to this pin, or it cannot play.
        if config >> 30 == 1 || caps & 0x10 == 0 {
            continue;
        }
        let kind = match config >> 20 & 15 {
            0 => Kind::Line,
            1 => Kind::Speaker,
            2 => Kind::Headphone,
            _ => continue,
        };
        if count < PINS {
            found[count] = Some((pin, kind, config, caps));
            count += 1;
        }
    }
    let mut route = Route { sockets: [None; PINS] };
    let mut used = 0;
    for &(pin, kind, config, caps) in found.iter().flatten() {
        // Line outputs of one group are front, center and rear. Stereo sound
        // belongs to the front only.
        if kind == Kind::Line
            && found.iter().flatten().any(|&(_, other, first, _)| {
                other == Kind::Line && first >> 4 & 15 == config >> 4 & 15 && first & 15 < config & 15
            })
        {
            continue;
        }
        let Some(path) = find_path(codec, pin, analog) else { continue };
        let Some(volume) = configure(codec, group, &path, kind, format, tag) else {
            // Leave no half opened output behind.
            codec.command(pin, SET_PIN);
            continue;
        };
        route.sockets[used] = Some(Socket {
            pin,
            kind,
            dac: path.0[path.1 - 1].nid,
            detect: caps & 4 != 0 && config & 0x100 == 0,
            trigger: caps & 2 != 0,
            plugged: false,
            speaker_muted: Some(false), // configure verified output enable
            volume,
        });
        used += 1;
    }
    (used > 0).then_some(route)
}

impl Route {
    pub(crate) fn sockets(&self) -> impl Iterator<Item = &Socket> {
        self.sockets.iter().flatten()
    }

    /// Set the volume from 0 to 100. False if the codec stopped answering.
    pub(crate) fn set_volume(&self, codec: &mut impl Codec, level: u8) -> bool {
        let level = u32::from(level.min(100));
        self.sockets().filter_map(|socket| socket.volume).all(|volume| {
            let gain = match level {
                0 if volume.mute => MUTE,
                0 => 0,
                _ => volume.bottom + (volume.top - volume.bottom) * level / 100,
            };
            codec.command(volume.nid, SET_AMP | volume.select | gain).is_some()
        })
    }

    /// True if the volume reaches every output, down to silence.
    pub(crate) fn has_volume(&self) -> bool {
        self.sockets().all(|socket| socket.volume.is_some())
    }

    /// Plugged headphones silence the built-in speakers.
    pub(crate) fn follow_headphones(&mut self, codec: &mut impl Codec) {
        if !self.sockets().any(|socket| socket.kind == Kind::Speaker) {
            return;
        }
        let mut plugged = false;
        for socket in self.sockets.iter_mut().flatten() {
            if socket.kind != Kind::Headphone || !socket.detect {
                continue;
            }
            // A missed reply leaves this jack at its last known state.
            if !socket.trigger || codec.command(socket.pin, SET_SENSE).is_some() {
                if let Some(sense) = codec.command(socket.pin, GET_SENSE) {
                    socket.plugged = sense >> 31 != 0;
                }
            }
            plugged |= socket.plugged;
        }
        for socket in self.sockets.iter_mut().flatten() {
            if socket.kind != Kind::Speaker || socket.speaker_muted == Some(plugged) {
                continue;
            }
            // The write may have taken effect even if its reply was lost.
            // Retry unconfirmed pins on the next poll, even if the plug moved.
            let value = if plugged { 0 } else { drive(Kind::Speaker) };
            socket.speaker_muted = codec.command(socket.pin, SET_PIN | value)
                .and_then(|_| codec.command(socket.pin, GET_PIN))
                .map(|control| control & 0x40 == 0);
        }
    }
}
