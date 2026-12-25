//! Projects for the anyOS kernel: the template and what its build needs.
//! The sources are those of the running anyOS, in a Git checkout of their own.
use alloc::{format, string::String};

/// Only the kernel template sets this in its Makefile.
const MARK: &str = "ANYOS_KERNEL_FOLDERS := ";

/// Folder of the anyOS sources below the project.
pub const SOURCES: &str = "anyos";
/// For the language server, below the project folder.
pub const MANIFEST: &str = "anyos/kernel/Cargo.toml";
/// Files the kernel uses although they lie outside its package.
pub const OUTSIDE: &[&str] = &["anyos/drivers", "anyos/libs/libzip/src", "anyos/libs/libzip_client/src"];
/// Opened when the sources are there.
pub const MAIN: &str = "anyos/kernel/src/main.rs";

pub fn is_kernel(makefile: &str) -> bool {
    makefile.lines().any(|l| l.starts_with(MARK))
}

/// The kernel with its debug information.
pub fn program(root: &str, release: bool) -> String {
    format!("{root}/build/kernel/x86_64-anyos/{}/anyos_kernel.elf", if release { "release" } else { "debug" })
}

/// A disk with this kernel, for the virtual machine.
pub fn disk(root: &str) -> String {
    format!("{root}/build/kernel.img")
}

/// File names below the project folder and their content.
pub fn files() -> [(&'static str, &'static str); 3] {
    [("Makefile", MAKEFILE), (".cargo/config.toml", CONFIG), (".gitignore", "/build/\n/.cache/\n/.anycode-workspace\n/anyos/\n/corefs/\n")]
}

const CONFIG: &str = r#"# The kernel has its own target and builds the Rust library for it.
[build]
target = "anyos/x86_64-anyos.json"
target-dir = "build/kernel"
# Known warnings of the kernel would hide errors, as in the build of anyOS.
rustflags = ["-Cforce-frame-pointers=yes", "-Awarnings"]

[unstable]
build-std = ["core", "alloc"]
build-std-features = ["compiler-builtins-mem"]
json-target-spec = true
profile-rustflags = true

[future-incompat-report]
frequency = "never"

[env]
ANYOS_AP_TRAMPOLINE = { value = "build/ap_trampoline.bin", relative = true }

# Less optimization shows more variables in the debugger. A kernel stack is
# too small for a build without any. Functions stay separate, because a
# breakpoint would miss the copies of one within others.
[profile.dev]
opt-level = 1
debug = "full"
rustflags = ["-Zinline-mir=no", "-Cllvm-args=-inline-threshold=-10000"]

[profile.dev.package."*"]
opt-level = 2
rustflags = []

# As the kernel of anyOS itself, but the debugger and crashes show lines.
[profile.release]
debug = "full"
"#;

const MAKEFILE: &str = r#"# anyOS kernel for x86-64
#
# anyos/ has the kernel with its drivers, corefs/ the CoreFS file system. Both
# are Git checkouts for you to change. They are loaded when they are missing,
# in the version ANYOS, as printed by /System/bin/uname -v. anyOS Studio passes it.
PROFILE ?= debug
ANYOS ?=
# A system built from changed sources is closest to the commit it started from.
VERSION := $(firstword $(subst +, ,$(ANYOS)))
ANYOS_URL := https://github.com/brianmayclone/anyos.git
COREFS_URL := https://github.com/corevm-team/corefs.git
# Large libraries that only programs use stay away. More folders can be added
# at any time: git -C anyos sparse-checkout add /apps/
ANYOS_KERNEL_FOLDERS := /kernel/ /drivers/ /third_party/uacpi/ /third_party/rtw89/ /third_party/wpa_core/ \
	/libs/ !/libs/libwx*/ /libs/libwxeui/ /libs/libwxecore/oleaut32.def !/libs/libwebview/ !/libs/libjs/ !/libs/anyrc*/ \
	!/libs/libanyui*/ !/libs/libgl*/ !/libs/libc*/ !/libs/libfont*/ \
	/bin/sysupdate/src/ /bootloader/ /buildsystem/mkimage/ /tests/**/*.rs \
	/x86_64-anyos.json /Cargo.lock /VERSION

K := anyos/kernel
ELF := build/kernel/x86_64-anyos/$(PROFILE)/anyos_kernel.elf
OBJECTS := $(patsubst %,build/asm/%.o,boot interrupts context_switch syscall_fast)
BOOT := build/stage1.bin build/stage2.bin build/mkimage
MKIMAGE := $(addprefix anyos/buildsystem/mkimage/src/,mkimage.c elf.c fat16.c fat16_populate.c \
	exfat.c gpt.c iso9660.c uefi_image.c arm64_image.c)
