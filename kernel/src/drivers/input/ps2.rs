//! Bounded i8042 boot probe for the shared PS/2 controller.

#[path = "../../../../drivers/input/ps2_pads.rs"]
pub(crate) mod pads;
use pads::synaptics;

const POLL_LIMIT: usize = 100_000;
const RESET_TIMEOUT_MS: u64 = 1000;
// Keep the reset bounded even if the boot clock has stopped.
const RESET_POLL_LIMIT: usize = 4_000_000;
const IRQ_KEYBOARD: u8 = 1;
const IRQ_MOUSE: u8 = 2;
const CLOCK_KEYBOARD_DISABLED: u8 = 0x10;
const CLOCK_MOUSE_DISABLED: u8 = 0x20;
const TRANSLATE: u8 = 0x40;

pub(crate) trait Io {
    fn status(&mut self) -> u8;
    fn read_data(&mut self) -> u8;
    fn write_command(&mut self, byte: u8);
    fn write_data(&mut self, byte: u8);
    fn millis(&self) -> u64 {
        0
    }
    fn config_read_delay(&mut self) {}
    /// Maker and model of the computer
    fn computer(&self) -> Option<(&'static [u8], &'static [u8])> {
        None
    }
    /// The touchpad has been reset and is silent on this port. Tries to start it
    /// on the SMBus, see `synaptics::on_smbus`. False leaves it to this port.
    fn start_on_smbus(&mut self, _clickpad: bool, _stick_buttons: bool) -> bool {
        false
    }
}

pub(crate) struct Devices {
    pub keyboard: bool,
    pub mouse: Option<u8>,
    /// The mouse is a touchpad that tells where the fingers are.
    pub pad: Option<pads::Pad>,
    /// What the mouse says to the questions of touchpads
    pub answers: pads::Answers,
}

#[derive(Default)]
struct Pointer {
    id: u8,
    pad: Option<pads::Pad>,
    answers: pads::Answers,
}
impl Devices {
    fn new(keyboard: bool, pointer: Option<Pointer>) -> Self {
        let mouse = pointer.as_ref().map(|p| p.id);
        let Pointer { pad, answers, .. } = pointer.unwrap_or_default();
        Self { keyboard, mouse, pad, answers }
    }
}

struct Aux<'c, 'a, T>(&'c mut Controller<'a, T>);
impl<T: Io> pads::Port for Aux<'_, '_, T> {
    fn send(&mut self, byte: u8) -> Option<()> {
        self.0.device_command(true, byte)
    }
    fn reply(&mut self) -> Option<u8> {
        self.0.receive(true, |_| true)
    }
    fn reset(&mut self) -> Option<()> {
        self.0.device_command(true, 0xff)?;
        self.0.receive_late(true, |byte| matches!(byte, 0xaa | 0xfc)).filter(|byte| *byte == 0xaa)?;
        // Then follows the kind of the device, 0 for a mouse.
        self.0.receive(true, |_| true).map(|_| ())
    }
}

struct Controller<'a, T> {
    io: &'a mut T,
}

