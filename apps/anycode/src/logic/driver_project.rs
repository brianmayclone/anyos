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
-mcmodel=kernel -fno-stack-protector -Isdk/drivers/module/include";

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

const SOURCE: &str = r#"/* An anyOS driver. anyos_module.h describes everything it can use. */
#include "anyos_module.h"

/* Runs in its own thread when the driver is loaded. Returns 0 on success. */
int anyos_module_init(void)
{
	struct ak_pci device;
	unsigned count = 0;

	/* Look for your hardware here, by device.vendor and device.device. */
	while (ak_pci_at(count, &device))
		count++;

	ak_log(count ? "Hello, I can see PCI devices" : "Hello, there are no PCI devices");
	return 0;
}

/* Runs when the driver is unloaded. Stop the hardware, close interrupts, end
 * threads and release all memory before returning 0. */
int anyos_module_exit(void)
{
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
