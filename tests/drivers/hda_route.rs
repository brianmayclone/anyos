// SPDX-License-Identifier: MIT
//! Routes through codecs, checked by following the signal back from the pin
//! through the registers the driver has written.
#[path = "../../drivers/audio/hda_route.rs"]
mod hda_route;
#[path = "../../drivers/audio/hda_mic.rs"]
mod hda_mic;
#[allow(dead_code)]
#[path = "../../drivers/audio/intel_cavs.rs"]
mod intel_cavs;
use hda_route::{build, Codec, Kind, Route, GET_PIN, GET_SENSE, SET_PIN, SET_SENSE};
use std::collections::HashMap;

const FORMAT: u16 = 0x11;

#[derive(Clone, Default)]
struct Node {
    widget: u32,
    pin: u32,
    config: u32,
    input: u32,
    output: u32,
    list: Vec<u8>,
    select: u32,
    power: u32,
    format: u32,
    stream: u32,
    control: u32,
    eapd: u32,
    sense: u32,
    out_amp: u32,
    in_amp: HashMap<u32, u32>,
}

#[derive(Default)]
struct Fake {
    nodes: HashMap<u16, Node>,
    dead: bool,
    stuck: Option<u16>,
    commands: u32,
    fault: Option<(u16, u32, Fault)>,
    sense_reads: usize,
    pin_writes: Vec<u16>,
}

enum Fault { Missing, Ignored, LostReply }

fn amp(offset: u32, steps: u32, size: u32, mute: bool) -> u32 {
    offset | steps << 8 | size << 16 | u32::from(mute) << 31
}

impl Fake {
    fn add(&mut self, nid: u16, widget: u32, list: &[u8]) -> &mut Node {
        let node = self.nodes.entry(nid).or_default();
        // Everything starts asleep and muted.
        *node = Node { widget, list: list.to_vec(), power: 0x33, out_amp: 0x80, select: 9, ..Node::default() };
        node
    }

    /// The converter which can be heard at this pin and its gain, if any.
    fn heard(&self, pin: u16) -> Option<(u16, u32)> {
        let node = &self.nodes[&pin];
        if node.control & 0x40 == 0 || node.pin >> 16 & 1 != 0 && node.eapd & 2 == 0 {
            return None;
        }
        self.trace(pin, 0)
    }

    fn trace(&self, nid: u16, level: u32) -> Option<(u16, u32)> {
        let node = &self.nodes[&nid];
        if node.widget & 1 << 10 != 0 && node.power != 0
            || node.widget & 4 != 0 && node.output >> 31 != 0 && node.out_amp & 0x80 != 0
        {
            return None;
        }
        let level = level + (node.out_amp & 0x7f);
        match node.widget >> 20 & 15 {
            0 => (node.stream == 0x10 && node.format == u32::from(FORMAT)).then_some((nid, level)),
            2 => {
                let open: Vec<_> = (0..node.list.len() as u32)
                    .filter(|i| node.widget & 2 == 0 || node.in_amp.get(i).copied().unwrap_or(0x80) & 0x80 == 0)
                    .collect();
                assert_eq!(open.len(), 1, "mixer {nid:#x} lets something else through");
                self.trace(node.list[open[0] as usize].into(), level)
            }
            _ if node.list.len() == 1 => self.trace(node.list[0].into(), level),
            _ => self.trace((*node.list.get(node.select as usize)?).into(), level),
        }
    }
}