impl<T: Io> Controller<'_, T> {
    fn wait_input(&mut self) -> Option<()> {
        for _ in 0..POLL_LIMIT {
            let status = self.io.status();
            if status == 0xff {
                return None;
            }
            if status & 2 == 0 {
                return Some(());
            }
            core::hint::spin_loop();
        }
        None
    }

    fn command(&mut self, byte: u8) -> Option<()> {
        self.wait_input()?;
        self.io.write_command(byte);
        self.wait_input()
    }

    fn data(&mut self, byte: u8) -> Option<()> {
        self.wait_input()?;
        self.io.write_data(byte);
        self.wait_input()
    }

    fn drain(&mut self) -> Option<()> {
        for _ in 0..64 {
            let status = self.io.status();
            if status == 0xff {
                return None;
            }
            if status & 1 == 0 {
                return Some(());
            }
            self.io.read_data();
        }
        None
    }

    // Discard corrupted bytes and replies from the other port, while keeping
    // a single polling budget even if that port continually produces data.
    fn receive(&mut self, aux: bool, accept: impl Fn(u8) -> bool) -> Option<u8> {
        for _ in 0..POLL_LIMIT {
            let status = self.io.status();
            if status == 0xff {
                return None;
            }
            if status & 1 != 0 {
                let byte = self.io.read_data();
                if status & 0xc0 == 0 && (status & 0x20 != 0) == aux && accept(byte) {
                    return Some(byte);
                }
            }
            core::hint::spin_loop();
        }
        None
    }

    fn read_config(&mut self) -> Option<u8> {
        self.command(0x20)?;
        self.receive(false, |_| true)
    }

    /// Require consecutive equal command-byte replies. The caller must
    /// inhibit both ports, or stop keyboard scanning with AUX inhibited.
    fn read_stable_config(&mut self) -> Option<u8> {
        let mut previous = self.read_config()?;
        for _ in 1..10 {
            self.io.config_read_delay();
            let current = self.read_config()?;
            if current == previous {
                return Some(current);
            }
            previous = current;
        }
        None
    }

    /// Reset completion can take much longer than a normal command reply.
    fn receive_reset_reply(&mut self, accept: impl Fn(u8) -> bool) -> Option<u8> {
        self.receive_late(false, accept)
    }

    fn receive_late(&mut self, aux: bool, accept: impl Fn(u8) -> bool) -> Option<u8> {
        let start = self.io.millis();
        for _ in 0..RESET_POLL_LIMIT {
            if self.io.millis().wrapping_sub(start) >= RESET_TIMEOUT_MS {
                return None;
            }
            let status = self.io.status();
            if status == 0xff {
                return None;
            }
            if status & 1 != 0 {
                let byte = self.io.read_data();
                if status & 0xc0 == 0 && (status & 0x20 != 0) == aux && accept(byte) {
                    return Some(byte);
                }
            }
            core::hint::spin_loop();
        }
        None
    }

    fn reset_keyboard(
        &mut self,
        stage: &mut impl FnMut(&'static &'static str),
    ) -> Option<()> {
        stage(&"PS/2 keyboard reset");
        for _ in 0..3 {
            if self.data(0xff).is_none() {
                stage(&"PS/2 keyboard reset command failed");
                return None;
            }
            match self.receive_reset_reply(|byte| matches!(byte, 0xfa | 0xfe | 0xfc | 0xfd)) {
                Some(0xfa) => {
                    stage(&"PS/2 keyboard reset acknowledged");
                    return match self.receive_reset_reply(|byte| {
                        matches!(byte, 0xaa | 0xfc | 0xfd | 0x00 | 0xff)
                    }) {
                        Some(0xaa) => {
                            stage(&"PS/2 keyboard BAT passed");
                            Some(())
                        }
                        Some(_) => {
                            stage(&"PS/2 keyboard BAT failed");
                            None
                        }
                        None => {
                            stage(&"PS/2 keyboard BAT timed out");
                            None
                        }
                    };
                }
                Some(0xfe) => continue,
                Some(_) => {
                    // FC/FD indicate keyboard errors. They cannot establish
                    // that an embedded controller safely ignored the reset.
                    stage(&"PS/2 keyboard reset rejected");
                    return None;
                }
                None => {
                    stage(&"PS/2 keyboard reset ACK timed out");
                    return None;
                }
            }
        }
        stage(&"PS/2 keyboard reset resend limit reached");
        None
    }

    fn write_config(&mut self, config: u8) -> Option<()> {
        self.command(0x60)?;
        self.data(config)
    }

    fn device_command(&mut self, aux: bool, byte: u8) -> Option<()> {
        self.command_ack(aux, byte).filter(|ack| *ack).map(|_| ())
    }

    // Distinguish an explicit refusal from a lost reply: after a lost ACK
    // to a parameterized command the keyboard may still expect its argument.
    fn command_ack(&mut self, aux: bool, byte: u8) -> Option<bool> {
        for _ in 0..3 {
            if aux {
                self.command(0xd4)?;
            }
            self.data(byte)?;
            match self.receive(aux, |reply| matches!(reply, 0xfa | 0xfe | 0xfc | 0xfd))? {
                0xfa => return Some(true),
                0xfe => continue,
                _ => return Some(false),
            }
        }
        None
    }

    // A rejected optional command can be skipped. A failed parameter or
    // missing ACK requires recovery before another command may be sent.
    fn optional_keyboard_setting(&mut self, command: u8, value: u8) -> Option<bool> {
        if !self.command_ack(false, command)? {
            return Some(false);
        }
        self.device_command(false, value)?;
        Some(true)
    }

    fn prepare_firmware_keyboard(
        &mut self,
        stage: &mut impl FnMut(&'static &'static str),
        mouse: bool,
    ) -> Option<()> {
        stage(&"PS/2 firmware keyboard handoff");
        self.command(0xad)?;
        self.command(0xa7)?;
        self.drain()?;
        let config = (self.read_stable_config()? & !IRQ_MOUSE)
            | if mouse { IRQ_MOUSE } else { 0 }
            | IRQ_KEYBOARD
            | CLOCK_KEYBOARD_DISABLED
            | CLOCK_MOUSE_DISABLED
            | TRANSLATE;
        self.write_config(config)?;
        let mask = IRQ_KEYBOARD | IRQ_MOUSE | CLOCK_KEYBOARD_DISABLED | CLOCK_MOUSE_DISABLED | TRANSLATE;
        if self.read_stable_config()? & mask != config & mask {
            return None;
        }
        // Release both the configuration latch and the physical port.
        // Some ECs keep the two controls separate even when commands ACK.
        self.write_config(config & !CLOCK_KEYBOARD_DISABLED)?;
        self.command(0xae)
    }

    fn probe_mouse(&mut self, stage: &mut impl FnMut(&'static &'static str)) -> Option<Pointer> {
        stage(&"PS/2 auxiliary port");
        self.command(0xa8)?;
        if self.read_config()? & CLOCK_MOUSE_DISABLED != 0 {
            return None;
        }
        stage(&"PS/2 mouse defaults");
        // Some embedded controllers only implement basic relative reporting.
        // Never require IntelliMouse negotiation to enable a pointing stick.
        if self.device_command(true, 0xf6).is_none() {
            self.device_command(true, 0xf4)?;
            return Some(Pointer::default());
        }
        let mut answers = [None; 2];
        if cfg!(feature = "ps2-synaptics") {
            stage(&"PS/2 touchpad");
            answers = synaptics::ask(&mut Aux(self));
            if cfg!(feature = "smbus-touchpad") && self.go_to_smbus(answers) {
                // It says nothing here any more. The port stays on for it.
                return Some(Pointer { id: 0, pad: None, answers });
            }
            let computer = self.io.computer();
            let pad = pads::begin(&mut Aux(self), answers, computer);
            if pad.is_some() {
                if self.device_command(true, 0xf4).is_some() {
                    return Some(Pointer { id: 0, pad, answers });
                }
                // Its packets are not those of a mouse until it is reset.
                let _ = pads::Port::reset(&mut Aux(self));
            }
            // The questions have changed the resolution, at least. A mouse that
            // refuses this still moves.
            let _ = self.device_command(true, 0xf6);
        }
        let id = match self.identify_mouse(stage) {
            Some(id) => id,
            None => {
                // F6 alone does not guarantee a return to 3-byte packets.
                self.device_command(true, 0xf6)?;
                self.mouse_id()?
            }
        };
        stage(&"PS/2 mouse reporting");
        self.device_command(true, 0xf4)?;
        Some(Pointer { id, pad: None, answers })
    }

    fn go_to_smbus(&mut self, answers: pads::Answers) -> bool {
        let Some(version) = answers[0].and_then(synaptics::version) else { return false };
        let Some((clickpad, stick)) = synaptics::on_smbus(&mut Aux(self), version) else { return false };
        let ready = pads::Port::reset(&mut Aux(self)).is_some() && self.device_command(true, 0xf5).is_some();
        if ready && self.io.start_on_smbus(clickpad, stick) {
            return true;
        }
        // Back to this port, and to a mouse
        let _ = pads::Port::reset(&mut Aux(self));
        false
    }

    fn identify_mouse(&mut self, stage: &mut impl FnMut(&'static &'static str)) -> Option<u8> {
        stage(&"PS/2 mouse identification");
        for rate in [200, 100, 80] {
            self.device_command(true, 0xf3)?;
            self.device_command(true, rate)?;
        }
        self.mouse_id()
    }

    fn mouse_id(&mut self) -> Option<u8> {
        self.device_command(true, 0xf2)?;
        let id = self.receive(true, |_| true)?;
        if !matches!(id, 0 | 3 | 4) {
            return None;
        }
        Some(id)
    }

    fn probe_keyboard(&mut self, stage: &mut impl FnMut(&'static &'static str)) -> Option<()> {
        stage(&"PS/2 keyboard port");
        self.command(0xae)?;
        stage(&"PS/2 keyboard scan set");
        // A firmware keyboard may reject Set Defaults and Disable Scanning.
        // Keep its scan set in that case, but still request reporting.
        let stopped = self.device_command(false, 0xf5).is_some();
        // F5 restores the keyboard's default set 2. Some laptop controllers
        // reject explicit scan-set selection, but still accept F4.
        if stopped && self.device_command(false, 0xf0).is_some() {
            let _ = self.device_command(false, 2);
        }
        stage(&"PS/2 keyboard reporting");
        self.device_command(false, 0xf4)
    }
}

