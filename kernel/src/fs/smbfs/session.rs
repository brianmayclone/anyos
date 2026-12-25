//! The connection to the server: setting it up, noticing that it is gone and
//! setting it up again.
use super::*;

/// How long a server may take for an answer. A disk that has to start up
/// needs more than ten seconds.
const ANSWER_SECONDS: u32 = 30;
const CONNECT_SECONDS: u32 = 10;
/// After a failed attempt all others fail at once for this time.
const PAUSE_SECONDS: u32 = 3;

pub(super) fn ticks(seconds: u32) -> u32 {
    seconds * crate::arch::hal::timer_frequency_hz() as u32
}

fn now() -> u32 {
    crate::arch::hal::timer_current_ticks()
}

/// What it takes to log on again without asking.
pub(super) struct Login {
    pub host: String,
    pub domain: String,
    pub user: String,
    pub password: Zeroizing<String>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Link {
    Up,
    /// Set up again before the next request.
    Lost,
    /// Not before this many ticks have passed since then.
    Failed(u32),
    /// Unmounted, or the server no longer accepts the account. Asking again
    /// and again could lock the account.
    Over,
}

impl SmbFs {
    pub(super) fn establish(&mut self) -> Result<(), FsError> {
        self.inbox.clear();
        self.key = None;
        self.session_id = 0;
        self.tree_id = 0;
        self.message_id = 0;
        self.session += 1;
        self.sending = true;
        let ip = self.server_ip;
        self.socket_id = self.turn.clone().outside(|| tcp::connect(Ipv4Addr(ip), 445, ticks(CONNECT_SECONDS)));
        self.sending = false;
        if self.socket_id == u32::MAX {
            return Err(FsError::IoError);
        }
        self.link = Link::Up;
        let login = self.login.take();
        let result = self.negotiate()
            .and_then(|_| match &login {
                Some(login) => self.authenticated_setup(login),
                None => self.session_setup(),
            })
            .and_then(|_| {
                let tree = self.tree.clone();
                self.tree_connect(&tree)
            });
        self.login = login;
        if result.is_err() {
            self.hang_up();
        } else {
            // The mount owns this socket until unmount, even if its worker exits.
            tcp::util::own_by_descriptor(self.socket_id);
        }
        result
    }

    fn hang_up(&mut self) {
        if self.socket_id != u32::MAX {
            tcp::close(self.socket_id);
            self.socket_id = u32::MAX;
        }
        if self.link != Link::Over {
            self.link = Link::Lost;
        }
    }

    /// Disconnect from the server for good.
    pub fn disconnect(&mut self) {
        self.link = Link::Over;
        if self.here() {
            self.hang_up();
        }
    }

    /// A thread has ended while it waited for the network.
    pub fn taken_over(&mut self) {
        // Nobody knows how much of a request has gone out. A missing answer
        // is no harm, it is skipped when it comes.
        if core::mem::take(&mut self.sending) && self.link == Link::Up {
            self.link = Link::Lost;
        }
    }

    /// Sockets are numbered in each network namespace of its own.
    fn here(&self) -> bool {
        crate::net::namespace::current().id() == self.network
    }

    pub(super) fn ready(&mut self) -> Result<(), FsError> {
        if !self.here() {
            return Err(FsError::NotSupported);
        }
        // A server hangs up if nobody needs it for some minutes.
        if self.link == Link::Up && tcp::recv_available(self.socket_id) >= u32::MAX - 1 {
            self.link = Link::Lost;
        }
        match self.link {
            Link::Up => return Ok(()),
            Link::Over => return Err(FsError::IoError),
            Link::Failed(since) if now().wrapping_sub(since) < ticks(PAUSE_SECONDS) => return Err(FsError::IoError),
            Link::Lost | Link::Failed(_) => {}
        }
        self.hang_up();
        crate::serial_println!("smb: connecting to {} again", self.share_path);
        self.establish().map_err(|error| {
            crate::serial_println!("smb: {} does not come back: {:?}", self.share_path, error);
            self.link = match error {
                FsError::PermissionDenied => Link::Over,
                _ => Link::Failed(now()),
            };
            FsError::IoError
        })
    }

    /// Do something on a working connection, and once more if it breaks
    /// meanwhile. For what has the same effect the second time.
    pub(super) fn again<T>(&mut self, mut work: impl FnMut(&mut Self) -> Result<T, FsError>) -> Result<T, FsError> {
        self.ready()?;
        let result = work(self);
        if result.is_err() && self.link != Link::Up {
            self.ready()?;
            return work(self);
        }
        result
    }

