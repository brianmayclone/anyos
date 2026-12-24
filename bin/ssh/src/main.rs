//! ssh: a shell or a single program on another computer.

#![no_std]
#![no_main]

use anyos_std::{args, env, format, fs, ipc, process, String, Vec};
use libssh::terminal::{show, write_all, Session, Target};
use libssh::Event;

anyos_std::entry!(main);

const USAGE: &str = "ssh - Run a shell or a program on another computer\n\n\
Usage: ssh [-t] [-T] [-p PORT] [-l USER] [-i KEYFILE] [USER@]HOST [COMMAND...]\n\n\
Options:\n\
  -p PORT     Port of the server, 22 by default\n\
  -l USER     User name on the server\n\
  -i KEYFILE  Sign in with this key, ~/.ssh/id_ed25519 by default\n\
  -t          Use a terminal for COMMAND too\n\
  -T          Use no terminal\n\n\
Type ~. at the start of a line to end the connection.\n";

/// Exit code for problems of ssh itself.
const FAILED: u32 = 255;

struct Options {
    target: Target,
    command: String,
    terminal: Option<bool>,
}

fn parse(raw: &str) -> Option<Options> {
    let tokens = args::tokenize(raw);
    let mut tokens = tokens.iter().map(|token| &token[..]);
    let (mut port, mut user, mut identity, mut terminal) = (22, None, None, None);
    let host = loop {
        let token = tokens.next()?;
        if !token.starts_with('-') {
            break token;
        }
        match token {
            "-t" => terminal = Some(true),
            "-T" => terminal = Some(false),
            _ if token.len() < 2 || !token.is_char_boundary(2) => return None,
            _ => {
                let (name, value) = token.split_at(2);
                let value = if value.is_empty() { tokens.next()? } else { value };
                match name {
                    "-p" => port = value.parse().ok().filter(|port| *port != 0)?,
                    "-l" => user = Some(value),
                    "-i" => identity = Some(value.into()),
                    _ => return None,
                }
            }
        }
    };
    let mut target = Target::new(host)?;
    target.port = port;
    target.identity = identity;
    if let Some(user) = user {
        target.user = user.into();
    }
    Some(Options { target, command: tokens.collect::<Vec<_>>().join(" "), terminal })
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
        return FAILED;
    };
    let result = Session::open(&options.target).and_then(|mut session| run(&mut session, &options));
    // The terminal works as before, also after an error.
    ipc::terminal_keys(false);
    result.unwrap_or_else(|error| {
        show(&format!("ssh: {error}\n"));
        FAILED
    })
}

fn run(session: &mut Session, options: &Options) -> Result<u32, String> {
    let wanted = options.terminal.unwrap_or(options.command.is_empty());
    let mut size = if wanted { ipc::terminal_keys(true) } else { None };
    let text = |error: libssh::Error| format!("{error}");

    let id = session.client.open().map_err(text)?;
    let mut requests = 1;
    let mut code = None;
    let mut input = Input::new(size.is_some());
    let mut idle = 0;
    loop {
        let mut busy = false;
        if let Some(event) = session.poll()? {
            busy = true;
            match event {
                Event::Opened(_) => {
                    if let Some((columns, rows)) = size {
                        let mut buf = [0; 64];
                        let name = match env::get("TERM", &mut buf) {
                            n @ 1..=64 => core::str::from_utf8(&buf[..n as usize]).unwrap_or(""),
                            _ => "",
                        };
                        // Other systems do not know the name of our terminal.
                        let name = if matches!(name, "" | "anyos") { "xterm-256color" } else { name };
                        session.client.terminal(id, name, columns, rows).map_err(text)?;
                        requests += 1;
                    }
                    if options.command.is_empty() {
                        session.client.shell(id).map_err(text)?;
                    } else {
                        session.client.exec(id, &options.command).map_err(text)?;
                    }
                }
                Event::Done(_) => {
                    requests -= 1;
                    input.open |= requests == 0;
                }
                Event::Refused(_) => return Err("the server refused to start the program".into()),
                Event::Data(_, data) => {
                    if !write_all(1, &data) {
                        // Nobody reads the output any more, as with `ssh … | head`.
                        session.client.close(id).map_err(text)?;
                    }
                }
                Event::Errors(_, data) => {
                    write_all(2, &data);
                }
                Event::Exit(_, value) => code = Some(value),
                Event::Signal(_, name) => {
                    show(&format!("The program was ended by the signal {name}.\n"));
                    code = Some(FAILED);
                }
                Event::Closed(_) => return code.ok_or("the program ended without a result".into()),
                _ => {}
            }
        }
        match input.pass_on(session, id).map_err(text)? {
            Passed::Nothing => {}
            Passed::Some => busy = true,
            Passed::Leave => {
                show("\nConnection closed.\n");
                return Ok(FAILED);
            }
        }
        if busy {
            idle = 0;
            continue;
        }
        idle += 1;
        if idle % 25 == 0 && size.is_some() {
            let now = ipc::terminal_keys(true);
            if let Some((columns, rows)) = now.filter(|_| now != size) {
                size = now;
                session.client.resize(id, columns, rows).map_err(text)?;
            }
        }
        // Short after a key, so that the answer shows up at once.
        process::sleep(if idle < 100 { 2 } else { 10 });
    }
}

enum Passed {
    Nothing,
    Some,
    /// The user typed `~.`.
    Leave,
}

/// Input of this program on its way to the server.
struct Input {
    /// The program on the server has started.
    open: bool,
    ended: bool,
    waiting: Vec<u8>,
    escape: Option<Escape>,
}

impl Input {
    fn new(keys: bool) -> Self {
        fs::set_fd_nonblock(0, true);
        Self { open: false, ended: false, waiting: Vec::new(), escape: keys.then(|| Escape { line_start: true, tilde: false }) }
    }

    fn pass_on(&mut self, session: &mut Session, id: u32) -> Result<Passed, libssh::Error> {
        if !self.open {
            return Ok(Passed::Nothing);
        }
        if self.waiting.is_empty() && !self.ended {
            let mut buf = [0; 16 * 1024];
            match fs::read_nonblock(0, &mut buf) {
                n @ 1.. => {
                    let data = &buf[..n as usize];
                    match &mut self.escape {
                        None => self.waiting.extend_from_slice(data),
                        Some(escape) => {
                            if escape.filter(data, &mut self.waiting) {
                                return Ok(Passed::Leave);
                            }
                        }
                    }
                }
                -11 => {}
                _ => {
                    self.ended = true;
                    session.client.eof(id)?;
                }
            }
        }
        if self.waiting.is_empty() {
            return Ok(Passed::Nothing);
        }
        let count = session.client.write(id, &self.waiting)?;
        self.waiting.drain(..count);
        Ok(if count > 0 { Passed::Some } else { Passed::Nothing })
    }
}

struct Escape {
    line_start: bool,
    tilde: bool,
}

impl Escape {
    /// Copies the keys to `out`, `true` for `~.` at the start of a line.
    /// `~~` sends one `~`.
    fn filter(&mut self, data: &[u8], out: &mut Vec<u8>) -> bool {
        for byte in data {
            if core::mem::take(&mut self.tilde) {
                match byte {
                    b'.' => return true,
                    b'~' => {}
                    _ => out.push(b'~'),
                }
            } else if self.line_start && *byte == b'~' {
                self.tilde = true;
                self.line_start = false;
                continue;
            }
            out.push(*byte);
            self.line_start = matches!(byte, b'\r' | b'\n');
        }
        false
    }
}
