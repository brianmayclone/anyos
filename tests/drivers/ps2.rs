//! Run from the repository root with rustc --edition 2021 --test, also with
//! --cfg 'feature="ps2-synaptics"', and with "smbus-touchpad" on top of that.
#[path = "../../kernel/src/drivers/input/ps2.rs"]
mod ps2;

use std::collections::VecDeque;

// Model the shared i8042 data register, its two clocks, and device replies.
// Start from firmware that has disabled both clocks and interrupts, with the
// keyboard no longer scanning and its scan-code set left at 1.
struct Controller {
    config: u8,
    config_samples: VecDeque<u8>,
    config_read_delays: usize,
    // On some ECs a configuration write alone cannot release either latch.
    keyboard_inhibited: bool,
    aux_inhibited: bool,
    output: VecDeque<(bool, u8)>,
    next_config: bool,
    next_aux: bool,
    keyboard_present: bool,
    mouse_present: bool,
    aux_port_present: bool,
    scanning: bool,
    scan_set: u8,
    preserve_set_on_f5: bool,
    next_scan_set: bool,
    next_sample_rate: bool,
    keyboard_resend: bool,
    stray_aux_ack: bool,
    basic_only: bool,
    reject_scan_set: bool,
    lose_scan_set_parameter_ack: bool,
    stuck: bool,
    disconnected: bool,
    polls: usize,
    inhibit_stops_scanning: bool,
    fail_keyboard_enable: Option<usize>,
    fail_aux_enable: Option<usize>,
    keyboard_enables: usize,
    aux_enables: usize,
    keyboard_commands: Vec<u8>,
    lose_clock_after_disable: bool,
    independent_latch: bool,
    ignore_config_write: bool,
    reset_reply: u8,
    bat_reply: Option<u8>,
    bat_delay: usize,
    pending_bat: Option<(usize, u8)>,
    next_keyboard_setting: bool,
    reject_leds: bool,
    reject_setting_parameter: bool,
    fail_enable_reporting_once: bool,
    lose_deactivate_ack: bool,
    touchpad: Option<Touchpad>,
    knocks: Vec<u8>,
    next_resolution: bool,
    mouse_id: u8,
    /// The mouse says nothing any more after so many commands.
    mouse_commands: Option<usize>,
    refuses_questions: bool,
    /// Any command for a port silences the keys for good, yet all is answered.
    one_port: bool,
    silenced: bool,
}

#[derive(Default)]
struct Touchpad {
    answers: std::collections::HashMap<u8, [u8; 3]>,
    silent_after: Option<u8>,
    mode: u8,
    stick: bool,
    reporting: bool,
    resets: usize,
    /// How the SMBus answers, and what it was told
    smbus: bool,
    told: Vec<(bool, bool)>,
}

impl Controller {
    fn new() -> Self {
        Self {
            config: 0x34,
            config_samples: VecDeque::new(),
            config_read_delays: 0,
            keyboard_inhibited: true,
            aux_inhibited: true,
            output: VecDeque::from([(false, 0x1e), (true, 0x08)]),
            next_config: false,
            next_aux: false,
            keyboard_present: true,
            mouse_present: true,
            aux_port_present: true,
            scanning: false,
            scan_set: 1,
            preserve_set_on_f5: false,
            next_scan_set: false,
            next_sample_rate: false,
            keyboard_resend: false,
            stray_aux_ack: false,
            basic_only: false,
            reject_scan_set: false,
            lose_scan_set_parameter_ack: false,
            stuck: false,
            disconnected: false,
            polls: 0,
            inhibit_stops_scanning: false,
            fail_keyboard_enable: None,
            fail_aux_enable: None,
            keyboard_enables: 0,
            aux_enables: 0,
            keyboard_commands: Vec::new(),
            lose_clock_after_disable: false,
            independent_latch: false,
            ignore_config_write: false,
            reset_reply: 0xfa,
            bat_reply: Some(0xaa),
            bat_delay: 0,
            pending_bat: None,
            next_keyboard_setting: false,
            reject_leds: false,
            reject_setting_parameter: false,
            fail_enable_reporting_once: false,
            lose_deactivate_ack: false,
            touchpad: None,
            knocks: Vec::new(),
            next_resolution: false,
            mouse_id: 3,
            mouse_commands: None,
            refuses_questions: false,
            one_port: false,
            silenced: false,
        }
    }

    /// Four arguments of "set resolution" in a row
    fn knock(&mut self) -> Option<u8> {
        let all = std::mem::take(&mut self.knocks);
        (all.len() == 4).then(|| all.iter().fold(0, |v, b| v << 2 | b))
    }

    fn probe(&mut self) -> Option<ps2::Devices> {
        ps2::probe(self, |_| {})
    }
}

impl ps2::Io for Controller {
    fn millis(&self) -> u64 {
        (self.polls / 100) as u64
    }

    fn config_read_delay(&mut self) {
        self.config_read_delays += 1;
    }

    fn start_on_smbus(&mut self, clickpad: bool, stick: bool) -> bool {
        assert!(cfg!(feature = "smbus-touchpad") && self.output.is_empty());
        let pad = self.touchpad.as_mut().unwrap();
        assert!(pad.resets == 1 && pad.mode == 0 && !pad.reporting, "reset and silent");
        pad.told.push((clickpad, stick));
        pad.smbus
    }

    fn status(&mut self) -> u8 {
        self.polls += 1;
        assert!(self.polls < 1_000_000, "unbounded controller polling");
        if self.disconnected {
            return 0xff;
        }
        if self.stuck {
            return 2;
        }
        if let Some((due, reply)) = self.pending_bat {
            if self.polls >= due {
                self.pending_bat = None;
                self.output.push_back((false, reply));
            }
        }
        match self.output.front() {
            Some((true, _)) => 0x21,
            Some((false, _)) => 1,
            None => 0,
        }
    }

    fn read_data(&mut self) -> u8 {
        self.output
            .pop_front()
            .expect("read with no pending data")
            .1
    }

