//! ACPI tables that describe the hardware of a machine.
//!
//! The firmware expects them from the machine, together with a script that
//! tells it where to put them and which addresses to fill in, see [`files`].
//! SeaBIOS has tables of its own, but they name a floppy disk controller.
use alloc::{vec, vec::Vec};

const TABLES: &str = "etc/acpi/tables";
const POINTER: &str = "etc/acpi/rsdp";
const LOADER: &str = "etc/table-loader";

const IO_APIC: u32 = 0xfec0_0000;
const LOCAL_APIC: u32 = 0xfee0_0000;
/// General events of the PIIX4. AVM never raises one.
const EVENTS: u32 = 0xafe0;
/// Interrupts of the lines A to D, as the firmware programs the ISA bridge.
const LINES: [u8; 4] = [10, 10, 11, 11];

/// The parts of the ACPI machine language that the tables need.
mod aml {
    use alloc::vec::Vec;

    /// The length counts its own bytes.
    fn sized(opcode: &[u8], body: &[u8]) -> Vec<u8> {
        let mut out = opcode.to_vec();
        let len = body.len();
        if len + 1 < 0x40 {
            out.push(len as u8 + 1);
        } else {
            let extra = if len + 2 < 0x1000 { 1 } else { 2 };
            let total = len + 1 + extra;
            out.push((extra << 6) as u8 | (total & 15) as u8);
            out.extend((0..extra).map(|i| (total >> (4 + 8 * i)) as u8));
        }
        out.extend_from_slice(body);
        out
    }

    pub fn integer(value: u64) -> Vec<u8> {
        let bytes = value.to_le_bytes();
        let (code, len) = match value {
            0 | 1 => return alloc::vec![value as u8],
            2..=0xff => (0x0a, 1),
            0x100..=0xffff => (0x0b, 2),
            0x1_0000..=0xffff_ffff => (0x0c, 4),
            _ => (0x0e, 8),
        };
        let mut out = alloc::vec![code];
        out.extend_from_slice(&bytes[..len]);
        out
    }

    pub fn text(value: &str) -> Vec<u8> {
        let mut out = alloc::vec![0x0d];
        out.extend_from_slice(value.as_bytes());
        out.push(0);
        out
    }

    /// Three letters and four hexadecimal digits in compressed form.
    pub fn eisa(id: &[u8; 7]) -> Vec<u8> {
        let letter = |i: usize| (id[i] - b'@') as u32;
        let digit = |i: usize| (id[i] as char).to_digit(16).unwrap_or(0);
        let maker = letter(0) << 10 | letter(1) << 5 | letter(2);
        let product = (3..7).fold(0, |value, i| value << 4 | digit(i));
        integer((maker << 16 | product).swap_bytes() as u64)
    }

    pub fn name(name: &[u8; 4], value: &[u8]) -> Vec<u8> {
        [&[8][..], name, value].concat()
    }

    pub fn device(name: &[u8; 4], content: &[Vec<u8>]) -> Vec<u8> {
        sized(&[0x5b, 0x82], &[&name[..], &content.concat()].concat())
    }

    /// Everything below `\_SB`.
    pub fn system(content: &[Vec<u8>]) -> Vec<u8> {
        sized(&[0x10], &[b"\\_SB_", &content.concat()[..]].concat())
    }

    pub fn package(items: &[Vec<u8>]) -> Vec<u8> {
        sized(&[0x12], &[&[items.len() as u8], &items.concat()[..]].concat())
    }

    pub fn buffer(bytes: &[u8]) -> Vec<u8> {
        sized(&[0x11], &[&integer(bytes.len() as u64)[..], bytes].concat())
    }

    /// The method through which a system asks a device for what no standard
    /// name covers. `answers` belong to the numbers of the functions. The
    /// first question of a system is which of them exist.
    pub fn questions(uuid: &[u8; 16], answers: &[(u8, Vec<u8>)]) -> Vec<u8> {
        const ARGUMENT_0: u8 = 0x68;
        const ARGUMENT_2: u8 = 0x6a;
        let reply = |value: &[u8]| [&[0xa4][..], value].concat();
        let when = |argument: u8, value: &[u8], then: &[u8]| {
            sized(&[0xa0], &[&[0x93, argument][..], value, then].concat())
        };
        let known = answers.iter().fold(1u16, |bits, (number, _)| bits | 1 << number);
        let mut inside = when(ARGUMENT_2, &integer(0), &reply(&buffer(&known.to_le_bytes())));
        for (number, answer) in answers {
            inside.extend(when(ARGUMENT_2, &integer(*number as u64), &reply(answer)));
        }
        let body = [when(ARGUMENT_0, &buffer(uuid), &inside), reply(&buffer(&[0]))].concat();
        sized(&[0x14], &[&b"_DSM\x04"[..], &body].concat())
    }