    /// The same for changes. If the first attempt has got through, the second
    /// finds its result and cannot tell whose it is.
    pub(super) fn change<T>(&mut self, mut work: impl FnMut(&mut Self) -> Result<T, FsError>) -> Result<T, FsError> {
        let mut attempts = 0;
        let result = self.again(|fs| {
            attempts += 1;
            work(fs)
        });
        match result {
            Err(FsError::AlreadyExists | FsError::NotFound) if attempts > 1 => Err(FsError::IoError),
            result => result,
        }
    }

    pub(super) fn transact(&mut self, header: &[u8; SMB2_HEADER_SIZE], payload: &[u8]) -> Result<Vec<u8>, FsError> {
        let result = self.exchange(header, payload);
        let over = match &result {
            Err(_) => true,
            // The server has forgotten the session or the share.
            Ok(response) => matches!(Self::response_status(response), 0xC000_0203 | 0xC000_00C9 | 0xC000_035C),
        };
        if over && self.link == Link::Up {
            crate::serial_println!("smb: lost the connection to {}", self.share_path);
            self.link = Link::Lost;
        }
        if over { result.and(Err(FsError::IoError)) } else { result }
    }

    /// Send an SMB2 message (length, header, payload) and receive the answer.
    fn exchange(&mut self, header: &[u8; SMB2_HEADER_SIZE], payload: &[u8]) -> Result<Vec<u8>, FsError> {
        let total_len = SMB2_HEADER_SIZE + payload.len();
        let mut packet = Zeroizing::new(Vec::with_capacity(4 + total_len));
        // NetBIOS session service: 4-byte big-endian length
        packet.extend_from_slice(&(total_len as u32).to_be_bytes());
        packet.extend_from_slice(header);
        packet.extend_from_slice(payload);
        if let Some(key) = self.key.as_ref() {
            signing::sign(key, &mut packet[4..]);
        }
        let socket = self.socket_id;
        self.sending = true;
        let sent = self.turn.clone().outside(|| tcp::send(socket, &packet, ticks(ANSWER_SECONDS)));
        self.sending = false;
        if sent as usize != packet.len() {
            return Err(FsError::IoError);
        }

        for _ in 0..64 {
            let response = self.receive()?;
            if response[..4] != SMB2_MAGIC || get_u16_le(&response[4..]) != 64 || response[16] & 1 == 0 {
                return Err(FsError::IoError);
            }
            // Meant for a program that has ended before it came.
            if get_u64_le(&response[24..32]) < get_u64_le(&header[24..32]) {
                continue;
            }
            if response[12..14] != header[12..14] || response[24..32] != header[24..32] {
                return Err(FsError::IoError);
            }
            // A server that needs longer first says that it works on the
            // request. That message carries no data and need not be signed.
            if Self::is_interim(&response) {
                continue;
            }
            if let Some(key) = self.key.as_ref() {
                if !signing::verify(key, &response) || Self::response_session_id(&response) != self.session_id {
                    return Err(FsError::PermissionDenied);
                }
            }
            return Ok(response);
        }
        Err(FsError::IoError)
    }

    fn is_interim(response: &[u8]) -> bool {
        Self::response_status(response) == STATUS_PENDING && response[16] & FLAG_ASYNC != 0
    }

    /// Receive one message without its length in front. What has arrived is
    /// kept in the inbox, for whoever takes over.
    fn receive(&mut self) -> Result<Vec<u8>, FsError> {
        let start = now();
        loop {
            let need = match self.inbox.get(..4) {
                Some(length) => {
                    let len = u32::from_be_bytes([length[0], length[1], length[2], length[3]]) as usize;
                    if !(SMB2_HEADER_SIZE..=1024 * 1024).contains(&len) {
                        return Err(FsError::IoError);
                    }
                    4 + len
                }
                None => 4,
            };
            let have = self.inbox.len();
            if need > 4 && have == need {
                self.inbox.drain(..4);
                return Ok(core::mem::take(&mut self.inbox));
            }
            let socket = self.socket_id;
            let arrived = self.turn.clone().outside(|| {
                let mut attempts = 0;
                loop {
                    crate::net::poll();
                    let bytes = tcp::recv_available(socket);
                    if bytes != 0 || now().wrapping_sub(start) >= ticks(ANSWER_SECONDS) {
                        return bytes;
                    }
                    crate::task::scheduler::contention_backoff(&mut attempts);
                }
            });
            if arrived == 0 || arrived >= u32::MAX - 1 {
                return Err(FsError::IoError);
            }
            self.inbox.resize(need.min(have + arrived as usize), 0);
            let n = tcp::recv(socket, &mut self.inbox[have..], 0);
            if n == 0 || n == u32::MAX {
                return Err(FsError::IoError);
            }
            self.inbox.truncate(have + n as usize);
        }
    }
}