/// Which pin the converter records, and with how much gain.
impl Fake {
    fn recorded(&self) -> Option<(u16, u32)> {
        let adc = self.nodes.iter().find(|(_, n)| n.widget >> 20 & 15 == 1 && n.stream == 0x20)?;
        assert_eq!(adc.1.format, u32::from(FORMAT));
        self.follow(*adc.0, 0)
    }
    fn follow(&self, nid: u16, level: u32) -> Option<(u16, u32)> {
        let node = &self.nodes[&nid];
        if node.widget & 1 << 10 != 0 && node.power != 0 {
            return None;
        }
        let gain = |index: u32| match node.widget & 2 {
            0 => Some(0),
            _ => node.in_amp.get(&index).filter(|&&g| g & 0x80 == 0).copied(),
        };
        match node.widget >> 20 & 15 {
            4 => (node.control & 0x20 != 0).then_some((nid, level + gain(0)?)),
            2 => {
                let open: Vec<_> = (0..node.list.len() as u32).filter(|&i| gain(i).is_some()).collect();
                assert_eq!(open.len(), 1, "mixer {nid:#x} lets something else through");
                self.follow(node.list[open[0] as usize].into(), level + gain(open[0])?)
            }
            kind => {
                let at = if node.list.len() == 1 { 0 } else { node.select };
                let level = level + gain(if kind == 1 { 0 } else { at })?;
                self.follow((*node.list.get(at as usize)?).into(), level)
            }
        }
    }
}

impl Codec for Fake {
    fn wait(&mut self, _: u64) {}
    fn command(&mut self, nid: u16, verb: u32) -> Option<u32> {
        self.commands += 1;
        assert!(self.commands < 20_000, "search does not end");
        if self.dead {
            return None;
        }
        if verb == GET_SENSE {
            self.sense_reads += 1;
        }
        if verb & !0xff == SET_PIN {
            self.pin_writes.push(nid);
        }
        if self.fault.as_ref().is_some_and(|&(pin, op, _)| (pin, op) == (nid, verb)) {
            match self.fault.take().unwrap().2 {
                Fault::Missing => return None,
                Fault::Ignored => return Some(0),
                Fault::LostReply => {
                    self.nodes.get_mut(&nid)?.control = verb & 0xff;
                    return None;
                }
            }
        }
        let stuck = self.stuck == Some(nid);
        let node = self.nodes.get_mut(&nid)?;
        let value = verb & 0xff;
        match verb >> 16 {
            2 => node.format = verb & 0xffff,
            3 => {
                let (gain, index) = (verb & 0xff, verb >> 8 & 15);
                assert_eq!(verb & 0x3000, 0x3000, "both channels");
                if verb & 0x8000 != 0 {
                    assert!(gain & 0x7f <= node.output >> 8 & 0x7f, "gain beyond the amplifier");
                    node.out_amp = gain;
                }
                if verb & 0x4000 != 0 {
                    assert!(gain & 0x7f <= node.input >> 8 & 0x7f, "gain beyond the amplifier");
                    node.in_amp.insert(index, gain);
                }
            }
            0xA => return Some(node.format),
            0xB if verb & 0x8000 == 0 => {
                return Some(node.in_amp.get(&(verb & 15)).copied().unwrap_or(0x80))
            }
            _ => match verb >> 8 {
                0xF00 => {
                    return Some(match value {
                        0x09 => node.widget,
                        0x0C => node.pin,
                        0x0D => node.input,
                        0x0E => node.list.len() as u32,
                        0x12 => node.output,
                        _ => 0,
                    })
                }
                0xF01 => return Some(node.select),
                0xF02 => {
                    return Some((0..4).fold(0, |sum, i| {
                        sum | u32::from(node.list.get(value as usize + i).copied().unwrap_or(0)) << (i * 8)
                    }))
                }
                0xF05 => return Some(node.power),
                0xF06 => return Some(node.stream),
                0xF07 => return Some(node.control),
                0xF09 => return Some(node.sense),
                0xF0C => return Some(node.eapd),
                0xF1C => return Some(node.config),
                0x701 if !stuck => node.select = value,
                0x705 => node.power = value | value << 4,
                0x706 => node.stream = value,
                0x707 => node.control = value,
                0x70C => node.eapd = value,
                _ => {}
            },
        }
        Some(0)
    }
}