    fn write_command(&mut self, byte: u8) {
        assert!(!self.stuck && !self.disconnected);
        self.silenced |= self.one_port && matches!(byte, 0xa7 | 0xa8 | 0xad | 0xae | 0xd4);
        match byte {
            0xad => {
                self.keyboard_inhibited = true;
                self.config |= 0x10;
                if self.inhibit_stops_scanning {
                    self.scanning = false;
                }
            }
            0xae => {
                self.keyboard_enables += 1;
                if self.fail_keyboard_enable == Some(self.keyboard_enables) {
                    self.stuck = true;
                    return;
                }
                self.keyboard_inhibited = false;
                if !self.independent_latch { self.config &= !0x10; }
            }
            0xa7 => {
                self.aux_inhibited = true;
                self.config |= 0x20;
            }
            0xa8 if self.aux_port_present => {
                self.aux_enables += 1;
                if self.fail_aux_enable == Some(self.aux_enables) {
                    self.stuck = true;
                    return;
                }
                self.aux_inhibited = false;
                self.config &= !0x20;
            }
            0xa8 => (),
            0x20 => {
                assert!(self.config & 0x10 != 0 || (!self.scanning && self.keyboard_commands.last() == Some(&0xf5)), "config read with active keyboard");
                if self.lose_clock_after_disable && self.keyboard_commands.last() == Some(&0xf5) {
                    self.config |= 0x10;
                }
                let sample = self.config_samples.pop_front().unwrap_or(self.config);
                self.output.push_back((false, sample));
            }
            0x60 => self.next_config = true,
            0xd4 => self.next_aux = true,
            _ => panic!("unexpected controller command {byte:#x}"),
        }
    }

    fn write_data(&mut self, byte: u8) {
        assert!(!self.stuck && !self.disconnected);
        if self.next_config {
            self.next_config = false;
            if !self.ignore_config_write {
                self.config = byte;
            }
            return;
        }
        if self.next_aux {
            self.next_aux = false;
            assert!(!self.aux_inhibited, "AUX port latched off");
            assert_eq!(self.config & 0x20, 0, "AUX clock disabled");
            if !self.mouse_present {
                return;
            }
            if let Some(left) = &mut self.mouse_commands {
                if *left == 0 {
                    return;
                }
                *left -= 1;
            }
            if self.refuses_questions && matches!(byte, 0xe6 | 0xe8 | 0xe9) {
                self.output.push_back((true, 0xfc));
                return;
            }
            if self.basic_only && byte == 0xf3 {
                self.output.push_back((true, 0xfc));
                return;
            }
            self.output.push_back((true, 0xfa));
            if self.next_sample_rate {
                self.next_sample_rate = false;
                let knock = self.knock();
                match (&mut self.touchpad, knock, byte) {
                    (Some(pad), Some(mode), 0x14) => pad.mode = mode,
                    (Some(pad), Some(0xf4), 0x28) => pad.stick = true,
                    _ => assert!(matches!(byte, 200 | 100 | 80)),
                }
                return;
            }
            if self.next_resolution {
                self.next_resolution = false;
                assert!(byte < 4);
                self.knocks.push(byte);
                return;
            }
            assert!(cfg!(feature = "ps2-synaptics") || !matches!(byte, 0xe6 | 0xe8 | 0xe9), "a question that nobody asked before");
            match byte {
                0xe6 => self.knocks.clear(),
                0xe8 => self.next_resolution = true,
                0xe9 => {
                    let knock = self.knock();
                    let mut answer = [0, 2, 100];
                    if let (Some(pad), Some(what)) = (&self.touchpad, knock) {
                        if pad.silent_after == Some(what) {
                            return;
                        }
                        answer = pad.answers.get(&what).copied().unwrap_or([0; 3]);
                    }
                    self.output.extend(answer.map(|b| (true, b)));
                }
                0xf6 if self.touchpad.is_some() => {
                    let pad = self.touchpad.as_mut().unwrap();
                    (pad.mode, pad.reporting) = (0, false);
                }
                0xff if self.touchpad.is_some() => {
                    let pad = self.touchpad.as_mut().unwrap();
                    (pad.mode, pad.stick, pad.reporting) = (0, false, false);
                    pad.resets += 1;
                    self.output.extend([(true, 0xaa), (true, 0)]);
                }
                0xf4 if self.touchpad.is_some() => self.touchpad.as_mut().unwrap().reporting = true,
                0xf3 => self.next_sample_rate = true,
                0xf2 => self.output.push_back((true, if self.basic_only { 0 } else { self.mouse_id })),
                0xf6 | 0xf5 | 0xf4 => (),
                _ => panic!("unexpected AUX command {byte:#x}"),
            }
            return;
        }
        assert!(!self.keyboard_inhibited, "keyboard port latched off");
        assert_eq!(self.config & 0x10, 0, "keyboard clock disabled");
        self.keyboard_commands.push(byte);
        if self.stray_aux_ack {
            self.output.push_back((true, 0xfa));
        }
        if !self.keyboard_present {
            return;
        }
        if self.keyboard_resend {
            self.keyboard_resend = false;
            self.output.push_back((false, 0xfe));
            return;
        }
        if (self.reject_scan_set && byte == 0xf0) || (self.basic_only && byte == 0xf5) {
            self.output.push_back((false, 0xfc));
            return;
        }
        if self.lose_deactivate_ack && byte == 0xf5 {
            return;
        }
        if self.reject_leds && byte == 0xed {
            self.output.push_back((false, 0xfc));
            return;
        }
        if self.fail_enable_reporting_once && byte == 0xf4 {
            self.fail_enable_reporting_once = false;
            self.output.push_back((false, 0xfc));
            return;
        }
        if self.next_keyboard_setting {
            self.next_keyboard_setting = false;
            assert_eq!(byte, 0, "unexpected keyboard setting parameter");
            self.output.push_back((false, if self.reject_setting_parameter { 0xfc } else { 0xfa }));
            return;
        }
        if byte == 0xff {
            self.output.push_back((false, self.reset_reply));
            if self.reset_reply == 0xfa {
                self.scanning = false;
                self.scan_set = 2;
                if let Some(reply) = self.bat_reply {
                    self.pending_bat = Some((self.polls + self.bat_delay, reply));
                }
            }
            return;
        }
        if self.next_scan_set && self.lose_scan_set_parameter_ack {
            self.next_scan_set = false;
            return;
        }
        self.output.push_back((false, 0xfa));
        if self.next_scan_set {
            self.next_scan_set = false;
            self.scan_set = byte;
            return;
        }
        match byte {
            0xf5 => {
                self.scanning = false;
                if !self.preserve_set_on_f5 { self.scan_set = 2; }
            }
            0xf0 => self.next_scan_set = true,
            0xed | 0xf3 => self.next_keyboard_setting = true,
            0xf4 => self.scanning = !self.silenced,
            0xf2 => self.output.extend([(false, 0xab), (false, 0x41)]),
            _ => panic!("unexpected keyboard command {byte:#x}"),
        }
    }
}