    /// A list of resources, closed by its end tag.
    pub fn resources(items: &[Vec<u8>]) -> Vec<u8> {
        let mut list = items.concat();
        list.extend_from_slice(&[0x79, 0]);
        sized(&[0x11], &[integer(list.len() as u64), list].concat())
    }

    pub fn ports(start: u16, count: u8) -> Vec<u8> {
        let [low, high] = start.to_le_bytes();
        alloc::vec![0x47, 1, low, high, low, high, 1, count]
    }

    pub fn irq(line: u8) -> Vec<u8> {
        let [low, high] = (1u16 << line).to_le_bytes();
        alloc::vec![0x22, low, high]
    }

    /// Addresses that the bridge passes on. `kind` is 0 for memory, 1 for
    /// ports and 2 for the numbers of buses.
    pub fn window16(kind: u8, flags: u8, first: u16, last: u16) -> Vec<u8> {
        let mut out = alloc::vec![0x88, 13, 0, kind, 0x0c, flags];
        for value in [0, first, last, 0, (last - first).wrapping_add(1)] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out
    }

    /// A range that never moves, for one device.
    pub fn fixed(start: u32, length: u32) -> Vec<u8> {
        let mut out = alloc::vec![0x86, 9, 0, 1];
        out.extend_from_slice(&start.to_le_bytes());
        out.extend_from_slice(&length.to_le_bytes());
        out
    }

    pub fn memory(first: u32, last: u32, flags: u8) -> Vec<u8> {
        let mut out = alloc::vec![0x87, 23, 0, 0, 0x0c, flags];
        for value in [0, first, last, 0, last - first + 1] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out
    }
}

fn header(signature: &[u8; 4], revision: u8, body: &[u8]) -> Vec<u8> {
    let mut table = Vec::with_capacity(36 + body.len());
    table.extend_from_slice(signature);
    table.extend_from_slice(&(36 + body.len() as u32).to_le_bytes());
    table.extend_from_slice(&[revision, 0]);
    table.extend_from_slice(b"ANYOS AVMGUEST");
    table.extend_from_slice(&1u32.to_le_bytes());
    table.extend_from_slice(b"ANYO");
    table.extend_from_slice(&1u32.to_le_bytes());
    table.extend_from_slice(body);
    table
}

/// The devices that a system cannot find by itself.
fn devices(cpus: u32, low_memory: u32, tpm: bool) -> Vec<u8> {
    use aml::*;
    let legacy = |id: &[u8; 4], number: &[u8; 7], resource: &[Vec<u8>]| {
        device(id, &[name(b"_HID", &eisa(number)), name(b"_CRS", &resources(resource))])
    };
    // Slot and pin choose one of the four lines.
    let mut routes = Vec::new();
    for slot in 1..32u32 {
        for pin in 0..4 {
            // The power management of the ISA bridge does not share its line.
            let line = LINES[(slot as usize - 1 + pin) % 4];
            let address = integer((slot << 16 | 0xffff) as u64);
            routes.push(package(&[address, integer(pin as u64), integer(0), integer(line as u64)]));
        }
    }
    let bridge = device(b"ISA_", &[
        name(b"_ADR", &integer(0x1_0000)),
        legacy(b"KBD_", b"PNP0303", &[ports(0x60, 1), ports(0x64, 1), irq(1)]),
        legacy(b"MOU_", b"PNP0F13", &[irq(12)]),
        legacy(b"RTC_", b"PNP0B00", &[ports(0x70, 2), irq(8)]),
        device(b"COM1", &[
            name(b"_HID", &eisa(b"PNP0501")),
            name(b"_UID", &integer(1)),
            name(b"_CRS", &resources(&[ports(0x3f8, 8), irq(4)])),
        ]),
    ]);
    let pci = device(b"PCI0", &[
        name(b"_HID", &eisa(b"PNP0A03")),
        name(b"_UID", &integer(0)),
        name(b"_CRS", &resources(&[
            window16(2, 0, 0, 255),
            ports(0xcf8, 8),
            window16(1, 3, 0, 0xcf7),
            window16(1, 3, 0xd00, 0xffff),
            memory(0xa_0000, 0xb_ffff, 3),
            memory(low_memory.max(0x8000_0000), 0xfebf_ffff, 1),
        ])),
        name(b"_PRT", &package(&routes)),
        bridge,
    ]);
    let mut content = vec![pci];
    for cpu in 0..cpus {
        let digits = b"0123456789ABCDEF";
        let id = [b'C', b'P', b'U', digits[cpu as usize % 16]];
        content.push(device(&id, &[
            name(b"_HID", &text("ACPI0007")),
            name(b"_UID", &integer(cpu as u64)),
        ]));
    }
    if tpm {
        content.push(device(b"TPM_", &[
            name(b"_HID", &text("MSFT0101")),
            name(b"_STA", &integer(15)),
            name(b"_CRS", &resources(&[fixed(super::tpm::BASE as u32, super::tpm::BYTES as u32)])),
            presence(),
        ]));
    }
    // The type that turns the machine off, see the power module.
    let off = name(b"_S5_", &package(&[integer(0), integer(0), integer(0), integer(0)]));
    [system(&content), off].concat()
}