/// Realtek ALC1220 as found on a mainboard: every output passes a mixer.
fn mainboard() -> Fake {
    let mut f = Fake::default();
    f.add(1, 0, &[]);
    for nid in 2..=5 {
        f.add(nid, 0x41d, &[]).output = amp(0x57, 0x57, 2, false);
    }
    f.add(6, 0x611, &[]);
    f.add(7, 0xf00000, &[]);
    f.add(0x0b, 0x20010b, &[0x18, 0x19, 0x1a, 0x1b, 0x1d, 0x15, 0x16, 0x17]).input = amp(0x17, 0x1f, 5, true);
    for (nid, dac) in [(0x0c, 2), (0x0d, 3), (0x0e, 4), (0x0f, 5)] {
        f.add(nid, 0x20010b, &[dac, 0x0b]).input = amp(0, 0, 0, true);
    }
    f.add(0x12, 0x40040b, &[]).pin = 0x20;
    let sockets = [0x18, 0x19, 0x1a, 0x1b, 0x1d, 0x14, 0x15, 0x16, 0x17, 0x0b];
    for (adc, mixer) in [(8, 0x23u8), (9, 0x22)] {
        f.add(adc, 0x10051b, &[mixer]).input = amp(0x17, 0x3f, 2, true);
        f.add(mixer.into(), 0x20010b, &sockets).input = amp(0, 0, 0, true);
    }
    for (nid, list, pin, config) in [
        (0x14, &[0x0c][..], 0x1001c, 0x01014010),
        (0x15, &[0x0d], 0x34, 0x01011012),
        (0x16, &[0x0e], 0x34, 0x01016011),
        (0x17, &[0x0f], 0x34, 0x40370000),
        (0x18, &[0x0c, 0x0d, 0x0e, 0x0f, 0x26], 0x3734, 0x01a19040),
        (0x19, &[0x0c, 0x0d, 0x0e, 0x0f, 0x26], 0x373c, 0x02a19050),
        (0x1a, &[0x0c, 0x0d, 0x0e, 0x0f, 0x26], 0x3734, 0x0181304f),
        (0x1b, &[0x0c, 0x0d, 0x0e, 0x0f, 0x26], 0x1373c, 0x02214020),
    ] {
        let node = f.add(nid, if list.len() == 1 { 0x40058d } else { 0x40058f }, list);
        (node.pin, node.config, node.output) = (pin, config, amp(0, 0, 0, true));
        node.input = amp(0, 3, 0x27, false);
    }
    let node = f.add(0x1e, 0x400781, &[6]);
    (node.pin, node.config) = (0x10, 0x411111f0);
    f.add(0x25, 0x41d, &[]).output = amp(0x57, 0x57, 2, false);
    f.add(0x26, 0x20010b, &[0x25, 0x0b]).input = amp(0, 0, 0, true);
    f
}

/// Speaker and headphone joined directly to converters.
fn notebook() -> Fake {
    let mut f = Fake::default();
    f.add(1, 0, &[]);
    for nid in [2, 3] {
        f.add(nid, 0x41d, &[]).output = amp(0x57, 0x57, 2, false);
    }
    let node = f.add(0x14, 0x40058d, &[2]);
    (node.pin, node.config, node.output) = (0x10014, 0x90170110, amp(0, 0, 0, true));
    let node = f.add(0x21, 0x40058d, &[2, 3]);
    (node.pin, node.config, node.output) = (0x1001c, 0x0221101f, amp(0, 0, 0, true));
    f
}

fn open(f: &mut Fake) -> Option<Route> {
    build(f, 1, 2..0x30, FORMAT, 1)
}

#[test]
fn a_mainboard_codec_is_heard_through_its_mixers() {
    let mut f = mainboard();
    let route = open(&mut f).unwrap();
    assert_eq!(
        route.sockets().map(|s| (s.pin, s.kind, s.dac)).collect::<Vec<_>>(),
        [(0x14, Kind::Line, 2), (0x1b, Kind::Headphone, 2)]
    );
    assert_eq!(f.heard(0x14), Some((2, 0x57)));
    assert_eq!(f.heard(0x1b), Some((2, 0x57)));
    // Rear and center sockets and the microphones stay as they were.
    for pin in [0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1e] {
        assert_eq!(f.nodes[&pin].control, 0, "{pin:#x}");
    }
    assert_eq!(f.nodes[&0x1b].control, 0xC0, "headphones need the stronger driver");
}