/// Called once with both legacy interrupt lines masked. Keep the other port
/// inhibited while probing each device so replies cannot masquerade as
/// keyboard scancodes or controller configuration.
pub(crate) fn probe(
    io: &mut impl Io,
    mut stage: impl FnMut(&'static &'static str),
) -> Option<Devices> {
    let mut controller = Controller { io };
    controller.command(0xad)?;
    controller.command(0xa7)?;
    controller.drain()?;
    let config = (controller.read_config()? & !(IRQ_KEYBOARD | IRQ_MOUSE))
        | CLOCK_KEYBOARD_DISABLED
        | CLOCK_MOUSE_DISABLED
        | TRANSLATE;
    controller.write_config(config)?;

    let mouse = controller.probe_mouse(&mut stage);
    controller.command(0xa7)?;
    controller.drain()?;
    let keyboard = controller.probe_keyboard(&mut stage).is_some();
    controller.command(0xad)?;
    controller.drain()?;

    stage(&"PS/2 controller interrupt configuration");
    let mut final_config = config;
    if keyboard {
        final_config = (final_config & !CLOCK_KEYBOARD_DISABLED) | IRQ_KEYBOARD;
    }
    if mouse.is_some() {
        final_config = (final_config & !CLOCK_MOUSE_DISABLED) | IRQ_MOUSE;
    }
    controller.write_config(final_config)?;
    // Some ECs latch port inhibition separately from the configuration
    // byte. The last AD/A7 commands must have matching explicit enables.
    if keyboard {
        controller.command(0xae)?;
    }
    if mouse.is_some() {
        controller.command(0xa8)?;
    }
    Some(Devices::new(keyboard, mouse))
}