#[test]
fn releases_latched_clocks_only_for_devices_that_responded() {
    for (keyboard, mouse) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut io = Controller::new();
        io.keyboard_present = keyboard;
        io.mouse_present = mouse;
        let detected = io.probe().unwrap();
        assert_eq!((detected.keyboard, detected.mouse.is_some()), (keyboard, mouse));
        assert_eq!(
            (!io.keyboard_inhibited, !io.aux_inhibited),
            (keyboard, mouse),
            "clock latches after probe with config {:#04x}",
            io.config
        );
    }
}

#[test]
fn enables_both_ports_even_when_firmware_disabled_them() {
    let mut io = Controller::new();
    let devices = io.probe().unwrap();
    assert!(devices.keyboard);
    assert_eq!(devices.mouse, Some(3));
    assert_eq!(io.config, 0x47);
    assert_eq!(io.scan_set, 2);
    assert!(io.scanning);
    assert!(io.output.is_empty());
}

#[test]
fn keyboard_remains_available_without_aux_device() {
    let mut io = Controller::new();
    io.mouse_present = false;
    let devices = io.probe().unwrap();
    assert!(devices.keyboard);
    assert_eq!(devices.mouse, None);
    assert_eq!(io.config, 0x65);
    assert!(io.scanning);
}

#[test]
fn mouse_remains_available_without_keyboard() {
    let mut io = Controller::new();
    io.keyboard_present = false;
    io.stray_aux_ack = true;
    let devices = io.probe().unwrap();
    assert!(!devices.keyboard);
    assert_eq!(devices.mouse, Some(3));
    assert_eq!(io.config & 0x33, 0x12);
}

#[test]
fn retries_keyboard_resend() {
    let mut io = Controller::new();
    io.keyboard_resend = true;
    assert!(io.probe().unwrap().keyboard);
    assert_eq!(io.scan_set, 2);
    assert!(io.scanning);
}

#[test]
fn stuck_and_missing_controller_are_bounded() {
    let mut io = Controller::new();
    io.stuck = true;
    assert!(io.probe().is_none());
    io.disconnected = true;
    assert!(io.probe().is_none());
}

#[test]
fn restores_reporting_when_firmware_keyboard_rejects_scan_set_change() {
    let mut io = Controller::new();
    io.scan_set = 2;
    io.scanning = true;
    io.reject_scan_set = true;
    let devices = io.probe().unwrap();
    assert!(devices.keyboard);
    assert_eq!(io.scan_set, 2);
    assert!(io.scanning);
    assert_eq!(io.config & 0x51, 0x41);
}

#[test]
fn keyboard_remains_available_on_single_port_controller() {
    let mut io = Controller::new();
    io.aux_port_present = false;
    let devices = io.probe().unwrap();
    assert!(devices.keyboard);
    assert_eq!(devices.mouse, None);
    assert_eq!(io.config, 0x65);
    assert!(io.scanning);
}

#[test]
fn basic_laptop_controller_rejecting_optional_commands_keeps_both_ports() {
    let mut io = Controller::new();
    io.basic_only = true;
    io.scan_set = 2;
    let devices = io.probe().unwrap();
    assert!(devices.keyboard && io.scanning);
    assert_eq!(devices.mouse, Some(0));
    assert_eq!(io.config, 0x47);
    assert!(io.output.is_empty());
}

#[test]
fn firmware_keyboard_handoff_resets_and_finishes_with_reporting() {
    let mut io = Controller::new();
    io.scan_set = 2;
    io.scanning = true;
    io.inhibit_stops_scanning = true;
    // A normal probe can observe F4's ACK but lose scanning when the port is
    // subsequently inhibited by AD. The firmware handoff does F4 last.
    assert!(io.probe().unwrap().keyboard);
    assert!(!io.scanning);

    io.keyboard_commands.clear();
    io.aux_enables = 0;
    io.scan_set = 1;
    let devices = ps2::probe_firmware_keyboard(&mut io, |_| {}).unwrap();
    assert!(devices.keyboard);
    assert_eq!(devices.mouse, None);
    assert_eq!(io.keyboard_commands, [0xff, 0xf4]);
    assert_eq!(io.scan_set, 2);
    assert!(io.scanning && !io.keyboard_inhibited && io.aux_inhibited);
    assert_eq!(io.aux_enables, 0);
    assert_eq!(io.config, 0x65);
    assert!(io.output.is_empty());
}

#[test]
fn firmware_keyboard_handoff_requires_successful_enable_and_ack() {
    let mut io = Controller::new();
    io.fail_keyboard_enable = Some(1);
    assert!(ps2::probe_firmware_keyboard(&mut io, |_| {}).is_none());
    assert!(io.keyboard_commands.is_empty());
    assert!(io.keyboard_inhibited && io.aux_inhibited);

    let mut io = Controller::new();
    io.keyboard_present = false;
    assert!(ps2::probe_firmware_keyboard(&mut io, |_| {}).is_none());
    assert_eq!(io.keyboard_commands, [0xff]);
}