comma := ,
empty :=
export ANYOS_ASM_OBJECTS := $(subst $(empty) $(empty),$(comma),$(addprefix $(CURDIR)/,$(OBJECTS)))
export GIT_TERMINAL_PROMPT := 0

# The first call may have to load the sources, the second one builds.
.PHONY: all image clean
all: anyos/VERSION corefs/Cargo.toml
	@$(MAKE) --no-print-directory image

image: export ANYOS_VERSION := $(shell cat anyos/VERSION 2>/dev/null)
image: export ANYOS_SOURCE := $(shell git -C anyos rev-parse HEAD 2>/dev/null)+local
image: $(OBJECTS) build/ap_trampoline.bin $(BOOT)
	cd $(K) && cargo build $(if $(filter release,$(PROFILE)),--release)
	@mkdir -p build/root/System/etc build/root/System/bin
	@printf 'timeout=0\ndefault=0\n\n[anyOS]\nkernel=0\nparams=nogui\n' > build/boot.cfg
	@build/mkimage --stage1 build/stage1.bin --stage2 build/stage2.bin --kernel $(ELF) \
	  --output build/kernel.img --image-size 48 --sysroot build/root --fs-start 128 \
	  --boot-cfg build/boot.cfg --boot-logo $(K)/src/graphics/boot_logo.bin > build/image.log || \
	  { cat build/image.log; exit 1; }
	@echo "The kernel is ready: build/kernel.img"

build/asm/%.o: $(K)/asm/x86/%.asm
	@mkdir -p build/asm
	nasm -w-all -f elf64 -o $@ $<
build/ap_trampoline.bin: $(K)/asm/x86/ap_trampoline.asm
	@mkdir -p build
	nasm -w-all -f bin -o $@ $<
build/stage1.bin: $(wildcard anyos/bootloader/stage1/*.asm)
	@mkdir -p build
	nasm -w-all -f bin -o $@ anyos/bootloader/stage1/boot.asm
build/stage2.bin: $(wildcard anyos/bootloader/stage2/*.asm)
	@mkdir -p build
	nasm -w-all -f bin -I anyos/bootloader/stage2/ -o $@ anyos/bootloader/stage2/stage2.asm
build/mkimage: $(MKIMAGE)
	@mkdir -p build
	gcc -w -O2 -std=c99 -D_POSIX_C_SOURCE=200809L -o $@ $(MKIMAGE)

anyos/VERSION:
	@test -n "$(VERSION)" || { echo "error: The version of anyOS is unknown. Set ANYOS to its commit."; exit 1; }
	@echo "Loading the sources of anyOS $(VERSION)"
	@mkdir -p anyos && cd anyos && { test -d .git || git init -q .; } && \
	exec 2>.git/anycode.log && git config remote.origin.url $(ANYOS_URL) && \
	git config remote.origin.fetch '+refs/heads/main:refs/remotes/origin/main' && \
	git config remote.origin.promisor true && \
	git config remote.origin.partialclonefilter blob:none && \
	git fetch -q --depth 1 --filter=blob:none origin $(VERSION) && \
	git sparse-checkout set --no-cone $(patsubst %,'%',$(ANYOS_KERNEL_FOLDERS)) && \
	git checkout -q --force -B my-kernel $(VERSION) && \
	cp Cargo.lock kernel/Cargo.lock && git update-index --assume-unchanged kernel/Cargo.lock || { \
	cat .git/anycode.log; rm -f VERSION; echo "error: The sources of this anyOS could not be loaded."; \
	echo "Check the network. Versions that were not published have none."; exit 1; }
# The state of CoreFS at the time of that anyOS version
corefs/Cargo.toml: | anyos/VERSION
	@echo "Loading the sources of CoreFS"
	@{ test -d corefs/.git || git clone -q --filter=blob:none --no-checkout $(COREFS_URL) corefs; } && \
	git -C corefs checkout -q --force -B my-kernel \
	  $$(git -C corefs rev-list -1 --before="$$(git -C anyos log -1 --format=%cI $(VERSION))" origin/HEAD) || { \
	echo "error: The sources of CoreFS could not be loaded. Check the network."; exit 1; }

# The sources with your changes stay.
clean:
	rm -rf build
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_is_recognised() {
        let [(_, makefile), ..] = files();
        assert!(is_kernel(makefile));
        // The kinds of project must not be mistaken for each other.
        assert!(super::super::driver_project::driver_name(makefile).is_none());
        assert!(super::super::app_project::app_name(makefile).is_none());
        let [(_, driver), ..] = super::super::driver_project::files("demo");
        assert!(!is_kernel(&driver));
        assert!(program("/p", false).starts_with("/p/build/kernel/"));
    }
}
