//! What the developer signs for a driver of a visit.
//! rustc --edition 2021 --test tests/drivers/permit.rs -o /tmp/permit && /tmp/permit
extern crate alloc;
#[path = "../../drivers/module/permit.rs"]
mod permit;
use permit::*;

const HEADER: &str = include_str!("../../drivers/module/include/anyos_module.h");
const SERVICES: &str = include_str!("../../kernel/src/drivers/module/services.rs");

fn example() -> Permit {
    Permit { purpose: Purpose::Visit { number: [7; 16], kernel: "0123abcd".into() }, name: "card-reader".into(), at: (2, 31, 7), vendor: 0x10ec, device: 0x525a, sum: [9; 32] }
}

#[test]
fn there_is_one_text_for_each_permission() {
    let text = example().text();
    assert!(text.len() <= MOST);
    assert_eq!(Permit::parse(text.as_bytes()), Some(example()));
    for other in [text.replace("525a", "525A"), format!("{text}\n"), text.trim_end().into(), text.replace('\n', "\r\n"),
                  text.replace("v1", "v2"), text.replace("card-reader", "card reader"), text.replace("card-reader", ""),
                  text.replace("0909", "+909"), text.replace("device 02", "device +2")] {
        assert_eq!(Permit::parse(other.as_bytes()), None, "{other:?}");
    }
}

#[test]
fn a_permission_to_stay_is_another_one() {
    let stays = Permit { purpose: Purpose::Stay { computer: [7; 16], interface: 1 }, ..example() };
    let text = stays.text();
    assert!(text.len() <= MOST);
    assert_eq!(Permit::parse(text.as_bytes()), Some(stays));
    let tries = example().text();
    let mixed = [text.replace("kept", "visit"), tries.replace("visit driver", "kept driver"), text.replace("computer", "visit"),
                 text.replace("interface 1", "interface 01"), text.replace("interface 1", "interface +1"), text.replace("interface 1", "kernel 1"),
                 text.replace("interface 1", "interface 4294967296")];
    for other in mixed {
        assert_eq!(Permit::parse(other.as_bytes()), None, "{other:?}");
    }
}

/// What drivers that stay were built with. The first line is the version.
///
/// If this fails: a new service needs a new line here and nothing else. Any
/// other change breaks drivers on the computers of testers. Then the old one
/// has to go on working under its name, or INTERFACE counts up.
const RECORDED: &str = "\
version 1
int anyos_module_init(void);
int anyos_module_exit(void);
void ak_log(const char *text);
void ak_log_from(const char *module, const char *text);
void *ak_alloc(size_t bytes);
void ak_free(void *);
enum { AK_PAGES_RUN = 1 };
int ak_pages_alloc(size_t pages, unsigned flags, uint64_t *addresses);
void ak_pages_free(size_t pages, unsigned flags, const uint64_t *addresses);
void *ak_ram(uint64_t physical);
uint64_t ak_physical(const void *);
enum { AK_CACHED, AK_COMBINED, AK_UNCACHED };
void *ak_map_pages(const uint64_t *addresses, size_t pages, int caching);
void *ak_map_range(uint64_t physical, uint64_t bytes, int caching);
void ak_unmap(void *, uint64_t bytes);
uint64_t ak_time_ns(void);
uint64_t ak_calendar_us(void);
void ak_spin_us(uint32_t us);
void ak_relax(void);
void ak_sleep_us(uint64_t us);
int ak_thread(void (*entry)(void *), void *arg);
uint32_t ak_thread_id(void);
unsigned ak_cpu(void);
unsigned ak_cpus(void);
uint64_t ak_cpu_hz(void);
struct ak_semaphore *ak_semaphore_new(unsigned count);
void ak_semaphore_free(struct ak_semaphore *);
int ak_down(struct ak_semaphore *, uint64_t timeout_us);
int ak_try_down(struct ak_semaphore *);
void ak_up(struct ak_semaphore *);
struct ak_pci { uint8_t bus, slot, function, revision; uint16_t vendor, device, subsystem_vendor, subsystem_device; uint32_t class_code; struct { uint64_t address, bytes; } bar[6]; };
int ak_pci_at(unsigned index, struct ak_pci *);
void ak_pci_bars(struct ak_pci *);
int ak_pci_read(const struct ak_pci *, unsigned offset, unsigned width, uint32_t *);
int ak_pci_write(const struct ak_pci *, unsigned offset, unsigned width, uint32_t);
int ak_irq_open(const struct ak_pci *, void (*handler)(void *), void *arg);
void ak_irq_close(const struct ak_pci *, int irq);
void ak_random(void *, size_t);
enum { AK_KILLED = 2 };
int ak_interrupted(void);
int ak_power(const struct ak_pci *, int (*suspend)(void *), void (*resume)(void *), void *context);
";