#[test]
fn firmware_keyboard_handoff_waits_for_delayed_bat() {
    let mut io = Controller::new();
    io.bat_delay = 70_000; // Model 700ms.
    let devices = ps2::probe_firmware_keyboard(&mut io, |_| {}).unwrap();
    assert!(devices.keyboard && io.scanning);
    assert_eq!(io.keyboard_commands, [0xff, 0xf4]);
    assert!(io.polls >= io.bat_delay);
}

/// The firmware has just used the keyboard and names no mouse port.
fn one_port() -> Controller {
    let mut io = Controller::new();
    (io.config, io.keyboard_inhibited) = (0x65, false);
    (io.mouse_present, io.aux_port_present, io.one_port) = (false, false, true);
    // It still scans, but the model wants a quiet line for that question.
    io.config |= 0x10;
    io
}

#[test]
fn keyboard_port_alone_gets_no_port_commands() {
    // The usual ways get every answer, and still no key arrives.
    for start in [ps2::probe as fn(&mut Controller, fn(&'static &'static str)) -> _, ps2::probe_translated_keyboard] {
        let mut io = one_port();
        assert!(start(&mut io, |_| {}).unwrap().keyboard);
        assert!(!io.scanning);
    }
    let mut io = one_port();
    let devices = ps2::probe_keyboard_port(&mut io, |_| {}).unwrap();
    assert!(devices.keyboard && devices.mouse.is_none());
    assert!(io.scanning && !io.silenced && io.output.is_empty());
    assert_eq!(io.keyboard_commands, [0xf2, 0xf5, 0xed, 0, 0xf3, 0, 0xf4]);
    // Interrupt and clock on, translated, the mouse port as it was
    assert_eq!(io.config, 0x65);
    assert_eq!(io.scan_set, 2);
}

#[test]
fn the_choice_at_the_start_keeps_the_former_way() {
    assert!(ps2::keyboard_port_first(true, false));
    for (described, requested) in [(true, true), (false, true), (false, false)] {
        assert!(!ps2::keyboard_port_first(described, requested));
    }
}

#[test]
fn keyboard_port_alone_leaves_the_other_ways_open() {
    // No answer: the caller tries both ports, and that still works.
    let mut io = one_port();
    io.one_port = false;
    io.lose_deactivate_ack = true;
    assert!(ps2::probe_keyboard_port(&mut io, |_| {}).is_none());
    io.lose_deactivate_ack = false;
    assert!(ps2::probe(&mut io, |_| {}).unwrap().keyboard);
    assert!(io.scanning);
    for broken in [|io: &mut Controller| io.stuck = true, |io: &mut Controller| io.disconnected = true] {
        let mut io = one_port();
        broken(&mut io);
        assert!(ps2::probe_keyboard_port(&mut io, |_| {}).is_none());
    }
    // Refused settings do not matter.
    let mut io = one_port();
    io.reject_leds = true;
    assert!(ps2::probe_keyboard_port(&mut io, |_| {}).is_some() && io.scanning);
}

#[test]
fn translated_keyboard_uses_laptop_command_sequence() {
    let mut io = Controller::new();
    io.preserve_set_on_f5 = true;
    let mut stages = Vec::new();
    let devices = ps2::probe_translated_keyboard(&mut io, |stage| stages.push(*stage)).unwrap();
    assert!(devices.keyboard && io.scanning);
    assert_eq!(devices.mouse, Some(3));
    assert_eq!(io.keyboard_commands, [0xf5, 0xf0, 2, 0xed, 0, 0xf3, 0, 0xf4]);
    assert_eq!(io.scan_set, 2);
    assert_eq!(io.config, 0x47);
    assert!(!io.aux_inhibited && !io.keyboard_inhibited);
    assert!(stages.iter().position(|s| *s == "PS/2 auxiliary port").unwrap()
        < stages.iter().position(|s| *s == "PS/2 keyboard translated initialization").unwrap());
    assert!(stages.contains(&"PS/2 keyboard translated initialization passed"));
}

#[test]
fn translated_keyboard_tolerates_rejected_optional_commands() {
    let mut io = Controller::new();
    io.basic_only = true;
    io.reject_leds = true;
    assert!(ps2::probe_translated_keyboard(&mut io, |_| {}).unwrap().keyboard);
    assert!(io.scanning);
    assert_eq!(io.keyboard_commands, [0xf5, 0xed, 0xf4]);
}

#[test]
fn translated_keyboard_resets_after_setting_parameter_failure() {
    let mut io = Controller::new();
    io.reject_setting_parameter = true;
    assert!(ps2::probe_translated_keyboard(&mut io, |_| {}).unwrap().keyboard);
    assert!(io.scanning);
    assert_eq!(io.keyboard_commands, [0xf5, 0xf0, 2, 0xed, 0, 0xff, 0xf4]);
}

#[test]
fn translated_keyboard_resets_after_enable_failure() {
    let mut io = Controller::new();
    io.fail_enable_reporting_once = true;
    assert!(ps2::probe_translated_keyboard(&mut io, |_| {}).unwrap().keyboard);
    assert!(io.scanning);
    assert_eq!(io.keyboard_commands, [0xf5, 0xf0, 2, 0xed, 0, 0xf3, 0, 0xf4, 0xff, 0xf4]);
}

#[test]
fn firmware_keyboard_handoff_rejects_failed_or_missing_bat() {
    for reply in [Some(0xfc), Some(0xfd), None] {
        let mut io = Controller::new();
        io.bat_reply = reply;
        let mut stages = Vec::new();
        assert!(ps2::probe_firmware_keyboard(&mut io, |stage| stages.push(*stage)).is_none());
        assert_eq!(io.keyboard_commands, [0xff]);
        assert!(!io.scanning);
        assert!(stages.contains(&"PS/2 keyboard reset acknowledged"));
        assert!(stages.contains(&if reply.is_none() {
            "PS/2 keyboard BAT timed out"
        } else {
            "PS/2 keyboard BAT failed"
        }));
        assert!(io.polls < 101_000);
    }
}

