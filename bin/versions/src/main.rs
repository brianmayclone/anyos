#![no_std]
#![no_main]

mod command;

use anyos_std::{args, fs, process};
use command::Command;
use libfiles::versions;

anyos_std::entry!(main);

const HELP: &str = "versions - Inspect earlier versions of a file

Usage: versions list FILE
       versions cat FILE ID
       versions save FILE ID NEW_FILE
       versions restore FILE ID
       versions delete FILE ID

Use the decimal ID printed by list. Times are Unix seconds.
cat writes the original bytes to standard output.
restore requires the owner or root. It replaces the current file and keeps its previous contents as a version.
save requires an unused name on the home exFAT volume.
delete permanently removes one version.";

// A pipe may take only part of a write. Never put diagnostics into the data.
fn stream(fd: u32) -> Result<(), &'static str> {
    let mut buffer = [0; 16384];
    loop {
        let n = fs::read(fd, &mut buffer);
        if n == 0 {
            return Ok(());
        }
        let mut bytes = buffer.get(..n as usize).ok_or("cannot read version")?;
        while !bytes.is_empty() {
            let sent = fs::write(1, bytes) as usize;
            if sent == 0 || sent > bytes.len() {
                return Err("cannot write to standard output");
            }
            bytes = &bytes[sent..];
        }
    }
}

fn run(command: Command<'_>) -> Result<(), versions::Failure> {
    match command {
        Command::Help => anyos_std::println!("{}", HELP),
        Command::List(path) => {
            let rows = versions::list(path)?;
            anyos_std::println!("ID\tBytes\tModified\tSaved");
            for row in rows {
                anyos_std::println!("{}\t{}\t{}\t{}", row.id, row.size, row.modified, row.saved);
            }
        }
        Command::Cat(path, id) => {
            let file = versions::open(path, id)?;
            stream(file.fd())?;
        }
        Command::Restore(path, id) => return versions::restore(path, id),
        Command::Delete(path, id) => versions::delete(path, id)?,
        Command::Save(path, id, target) => versions::save(path, id, target)?,
    }
    Ok(())
}

fn main() -> u32 {
    let mut buffer = [0; process::ARGS_MAX];
    let words = args::tokenize(process::args(&mut buffer));
    let Some(command) = command::parse(&words) else {
        anyos_std::eprintln!("{}", HELP);
        return 2;
    };
    if let Err(error) = run(command) {
        let (code, message) = error.report();
        anyos_std::i18n::init();
        anyos_std::eprintln!("versions: {}", anyos_std::i18n::t(message));
        return code;
    }
    0
}
