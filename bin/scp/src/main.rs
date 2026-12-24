//! scp: copies files to and from another computer.

#![no_std]
#![no_main]

use anyos_std::{args, format, process, String, Vec};
use libssh::copy::Copy;
use libssh::sftp::split_remote;
use libssh::terminal::{show, Target};

anyos_std::entry!(main);

const USAGE: &str = "scp - Copy files to and from another computer\n\n\
Usage: scp [-r] [-q] [-P PORT] [-i KEYFILE] SOURCE... TARGET\n\n\
Files on the other computer are written as [USER@]HOST:PATH. A path without\n\
a leading / starts in the folder of the user.\n\n\
Options:\n\
  -r          Copy folders with their content\n\
  -q          Show no progress\n\
  -P PORT     Port of the server, 22 by default\n\
  -i KEYFILE  Sign in with this key, ~/.ssh/id_ed25519 by default\n";

struct Options {
    recursive: bool,
    quiet: bool,
    port: u16,
    identity: Option<String>,
    places: Vec<String>,
}

fn parse(raw: &str) -> Option<Options> {
    let mut options = Options { recursive: false, quiet: false, port: 22, identity: None, places: Vec::new() };
    let tokens = args::tokenize(raw);
    let mut tokens = tokens.iter().map(|token| &token[..]);
    while let Some(token) = tokens.next() {
        match token {
            "-r" => options.recursive = true,
            "-q" => options.quiet = true,
            "-rq" | "-qr" => (options.recursive, options.quiet) = (true, true),
            "-P" => options.port = tokens.next()?.parse().ok().filter(|port| *port != 0)?,
            "-i" => options.identity = Some(tokens.next()?.into()),
            "--" => options.places.extend(tokens.by_ref().map(String::from)),
            _ if token.starts_with('-') => return None,
            _ => options.places.push(token.into()),
        }
    }
    (options.places.len() >= 2).then_some(options)
}

fn main() -> u32 {
    let mut buf = [0u8; 4096];
    let raw = process::args(&mut buf);
    if raw.trim() == "--help" {
        anyos_std::print!("{}", USAGE);
        return 0;
    }
    let Some(options) = parse(raw) else {
        show(USAGE);
        return 1;
    };
    match run(options) {
        Ok(failed) => failed as u32,
        Err(error) => {
            show(&format!("scp: {error}\n"));
            1
        }
    }
}

/// Returns whether something could not be copied.
fn run(mut options: Options) -> Result<bool, String> {
    let target = options.places.pop().unwrap_or_default();
    let open = |host: &str| {
        let mut target = Target::new(host).ok_or_else(|| format!("{host} is no valid server"))?;
        target.port = options.port;
        target.identity = options.identity.clone();
        Copy::open(&target, !options.quiet)
    };
    let text = |error: libssh::sftp::Error| format!("{error}");
    let sources: Vec<_> = options.places.iter().map(|place| split_remote(place)).collect();

    if let Some((host, path)) = split_remote(&target) {
        if sources.iter().any(Option::is_some) {
            return Err("only one side can be another computer".into());
        }
        let mut copy = open(host)?;
        copy.put(&options.places, path, options.recursive).map_err(text)?;
        return Ok(copy.failed);
    }
    let Some(sources) = sources.into_iter().collect::<Option<Vec<_>>>() else {
        return Err("one side must be another computer, as in HOST:PATH".into());
    };
    let host = sources[0].0;
    if sources.iter().any(|source| source.0 != host) {
        return Err("all sources must be on the same computer".into());
    }
    let mut copy = open(host)?;
    let mut paths = Vec::new();
    for (_, path) in &sources {
        paths.extend(copy.find_remote(path).map_err(text)?);
    }
    if !paths.is_empty() {
        copy.get(&paths, &target, options.recursive).map_err(text)?;
    }
    Ok(copy.failed)
}
