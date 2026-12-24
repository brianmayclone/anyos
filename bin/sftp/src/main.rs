//! sftp: looks at files on another computer and copies them.

#![no_std]
#![no_main]

use anyos_std::{args, format, fs, path, process, String, Vec};
use libssh::copy::{amount, Copy};
use libssh::sftp::{split_remote, Error, Kind};
use libssh::terminal::{ask, show, Target};

anyos_std::entry!(main);

const USAGE: &str = "sftp - Look at files on another computer and copy them\n\n\
Usage: sftp [-P PORT] [-i KEYFILE] [USER@]HOST[:FOLDER]\n\n\
Options:\n\
  -P PORT     Port of the server, 22 by default\n\
  -i KEYFILE  Sign in with this key, ~/.ssh/id_ed25519 by default\n";

const HELP: &str = "\
ls [-l] [PATH]           Show a folder on the server\n\
cd PATH                  Change the folder on the server\n\
pwd                      Show the folder on the server\n\
get [-r] PATH [LOCAL]    Copy from the server, -r with folders\n\
put [-r] LOCAL [PATH]    Copy to the server, -r with folders\n\
mkdir PATH               Create a folder on the server\n\
rename OLD NEW           Rename a file on the server\n\
rm PATH                  Delete a file on the server\n\
rmdir PATH               Delete an empty folder on the server\n\
lls, lcd, lpwd           The same as ls, cd, pwd on this computer\n\
exit                     End the connection\n";

fn parse(raw: &str) -> Option<(Target, String)> {
    let (mut port, mut identity, mut place) = (22, None, None);
    let tokens = args::tokenize(raw);
    let mut tokens = tokens.iter().map(|token| &token[..]);
    while let Some(token) = tokens.next() {
        match token {
            "-P" => port = tokens.next()?.parse().ok().filter(|port| *port != 0)?,
            "-i" => identity = Some(tokens.next()?.into()),
            _ if token.starts_with('-') || place.is_some() => return None,
            _ => place = Some(token),
        }
    }
    let place = place?;
    let (host, folder) = split_remote(place).unwrap_or((place, "."));
    let mut target = Target::new(host)?;
    target.port = port;
    target.identity = identity;
    Some((target, folder.into()))
}

fn main() -> u32 {
    let mut buf = [0u8; 4096];
    let raw = process::args(&mut buf);
    if raw.trim() == "--help" {
        anyos_std::print!("{}", USAGE);
        return 0;
    }
    let Some((target, folder)) = parse(raw) else {
        show(USAGE);
        return 1;
    };
    let opened = Copy::open(&target, true).and_then(|mut copy| {
        let folder = copy.sftp.real_path(&folder).map_err(|error| format!("{folder}: {error}"))?;
        Ok(Shell { copy, folder })
    });
    let result = opened.and_then(|mut shell| shell.run(&target.host).map_err(|error| format!("{error}")));
    match result {
        Ok(failed) => failed as u32,
        Err(error) => {
            show(&format!("sftp: {error}\n"));
            1
        }
    }
}

struct Shell {
    copy: Copy,
    /// The current folder on the server.
    folder: String,
}

impl Shell {
    /// Returns whether a command of a script failed.
    fn run(&mut self, host: &str) -> Result<bool, Error> {
        let interactive = fs::isatty(0) == 1;
        if interactive {
            show(&format!("Connected to {host}. Type help for the commands.\n"));
        }
        while let Some(line) = ask(if interactive { "sftp> " } else { "" }) {
            let words = args::tokenize(&line);
            let words: Vec<&str> = words.iter().map(|word| &word[..]).collect();
            let Some((command, words)) = words.split_first() else { continue };
            if matches!(*command, "exit" | "quit" | "bye") {
                break;
            }
            if !command.starts_with('#') {
                self.command(command, words)?;
            }
        }
        Ok(!interactive && self.copy.failed)
    }

    fn full(&self, name: &str) -> String {
        match name.strip_prefix("~/").unwrap_or(name) {
            name if name.starts_with('/') => name.into(),
            name => path::join(&self.folder, name),
        }
    }