#[test]
fn the_interface_for_drivers_that_stay_is_the_recorded_one() {
    // Without comments, and every declaration in one line.
    let mut plain = String::new();
    let mut rest = HEADER;
    while let Some((before, after)) = rest.split_once("/*") {
        plain += before;
        rest = after.split_once("*/").unwrap().1;
    }
    plain += rest;
    let plain: Vec<&str> = plain.lines().filter(|l| !l.starts_with('#')).flat_map(str::split_whitespace).collect();
    let mut found = vec![format!("version {INTERFACE}")];
    let mut depth = 0;
    let mut one = String::new();
    for c in plain.join(" ").chars() {
        one.push(c);
        depth += (c == '{') as i32 - (c == '}') as i32;
        if c == ';' && depth == 0 {
            let line = core::mem::take(&mut one).trim().to_string();
            let name = |n: &str| line.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').any(|w| w == n);
            let types = ["AK_PAGES_RUN", "AK_CACHED", "AK_KILLED", "anyos_module_init", "anyos_module_exit"].iter().any(|n| name(n));
            if types || line.starts_with("struct ak_pci {") || services().iter().any(|s| line.contains(&format!("{s}("))) {
                found.push(line);
            }
        }
    }
    assert_eq!(found.len(), 1 + 6 + services().len());
    assert_eq!(found.join("\n"), RECORDED.trim_end());
}

/// The other side of the same agreement: how the kernel takes the arguments.
/// The same rules count as for `RECORDED`.
#[test]
fn the_kernel_takes_what_the_header_promises() {
    let code = [SERVICES, include_str!("../../kernel/src/drivers/module/device.rs")].concat();
    let words = code.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut found = String::new();
    for name in services() {
        let begin = format!("extern \"C\" fn {name}(");
        assert_eq!(words.matches(&begin).count(), 1, "{name}");
        let rest = &words[words.find(&begin).unwrap() + begin.len() - 1..];
        let end = rest.find(" {").unwrap();
        found += &format!("{name}{}\n", rest[..end].replace("( ", "(").replace(", )", ")"));
    }
    assert_eq!(found, include_str!("interface-1.txt"), "see RECORDED in this file for what to do");
    assert!(include_str!("permit.rs").contains(&format!("interface-{INTERFACE}.txt")), "a new version has a record of its own");
}

#[test]
fn dangerous_devices_stay_closed() {
    for (class, subclass, what) in [(1, 6, "disks"), (1, 8, "NVMe"), (3, 0, "displays"), (6, 1, "bridges"), (0x0c, 3, "USB"),
                                    (0x0c, 5, "SMBus"), (5, 0, "memory"), (8, 0, "interrupt controllers"), (0x0b, 0, "processors"),
                                    (0x0c, 0x80, "flash of the firmware"), (7, 0x80, "management engine")] {
        assert!(!device_class(class, subclass), "{what}");
    }
    for (class, subclass, what) in [(2, 0x80, "Wi-Fi"), (2, 0, "Ethernet"), (0xff, 0, "card readers"), (8, 5, "SD hosts"), (0x0d, 0x11, "Bluetooth"),
                                    (4, 3, "sound"), (0x11, 0x80, "sensors")] {
        assert!(device_class(class, subclass), "{what}");
    }
}

#[test]
fn every_service_exists_and_none_reaches_files_or_the_screen() {
    let list = SERVICES.split_once("\nexports! {").unwrap().1.split_once('}').unwrap().0;
    let all: Vec<&str> = list.split_whitespace().collect();
    assert_eq!(all.iter().filter(|name| service(name)).count(), 35);
    for name in all.iter().filter(|n| ["file", "acpi", "light", "display", "screen", "user", "device_", "fd_", "process", "memory", "area"].iter().any(|w| n.contains(w))) {
        assert!(!service(name), "{name}");
    }
}