/// Physical Presence Interface 1.3 of the TCG: a system may ask the firmware to
/// change the chip at the next start, after somebody at the machine agrees.
/// This firmware does not do that, and says so. Windows needs the answers all
/// the same, `Get-Tpm` fails without them.
fn presence() -> Vec<u8> {
    use aml::{integer, package, questions, text};
    // 3dddfaa6-361b-4eb4-a424-8d10089d1653
    const UUID: [u8; 16] =
        [0xa6, 0xfa, 0xdd, 0x3d, 0x1b, 0x36, 0xb4, 0x4e, 0xa4, 0x24, 0x8d, 0x10, 0x08, 0x9d, 0x16, 0x53];
    let nothing = |values: usize| package(&vec![integer(0); values]);
    questions(&UUID, &[
        (1, text("1.3")),
        (2, integer(1)), // Ask for a change: not supported
        (3, nothing(2)), // The change that waits: none
        (4, integer(0)), // What has to happen for it: nothing
        (5, nothing(3)), // The last change: none
        (7, integer(1)), // Like 2, with a parameter
        (8, integer(0)), // Is this change possible: no
    ])
}

fn interrupts(cpus: u32) -> Vec<u8> {
    let mut body = LOCAL_APIC.to_le_bytes().to_vec();
    // There is also a pair of older interrupt controllers.
    body.extend_from_slice(&1u32.to_le_bytes());
    for cpu in 0..cpus as u8 {
        body.extend_from_slice(&[0, 8, cpu, cpu, 1, 0, 0, 0]);
    }
    body.extend_from_slice(&[1, 12, 0, 0]);
    body.extend_from_slice(&IO_APIC.to_le_bytes());
    body.extend_from_slice(&0u32.to_le_bytes());
    // The lines of PCI and power management are level triggered, active high.
    for line in [super::power::IRQ, 10, 11] {
        body.extend_from_slice(&[2, 10, 0, line, line, 0, 0, 0, 0x0d, 0]);
    }
    // Every processor receives the non-maskable interrupt at its second pin.
    body.extend_from_slice(&[4, 6, 0xff, 0, 0, 1]);
    header(b"APIC", 3, &body)
}

/// How to talk to the security chip: a client, no area for control, and the
/// interface with registers at its fixed address.
fn security() -> Vec<u8> {
    let mut body = vec![0; 12];
    body.extend_from_slice(&6u32.to_le_bytes());
    header(b"TPM2", 4, &body)
}

/// Offsets of the addresses in the fixed table.
const FACS_FIELD: usize = 36;
const DSDT_FIELD: usize = 40;
const DSDT_FIELD_64: usize = 140;