#[test]
fn the_volume_uses_the_steps_of_the_converter() {
    let mut f = mainboard();
    let route = open(&mut f).unwrap();
    assert!(route.has_volume());
    let mut last = 0;
    for level in 1..=100 {
        assert!(route.set_volume(&mut f, level));
        let gain = f.heard(0x14).unwrap().1;
        assert!(gain >= last && gain > 0);
        last = gain;
    }
    assert_eq!(last, 0x57);
    // This converter cannot mute, the lowest step is the quietest it has.
    route.set_volume(&mut f, 0);
    assert_eq!(f.heard(0x14), Some((2, 0)));
}

#[test]
fn volume_sits_where_the_codec_has_it() {
    // Neither converter nor pin has steps, only the input of the mixer.
    let mut f = Fake::default();
    f.add(1, 0, &[]);
    f.add(2, 0x11, &[]);
    f.add(3, 0x20010b, &[9, 2]).input = amp(0x1f, 0x1f, 5, true);
    f.add(9, 0x40000b, &[]).pin = 0x20;
    let node = f.add(4, 0x400101, &[3]);
    (node.pin, node.config) = (0x10, 0x01014010);
    let route = build(&mut f, 1, 2..10, FORMAT, 1).unwrap();
    assert_eq!(f.heard(4).unwrap().0, 2);
    assert!(route.has_volume());
    route.set_volume(&mut f, 50);
    assert!((1..0x1f).contains(&f.nodes[&3].in_amp[&1]));
    assert_eq!(f.nodes[&3].in_amp[&0], 0x80, "the microphone stays out");
    route.set_volume(&mut f, 0);
    assert_eq!(f.nodes[&3].in_amp[&1], 0x80);
}

#[test]
fn headphones_silence_the_speaker_until_they_are_pulled() {
    let mut f = notebook();
    let mut route = open(&mut f).unwrap();
    assert!(f.heard(0x14).is_some() && f.heard(0x21).is_some());
    for plugged in [false, true, true, false] {
        f.nodes.get_mut(&0x21).unwrap().sense = u32::from(plugged) << 31;
        route.follow_headphones(&mut f);
        assert_eq!(f.heard(0x14).is_none(), plugged);
        assert!(f.heard(0x21).is_some());
    }
    // A codec which no longer answers must not silence anything.
    f.dead = true;
    route.follow_headphones(&mut f);
    f.dead = false;
    assert!(f.heard(0x14).is_some());
}

#[test]
fn jack_failed_trigger_skips_the_stale_read() {
    let mut f = notebook();
    f.nodes.get_mut(&0x21).unwrap().pin |= 2;
    let mut route = open(&mut f).unwrap();
    f.nodes.get_mut(&0x21).unwrap().sense = 1 << 31;
    f.fault = Some((0x21, SET_SENSE, Fault::Missing));
    let before = f.sense_reads;
    route.follow_headphones(&mut f);
    assert!(f.fault.is_none());
    assert_eq!(f.sense_reads, before);
    assert!(f.heard(0x14).is_some());
    route.follow_headphones(&mut f);
    assert!(f.heard(0x14).is_none());
}

#[test]
fn jack_each_socket_keeps_its_last_valid_reading() {
    let mut f = notebook();
    f.nodes.insert(0x22, f.nodes[&0x21].clone());
    let mut route = open(&mut f).unwrap();
    for (a, b, missing, muted) in [
        (1u32, 0u32, None, true),
        (0, 0, Some(0x21), true),
        (0, 0, Some(0x22), false),
        (0, 1, Some(0x21), true),
        (0, 0, Some(0x22), true),
        (0, 0, None, false),
    ] {
        f.nodes.get_mut(&0x21).unwrap().sense = a << 31;
        f.nodes.get_mut(&0x22).unwrap().sense = b << 31;
        f.fault = missing.map(|pin| (pin, GET_SENSE, Fault::Missing));
        route.follow_headphones(&mut f);
        assert!(f.fault.is_none());
        assert_eq!(f.heard(0x14).is_none(), muted);
    }
}

