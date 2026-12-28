#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let args = anyos_std::process::args(&mut args_buf);

    if args.contains("--help") {
        anyos_std::println!("yes - Repeatedly print a string\n\nUsage: yes [STRING]");
        return;
    }

    let text = args.trim();
    let msg = if text.is_empty() { "y" } else { text };

    // Ends with Ctrl+C or with the program that reads this.
    loop {
        anyos_std::println!("{}", msg);
    }
}
