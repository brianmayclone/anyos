#!/bin/sh
# The tests of anyOS Studio that need no window, on the build computer.
# tests/studio.sh [filter]
set -e
cd "$(dirname "$0")/.."; T=build/studio-tests; mkdir -p $T/src/util $T/src/logic
cat > $T/Cargo.toml <<C
[package]
name="t"
version="0.1.0"
edition="2021"
[lib]
path="src/lib.rs"
[dependencies]
anyos_std={path="../../libs/stdlib",features=["host"]}
libregex={path="../../libs/libregex"}
[workspace]
C
sed 's/read_to_vec(file_path).ok()/read_to_vec(file_path)/' apps/anycode/src/logic/file_manager.rs > $T/src/file_manager.rs
sed 's/user_dirs::private_temp()/Some(String::from("\/tmp\/user-1000"))/; s/{fs, user_dirs}/fs/' apps/anycode/src/logic/java_library.rs > $T/src/java_library.rs
cat > $T/src/lib.rs <<C
#![allow(dead_code)]
extern crate alloc;
pub struct NoEntry { pub name: String }
impl NoEntry { pub fn is_dir(&self) -> bool { false } }
mod logic {
#[path="../../../../apps/anycode/src/logic/lsp.rs"] pub mod lsp;
#[path="../../../../apps/anycode/src/logic/text_change.rs"] pub mod text_change;
#[path="../../../../apps/anycode/src/logic/relation_tree.rs"] pub mod relation_tree;
#[path="../../../../apps/anycode/src/logic/language.rs"] pub mod language;
#[path="../../../../apps/anycode/src/logic/database.rs"] pub mod database;
#[path="../../../../apps/anycode/src/logic/gdb.rs"] pub mod gdb;
#[path="../../../../apps/anycode/src/logic/program_end.rs"] pub mod program_end;
#[path="../../../../apps/anycode/src/logic/debug_engine.rs"] pub mod debug_engine;
#[path="../git.rs"] pub mod git;
#[path="../../../../apps/anycode/src/logic/conflicts.rs"] pub mod conflicts;
#[path="../../../../apps/anycode/src/logic/join.rs"] pub mod join;
#[path="../../../../apps/anycode/src/logic/gtk/mod.rs"] pub mod gtk;
#[path="../designer/mod.rs"] pub mod designer;
#[path="../../../../apps/anycode/src/logic/designer_arrange.rs"] pub mod designer_arrange;
#[path="../../../../apps/anycode/src/logic/profile.rs"] pub mod profile;
#[path="../../../../apps/anycode/src/logic/memory_use.rs"] pub mod memory_use;
#[path="../../../../apps/anycode/src/logic/trace_rows.rs"] pub mod trace_rows;
#[path="../../../../apps/anycode/src/logic/crash.rs"] pub mod crash;
#[path="../../../../apps/anycode/src/logic/branches.rs"] pub mod branches;
#[path="../../../../apps/anycode/src/logic/blame.rs"] pub mod blame;
#[path="../../../../apps/anycode/src/logic/line_diff.rs"] pub mod line_diff;
#[path="../../../../apps/anycode/src/logic/widen.rs"] pub mod widen;
#[path="../../../../apps/anycode/src/logic/inline_values.rs"] pub mod inline_values;
#[path="../../../../apps/anycode/src/logic/places.rs"] pub mod places;
#[path="../../../../apps/anycode/src/logic/suggest.rs"] pub mod suggest;
#[path="../../../../apps/anycode/src/logic/git_server.rs"] pub mod git_server;
#[path="../../../../apps/anycode/src/logic/clone_address.rs"] pub mod clone_address;
#[path="../../../../apps/anycode/src/logic/snippets.rs"] pub mod snippets;
#[path="../../../../apps/anycode/src/logic/worktree_list.rs"] pub mod worktree_list;
#[path="../../../../apps/anycode/src/logic/commits.rs"] pub mod commits;
#[path="../../../../apps/anycode/src/logic/shortcuts.rs"] pub mod shortcuts;
#[path="../../../../apps/anycode/src/logic/workloads.rs"] pub mod workloads;
#[path="../../../../apps/anycode/src/logic/templates.rs"] pub mod templates;
#[path="../../../../apps/anycode/src/logic/web_address.rs"] pub mod web_address;
#[path="../../../../apps/anycode/src/logic/web_project.rs"] pub mod web_project;
#[path="../../../../apps/anycode/src/logic/driver_project.rs"] pub mod driver_project;
#[path="../../../../apps/anycode/src/logic/dotnet.rs"] pub mod dotnet;
#[path="../../../../apps/anycode/src/logic/python.rs"] pub mod python;
#[path="../../../../apps/anycode/src/logic/rust_settings.rs"] pub mod rust_settings;
#[path="../go.rs"] pub mod go;
#[path="../../../../apps/anycode/src/logic/go_tests.rs"] pub mod go_tests;
#[path="../java.rs"] pub mod java;
#[path="../gradle.rs"] pub mod gradle;
#[path="../../../../apps/anycode/src/logic/android.rs"] pub mod android;
#[path="../../../../apps/anycode/src/logic/java_tests.rs"] pub mod java_tests;
#[path="../java_library.rs"] pub mod java_library;
#[path="../../../../apps/anycode/src/logic/mcp.rs"] pub mod mcp;
#[path="../../../../apps/anycode/src/logic/app_project.rs"] pub mod app_project;
#[path="../../../../apps/anycode/src/logic/kernel_project.rs"] pub mod kernel_project;
#[path="../../../../apps/anycode/src/logic/program_project.rs"] pub mod program_project;
#[path="../../../../apps/anycode/src/logic/window_project.rs"] pub mod window_project;
#[path="../../../../apps/anycode/src/logic/windows_project.rs"] pub mod windows_project;
pub mod language_server { pub const RUST: &str = "/opt/rust"; pub fn web() -> bool { true } }
pub mod node_project { pub fn ensure_support_files(_: &str) -> Result<(), &'static str> { Ok(()) } }
pub mod linux_base { pub fn ready() -> bool { true } }
pub mod extensions { pub fn available() -> bool { false } }
pub mod subsystem { pub fn node() -> bool { false } }
#[path="../../../../apps/anycode/src/logic/workspace.rs"] pub mod workspace;
#[path="../../../../apps/anycode/src/logic/diagnostics.rs"] pub mod diagnostics;
#[path="../file_manager.rs"] pub mod file_manager;
#[path="../../../../apps/anycode/src/logic/test_list.rs"] pub mod test_list;
#[path="../../../../apps/anycode/src/logic/test_values.rs"] pub mod test_values;
#[path="../../../../apps/anycode/src/logic/coverage.rs"] pub mod coverage;
#[path="../../../../apps/anycode/src/logic/line_patch.rs"] pub mod line_patch;
#[path="../../../../apps/anycode/src/logic/ansi.rs"] pub mod ansi;
#[path="../../../../libs/libanyui/src/controls/text_pattern.rs"] mod text_pattern;
#[path="../../../../libs/libanyui/src/controls/text_columns.rs"] pub mod text_columns;
#[path="../../../../libs/libanyui/src/controls/text_lines.rs"] pub mod text_lines;
#[path="../../../../libs/libanyui/src/controls/text_find.rs"] pub mod text_find;
#[path="../../../../apps/anycode/src/logic/search.rs"] pub mod search;
#[path="../../../../apps/anycode/src/logic/editorconfig.rs"] pub mod editorconfig;
#[path="../../../../apps/anycode/src/logic/manifest.rs"] pub mod manifest;
#[path="../../../../apps/anycode/src/logic/registry.rs"] pub mod registry;
#[path="../../../../apps/anycode/src/logic/page_files.rs"] pub mod page_files;
#[path="../../../../apps/anycode/src/logic/notebook.rs"] pub mod notebook;
#[path="../../../../apps/anycode/src/logic/notebook_kernel.rs"] pub mod notebook_kernel;
#[path="../../../../apps/anycode/src/logic/markdown.rs"] pub mod markdown;
}
mod util { #[path="../../../../apps/anycode/src/util/number.rs"] pub mod number; #[path="../../../../apps/anycode/src/util/path.rs"] pub mod path; }
C
sed "/fs::chdir/d" apps/anycode/src/logic/git.rs > $T/src/git.rs
sed -i 's/anyos_std::ipc::pipe_set_eof(input);//; s/spawn_streams(/spawn_piped_full(/' $T/src/git.rs
sed "s/anyos_std::fs::read_dir(dir)/Err::<Vec<crate::NoEntry>, ()>(())/" apps/anycode/src/logic/designer/files.rs > $T/files.rs; rm -rf $T/src/designer $T/src/designer.rs; cp -r apps/anycode/src/logic/designer $T/src/designer; cp $T/files.rs $T/src/designer/files.rs
sed "s/anyos_std::fs::read_dir(folder)/Err::<Vec<crate::NoEntry>, ()>(())/; s#../../templates#../../../apps/anycode/templates#g" apps/anycode/src/logic/go.rs > $T/src/go.rs
sed "s/anyos_std::fs::read_dir(folder)/Err::<Vec<crate::NoEntry>, ()>(())/; s#../../templates#../../../apps/anycode/templates#g" apps/anycode/src/logic/java.rs > $T/src/java.rs
sed "s#../../templates#../../../apps/anycode/templates#g" apps/anycode/src/logic/gradle.rs > $T/src/gradle.rs
cd $T; mkdir -p .cargo; printf '[build]\ntarget="x86_64-unknown-linux-gnu"\n[unstable]\n' > .cargo/config.toml
# GDB says in the language of the computer why it stopped.
LC_ALL=C RUSTFLAGS=-Awarnings cargo test --quiet "$@"
