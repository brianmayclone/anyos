//! Projects for anyOS apps in Rust: what their build needs beside the code.
//! The libraries come from the sources of the running anyOS.
use alloc::{format, string::String};

/// Only the app template sets this in its Makefile.
const MARK: &str = "ANYOS_LIBRARIES";
const TARGET: &str = "x86_64-anyos-user";

/// Name of the app if this Makefile builds one.
pub fn app_name(makefile: &str) -> Option<String> {
    let name = makefile.lines().find_map(|l| l.strip_prefix("NAME := "))?.trim();
    (makefile.contains(MARK) && valid(name)).then(|| String::from(name))
}
fn valid(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// Neither make nor LXE's arguments can take spaces: "My App" becomes "MyApp".
pub fn bundle_name(project: &str) -> String {
    project.chars().filter(|c| !c.is_whitespace()).take(64).collect()
}

pub fn bundle(root: &str, name: &str) -> String {
    format!("{root}/build/{name}.app")
}

/// The program in the bundle. It keeps its debug information.
pub fn program(root: &str, name: &str) -> String {
    format!("{}/{name}", bundle(root, name))
}

/// File names below the project folder and their content, without the form.
pub fn files(name: &str, package: &str) -> [(&'static str, String); 6] {
    let fill = |text: &str| text.replace("@NAME@", name).replace("@PACKAGE@", package).replace("@TARGET@", TARGET);
    [
        ("Cargo.toml", fill(CARGO)),
        (".cargo/config.toml", fill(CONFIG)),
        ("Makefile", fill(MAKEFILE)),
        ("Info.conf", fill(INFO)),
        ("src/main.rs", fill(MAIN)),
        (".gitignore", String::from("/build/\n/.cache/\n/.anycode-workspace\n/sdk/\n/target/\n")),
    ]
}

const CARGO: &str = r#"[package]
name = "@PACKAGE@"
version = "0.1.0"
edition = "2021"

[dependencies]
anyos_std = { path = "sdk/libs/stdlib" }
libanyui_client = { path = "sdk/libs/libanyui_client" }

# There are no tests without a standard library.
[[bin]]
name = "@PACKAGE@"
path = "src/main.rs"
test = false
bench = false

[workspace]
exclude = ["sdk"]

[profile.dev]
panic = "abort"
debug = "full"

[profile.release]
panic = "abort"
debug = "full"
"#;

const CONFIG: &str = r#"[build]
target = "sdk/@TARGET@.json"
rustflags = ["-Clink-arg=-Tsdk/libs/stdlib/link.ld", "-Cforce-frame-pointers=yes"]

[unstable]
build-std = ["core", "alloc"]
build-std-features = ["compiler-builtins-mem"]
json-target-spec = true
profile-rustflags = true

# The libraries are fast in every build, and only your own code gives warnings.
[profile.dev.package."*"]
opt-level = 2
rustflags = ["--cap-lints=allow"]

[profile.release.package."*"]
rustflags = ["--cap-lints=allow"]
"#;

const MAIN: &str = r#"#![no_std]
#![no_main]

use libanyui_client as ui;

#[path = "ui/main_form/mod.rs"]
mod main_form;

anyos_std::entry!(main);

fn main() {
    if !ui::init() {
        anyos_std::println!("The user interface is not available.");
        return;
    }
    let window = ui::Window::new("@NAME@", -1, -1, 640, 420);
    let form = main_form::MainForm::new();
    form.root().set_dock(ui::DOCK_FILL);
    window.add(form.root());
    window.on_close(|_| ui::quit());
    ui::run();
}
"#;

/// The commit whose libraries belong to the running system. They can be newer
/// than its kernel.
pub fn system_libraries() -> Option<String> {
    let text = anyos_std::fs::read_to_string("/System/share/anyos/libraries.commit").ok()?;
    let commit = text.trim();
    let digits = commit.split('+').next()?;
    (digits.len() >= 40 && digits.bytes().all(|b| b.is_ascii_hexdigit())).then(|| commit.into())
}

const INFO: &str = "id=local.@PACKAGE@
name=@NAME@
exec=@NAME@
version=0.1.0
category=Utilities
capabilities=dll,event,thread,pipe,shm
";

/// Up to 0.5.7570 the Makefile itself named the libraries. Such a project cannot
/// be built any more once the libraries of a newer anyOS need others.
/// Each pair is what stood there and what stands there now.
const RENEWED: [(&str, &str); 2] = [
    (
        r#"ANYOS_LIBRARIES := /libs/*_client/ /libs/stdlib/ /libs/dynlink/ /libs/libheap/ \
	/libs/libwifi/ /libs/libsyscall/ /libs/libgpu_abi/ /libs/libzip/ \
	/libs/libcompositor/src/title_actions.rs /libs/libanyui/src/dpi.rs \
	/x86_64-anyos-user.json /VERSION
"#,
        r#"# Names the libraries that apps need. Every version of anyOS has its own list.
ANYOS_LIBRARIES := libs/app-libraries.txt
"#,
    ),
    (
        r#"	git sparse-checkout set --no-cone $(foreach p,$(ANYOS_LIBRARIES),'$(p)') && \
"#,
        r#"	git show $(VERSION):$(ANYOS_LIBRARIES) >.git/anycode.list && \
	git sparse-checkout set --no-cone --stdin <.git/anycode.list && \
"#,
    ),
];

/// The Makefile with the libraries of the running system, if it still names
/// them itself. One that was changed there by hand stays as it is.
fn renewed(makefile: &str) -> Option<String> {
    app_name(makefile)?;
    RENEWED.iter().try_fold(String::from(makefile), |text, (old, new)| {
        text.contains(old).then(|| text.replacen(old, new, 1))
    })
}

/// Before a build. True if the Makefile was changed.
pub fn renew(root: &str) -> bool {
    let path = format!("{root}/Makefile");
    let new = anyos_std::fs::read_to_string(&path).ok().and_then(|text| renewed(&text));
    new.is_some_and(|text| anyos_std::fs::write_bytes(&path, text.as_bytes()).is_ok())
}

const MAKEFILE: &str = r#"# anyOS app for x86-64
#
# ANYOS is the version whose libraries are used, as in
# /System/share/anyos/libraries.commit. anyOS Studio passes it. The libraries are loaded into sdk/
# when they are missing or belong to another version.
NAME := @NAME@
PACKAGE := @PACKAGE@
PROFILE ?= debug
ANYOS ?= $(shell cat sdk/commit 2>/dev/null)
# A system built from changed sources is closest to the commit it started from.
VERSION := $(firstword $(subst +, ,$(ANYOS)))
SOURCES := https://github.com/brianmayclone/anyos.git
# Names the libraries that apps need. Every version of anyOS has its own list.
ANYOS_LIBRARIES := libs/app-libraries.txt

BUNDLE := build/$(NAME).app

.PHONY: app
app: sdk/commit
	cargo build $(if $(filter release,$(PROFILE)),--release)
	@mkdir -p $(BUNDLE)
	@cp Info.conf $(wildcard Icon.ico) $(BUNDLE)/
	@cp target/@TARGET@/$(PROFILE)/$(PACKAGE).elf $(BUNDLE)/$(NAME).new
	@mv -f $(BUNDLE)/$(NAME).new $(BUNDLE)/$(NAME)
	@echo "$(BUNDLE) is ready"

ifneq ($(VERSION),$(shell cat sdk/commit 2>/dev/null))
.PHONY: sdk/commit
endif
sdk/commit:
	@test -n "$(VERSION)" || { \
	echo "error: The version of anyOS is unknown. Set ANYOS to its commit."; exit 1; }
	@echo "Loading the libraries of anyOS $(VERSION)"
	@if ( mkdir -p sdk && cd sdk && export GIT_TERMINAL_PROMPT=0 && \
	{ test -d .git || git init -q .; } && \
	exec 2>.git/anycode.log && git config remote.origin.url $(SOURCES) && \
	git config remote.origin.promisor true && \
	git config remote.origin.partialclonefilter blob:none && \
	git fetch -q --depth 1 --filter=blob:none origin $(VERSION) && \
	git show $(VERSION):$(ANYOS_LIBRARIES) >.git/anycode.list && \
	git sparse-checkout set --no-cone --stdin <.git/anycode.list && \
	git -c advice.detachedHead=false checkout -q --force $(VERSION) ); \
	then echo $(VERSION) > $@; \
	elif cat sdk/.git/anycode.log; test -f $@; then echo "They could not be loaded. The older ones are used again."; \
	else echo "error: The libraries of this anyOS could not be loaded."; \
	echo "Check the network. Versions that were not published have none."; exit 1; fi

.PHONY: clean
clean:
	rm -rf build target
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_is_recognised() {
        let files = files("MyApp", "my_app");
        assert_eq!(app_name(&files[2].1).as_deref(), Some("MyApp"));
        assert_eq!(app_name("NAME := demo\nall:\n"), None);
        assert_eq!(app_name(&files[2].1.replace("NAME := MyApp", "NAME := ../x")), None);
        assert!(["@NAME@", "@PACKAGE@", "@TARGET@"].iter().all(|p| files.iter().all(|f| !f.1.contains(p))));
        assert_eq!(bundle_name(" My App 2"), "MyApp2");
    }

    #[test]
    fn older_makefiles_are_renewed_once() {
        let current = files("MyApp", "my_app")[2].1.clone();
        assert_eq!(renewed(&current), None);
        let older = RENEWED.iter().fold(current.clone(), |text, (old, new)| {
            assert!(text.contains(new));
            text.replacen(new, old, 1)
        });
        assert_eq!(renewed(&older).as_deref(), Some(current.as_str()));
        // Changed by hand, or no app at all.
        assert_eq!(renewed(&older.replace("/VERSION", "/VERSION /libs/own/")), None);
        assert_eq!(renewed(RENEWED[0].0), None);
    }
}