#[test]
fn firmware_keyboard_handoff_requires_reset_ack() {
    for reply in [0xfc, 0xfd, 0xfe] {
        let mut io = Controller::new();
        io.reset_reply = reply;
        let mut stages = Vec::new();
        assert!(ps2::probe_firmware_keyboard(&mut io, |stage| stages.push(*stage)).is_none());
        if reply == 0xfe {
            assert_eq!(io.keyboard_commands, [0xff; 3]);
            assert!(stages.contains(&"PS/2 keyboard reset resend limit reached"));
        } else {
            assert_eq!(io.keyboard_commands, [0xff]);
            assert!(stages.contains(&"PS/2 keyboard reset rejected"));
        }
        assert!(!io.scanning);
    }
}

#[test]
fn firmware_keyboard_handoff_rejects_ignored_configuration_write() {
    let mut io = Controller::new();
    io.ignore_config_write = true;
    assert!(ps2::probe_firmware_keyboard(&mut io, |_| {}).is_none());
    assert!(io.keyboard_commands.is_empty());
}

#[test]
fn normal_probe_rejects_failed_final_port_enable() {
    let mut io = Controller::new();
    io.fail_keyboard_enable = Some(2);
    assert!(io.probe().is_none());

    let mut io = Controller::new();
    io.fail_aux_enable = Some(2);
    assert!(io.probe().is_none());
}

#[test]
fn firmware_keyboard_overrides_missing_fadt_flag_but_not_explicit_opt_out() {
    for uefi in [false, true] {
        for aml in [false, true] {
            assert_eq!(ps2::should_probe(false, true, uefi, aml, false), uefi || aml);
            assert!(ps2::should_probe(false, false, uefi, aml, false));
            for absent in [false, true] {
                assert!(!ps2::should_probe(true, absent, uefi, aml, false));
                assert!(!ps2::should_probe(true, absent, uefi, aml, true));
                assert!(ps2::should_probe(false, absent, uefi, aml, true));
            }
        }
    }
}

#[test]
fn translated_keyboard_preserves_responding_ports() {
    for (keyboard, mouse) in [(true, true), (true, false), (false, true)] {
        let mut io = Controller::new();
        io.keyboard_present = keyboard;
        io.mouse_present = mouse;
        io.inhibit_stops_scanning = true;
        let devices = ps2::probe_translated_keyboard(&mut io, |_| {}).unwrap();
        assert_eq!((devices.keyboard, devices.mouse.is_some()), (keyboard, mouse));
        assert_eq!((!io.keyboard_inhibited, !io.aux_inhibited), (keyboard, mouse));
        assert_eq!(io.scanning, keyboard);
        assert_eq!(io.config & 3, (keyboard as u8) | ((mouse as u8) << 1));
    }
}

#[test]
fn translated_keyboard_works_on_single_port_controller() {
    let mut io = Controller::new();
    io.aux_port_present = false;
    io.inhibit_stops_scanning = true;
    let devices = ps2::probe_translated_keyboard(&mut io, |_| {}).unwrap();
    assert!(devices.keyboard && io.scanning);
    assert_eq!(devices.mouse, None);
    assert_eq!(io.config, 0x65);
    assert!(io.aux_inhibited);
}

#[test]
fn translated_keyboard_releases_independent_clock_latch() {
    let mut io = Controller::new();
    io.independent_latch = true;
    let mut stages = Vec::new();
    let devices = ps2::probe_translated_keyboard(&mut io, |s| stages.push(*s)).unwrap();
    assert!(devices.keyboard && io.scanning);
    assert_eq!(io.config & 0x51, 0x41);
    assert!(stages.contains(&"PS/2 keyboard active config verified"));
}

#[test]
fn translated_keyboard_rejects_inhibited_readback() {
    let mut io = Controller::new();
    io.lose_clock_after_disable = true;
    let devices = ps2::probe_translated_keyboard(&mut io, |_| {}).unwrap();
    assert!(!devices.keyboard && devices.mouse.is_some());
    assert_eq!(io.config & 3, 2);
    assert_eq!(io.keyboard_commands, [0xf5]);
}


#[test]
fn translated_keyboard_waits_for_stable_firmware_config() {
    let mut io = Controller::new();
    io.config_samples = VecDeque::from([0x74, 0x34, 0x34]);
    let mut stages = Vec::new();
    let devices = ps2::probe_translated_keyboard(&mut io, |s| stages.push(*s)).unwrap();
    assert!(devices.keyboard && io.scanning);
    assert!(stages.contains(&"PS/2 controller firmware translation off"));
    assert!(io.config_read_delays >= 2);
}

#[test]
fn translated_keyboard_rejects_unstable_firmware_config() {
    let mut io = Controller::new();
    io.config_samples = VecDeque::from([0x34, 0x74, 0x34, 0x74, 0x34, 0x74, 0x34, 0x74, 0x34, 0x74, 0x34, 0x34]);
    let mut stages = Vec::new();
    assert!(ps2::probe_translated_keyboard(&mut io, |s| stages.push(*s)).is_none());
    assert_eq!(io.config_read_delays, 9);
    assert!(io.keyboard_commands.is_empty());
    assert!(stages.contains(&"PS/2 controller unstable firmware config"));
}


#[test]
fn translated_keyboard_recovers_before_settings_after_lost_deactivate_ack() {
    let mut io = Controller::new();
    io.lose_deactivate_ack = true;
    let devices = ps2::probe_translated_keyboard(&mut io, |_| {}).unwrap();
    assert!(devices.keyboard && io.scanning);
    assert_eq!(io.keyboard_commands, [0xf5, 0xff, 0xf4]);
}

#[test]
fn translated_keyboard_tolerates_rejected_scan_set_command() {
    let mut io = Controller::new();
    io.reject_scan_set = true;
    let mut stages = Vec::new();
    let devices = ps2::probe_translated_keyboard(&mut io, |s| stages.push(*s)).unwrap();
    assert!(devices.keyboard && io.scanning);
    assert_eq!(io.keyboard_commands, [0xf5, 0xf0, 0xed, 0, 0xf3, 0, 0xf4]);
    assert!(stages.contains(&"PS/2 scan set command rejected"));
}

