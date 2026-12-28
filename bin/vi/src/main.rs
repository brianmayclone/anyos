//! The text editor vi.

#![no_std]
#![no_main]

mod commands;
mod editing;
mod editor;
mod input;
mod keys;
mod motion;
mod screen;
mod terminal;
mod undo;

anyos_std::entry!(main);

use crate::editor::Editor;
use crate::input::{InputReader, Key};

fn main() {
    let mut editor = Editor::new();
    let mut input = InputReader::new();

    // Parse arguments
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let args_str = anyos_std::process::args(&mut args_buf);

    if args_str.contains("--help") {
        anyos_std::println!("vi - Text editor\n\nUsage: vi [FILE]");
        return;
    }

    // Open file if argument provided
    let arg = args_str.trim();
    if !arg.is_empty() {
        editor.load_file(arg);
    } else {
        editor.set_message("vi - type :q to quit, i to insert");
    }

    // Clear screen
    anyos_std::print!("\x1B[2J");

    // Main loop
    while editor.running {
        editor.render();

        let key = input.read_key();
        if key == Key::None {
            anyos_std::process::sleep(10);
            continue;
        }

        editor.handle_key(key);
    }

    // Cleanup: clear screen and move cursor home
    anyos_std::print!("\x1B[2J\x1B[H");
}