/// A keyboard whose controller has no mouse port according to the firmware.
/// Embedded controllers of notebooks need not expect commands for a port that
/// they lack, nor the commands that switch the ports. So this uses only the
/// configuration byte and the usual start of a keyboard.
/// The caller must mask IRQ1. After None it may try the other ways.
pub(crate) fn probe_keyboard_port(
    io: &mut impl Io,
    mut stage: impl FnMut(&'static &'static str),
) -> Option<Devices> {
    let mut controller = Controller { io };
    stage(&"PS/2 keyboard port only");
    controller.drain()?;
    let config = controller.read_stable_config()? | TRANSLATE;
    controller.write_config((config | CLOCK_KEYBOARD_DISABLED) & !IRQ_KEYBOARD)?;
    controller.drain()?;
    controller.write_config((config | IRQ_KEYBOARD) & !CLOCK_KEYBOARD_DISABLED)?;
    // Keyboards name themselves with two bytes. Some say nothing.
    if controller.command_ack(false, 0xf2)? {
        for _ in 0..2 {
            controller.receive(false, |_| true);
        }
    }
    controller.command_ack(false, 0xf5)?;
    controller.optional_keyboard_setting(0xed, 0)?;
    controller.optional_keyboard_setting(0xf3, 0)?;
    controller.device_command(false, 0xf4)?;
    Some(Devices::new(true, None))
}

/// Reset a firmware-enumerated AT keyboard. A successful BAT restores the
/// standard keyboard defaults, including scan-code set 2. Controller
/// translation lets the existing decoder consume set 1.
/// The caller must mask both legacy IRQs before invoking this probe. Keep AUX
/// inhibited throughout, and finish with F4 so an EC that loses its scanning
/// state when inhibited cannot be left with reporting disabled.
pub(crate) fn probe_firmware_keyboard(
    io: &mut impl Io,
    mut stage: impl FnMut(&'static &'static str),
) -> Option<Devices> {
    let mut controller = Controller { io };
    controller.prepare_firmware_keyboard(&mut stage, false)?;
    controller.reset_keyboard(&mut stage)?;
    stage(&"PS/2 firmware keyboard reporting");
    controller.device_command(false, 0xf4)?;
    Some(Devices::new(true, None))
}

/// Translated firmware AT keyboard initialization using the Linux laptop
/// command sequence. Both IRQ lines must remain masked during the probe.
pub(crate) fn probe_translated_keyboard(
    io: &mut impl Io,
    mut stage: impl FnMut(&'static &'static str),
) -> Option<Devices> {
    let mut controller = Controller { io };
    controller.command(0xad)?;
    controller.command(0xa7)?;
    controller.drain()?;
    let firmware_config = match controller.read_stable_config() {
        Some(config) => config,
        None => {
            stage(&"PS/2 controller unstable firmware config");
            return None;
        }
    };
    stage(if firmware_config & TRANSLATE != 0 {
        &"PS/2 controller firmware translation on"
    } else {
        &"PS/2 controller firmware translation off"
    });
    let config = (firmware_config & !(IRQ_KEYBOARD | IRQ_MOUSE))
        | CLOCK_KEYBOARD_DISABLED
        | CLOCK_MOUSE_DISABLED
        | TRANSLATE;
    controller.write_config(config)?;
    // Probe AUX first, as Linux does. During keyboard exchanges keep AUX
    // inhibited. Restore any responding mouse after keyboard activation.
    let mouse = controller.probe_mouse(&mut stage);
    controller.prepare_firmware_keyboard(&mut stage, mouse.is_some())?;
    let keyboard = controller.init_translated_keyboard(&mut stage, mouse.is_some()).is_some();
    if !keyboard {
        controller.command(0xad)?;
        controller.drain()?;
        controller.write_config(config | if mouse.is_some() { IRQ_MOUSE } else { 0 })?;
    }
    if mouse.is_some() {
        controller.command(0xa8)?;
    }
    Some(Devices::new(keyboard, mouse))
}

