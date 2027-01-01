// SPDX-License-Identifier: MIT
//! Touchpads on the PS/2 port that tell where the fingers are. Each kind has a
//! file of its own, the meaning of the fingers is in touch.rs.

#[path = "alps_ps2.rs"]
pub(crate) mod alps;
#[path = "elan_ps2.rs"]
pub(crate) mod elan;
#[path = "synaptics.rs"]
pub(crate) mod synaptics;
#[path = "touch.rs"]
pub(crate) mod touch;

/// The commands of a PS/2 device, each with its acknowledgement.
pub(crate) trait Port {
    fn send(&mut self, byte: u8) -> Option<()>;
    fn reply(&mut self) -> Option<u8>;
    /// Back to the simple mouse, whatever was set before
    fn reset(&mut self) -> Option<()> {
        None
    }
    fn replies(&mut self) -> Option<[u8; 3]> {
        Some([self.reply()?, self.reply()?, self.reply()?])
    }
}

/// What the two questions of `synaptics::ask` have brought.
pub(crate) type Answers = [Option<[u8; 3]>; 2];

#[derive(Clone, Copy, Debug)]
pub(crate) enum Pad {
    Synaptics(synaptics::Pad),
    Elan(elan::Pad),
    Alps(alps::Pad),
}

/// Switches a touchpad over whose answers are known. After None the caller has
/// to restore the defaults. Reporting is still off afterwards.
pub(crate) fn begin(port: &mut impl Port, answers: Answers, computer: Option<(&[u8], &[u8])>) -> Option<Pad> {
    if let Some(version) = answers[0].and_then(synaptics::version) {
        return synaptics::begin(port, version).map(Pad::Synaptics);
    }
    let answer = answers[1]?;
    if alps::possible(answer) {
        let pad = alps::begin(port);
        if pad.is_err() {
            let _ = port.reset();
        }
        return pad.ok().flatten().map(Pad::Alps);
    }
    if !elan::knocked(answer) {
        return None;
    }
    let version = elan::version(port)?;
    let pad = elan::begin(port, version, computer);
    if pad.is_none() {
        // Its registers keep their values when a mouse gets its defaults.
        let _ = port.reset();
    }
    pad.map(Pad::Elan)
}

/// Turns the bytes of such a touchpad into events.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Decoder {
    Synaptics(synaptics::Stream, synaptics::Fingers),
    Elan(elan::Decoder),
    Alps(alps::Decoder),
}
impl Decoder {
    pub fn new(pad: Pad) -> Self {
        match pad {
            Pad::Synaptics(p) => Self::Synaptics(Default::default(), synaptics::Fingers::new(p)),
            Pad::Elan(p) => Self::Elan(elan::Decoder::new(p)),
            Pad::Alps(p) => Self::Alps(alps::Decoder::new(p)),
        }
    }
    /// True after a whole packet
    pub fn push(&mut self, byte: u8, now: u32, screen: (u32, u32), event: impl FnMut(touch::Event)) -> bool {
        match self {
            Self::Synaptics(stream, fingers) => {
                let packet = stream.push(byte);
                if let Some(packet) = packet {
                    fingers.packet(packet, now, screen, event);
                }
                packet.is_some()
            }
            Self::Elan(decoder) => decoder.push(byte, now, screen, event),
            Self::Alps(decoder) => decoder.push(byte, now, screen, event),
        }
    }
    /// It has left its mode and is a mouse again.
    pub fn lost(&self) -> bool {
        match self {
            Self::Synaptics(stream, _) => stream.lost(),
            Self::Elan(decoder) => decoder.lost(),
            Self::Alps(decoder) => decoder.lost(),
        }
    }
    pub fn drop_partial(&mut self) {
        match self {
            Self::Synaptics(stream, _) => stream.drop_partial(),
            Self::Elan(decoder) => decoder.drop_partial(),
            Self::Alps(decoder) => decoder.drop_partial(),
        }
    }
}