#[test]
fn translated_keyboard_requires_bat_after_lost_scan_set_parameter_ack() {
    let mut io = Controller::new();
    io.lose_scan_set_parameter_ack = true;
    let mut stages = Vec::new();
    let devices = ps2::probe_translated_keyboard(&mut io, |s| stages.push(*s)).unwrap();
    assert!(devices.keyboard && io.scanning);
    assert_eq!(io.keyboard_commands, [0xf5, 0xf0, 2, 0xff, 0xf4]);
    assert!(stages.contains(&"PS/2 scan set selection failed"));
}

// A diagnostic reads only pending controller bytes. Any controller command
// or data write is a test failure, including on timeout and error paths.
struct SpaceProbeIo {
    input: VecDeque<(u8, u8)>,
    polls: u64,
    clock_running: bool,
    idle_status: u8,
}

impl SpaceProbeIo {
    fn new(input: &[(u8, u8)]) -> Self {
        Self {
            input: input.iter().copied().collect(),
            polls: 0,
            clock_running: true,
            idle_status: 0,
        }
    }
}

impl ps2::Io for SpaceProbeIo {
    fn status(&mut self) -> u8 {
        self.polls += 1;
        assert!(self.polls <= 50_000, "space probe exceeded polling budget");
        self.input.front().map_or(self.idle_status, |entry| entry.0)
    }

    fn read_data(&mut self) -> u8 {
        let (status, data) = self.input.pop_front().expect("read with no pending data");
        assert_ne!(status & 1, 0, "read with empty output buffer");
        data
    }

    fn write_command(&mut self, _: u8) {
        panic!("space probe wrote a controller command");
    }

    fn write_data(&mut self, _: u8) {
        panic!("space probe wrote controller data");
    }

    fn millis(&self) -> u64 {
        if self.clock_running { self.polls * 100 } else { 0 }
    }
}

#[test]
fn space_probe_recognizes_translated_space_press_and_release() {
    let mut io = SpaceProbeIo::new(&[(1, 0x39), (1, 0xb9)]);
    assert!(ps2::space_probe(&mut io));
    assert!(io.input.is_empty());
}

#[test]
fn space_probe_rejects_incomplete_or_reversed_pair() {
    for trace in [&[(1, 0x39)][..], &[(1, 0xb9)][..], &[(1, 0xb9), (1, 0x39)][..]] {
        let mut io = SpaceProbeIo::new(trace);
        assert!(!ps2::space_probe(&mut io));
    }
}

#[test]
fn space_probe_ignores_auxiliary_and_corrupted_bytes() {
    for bad_status in [0x21, 0x41, 0x81] {
        for trace in [
            [(bad_status, 0x39), (1, 0xb9)],
            [(1, 0x39), (bad_status, 0xb9)],
            [(bad_status, 0x39), (bad_status, 0xb9)],
        ] {
            let mut io = SpaceProbeIo::new(&trace);
            assert!(!ps2::space_probe(&mut io), "status {bad_status:#x}");
        }
    }
}

#[test]
fn space_probe_rejects_acknowledgement_and_other_scancodes() {
    let mut io = SpaceProbeIo::new(&[(1, 0xfa), (1, 0xaa), (1, 0x1c), (1, 0x9c)]);
    assert!(!ps2::space_probe(&mut io));
}

#[test]
fn space_probe_idle_timeout_and_frozen_clock_are_bounded() {
    let mut io = SpaceProbeIo::new(&[]);
    assert!(!ps2::space_probe(&mut io));
    assert!(io.polls <= 21, "probe did not respect advancing clock");

    let mut io = SpaceProbeIo::new(&[]);
    io.clock_running = false;
    assert!(!ps2::space_probe(&mut io));
}

#[test]
fn space_probe_handles_absent_controller_without_reading_data() {
    let mut io = SpaceProbeIo::new(&[]);
    io.idle_status = 0xff;
    assert!(!ps2::space_probe(&mut io));
}

/// A clickpad of a notebook with a pointing stick and its three buttons
fn touchpad() -> Touchpad {
    let answers = [
        (0x00, [1, 0x47, 8]),
        (0x02, [0xf0, 0, 0x82]),
        (0x09, [0, 0x30, 0]),
        (0x0c, [0x12, 0x20, 0]),
        (0x0d, [5600 >> 5, 0, 4600 >> 5].map(|v: u16| v as u8)),
        (0x0f, [1300 >> 5, 0, 1200 >> 5].map(|v: u16| v as u8)),
    ];
    Touchpad { answers: answers.into(), ..Default::default() }
}

#[cfg(feature = "ps2-synaptics")]
#[test]
fn touchpad_leaves_the_simple_mode_only_if_all_is_understood() {
    let mut io = Controller::new();
    io.touchpad = Some(touchpad());
    let found = io.probe().unwrap();
    assert!(found.keyboard && found.mouse == Some(0));
    let told = fingers::synaptics(found.pad);
    assert_eq!((told.version, told.stick), ((8, 1), true));
    let pad = io.touchpad.as_ref().unwrap();
    assert_eq!((pad.mode, pad.stick, pad.reporting), (0xc1, true, true));

    // One finger only: it stays a mouse and says what it is.
    let mut io = Controller::new();
    io.touchpad = Some(touchpad());
    io.touchpad.as_mut().unwrap().answers.insert(2, [0xf0, 0, 0x80]);
    let found = io.probe().unwrap();
    assert!(found.pad.is_none() && found.mouse == Some(3) && found.answers[0] == Some([1, 0x47, 8]));
    let pad = io.touchpad.as_ref().unwrap();
    assert_eq!((pad.mode, pad.reporting), (0, true));

    // It stops answering in the middle.
    for what in [0x00, 0x02, 0x09, 0x0c] {
        let mut io = Controller::new();
        io.touchpad = Some(touchpad());
        io.touchpad.as_mut().unwrap().silent_after = Some(what);
        let found = io.probe().unwrap();
        assert!(found.keyboard && found.pad.is_none() && found.mouse == Some(3), "{what:#x}");
        assert_eq!(io.touchpad.as_ref().unwrap().mode, 0);
    }
}

