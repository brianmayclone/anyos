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

/// Whether it also builds the program that uses the driver.
pub fn has_program(makefile: &str, root: &str) -> bool {
    makefile.contains("build/$(NAME)-test") && path::exists(&format!("{root}/test"))
}

/// Runs a driver in a small anyOS of its own, a virtual machine.
pub const TESTER: &str = "/System/bin/avm";
const INTERFACE: &str = "/System/share/avm/anyos_module.h";
const TEST_SYSTEM: &str = "/System/share/avm/driver-test.img.gz";

/// Whether this anyOS brings the system that drivers are tested in.
pub fn can_test() -> bool {
    path::exists(TESTER) && path::exists(TEST_SYSTEM)
}

/// Gives the project the interface of this kernel, which anyOS brings along.
/// False when it has none for it. Then the build loads the published one.
pub fn provide_interface(root: &str, kernel: &str) -> bool {
    let commit = format!("{root}/sdk/commit");
    let file = format!("{root}/sdk/drivers/module/include/anyos_module.h");
    if path::exists(&file) && anyos_std::fs::read_to_string(&commit).is_ok_and(|c| c.trim() == kernel) {
        return true;
    }
    let shipped = anyos_std::fs::read_to_string(INTERFACE).unwrap_or_default();
    let Some(header) = interface_for(&shipped, kernel) else { return false };
    let mut folder = String::from(root);
    for name in ["sdk", "drivers", "module", "include"] {
        folder = format!("{folder}/{name}");
        anyos_std::fs::mkdir(&folder);
    }
    // The commit comes last, it says that the file is complete.
    anyos_std::fs::write_bytes(&file, header.as_bytes()).is_ok()
        && anyos_std::fs::write_bytes(&commit, format!("{kernel}\n").as_bytes()).is_ok()
}

/// Whether the interface and the test system are of another version than the
/// running kernel, as after an update until the next start. No driver could be
/// built then that runs in both.
pub fn outdated(kernel: &str) -> bool {
    belongs_to_another(&anyos_std::fs::read_to_string(INTERFACE).unwrap_or_default(), kernel)
}
fn belongs_to_another(shipped: &str, kernel: &str) -> bool {
    !kernel.is_empty() && kernel_of(shipped).is_some_and(|(own, _)| !own.is_empty() && own != kernel)
}