#[test]
fn jack_retries_only_the_speaker_that_failed() {
    for fault in [Fault::Missing, Fault::Ignored] {
        let mut f = notebook();
        f.nodes.insert(0x15, f.nodes[&0x14].clone());
        let mut route = open(&mut f).unwrap();
        f.nodes.get_mut(&0x21).unwrap().sense = 1 << 31;
        f.fault = Some((0x14, SET_PIN, fault));
        route.follow_headphones(&mut f);
        assert!(f.heard(0x14).is_some());
        assert!(f.heard(0x15).is_none());
        f.pin_writes.clear();
        route.follow_headphones(&mut f);
        route.follow_headphones(&mut f);
        assert_eq!(f.pin_writes, [0x14]);
        assert!(f.heard(0x14).is_none());
    }
}

#[test]
fn jack_rechecks_a_speaker_after_missing_readback() {
    let mut f = notebook();
    let mut route = open(&mut f).unwrap();
    f.nodes.get_mut(&0x21).unwrap().sense = 1 << 31;
    f.fault = Some((0x14, GET_PIN, Fault::Missing));
    f.pin_writes.clear();
    route.follow_headphones(&mut f);
    assert!(f.fault.is_none());
    route.follow_headphones(&mut f);
    route.follow_headphones(&mut f);
    assert_eq!(f.pin_writes, [0x14, 0x14]);
}

#[test]
fn jack_unplug_after_a_lost_mute_reply_restores_sound() {
    let mut f = notebook();
    let mut route = open(&mut f).unwrap();
    f.nodes.get_mut(&0x21).unwrap().sense = 1 << 31;
    f.fault = Some((0x14, SET_PIN, Fault::LostReply));
    route.follow_headphones(&mut f);
    assert!(f.heard(0x14).is_none());
    f.nodes.get_mut(&0x21).unwrap().sense = 0;
    route.follow_headphones(&mut f);
    assert!(f.heard(0x14).is_some());
}

#[test]
fn a_socket_without_detection_never_mutes() {
    let mut f = notebook();
    let node = f.nodes.get_mut(&0x21).unwrap();
    node.config |= 0x100;
    node.sense = 1 << 31;
    let mut route = open(&mut f).unwrap();
    route.follow_headphones(&mut f);
    assert!(f.heard(0x14).is_some());
}

#[test]
fn display_audio_is_no_sound_card() {
    let mut f = Fake::default();
    f.add(1, 0, &[]);
    for (dac, pin) in [(4, 5), (6, 7)] {
        f.add(dac, 0x6611, &[]);
        let node = f.add(pin, 0x407381, &[dac as u8]);
        (node.pin, node.config) = (0x94, 0x185600f0);
    }
    assert!(open(&mut f).is_none());
    assert!(f.nodes.values().all(|node| node.control == 0));
}

#[test]
fn loops_and_faulty_selectors_end_without_a_route() {
    let mut f = Fake::default();
    f.add(1, 0, &[]);
    let ring: Vec<u8> = (2..18).collect();
    for nid in 2..18 {
        f.add(nid, 0x200101, &ring);
    }
    let node = f.add(20, 0x400101, &ring);
    (node.pin, node.config) = (0x10, 0x01014010);
    assert!(open(&mut f).is_none());

    let mut f = notebook();
    f.stuck = Some(0x21);
    let route = open(&mut f).unwrap();
    assert_eq!(route.sockets().map(|s| s.pin).collect::<Vec<_>>(), [0x14]);
    assert_eq!(f.nodes[&0x21].control, 0);
}