    fn command(&mut self, command: &str, words: &[&str]) -> Result<(), Error> {
        let (options, words): (Vec<&str>, Vec<&str>) = words.iter().partition(|word| word.len() > 1 && word.starts_with('-'));
        let known = match command {
            "get" | "put" => "-r",
            "ls" | "lls" => "-l",
            _ => "",
        };
        if let Some(option) = options.iter().find(|option| **option != known) {
            self.copy.report(command, &format!("unknown option {option}"));
            return Ok(());
        }
        let option = !options.is_empty();
        match (command, &words[..]) {
            ("help" | "?", _) => anyos_std::print!("{}", HELP),
            ("pwd", []) => anyos_std::println!("{}", self.folder),
            ("cd", [] | [_]) => {
                let folder = match words.first() {
                    None => self.copy.sftp.real_path("."),
                    Some(name) => self.copy.sftp.real_path(&self.full(name)),
                };
                // The path of a missing folder may be known too.
                let folder = folder.and_then(|folder| match self.copy.sftp.attributes(&folder)?.kind {
                    Kind::Folder => Ok(folder),
                    _ => Err(Error::Refused("is no folder".into())),
                });
                match folder {
                    Ok(folder) => self.folder = folder,
                    Err(error) => return self.copy.check(words.first().unwrap_or(&"~"), Err(error)),
                }
            }
            ("ls", [] | [_]) => return self.list(words.first().unwrap_or(&"."), option),
            ("get", [from] | [from, _]) => {
                let found = self.copy.find_remote(&self.full(from))?;
                if !found.is_empty() {
                    self.copy.get(&found, words.get(1).unwrap_or(&"."), option)?;
                }
            }
            ("put", [from] | [from, _]) => {
                let found = self.copy.find_local(from);
                if !found.is_empty() {
                    let to = self.full(words.get(1).unwrap_or(&"."));
                    self.copy.put(&found, &to, option)?;
                }
            }
            ("mkdir", [name]) => {
                let result = self.copy.sftp.make_folder(&self.full(name));
                return self.copy.check(name, result);
            }
            ("rmdir", [name]) => {
                let result = self.copy.sftp.remove_folder(&self.full(name));
                return self.copy.check(name, result);
            }
            ("rm", [name]) => {
                for path in self.copy.find_remote(&self.full(name))? {
                    let result = self.copy.sftp.remove(&path);
                    self.copy.check(&path, result)?;
                }
            }
            ("rename", [from, to]) => {
                let result = self.copy.sftp.rename(&self.full(from), &self.full(to));
                return self.copy.check(from, result);
            }
            ("lpwd", []) => {
                let mut buf = [0; 256];
                let count = (fs::getcwd(&mut buf) as usize).min(buf.len());
                let end = buf[..count].iter().position(|byte| *byte == 0).unwrap_or(count);
                anyos_std::println!("{}", core::str::from_utf8(&buf[..end]).unwrap_or("?"));
            }
            ("lcd", [name]) => {
                if fs::chdir(name) != 0 {
                    self.copy.report(name, "no such folder");
                }
            }
            ("lls", [] | [_]) => {
                let folder = words.first().unwrap_or(&".");
                match fs::read_dir(folder) {
                    Err(_) => self.copy.report(folder, "no such folder"),
                    Ok(entries) => {
                        let mut entries: Vec<_> = entries.filter(|entry| !entry.name.starts_with('.')).collect();
                        entries.sort_by(|a, b| a.name.cmp(&b.name));
                        for entry in entries {
                            print(&entry.name, entry.is_dir(), entry.size as u64, option);
                        }
                    }
                }
            }
            ("ls" | "cd" | "pwd" | "get" | "put" | "mkdir" | "rmdir" | "rm" | "rename" | "lls" | "lcd" | "lpwd", _) => {
                self.copy.report(command, "wrong number of names, see help");
            }
            _ => self.copy.report(command, "unknown command, see help"),
        }
        Ok(())
    }

    fn list(&mut self, name: &str, long: bool) -> Result<(), Error> {
        let mut single = false;
        for path in self.copy.find_remote(&self.full(name))? {
            let attributes = match self.copy.sftp.attributes(&path) {
                Ok(attributes) => attributes,
                Err(error) => {
                    self.copy.check(&path, Err(error))?;
                    continue;
                }
            };
            if attributes.kind != Kind::Folder || single {
                print(path::basename(&path), attributes.kind == Kind::Folder, attributes.size, long);
                single = true;
                continue;
            }
            match self.copy.sftp.list(&path) {
                Err(error) => self.copy.check(&path, Err(error))?,
                Ok((entries, left_out)) => {
                    for entry in entries.iter().filter(|entry| !entry.name.starts_with('.')) {
                        print(&entry.name, entry.attributes.kind == Kind::Folder, entry.attributes.size, long);
                    }
                    if left_out > 0 {
                        self.copy.report(&path, &format!("{left_out} entries have names that cannot be shown"));
                    }
                }
            }
        }
        Ok(())
    }
}

fn print(name: &str, folder: bool, size: u64, long: bool) {
    let end = if folder { "/" } else { "" };
    if long {
        let size = if folder { String::new() } else { amount(size) };
        anyos_std::println!("{:>10}  {}{}", size, name, end);
    } else {
        anyos_std::println!("{}{}", name, end);
    }
}