fn fixed(power: u16) -> Vec<u8> {
    let power = power as u32;
    let mut table = header(b"FACP", 3, &[0; 244 - 36]);
    let mut set = |at: usize, bytes: &[u8]| table[at..at + bytes.len()].copy_from_slice(bytes);
    set(46, &(super::power::IRQ as u16).to_le_bytes());
    set(48, &0xb2u32.to_le_bytes());
    set(52, &[0xf1, 0xf0]);
    set(56, &power.to_le_bytes());
    set(64, &(power + 4).to_le_bytes());
    set(76, &(power + 8).to_le_bytes());
    set(80, &EVENTS.to_le_bytes());
    // Lengths of event, control, second control, timer and general event block
    set(88, &[4, 2, 0, 4, 4]);
    // No deeper sleep states of a processor
    set(96, &0xffffu16.to_le_bytes());
    set(98, &0xffffu16.to_le_bytes());
    set(108, &[0x32]);
    // There are devices on the ISA bridge and a keyboard controller.
    set(109, &3u16.to_le_bytes());
    // The cache can be flushed, processors halt, the sleep button is absent,
    // the clock does not wake the machine, and a register restarts it.
    set(112, &(1u32 | 1 << 2 | 1 << 5 | 1 << 6 | 1 << 10).to_le_bytes());
    let mut register = |at: usize, bits: u8, port: u32| {
        set(at, &[1, bits, 0, 0]);
        set(at + 4, &(port as u64).to_le_bytes());
    };
    register(116, 8, 0xcf9);
    register(148, 32, power);
    register(172, 16, power + 4);
    register(208, 32, power + 8);
    register(220, 32, EVENTS);
    table[128] = 6;
    table
}

/// Commands for the firmware. Each has 128 bytes.
#[derive(Default)]
struct Loader(Vec<u8>);

impl Loader {
    fn command(&mut self, code: u32, names: &[&str], rest: &[u8]) {
        let start = self.0.len();
        self.0.extend_from_slice(&code.to_le_bytes());
        for name in names {
            let mut field = [0; 56];
            field[..name.len()].copy_from_slice(name.as_bytes());
            self.0.extend_from_slice(&field);
        }
        self.0.extend_from_slice(rest);
        self.0.resize(start + 128, 0);
    }

    fn allocate(&mut self, file: &str, align: u32, low: bool) {
        let mut rest = align.to_le_bytes().to_vec();
        rest.push(if low { 2 } else { 1 });
        self.command(1, &[file], &rest);
    }

    /// Adds the address of the tables to a field that holds an offset.
    fn pointer(&mut self, file: &str, field: usize, size: u8) {
        let mut rest = (field as u32).to_le_bytes().to_vec();
        rest.push(size);
        self.command(2, &[file, TABLES], &rest);
    }

    fn checksum(&mut self, file: &str, field: usize, start: usize, length: usize) {
        let rest = [field, start, length].map(|value| (value as u32).to_le_bytes()).concat();
        self.command(3, &[file], &rest);
    }
}