fn record(f: &mut Fake) -> Option<hda_mic::Microphones> {
    let mut found = hda_mic::find(f, 1, 2..0x30)?;
    assert!(f.recorded().is_none(), "nothing records before it is asked to");
    found.start(f, 1, FORMAT, 2)?;
    Some(found)
}

#[test]
fn the_plugged_microphone_is_recorded_through_the_mixer() {
    for (plugged, pin, gain) in [(None, 0x18, 0x17 + 2), (Some(0x19), 0x19, 0x17 + 2), (Some(0x1a), 0x1a, 0x17)] {
        let mut f = mainboard();
        if let Some(pin) = plugged {
            f.nodes.get_mut(&pin).unwrap().sense = 1 << 31;
        }
        let microphone = record(&mut f).unwrap();
        assert_eq!(f.recorded(), Some((pin, gain)));
        // Supply voltage for a microphone, none for a line input
        assert_eq!(f.nodes[&pin].control, if pin == 0x1a { 0x20 } else { 0x24 });
        microphone.stop(&mut f);
        assert!(f.recorded().is_none());
        assert_eq!(f.nodes[&pin].control, 0);
    }
}

#[test]
fn recording_leaves_the_playback_alone() {
    let mut f = mainboard();
    open(&mut f).unwrap();
    record(&mut f).unwrap();
    assert_eq!(f.heard(0x14), Some((2, 0x57)));
    assert_eq!(f.heard(0x1b), Some((2, 0x57)));
}

#[test]
fn a_notebook_uses_its_own_microphone_until_a_headset_is_plugged() {
    let mut f = notebook();
    f.add(8, 0x10051b, &[0x23]).input = amp(0x17, 0x3f, 2, true);
    // A selector, and one that refuses would record something else.
    f.add(0x23, 0x300101, &[0x18, 0x21, 0x12]);
    let node = f.add(0x12, 0x40040b, &[]);
    (node.pin, node.config, node.input) = (0x20, 0x90a60140, amp(0, 3, 0x27, false));
    let node = f.add(0x18, 0x40048b, &[]);
    (node.pin, node.config, node.input) = (0x3724, 0x04a11030, amp(0, 3, 0x27, false));
    let mut microphone = record(&mut f).unwrap();
    assert_eq!(f.recorded(), Some((0x12, 0x17)), "no boost for a digital microphone");
    microphone.stop(&mut f);
    f.nodes.get_mut(&0x18).unwrap().sense = 1 << 31;
    microphone.start(&mut f, 1, FORMAT, 2).unwrap();
    assert_eq!(f.recorded().unwrap().0, 0x18);
    microphone.stop(&mut f);
    f.nodes.get_mut(&0x18).unwrap().sense = 0;
    f.stuck = Some(0x23);
    assert!(microphone.start(&mut f, 1, FORMAT, 2).is_none());
    assert!(f.recorded().is_none() && f.nodes[&0x18].control == 0);
}

#[test]
fn the_recording_level_survives_a_restart() {
    let mut f = mainboard();
    let mut microphone = record(&mut f).unwrap();
    assert_eq!(microphone.level(&mut f, None), Some(37));
    for level in 0..=100 {
        let read = microphone.level(&mut f, Some(level)).unwrap();
        assert!(read.abs_diff(level) <= 1 && (read == 0) == (level == 0));
    }
    microphone.level(&mut f, Some(0)).unwrap();
    microphone.stop(&mut f);
    microphone.start(&mut f, 1, FORMAT, 2).unwrap();
    assert!(f.recorded().is_none(), "silent stays silent");
    assert_eq!(microphone.level(&mut f, None), Some(0));
}

#[test]
fn no_microphone_and_no_answer() {
    assert!(hda_mic::find(&mut notebook(), 1, 2..0x30).is_none());
    let mut f = mainboard();
    f.dead = true;
    assert!(hda_mic::find(&mut f, 1, 2..0x30).is_none());
}
