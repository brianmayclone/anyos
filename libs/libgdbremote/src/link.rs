//! Connection to the debugger and the packets on it.

use anyos_std::{net, process, String, Vec};

enum Channel {
    Socket(net::LxeStream),
    Tcp(u32),
}

pub enum Listener {
    Socket(net::LxeStream),
    Tcp(u32),
}

impl Listener {
    pub fn socket(path: &str, siblings: bool) -> Option<Self> {
        let listen = if siblings { net::LxeStream::listen_for_own_siblings } else { net::LxeStream::listen };
        listen(path).ok().map(Self::Socket)
    }

    /// Whoever connects controls the program. There is no password, so this is
    /// only for the same user on this computer.
    pub fn port(port: u16) -> Option<Self> {
        let id = net::tcp_listen_local(port, 1);
        (id != u32::MAX).then_some(Self::Tcp(id))
    }

    /// The first debugger that connects. `None` once `alive` fails.
    pub fn accept(&self, alive: impl Fn() -> bool) -> Option<Link> {
        while alive() {
            if let Some(link) = self.try_accept() {
                return Some(link);
            }
            process::sleep(20);
        }
        None
    }

    /// A debugger that has connected.
    pub fn try_accept(&self) -> Option<Link> {
        let channel = match self {
            Self::Socket(s) => Channel::Socket(s.accept().ok()??),
            Self::Tcp(id) => {
                let (peer, ..) = net::tcp_accept_nowait(*id);
                (peer != u32::MAX).then_some(Channel::Tcp(peer))?
            }
        };
        Some(Link { channel, input: Vec::new(), last: Vec::new(), acks: true, idle: 0 })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if let Self::Tcp(id) = self {
            net::tcp_close(*id);
        }
    }
}

pub enum Input {
    Packet(Vec<u8>),
    /// Ctrl+C in the debugger.
    Interrupt,
    Nothing,
    Closed,
}

pub struct Link {
    channel: Channel,
    input: Vec<u8>,
    last: Vec<u8>,
    pub acks: bool,
    idle: u32,
}

impl Link {
    /// Wait for the next packet.
    pub fn next(&mut self) -> Input {
        loop {
            match self.poll() {
                Input::Nothing => {
                    // Requests come in quick succession, so nap only later.
                    self.idle += 1;
                    if self.idle < 200 { process::yield_cpu() } else { process::sleep(2) }
                }
                input => {
                    self.idle = 0;
                    return input;
                }
            }
        }
    }

    pub fn poll(&mut self) -> Input {
        if let Some(input) = self.take() {
            return input;
        }
        let mut buf = [0u8; 4096];
        let n = match &self.channel {
            Channel::Socket(s) => match s.available() {
                Some(0) => return Input::Nothing,
                Some(_) => s.read(&mut buf),
                None => return Input::Closed,
            },
            Channel::Tcp(id) => match net::tcp_recv_available(*id) {
                0 => return Input::Nothing,
                n if n >= u32::MAX - 1 => return Input::Closed,
                _ => net::tcp_recv(*id, &mut buf) as i32,
            },
        };
        if n <= 0 {
            return Input::Closed;
        }
        self.input.extend_from_slice(&buf[..n as usize]);
        self.take().unwrap_or(Input::Nothing)
    }

    /// Next complete packet from what has arrived.
    fn take(&mut self) -> Option<Input> {
        loop {
            match *self.input.first()? {
                3 => {
                    self.input.remove(0);
                    return Some(Input::Interrupt);
                }
                b'-' => {
                    self.input.remove(0);
                    let again = self.last.clone();
                    self.write(&again);
                }
                b'$' => {
                    let end = self.input.iter().position(|&b| b == b'#')?;
                    if self.input.len() < end + 3 {
                        return None;
                    }
                    let packet: Vec<u8> = self.input.drain(..end + 3).collect();
                    let body = &packet[1..end];
                    let good = crate::unhex(&packet[end + 1..]).is_some_and(|c| c[0] == sum(body));
                    if self.acks {
                        self.write(if good { b"+" } else { b"-" });
                    }
                    if good {
                        return Some(Input::Packet(unescape(body)));
                    }
                }
                _ => {
                    self.input.remove(0);
                }
            }
        }
    }

    /// `body` must be plain text without `$`, `#`, `}` and `*`.
    pub fn send(&mut self, body: &str) {
        self.send_bytes(body.as_bytes());
    }

    /// The caller has escaped these characters.
    pub fn send_bytes(&mut self, body: &[u8]) {
        let mut check = String::new();
        crate::hex(&[sum(body)], &mut check);
        let packet = [b"$", body, b"#", check.as_bytes()].concat();
        self.write(&packet);
        self.last = packet;
    }

    fn write(&self, mut data: &[u8]) {
        while !data.is_empty() {
            let n = match &self.channel {
                Channel::Socket(s) => match s.write(data) {
                    -11 => 0,
                    n => n,
                },
                Channel::Tcp(id) => net::tcp_send(*id, data) as i32,
            };
            if n < 0 {
                return; // the next read reports the end
            }
            if n == 0 {
                process::sleep(1);
            }
            data = &data[(n as usize).min(data.len())..];
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        if let Channel::Tcp(id) = self.channel {
            net::tcp_close(id);
        }
    }
}

fn sum(data: &[u8]) -> u8 {
    data.iter().fold(0, |a, b| a.wrapping_add(*b))
}

fn unescape(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut bytes = data.iter();
    while let Some(&b) = bytes.next() {
        out.push(match b {
            b'}' => bytes.next().map_or(b, |n| n ^ 0x20),
            _ => b,
        });
    }
    out
}