fn interface_for<'a>(shipped: &'a str, kernel: &str) -> Option<&'a str> {
    kernel_of(shipped).filter(|(own, _)| !kernel.is_empty() && *own == kernel).map(|(_, header)| header)
}
/// The first line of the shipped file names its kernel.
fn kernel_of(shipped: &str) -> Option<(&str, &str)> {
    let (first, header) = shipped.split_once('\n')?;
    Some((first.strip_prefix("/* anyOS ")?.strip_suffix(" */")?, header))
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
pub fn files(name: &str) -> [(&'static str, String); 8] {
    [
        ("Makefile", MAKEFILE.replace("@NAME@", name)),
        ("src/driver.c", String::from(SOURCE)),
        ("compile_flags.txt", format!("{}\n-DANYOS_MODULE=\"{name}\"\n", FLAGS.replace(' ', "\n"))),
        ("test/test.c", String::from(PROGRAM)),
        ("test/test.h", String::from(TEST_HEADER)),
        ("test/main.c", String::from(TEST_MAIN)),
        // The editor takes the nearest of these files.
        ("test/compile_flags.txt", format!("-std=gnu11\n-Wall\n-Wextra\n-DDEVICE=\"/dev/{name}\"\n")),
        (".gitignore", String::from("/build/\n/.cache/\n/.anycode-workspace\n/sdk/\n")),
    ]
}

const FLAGS: &str = "-std=gnu11 -Wall -Wextra -ffreestanding -fno-pic -mno-red-zone -mgeneral-regs-only \
-mcmodel=kernel -fno-stack-protector -fno-omit-frame-pointer -Isdk/drivers/module/include";

const MAKEFILE: &str = r#"# anyOS driver for x86-64
#
# A driver runs only on the anyOS version it was built for. KERNEL is the
# version's commit, as printed by /System/bin/uname -v. anyOS Studio passes it.
# anyOS Studio puts the matching interface into sdk/. When it is missing there, it is
# loaded from the published sources.
NAME := @NAME@
KERNEL ?= $(shell cat sdk/commit 2>/dev/null)
SOURCES := https://github.com/brianmayclone/anyos.git

# -Og keeps every step visible for the debugger, release is for the finished driver.
PROFILE ?= debug
OPTIMIZE := $(if $(filter release,$(PROFILE)),-O2,-Og)

CFLAGS := -std=gnu11 $(OPTIMIZE) -g -Wall -Wextra -ffreestanding -fno-pic -mno-red-zone \
	-mgeneral-regs-only -mcmodel=kernel -fno-stack-protector \
	-fno-omit-frame-pointer \
	-Isdk/drivers/module/include \
	-DANYOS_KERNEL='"$(KERNEL)"' -DANYOS_MODULE='"$(NAME)"'
OBJECTS := $(patsubst src/%.c,build/%.o,$(wildcard src/*.c))

.PHONY: all
all: build/$(NAME).mod $(if $(wildcard test/*.c),build/$(NAME)-test)

build/$(NAME).mod: $(OBJECTS)
	ld -r -d $^ -o $@

# Everything is built again after a change between debug and release.
ifneq ($(PROFILE),$(shell cat build/profile 2>/dev/null))
.PHONY: build/profile
endif
build/profile:
	@mkdir -p build
	@echo $(PROFILE) > $@

build/%.o: src/%.c Makefile sdk/commit build/profile
	@mkdir -p build
	gcc $(CFLAGS) -MMD -c $< -o $@

# An ordinary Linux program that uses the driver. It runs without libraries.
build/$(NAME)-test: $(wildcard test/*.c test/*.h) Makefile
	@mkdir -p build
	gcc -std=gnu11 -O1 -g -fno-omit-frame-pointer -Wall -Wextra -static -DDEVICE='"/dev/$(NAME)"' $(filter %.c,$^) -o $@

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
 * the registers with those from its documentation.
 *
 * Programs find it as a file below /dev with the driver's name. They write a
 * number and read its factorial. test/test.c is such a program. */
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
static struct ak_semaphore *turn; /* one program after the other uses the device */
static uint32_t file;

enum { SECOND = 1000000 }; /* in microseconds */
enum { LARGEST = 12 }; /* its factorial still fits into 32 bits */
/* Errors as Linux programs know them, returned as negative numbers. */
enum { EIO = 5, ENOMEM = 12, EFAULT = 14, ENODEV = 19, EINVAL = 22 };

static uint32_t get(unsigned offset) { return registers[offset / 4]; }
static void set(unsigned offset, uint32_t value) { registers[offset / 4] = value; }
/* The device takes addresses only as a whole, not in two halves. */
static void set_long(unsigned offset, uint64_t value) { *(volatile uint64_t *)(registers + offset / 4) = value; }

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
	set_long(DMA_SOURCE, source);
	set_long(DMA_DESTINATION, destination);
	set_long(DMA_BYTES, PAGE / 2);
	set_long(DMA_COMMAND, DMA_START | DMA_INTERRUPT | command);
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

/* What a program sees that has opened the file. */
struct session {
	char answer[16];
	size_t length;
};

static int64_t session_open(void *context, int flags, void **session)
{
	(void)context, (void)flags;
	*session = ak_alloc(sizeof(struct session));
	return *session ? 0 : -ENOMEM;
}

static void session_close(void *context)
{
	ak_free(context);
}

/* The address belongs to the program, so only these functions may use it:
 * ak_from_user and ak_to_user. They fail when the program has no memory there. */
static int64_t session_write(void *context, uint64_t user, size_t bytes, int nonblock)
{
	struct session *session = context;
	char text[8];
	uint32_t number = 0, result;
	size_t digits = 0;

	(void)nonblock;
	if (bytes == 0 || bytes > sizeof text)
		return -EINVAL;
	if (!ak_from_user(text, user, bytes))
		return -EFAULT;
	for (; digits < bytes && text[digits] >= '0' && text[digits] <= '9' && number <= LARGEST; digits++)
		number = number * 10 + text[digits] - '0';
	if (digits == 0 || number > LARGEST || (digits < bytes && text[digits] != '\n'))
		return -EINVAL;

	ak_down(turn, AK_FOREVER);
	int computed = factorial(number, &result);
	ak_up(turn);
	if (!computed)
		return -EIO;

	char reversed[10];
	digits = 0;
	do
		reversed[digits++] = '0' + result % 10;
	while (result /= 10);
	session->length = 0;
	while (digits)
		session->answer[session->length++] = reversed[--digits];
	session->answer[session->length++] = '\n';
	return bytes;
}

/* Every answer can be read once, after that the file is at its end. */
static int64_t session_read(void *context, uint64_t user, size_t bytes, int nonblock)
{
	struct session *session = context;

	(void)nonblock;
	if (session->length == 0)
		return 0;
	if (bytes < session->length)
		return -EINVAL;
	if (!ak_to_user(user, session->answer, session->length))
		return -EFAULT;
	bytes = session->length;
	session->length = 0;
	return bytes;
}

static const struct ak_file_ops operations = {
	.close = session_close,
	.read = session_read,
	.write = session_write,
};

/* Stops the device first, then gives everything back. */
static void clean_up(void)
{
	if (file)
		ak_device_free(file);
	bus_master(0);
	if (irq > 0)
		ak_irq_close(&device, irq);
	if (registers)
		ak_unmap((void *)registers, PAGE);
	if (page)
		ak_pages_free(1, AK_PAGES_RUN, &page);
	if (done)
		ak_semaphore_free(done);
	if (turn)
		ak_semaphore_free(turn);
}

/* Runs in its own thread when the driver is loaded. Returns 0 on success. */
int anyos_module_init(void)
{
	uint32_t result = 0;

	if (!find()) {
		ak_log("The device was not found");
		return -ENODEV;
	}
	ak_pci_bars(&device);
	registers = ak_map_range(device.bar[0].address, PAGE, AK_UNCACHED);
	done = ak_semaphore_new(0);
	turn = ak_semaphore_new(1);
	if (!registers || !done || !turn || !ak_pages_alloc(1, AK_PAGES_RUN, &page)) {
		ak_log("There is not enough memory");
		clean_up();
		return -ENOMEM;
	}
	bus_master(1);
	irq = ak_irq_open(&device, on_interrupt, 0);
	if (irq <= 0) {
		ak_log("The device has no interrupt");
		clean_up();
		return -EIO;
	}

	/* A breakpoint here shows the device at work. */
	if (!factorial(5, &result) || result != 120) {
		ak_log("The device did not compute");
		clean_up();
		return -EIO;
	}
	ak_log("The device computed 5! = 120");
	if (!check_dma()) {
		ak_log("The device did not transfer memory");
		clean_up();
		return -EIO;
	}
	ak_log("The device transferred memory both ways");

	/* From here on programs can use the driver. */
	file = ak_device_new("/dev/" ANYOS_MODULE, 240, 0, 0666, NULL, session_open, NULL, &operations);
	if (!file) {
		ak_log("The file below /dev could not be created");
		clean_up();
		return -EIO;
	}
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

const PROGRAM: &str = r#"/* Uses the driver like any other Linux program. "Run Test Program" runs all
 * tests in a virtual machine, and the test view also runs single ones. */
#include <errno.h>
#include <fcntl.h>
#include <string.h>
#include <unistd.h>
#include "test.h"

static int open_device(void)
{
	int file = open(DEVICE, O_RDWR);
	CHECK(file >= 0);
	return file;
}

/* Writes a number and compares the answer. */
static void check(int file, const char *number, const char *expected)
{
	char answer[32] = "";

	CHECK(write(file, number, strlen(number)) == (ssize_t)strlen(number));
	CHECK(read(file, answer, sizeof answer - 1) > 0);
	answer[strcspn(answer, "\n")] = 0;
	printf("%s! = %s\n", number, answer);
	CHECK(strcmp(answer, expected) == 0);
	CHECK(read(file, answer, sizeof answer) == 0);
}

TEST(factorials)
{
	int file = open_device();

	check(file, "0", "1");
	check(file, "5", "120");
	check(file, "12", "479001600");
	close(file);
}

/* The driver has to refuse what it cannot do. */
TEST(wrong_numbers)
{
	int file = open_device();

	CHECK(write(file, "13", 2) == -1 && errno == EINVAL);
	CHECK(write(file, "abc", 3) == -1 && errno == EINVAL);
	close(file);
}

TEST(wrong_address)
{
	int file = open_device();
	void *volatile nowhere = (void *)8;

	CHECK(write(file, nowhere, 2) == -1 && errno == EFAULT);
	close(file);
}
"#;

const TEST_HEADER: &str = r#"/* TEST(name) { ... } makes a test, in any file of this folder. It has
 * succeeded when no CHECK in it has failed. */
#pragma once
#include <stdio.h>

struct test {
	const char *name;
	void (*run)(void);
	struct test *next;
};
void add_test(struct test *test);
extern int failures;

#define TEST(NAME) \
	static void test_##NAME(void); \
	__attribute__((constructor)) static void add_##NAME(void) \
	{ \
		static struct test test = { #NAME, test_##NAME, NULL }; \
		add_test(&test); \
	} \
	static void test_##NAME(void)

/* A mistake appears in the list of problems and leads to this line. */
#define CHECK(condition) \
	do { \
		if (!(condition)) { \
			printf("%s:%d:1: error: %s is not true\n", __FILE__, __LINE__, #condition); \
			failures++; \
		} \
	} while (0)
"#;

const TEST_MAIN: &str = r#"/* Runs the tests that the arguments name, or all of them. anyOS Studio reads the
 * lines that begin with "test". */
#include <string.h>
#include "test.h"

int failures;
static struct test *first, **last = &first;

void add_test(struct test *test)
{
	*last = test;
	last = &test->next;
}

static int chosen(const char *name, int count, char **names)
{
	for (int i = 0; i < count; i++)
		if (strcmp(name, names[i]) == 0)
			return 1;
	return count == 0;
}

int main(int count, char **names)
{
	int failed = 0;

	/* Nothing is lost when a test crashes. */
	setvbuf(stdout, NULL, _IOLBF, 0);
	for (struct test *test = first; test; test = test->next) {
		if (!chosen(test->name, count - 1, names + 1))
			continue;
		failures = 0;
		printf("test %s\n", test->name);
		test->run();
		printf("test %s ... %s\n", test->name, failures ? "FAILED" : "ok");
		failed |= failures != 0;
	}
	return failed;
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_is_recognised() {
        let [(_, makefile), _, (_, flags), ..] = files("my-driver");
        assert_eq!(driver_name(&makefile).as_deref(), Some("my-driver"));
        assert_eq!(driver_name("NAME := demo\nall:\n"), None);
        assert_eq!(driver_name(&makefile.replace("my-driver", "../x")), None);
        assert!(flags.lines().any(|l| l == "-Isdk/drivers/module/include"));
        // The editor has to see the same code as the compiler.
        assert!(FLAGS.split(' ').all(|flag| makefile.contains(flag)));
    }

    #[test]
    fn the_interface_belongs_to_one_kernel() {
        let shipped = "/* anyOS 12ab+34 */\n#pragma once\n";
        assert_eq!(interface_for(shipped, "12ab+34"), Some("#pragma once\n"));
        assert_eq!(interface_for(shipped, "12ab"), None);
        assert_eq!(interface_for("/* anyOS  */\n", ""), None);
        assert_eq!(interface_for("", "12ab"), None);
        assert!(belongs_to_another(shipped, "12ab"));
        assert!(!belongs_to_another(shipped, "12ab+34"));
        // Nothing is known, then nothing stands in the way.
        assert!(!belongs_to_another(shipped, "") && !belongs_to_another("", "12ab"));
        assert!(!belongs_to_another("/* anyOS  */\n", "12ab"));
    }

    #[test]
    fn names_the_kernel_accepts() {
        assert_eq!(module_name("MyDriver  2!"), "mydriver-2");
        assert_eq!(module_name("ÄÖ"), "driver");
        assert!(valid(&module_name(&"x".repeat(100))));
    }
}