impl<T: Io> Controller<'_, T> {
    fn init_translated_keyboard(
        &mut self,
        stage: &mut impl FnMut(&'static &'static str),
        mouse: bool,
    ) -> Option<()> {
        stage(&"PS/2 keyboard translated initialization");
        // F5 deactivates reporting and restores defaults. An explicit
        // rejection allows a compatibility attempt, but a missing ACK can
        // still arrive and be mistaken for the reply to a later command.
        let deactivated = self.command_ack(false, 0xf5);
        if deactivated == Some(true) {
            // With scanning stopped and AUX inhibited a command-byte reply
            // cannot be mistaken for a new scan code.
            let mask = IRQ_KEYBOARD | CLOCK_KEYBOARD_DISABLED | TRANSLATE;
            if self.read_stable_config()? & mask != IRQ_KEYBOARD | TRANSLATE {
                stage(&"PS/2 keyboard active config rejected");
                return None;
            }
            stage(&"PS/2 keyboard active config verified");
        } else {
            stage(&"PS/2 keyboard deactivate failed");
        }
        // Some notebook ECs ACK F5 without restoring the default set.
        // Explicitly select set 2 while scanning is stopped, which is the
        // input set expected by the controller's set 1 translation.
        let scan_set = if deactivated == Some(true) {
            let result = self.optional_keyboard_setting(0xf0, 2);
            stage(match result {
                Some(true) => &"PS/2 scan set 2 acknowledged",
                Some(false) => &"PS/2 scan set command rejected",
                None => &"PS/2 scan set selection failed",
            });
            result
        } else {
            deactivated
        };
        if scan_set.is_some() {
            let settings = match self.optional_keyboard_setting(0xed, 0) {
                Some(true) => self.optional_keyboard_setting(0xf3, 0),
                other => other,
            };
            if let Some(configured) = settings {
                if !configured {
                    stage(&"PS/2 keyboard optional setting rejected");
                }
                stage(&"PS/2 firmware keyboard reporting");
                if self.device_command(false, 0xf4).is_some() {
                    stage(&"PS/2 keyboard translated initialization passed");
                    return Some(());
                }
            }
        }
        // A lost command or parameter ACK may leave a parameter outstanding.
        // Never issue F4 into that uncertain state. Recover by requiring a BAT.
        stage(&"PS/2 keyboard translated initialization failed, resetting");
        self.prepare_firmware_keyboard(stage, mouse)?;
        self.reset_keyboard(stage)?;
        stage(&"PS/2 firmware keyboard reporting");
        self.device_command(false, 0xf4)
    }
}

/// A missing FADT bit is weaker evidence than a device enumerated by
/// firmware. The explicit boot opt-out still prohibits any port access.
pub(crate) fn should_probe(disabled: bool, absent: bool, uefi: bool, aml: bool, requested: bool) -> bool {
    !disabled && (!absent || uefi || aml || requested)
}

/// `described`: the tables name a keyboard port alone. Whoever asks for the
/// handover by the firmware at the start gets that way instead, in case the
/// tables keep silent about a mouse port.
pub(crate) fn keyboard_port_first(described: bool, requested: bool) -> bool {
    described && !requested
}

/// Observe both edges of translated Space before touching the controller.
/// Ignore command replies, stale releases, AUX data and corrupted bytes.
pub(crate) fn space_probe(io: &mut impl Io) -> bool {
    let start = io.millis();
    let mut pressed = false;
    for _ in 0..50_000 {
        let status = io.status();
        if status == 0xff || io.millis().wrapping_sub(start) >= 2000 {
            break;
        }
        if status & 1 != 0 {
            let byte = io.read_data();
            if status & 0xe0 == 0 {
                if pressed && byte == 0xb9 {
                    return true;
                }
                pressed = byte == 0x39;
            } else {
                pressed = false;
            }
        }
        io.config_read_delay();
    }
    false
}
