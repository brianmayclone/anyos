//! Projects for anyOS drivers: the template and what its build needs.
use alloc::{format, string::String};

use crate::util::path;

/// Only the driver template sets this in its Makefile.
const MARK: &str = "ANYOS_KERNEL";

/// Name of the driver if this Makefile builds one.
pub fn driver_name(makefile: &str) -> Option<String> {
    let name = makefile.lines().find_map(|l| l.strip_prefix("NAME := "))?.trim();
    (makefile.contains(MARK) && valid(name)).then(|| String::from(name))
}
fn valid(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Runs a driver in a small anyOS of its own, a virtual machine.
pub const TESTER: &str = "/System/bin/avm";
const TEST_SYSTEM: &str = "/System/share/avm/driver-test.img.gz";

/// Whether this anyOS brings the system that drivers are tested in.
pub fn can_test() -> bool {
    path::exists(TESTER) && path::exists(TEST_SYSTEM)
}

/// The driver file that a build makes, below the project folder.
pub fn module(root: &str, name: &str) -> String {
    format!("{root}/build/{name}.mod")
}

/// "MyDriver 2" becomes "mydriver-2".
pub fn module_name(project: &str) -> String {
    let mut out = String::new();
    for c in project.chars().take(64) {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    String::from(if out.is_empty() { "driver" } else { out })
}

/// File names below the project folder and their content.
pub fn files(name: &str) -> [(&'static str, String); 4] {
    [
        ("Makefile", MAKEFILE.replace("@NAME@", name)),
        ("src/driver.c", String::from(SOURCE)),
        ("compile_flags.txt", format!("{}\n-DANYOS_MODULE=\"{name}\"\n", FLAGS.replace(' ', "\n"))),
        (".gitignore", String::from("/build/\n/sdk/\n")),
    ]
}

const FLAGS: &str = "-std=gnu11 -Wall -Wextra -ffreestanding -fno-pic -mno-red-zone -mgeneral-regs-only \
-mcmodel=kernel -fno-stack-protector -fno-omit-frame-pointer -Isdk/drivers/module/include";

const MAKEFILE: &str = r#"# anyOS driver for x86-64
#
# A driver runs only on the anyOS version it was built for. KERNEL is the
# version's commit, as printed by /System/bin/uname -v. anyCode passes it.
# The matching sources are loaded into sdk/ when they are missing.
NAME := @NAME@
KERNEL ?= $(shell cat sdk/commit 2>/dev/null)
SOURCES := https://github.com/brianmayclone/anyos.git

# -Og keeps every step visible for the debugger. Use -O2 for the finished driver.
OPTIMIZE ?= -Og

CFLAGS := -std=gnu11 $(OPTIMIZE) -g -Wall -Wextra -ffreestanding -fno-pic -mno-red-zone \
	-mgeneral-regs-only -mcmodel=kernel -fno-stack-protector \
	-fno-omit-frame-pointer \
	-Isdk/drivers/module/include \
	-DANYOS_KERNEL='"$(KERNEL)"' -DANYOS_MODULE='"$(NAME)"'
OBJECTS := $(patsubst src/%.c,build/%.o,$(wildcard src/*.c))

build/$(NAME).mod: $(OBJECTS)
	ld -r -d $^ -o $@

build/%.o: src/%.c Makefile sdk/commit
	@mkdir -p build
	gcc $(CFLAGS) -MMD -c $< -o $@

ifneq ($(KERNEL),$(shell cat sdk/commit 2>/dev/null))
.PHONY: sdk/commit
endif
sdk/commit:
	@case "$(KERNEL)" in \
	"") echo "error: The version of anyOS is unknown. Set KERNEL to its commit."; exit 1;; \
	*+*) echo "error: This anyOS was built from changed sources, which cannot be downloaded."; \
	    echo "Copy drivers/module from them to sdk/drivers/module and write $(KERNEL) to sdk/commit."; \
	    exit 1;; \
	esac
	@echo "Loading the sources of anyOS $(KERNEL)"
	@mkdir -p sdk && cd sdk && export GIT_TERMINAL_PROMPT=0 && \
	{ test -d .git || git init -q .; } && \
	exec 2>.git/anycode.log && git config remote.origin.url $(SOURCES) && \
	git config remote.origin.promisor true && \
	git config remote.origin.partialclonefilter blob:none && \
	git fetch -q --depth 1 --filter=blob:none origin $(KERNEL) && \
	git sparse-checkout set --no-cone /drivers/module/ /VERSION && \
	git -c advice.detachedHead=false checkout -q --force $(KERNEL) || { \
	cat .git/anycode.log; echo "error: The sources of this anyOS could not be loaded."; \
	echo "Check the network. Versions that were not published have none."; exit 1; }
	@echo $(KERNEL) > $@

.PHONY: clean
clean:
	rm -rf build

-include $(OBJECTS:.o=.d)
"#;

const SOURCE: &str = r#"/* An anyOS driver. anyos_module.h describes everything it can use.
 *
 * It drives the training device, a PCI card that exists in the virtual machine
 * for driver tests. For your own hardware, change VENDOR and DEVICE and replace
 * the registers with those from its documentation. */
#include "anyos_module.h"

enum { VENDOR = 0x1234, DEVICE = 0x11e8 };

/* Registers, as offsets in bytes. */
enum {
	IDENTIFICATION = 0x00,
	FACTORIAL = 0x08, /* write a number, read its factorial */
	STATUS = 0x20,
	INTERRUPTS = 0x24,
	ACKNOWLEDGE = 0x64,
	DMA_SOURCE = 0x80,
	DMA_DESTINATION = 0x88,
	DMA_BYTES = 0x90,
	DMA_COMMAND = 0x98,
};
enum { STATUS_INTERRUPT = 0x80 };
enum { DMA_START = 1, DMA_TO_MEMORY = 2, DMA_INTERRUPT = 4 };
enum { DEVICE_BUFFER = 0x40000, PAGE = 4096 };

static struct ak_pci device;
static volatile uint32_t *registers;
static struct ak_semaphore *done;
static uint64_t page; /* physical address of memory that the device can use */
static int irq;

enum { SECOND = 1000000 }; /* in microseconds */

static uint32_t get(unsigned offset) { return registers[offset / 4]; }
static void set(unsigned offset, uint32_t value) { registers[offset / 4] = value; }

/* Runs when the device has finished something. Keep it short, never wait here. */
static void on_interrupt(void *context)
{
	(void)context;
	set(ACKNOWLEDGE, get(INTERRUPTS));
	ak_up(done);
}

static int find(void)
{
	for (unsigned i = 0; ak_pci_at(i, &device); i++)
		if (device.vendor == VENDOR && device.device == DEVICE)
			return 1;
	return 0;
}

/* Only with bus mastering can the device access memory and send interrupts. */
static void bus_master(int on)
{
	uint32_t command;
	ak_pci_read(&device, 4, 2, &command);
	ak_pci_write(&device, 4, 2, on ? command | 6 : command & ~4u);
}

/* Lets the device compute and waits for its interrupt. */
static int factorial(uint32_t number, uint32_t *result)
{
	set(STATUS, STATUS_INTERRUPT);
	set(FACTORIAL, number);
	if (!ak_down(done, SECOND))
		return 0;
	*result = get(FACTORIAL);
	return 1;
}

/* The device copies between its own buffer and our page. */
static int transfer(uint64_t source, uint64_t destination, uint32_t command)
{
	set(DMA_SOURCE, source);
	set(DMA_SOURCE + 4, source >> 32);
	set(DMA_DESTINATION, destination);
	set(DMA_DESTINATION + 4, destination >> 32);
	set(DMA_BYTES, PAGE / 2);
	set(DMA_COMMAND, DMA_START | DMA_INTERRUPT | command);
	return ak_down(done, SECOND);
}

/* Writes a pattern to the device and reads it back into the other half. */
static int check_dma(void)
{
	volatile uint8_t *memory = ak_ram(page);
	for (unsigned i = 0; i < PAGE / 2; i++)
		memory[i] = i * 7;
	if (!transfer(page, DEVICE_BUFFER, 0) || !transfer(DEVICE_BUFFER, page + PAGE / 2, DMA_TO_MEMORY))
		return 0;
	for (unsigned i = 0; i < PAGE / 2; i++)
		if (memory[PAGE / 2 + i] != memory[i])
			return 0;
	return 1;
}

/* Stops the device first, then gives everything back. */
static void clean_up(void)
{
	bus_master(0);
	if (irq > 0)
		ak_irq_close(&device, irq);
	if (registers)
		ak_unmap((void *)registers, PAGE);
	if (page)
		ak_pages_free(1, AK_PAGES_RUN, &page);
	if (done)
		ak_semaphore_free(done);
}

/* Runs in its own thread when the driver is loaded. Returns 0 on success. */
int anyos_module_init(void)
{
	uint32_t result = 0;

	if (!find()) {
		ak_log("The device was not found");
		return -19;
	}
	ak_pci_bars(&device);
	registers = ak_map_range(device.bar[0].address, PAGE, AK_UNCACHED);
	done = ak_semaphore_new(0);
	if (!registers || !done || !ak_pages_alloc(1, AK_PAGES_RUN, &page)) {
		ak_log("There is not enough memory");
		clean_up();
		return -12;
	}
	bus_master(1);
	irq = ak_irq_open(&device, on_interrupt, 0);
	if (irq <= 0) {
		ak_log("The device has no interrupt");
		clean_up();
		return -5;
	}

	/* A breakpoint here shows the device at work. */
	if (!factorial(5, &result) || result != 120) {
		ak_log("The device did not compute");
		clean_up();
		return -5;
	}
	ak_log("The device computed 5! = 120");
	if (!check_dma()) {
		ak_log("The device did not transfer memory");
		clean_up();
		return -5;
	}
	ak_log("The device transferred memory both ways");
	return 0;
}

/* Runs when the driver is unloaded. */
int anyos_module_exit(void)
{
	clean_up();
	ak_log("Goodbye");
	return 0;
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_is_recognised() {
        let [(_, makefile), _, (_, flags), _] = files("my-driver");
        assert_eq!(driver_name(&makefile).as_deref(), Some("my-driver"));
        assert_eq!(driver_name("NAME := demo\nall:\n"), None);
        assert_eq!(driver_name(&makefile.replace("my-driver", "../x")), None);
        assert!(flags.lines().any(|l| l == "-Isdk/drivers/module/include"));
        // The editor has to see the same code as the compiler.
        assert!(FLAGS.split(' ').all(|flag| makefile.contains(flag)));
    }

    #[test]
    fn names_the_kernel_accepts() {
        assert_eq!(module_name("MyDriver  2!"), "mydriver-2");
        assert_eq!(module_name("ÄÖ"), "driver");
        assert!(valid(&module_name(&"x".repeat(100))));
    }
}