/// The files that the firmware looks for. `power` is where the firmware
/// places the registers of the power management.
pub(super) fn files(cpus: u32, low_memory: u32, power: u16, tpm: bool) -> Vec<(&'static str, Vec<u8>)> {
    let mut loader = Loader::default();
    loader.allocate(TABLES, 64, false);
    loader.allocate(POINTER, 16, true);

    // The first structure needs an alignment of 64 bytes and no checksum.
    let mut tables = vec![0; 64];
    tables[..4].copy_from_slice(b"FACS");
    tables[4] = 64;
    tables[32] = 1;
    let mut add = |loader: &mut Loader, table: Vec<u8>, pointers: &[(usize, usize)]| {
        let start = tables.len();
        let length = table.len();
        tables.extend_from_slice(&table);
        for &(field, size) in pointers {
            loader.pointer(TABLES, start + field, size as u8);
        }
        loader.checksum(TABLES, start + 9, start, length);
        tables.resize(tables.len().next_multiple_of(8), 0);
        start
    };
    let code = add(&mut loader, header(b"DSDT", 2, &devices(cpus, low_memory, tpm)), &[]);
    let mut table = fixed(power);
    table[FACS_FIELD..FACS_FIELD + 4].fill(0);
    table[DSDT_FIELD..DSDT_FIELD + 4].copy_from_slice(&(code as u32).to_le_bytes());
    table[DSDT_FIELD_64..DSDT_FIELD_64 + 8].copy_from_slice(&(code as u64).to_le_bytes());
    let facp = add(&mut loader, table, &[(FACS_FIELD, 4), (DSDT_FIELD, 4), (DSDT_FIELD_64, 8)]);
    let madt = add(&mut loader, interrupts(cpus), &[]);
    let mut all = vec![facp, madt];
    if tpm {
        all.push(add(&mut loader, security(), &[]));
    }
    let list: Vec<u8> = all.iter().flat_map(|at| (*at as u64).to_le_bytes()).collect();
    let fields: Vec<_> = (0..all.len()).map(|i| (36 + 8 * i, 8)).collect();
    let root = add(&mut loader, header(b"XSDT", 1, &list), &fields);

    let mut pointer = vec![0; 36];
    pointer[..8].copy_from_slice(b"RSD PTR ");
    pointer[9..15].copy_from_slice(b"ANYOS ");
    pointer[15] = 2;
    pointer[20] = 36;
    pointer[24..32].copy_from_slice(&(root as u64).to_le_bytes());
    loader.pointer(POINTER, 24, 8);
    loader.checksum(POINTER, 8, 0, 20);
    loader.checksum(POINTER, 32, 0, 36);
    vec![(TABLES, tables), (POINTER, pointer), (LOADER, loader.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Does what the firmware does with the files.
    fn load(cpus: u32) -> (Vec<u8>, Vec<u8>) {
        const BASE: u64 = 0x7f00_0000;
        let files = files(cpus, 0xc000_0000, 0x600, true);
        let [(_, mut tables), (_, mut pointer), (_, script)] = <[_; 3]>::try_from(files).unwrap();
        assert_eq!(script.len() % 128, 0);
        let number = |bytes: &[u8]| u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        for command in script.chunks_exact(128) {
            let file = if command[4..].starts_with(TABLES.as_bytes()) { &mut tables } else { &mut pointer };
            match number(command) {
                1 => assert!(number(&command[60..]).is_power_of_two()),
                2 => {
                    let (at, size) = (number(&command[116..]), command[120] as usize);
                    let mut value = [0; 8];
                    value[..size].copy_from_slice(&file[at..at + size]);
                    let value = u64::from_le_bytes(value) + BASE;
                    file[at..at + size].copy_from_slice(&value.to_le_bytes()[..size]);
                }
                3 => {
                    let [at, start, length] = [60, 64, 68].map(|i| number(&command[i..]));
                    assert_eq!(file[at], 0);
                    let sum = file[start..start + length].iter().fold(0u8, |a, b| a.wrapping_add(*b));
                    file[at] = sum.wrapping_neg();
                }
                code => panic!("command {code}"),
            }
        }
        assert_eq!(u64::from_le_bytes(pointer[24..32].try_into().unwrap()) - BASE, find(&tables, b"XSDT") as u64);
        (tables, pointer)
    }

    fn find(tables: &[u8], name: &[u8; 4]) -> usize {
        (0..tables.len()).step_by(8).find(|i| tables[*i..].starts_with(name)).unwrap()
    }

    #[test]
    fn the_firmware_gets_valid_tables() {
        for cpus in [1, 2, 16] {
            let (tables, pointer) = load(cpus);
            assert_eq!(pointer.iter().fold(0u8, |a, b| a.wrapping_add(*b)), 0);
            for name in [b"DSDT", b"FACP", b"APIC", b"TPM2", b"XSDT"] {
                let start = find(&tables, name);
                let length = u32::from_le_bytes(tables[start + 4..start + 8].try_into().unwrap()) as usize;
                let sum = tables[start..start + length].iter().fold(0u8, |a, b| a.wrapping_add(*b));
                assert_eq!(sum, 0, "{name:?}");
                if let Ok(dir) = std::env::var("AVM_ACPI_OUT") {
                    let file = format!("{dir}/{}-{cpus}.dat", String::from_utf8_lossy(name));
                    std::fs::write(file, &tables[start..start + length]).unwrap();
                }
            }
            let fixed = find(&tables, b"FACP");
            let code = u32::from_le_bytes(tables[fixed + 40..fixed + 44].try_into().unwrap());
            assert_eq!(code as usize - 0x7f00_0000, find(&tables, b"DSDT"));
        }
    }

    #[test]
    fn names_and_numbers_have_their_short_form() {
        assert_eq!(aml::eisa(b"PNP0A03"), [0x0c, 0x41, 0xd0, 0x0a, 0x03]);
        assert_eq!(aml::integer(1), [1]);
        assert_eq!(aml::integer(0x1234), [0x0b, 0x34, 0x12]);
        let long = aml::package(&vec![aml::integer(0x55); 100]);
        assert_eq!(long[..4], [0x12, 0x4b, 0x0c, 100]);
        assert_eq!(long.len(), 1 + 0xcb);
    }
}