/// Like `touchpad`, but it can go to the SMBus.
#[cfg(feature = "ps2-synaptics")]
fn two_buses(smbus: bool) -> Touchpad {
    let mut pad = touchpad();
    pad.answers.extend([(0x0c, [0x12, 0x60, 0]), (0x01, [2, 0, 0]), (0x10, [1, 0, 0])]);
    pad.smbus = smbus;
    pad
}

#[cfg(all(feature = "ps2-synaptics", not(feature = "smbus-touchpad")))]
#[test]
fn without_the_switch_nobody_asks_for_the_smbus() {
    let mut io = Controller::new();
    io.touchpad = Some(two_buses(true));
    let found = io.probe().unwrap();
    let pad = io.touchpad.as_ref().unwrap();
    assert!(found.pad.is_some() && pad.told.is_empty() && pad.resets == 0);
}

#[cfg(feature = "smbus-touchpad")]
#[test]
fn goes_to_the_smbus_or_stays_as_it_was() {
    let mut io = Controller::new();
    io.touchpad = Some(two_buses(true));
    let found = io.probe().unwrap();
    assert!(found.keyboard && found.mouse == Some(0) && found.pad.is_none());
    let pad = io.touchpad.as_ref().unwrap();
    // It must stay silent here.
    assert_eq!((&pad.told[..], pad.resets, pad.reporting), (&[(true, true)][..], 1, false));

    // It does not answer there.
    let mut io = Controller::new();
    io.touchpad = Some(two_buses(false));
    let found = io.probe().unwrap();
    assert!(found.keyboard && found.mouse == Some(0));
    fingers::synaptics(found.pad);
    let pad = io.touchpad.as_ref().unwrap();
    assert_eq!((pad.told.len(), pad.resets, pad.mode, pad.reporting), (1, 2, 0xc1, true));

    // It cannot do so, or stops answering when asked.
    let mut io = Controller::new();
    io.touchpad = Some(touchpad());
    let found = io.probe().unwrap();
    assert!(found.pad.is_some() && io.touchpad.unwrap().told.is_empty());
    for what in [0x01, 0x10] {
        let mut io = Controller::new();
        io.touchpad = Some(two_buses(true));
        io.touchpad.as_mut().unwrap().silent_after = Some(what);
        let found = io.probe().unwrap();
        assert!(found.keyboard && found.pad.is_some(), "{what:#x}");
        assert!(io.touchpad.unwrap().told.is_empty());
    }
    // An old one has no such question, and buttons of its own.
    let mut io = Controller::new();
    io.touchpad = Some(two_buses(true));
    io.touchpad.as_mut().unwrap().answers.insert(0, [4, 0x47, 7]);
    io.probe().unwrap();
    assert_eq!(io.touchpad.unwrap().told, [(true, false)]);
}

#[cfg(feature = "ps2-synaptics")]
mod fingers {
    use super::*;
    use ps2::pads::{synaptics::{Fingers, Stream}, touch::Event, Pad};

    const SCREEN: (u32, u32) = (1920, 1080);
    struct Bench {
        fingers: Fingers,
        now: u32,
        events: Vec<Event>,
    }
    impl Bench {
        fn new() -> Self {
            let mut io = Controller::new();
            io.touchpad = Some(touchpad());
            Self { fingers: Fingers::new(synaptics(io.probe().unwrap().pad)), now: 0, events: Vec::new() }
        }
        fn send(&mut self, packet: [u8; 6]) {
            self.now += 12;
            let events = &mut self.events;
            self.fingers.packet(packet, self.now, SCREEN, |e| events.push(e));
        }
        /// width 4 is one finger, 0 two, 1 three
        fn touch(&mut self, x: i32, y: i32, width: u8, press: bool) {
            self.send(packet(x, y, 60, width, press));
        }
        fn lift(&mut self) {
            self.send(packet(0, 0, 0, 0, false));
        }
        fn taken(&mut self) -> (i32, i32, i32, Vec<u8>) {
            let all = std::mem::take(&mut self.events);
            let mut buttons: Vec<u8> = all.iter().map(|e| e.3).collect();
            buttons.dedup();
            (all.iter().map(|e| e.0).sum(), all.iter().map(|e| e.1).sum(), all.iter().map(|e| e.2).sum(), buttons)
        }
    }
    pub fn synaptics(pad: Option<Pad>) -> ps2::pads::synaptics::Pad {
        let Some(Pad::Synaptics(pad)) = pad else { panic!("{pad:?}") };
        pad
    }
    fn packet(x: i32, y: i32, z: u8, w: u8, press: bool) -> [u8; 6] {
        [
            0x80 | (w & 12) << 2 | (w & 2) << 1,
            ((y >> 8 & 15) << 4 | x >> 8 & 15) as u8,
            z,
            0xc0 | (y >> 12 & 1) as u8 * 0x20 | (x >> 12 & 1) as u8 * 0x10 | (w & 1) << 2 | press as u8,
            x as u8,
            y as u8,
        ]
    }

    #[test]
    fn one_finger_moves() {
        let mut b = Bench::new();
        for i in 0..50 {
            b.touch(2000 + i * 40, 3000 - i * 20, 4, false);
        }
        b.lift();
        let (right, down, wheel, buttons) = b.taken();
        assert!((800..900).contains(&right) && (290..330).contains(&down), "{right} {down}");
        assert_eq!((wheel, buttons), (0, vec![0]));
        // Lifting and touching elsewhere does not jump.
        b.touch(5000, 4000, 4, false);
        b.touch(5000, 4000, 4, false);
        b.lift();
        let (right, down, ..) = b.taken();
        assert_eq!((right, down), (0, 0));
    }

    #[test]
    fn a_resting_finger_is_still() {
        let mut b = Bench::new();
        for i in 0..100 {
            b.touch(3000 + i % 2 * 9, 3000 - i % 3 * 4, 4, false);
        }
        // It may settle once, but does not walk.
        let (right, down, ..) = b.taken();
        assert!(right.abs() <= 1 && down.abs() <= 1, "{right} {down}");
    }

    #[test]
    fn taps_and_presses() {
        for (width, button) in [(4, 1), (0, 2), (1, 4)] {
            let mut b = Bench::new();
            (0..5).for_each(|_| b.touch(3000, 3000, width, false));
            b.lift();
            assert_eq!(b.taken().3, [0, button, 0]);
            // Too long for a tap
            (0..40).for_each(|_| b.touch(3000, 3000, width, false));
            b.lift();
            assert_eq!(b.taken().3, [0]);
        }
        let mut b = Bench::new();
        for (x, y, width, button) in [(2000, 1300, 4, 1), (5000, 1300, 4, 2), (5000, 4000, 4, 1), (3000, 3000, 0, 2)] {
            b.touch(x, y, width, false);
            (0..5).for_each(|_| b.touch(x, y, width, true));
            (0..5).for_each(|_| b.touch(x, y, width, false));
            b.lift();
            assert_eq!(b.taken().3, [0, button, 0], "{x} {y} {width}");
        }
    }

    #[test]
    fn two_fingers_scroll_and_a_palm_does_nothing() {
        let mut b = Bench::new();
        (0..60).for_each(|i| b.touch(3000, 4000 - i * 30, 0, false));
        b.lift();
        let (right, down, wheel, buttons) = b.taken();
        assert_eq!((right, down, buttons), (0, 0, vec![0]));
        assert!(wheel.abs() >= 10, "{wheel}");
        (0..60).for_each(|i| b.touch(2000 + i * 30, 3000, 14, false));
        assert_eq!(b.taken().0, 0);
    }

    #[test]
    fn palm_cancels_tap_until_contact_ends() {
        for width in [4, 0, 1] {
            let mut b = Bench::new();
            b.touch(3000, 3000, width, false);
            b.touch(3000, 3000, 13, false);
            // The edge of the palm can look like a finger before lift.
            b.touch(3000, 3000, 4, false);
            b.touch(3900, 2000, 4, false);
            b.lift();
            assert_eq!(b.taken(), (0, 0, 0, vec![0]));
            b.touch(3000, 3000, 4, false);
            b.lift();
            assert_eq!(b.taken().3, [0, 1, 0]);
        }
    }

    #[test]
    fn palm_does_not_swallow_physical_buttons_or_stick_motion() {
        let mut b = Bench::new();
        b.touch(3000, 3000, 15, true);
        b.send([0x84, 0x08, 0, 0xc4, 5, 3]);
        b.touch(3000, 3000, 4, false);
        b.lift();
        assert_eq!(b.taken(), (5, -3, 0, vec![1, 0]));
    }

    #[test]
    fn stick_and_its_buttons() {
        let mut b = Bench::new();
        // 5 to the right and 3 up, as a mouse says it
        b.send([0x84, 0x08, 0, 0xc4, 5, 3]);
        b.send([0x84, 0x38, 0, 0xc4, 0xfb, 0xfd]);
        assert_eq!(b.events, [(5, -3, 0, 0), (-5, 3, 0, 0)]);
        b.events.clear();
        for (low, button) in [((1, 0), 1), ((0, 1), 2), ((2, 0), 4)] {
            b.send([0x80, 0, 0, 0xc2, low.0, low.1]);
            b.send([0x84, 0x08, 0, 0xc4, 2, 0]);
            b.lift();
            assert_eq!(b.taken(), (2, 0, 0, vec![button, 0]));
        }
    }

    #[test]
    fn finds_the_packets_again_or_gives_up() {
        let good = packet(3000, 3000, 60, 4, false);
        let mut s = Stream::default();
        for skip in 1..6 {
            let mut found = 0;
            for b in good[skip..].iter().chain((0..5).flat_map(|_| &good)) {
                found += s.push(*b).is_some_and(|p| p == good) as u8;
            }
            assert!(found >= 4, "{skip}");
            assert!(!s.lost());
            s = Stream::default();
        }
        // Packets of a simple mouse
        (0..200).for_each(|i| drop(s.push([0x08, 1, 0][i % 3])));
        assert!(s.lost());
    }
}

/// QEMU, VirtualBox and VMware show a mouse with a wheel (3) or with five
/// buttons (4). The questions must not change what they are.
#[test]
fn ordinary_mice_stay_what_they_are() {
    for id in [0, 3, 4] {
        for refuses in [false, true] {
            let mut io = Controller::new();
            io.mouse_id = id;
            io.refuses_questions = refuses;
            let found = io.probe().unwrap();
            assert_eq!((found.keyboard, found.mouse, found.pad.is_none()), (true, Some(id), true), "{id} {refuses}");
            assert!(io.output.is_empty());
            // Nothing had to be waited for.
            assert!(io.polls < 2_000, "{}", io.polls);
        }
    }
}

/// It must not cost the keyboard, nor hold the start up for long.
#[test]
fn a_mouse_that_falls_silent() {
    for commands in 0..60 {
        let mut io = Controller::new();
        io.mouse_commands = Some(commands);
        assert!(io.probe().unwrap().keyboard, "{commands}");
        // Each unanswered command waits for 100 000 looks at the port.
        assert!(io.polls < 600_000, "{commands}: {}", io.polls);
    }
}

#[cfg(not(feature = "ps2-synaptics"))]
#[test]
fn without_the_switch_a_touchpad_is_a_mouse() {
    let mut io = Controller::new();
    io.touchpad = Some(touchpad());
    let found = io.probe().unwrap();
    assert!(found.mouse == Some(3) && found.pad.is_none() && found.answers == [None; 2]);
    assert_eq!(io.touchpad.as_ref().map(|p| (p.mode, p.reporting)), Some((0, true)));
}
