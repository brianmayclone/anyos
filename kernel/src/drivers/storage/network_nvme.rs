//! NVMe/TCP synchronous block initiator. Failed commands poison the session.
use crate::net::{tcp, types::Ipv4Addr};
use crate::sync::spinlock::Spinlock;
use alloc::{vec, vec::Vec};
static DEADLINES: Spinlock<Vec<(u32, u32)>> = Spinlock::new(Vec::new());
fn budget(fd: u32) -> Option<u32> {
    let now = crate::arch::hal::timer_current_ticks();
    let d = DEADLINES.lock();
    let start = d.iter().find(|x| x.0 == fd)?.1;
    let elapsed = now.wrapping_sub(start);
    if elapsed >= 1000 {
        None
    } else {
        Some(1000 - elapsed)
    }
}
fn reset(fd: u32) {
    let mut d = DEADLINES.lock();
    if let Some(x) = d.iter_mut().find(|x| x.0 == fd) {
        x.1 = crate::arch::hal::timer_current_ticks();
    } else {
        d.push((fd, crate::arch::hal::timer_current_ticks()));
    }
}
fn retire(fd: u32) {
    DEADLINES.lock().retain(|x| x.0 != fd);
    tcp::close(fd);
}
fn send(fd: u32, b: &[u8]) -> Option<()> {
    let mut p = 0;
    while p < b.len() {
        let n = tcp::send(fd, &b[p..], budget(fd)?);
        if n == 0 || n == u32::MAX {
            return None;
        }
        p += n as usize;
    }
    Some(())
}
fn read(fd: u32, b: &mut [u8]) -> Option<()> {
    let mut p = 0;
    while p < b.len() {
        let n = tcp::recv(fd, &mut b[p..], budget(fd)?);
        if n == 0 || n == u32::MAX {
            return None;
        }
        p += n as usize;
    }
    Some(())
}
fn le32(b: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(p..p + 4)?.try_into().ok()?))
}
fn nv_pdu(fd: u32) -> Option<Vec<u8>> {
    let mut b = vec![0; 8];
    read(fd, &mut b)?;
    let n = le32(&b, 4)? as usize;
    if n < 8 || n > 131072 || b[2] < 8 || b[2] as usize > n || b[1] & 3 != 0 {
        return None;
    }
    b.resize(n, 0);
    read(fd, &mut b[8..])?;
    Some(b)
}
fn nv_cmd(fd: u32, cmd: &[u8; 64], data: &[u8]) -> Option<()> {
    let mut p = vec![0; 72];
    p[0] = 4;
    p[2] = 72;
    if !data.is_empty() {
        p[3] = 72;
    }
    let n = 72 + data.len();
    p[4..8].copy_from_slice(&(n as u32).to_le_bytes());
    p[8..].copy_from_slice(cmd);
    p.extend_from_slice(data);
    send(fd, &p)
}
fn nv_complete(fd: u32, cid: u16, wanted: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for _ in 0..256 {
        let p = nv_pdu(fd)?;
        match p[0] {
            5 => {
                if p.len() != 24
                    || u16::from_le_bytes(p[20..22].try_into().ok()?) != cid
                    || u16::from_le_bytes(p[22..24].try_into().ok()?) >> 1 != 0
                    || out.len() != wanted
                {
                    return None;
                }
                return Some(out);
            }
            7 => {
                if p.len() < 24
                    || u16::from_le_bytes(p[8..10].try_into().ok()?) != cid
                    || le32(&p, 12)? as usize != out.len()
                {
                    return None;
                }
                let n = le32(&p, 16)? as usize;
                let off = p[3] as usize;
                if off < 24 || off.checked_add(n)? != p.len() || out.len() + n > wanted {
                    return None;
                }
                out.extend_from_slice(&p[off..]);
                if p[1] & 8 != 0 {
                    return if p[1] & 4 != 0 && out.len() == wanted {
                        Some(out)
                    } else {
                        None
                    };
                }
            }
            _ => return None,
        }
    }
    None
}
fn nv_log(fd: u32, cid: u16, size: usize) -> Option<Vec<u8>> {
    let mut c = [0; 64];
    c[0] = 2;
    c[1] = 0x40;
    c[2..4].copy_from_slice(&cid.to_le_bytes());
    c[32..36].copy_from_slice(&(size as u32).to_le_bytes());
    c[39] = 0x5a;
    let num = (size / 4 - 1) as u32;
    c[40..44].copy_from_slice(&(0x70 | ((num & 0xffff) << 16)).to_le_bytes());
    c[44..48].copy_from_slice(&(num >> 16).to_le_bytes());
    nv_cmd(fd, &c, &[])?;
    nv_complete(fd, cid, size)
}

fn nv_write(fd: u32, c: &[u8; 64], data: &[u8], cid: u16) -> Option<Vec<u8>> {
    nv_cmd(fd, c, &[])?;
    let mut sent = 0;
    for _ in 0..256 {
        let p = nv_pdu(fd)?;
        if p[0] == 5 {
            return if p.len() == 24
                && p[20..22] == cid.to_le_bytes()
                && u16::from_le_bytes([p[22], p[23]]) >> 1 == 0
                && sent == data.len()
            {
                Some(Vec::new())
            } else {
                None
            };
        }
        if p[0] != 9 || p.len() != 24 || p[8..10] != cid.to_le_bytes() {
            return None;
        }
        let off = le32(&p, 12)? as usize;
        let n = le32(&p, 16)? as usize;
        if off != sent || n == 0 || off.checked_add(n)? > data.len() {
            return None;
        }
        let mut done = 0;
        while done < n {
            let size = (n - done).min(4096);
            let mut h = vec![0; 24];
            h[0] = 6;
            h[1] = if done + size == n { 4 } else { 0 };
            h[2] = 24;
            h[3] = 24;
            h[4..8].copy_from_slice(&((24 + size) as u32).to_le_bytes());
            h[8..12].copy_from_slice(&p[8..12]);
            h[12..16].copy_from_slice(&((off + done) as u32).to_le_bytes());
            h[16..20].copy_from_slice(&(size as u32).to_le_bytes());
            h.extend_from_slice(&data[off + done..off + done + size]);
            send(fd, &h)?;
            done += size;
        }
        sent += n;
    }
    None
}
fn channel(ip: [u8; 4], port: u16, nqn: &str, qid: u16, cntlid: u16) -> Option<(u32, u16)> {
    let fd = tcp::connect(Ipv4Addr(ip), port, 500);
    if fd == u32::MAX {
        return None;
    }
    reset(fd);
    let result = (|| {
        let mut ic = [0; 128];
        ic[2] = 128;
        ic[4..8].copy_from_slice(&128u32.to_le_bytes());
        send(fd, &ic)?;
        let r = nv_pdu(fd)?;
        if r.len() != 128 || r[0] != 1 || r[8..12] != [0; 4] {
            return None;
        }
        let mut c = [0; 64];
        c[0] = 0x7f;
        c[1] = 0x40;
        c[2] = 1;
        c[4] = 1;
        c[32..36].copy_from_slice(&1024u32.to_le_bytes());
        c[39] = 1;
        c[42..44].copy_from_slice(&qid.to_le_bytes());
        c[44..46].copy_from_slice(&31u16.to_le_bytes());
        let mut d = [0; 1024];
        d[..16].copy_from_slice(b"anyOSBlockClient");
        d[16..18].copy_from_slice(&cntlid.to_le_bytes());
        d[256..256 + nqn.len()].copy_from_slice(nqn.as_bytes());
        let h = b"nqn.2026-01.org.anyos:block";
        d[512..512 + h.len()].copy_from_slice(h);
        nv_cmd(fd, &c, &d)?;
        let r = nv_pdu(fd)?;
        if r.len() != 24
            || r[0] != 5
            || r[20..22] != [1, 0]
            || u16::from_le_bytes([r[22], r[23]]) >> 1 != 0
        {
            return None;
        }
        Some(u16::from_le_bytes([r[8], r[9]]))
    })();
    match result {
        Some(id) => Some((fd, id)),
        None => {
            retire(fd);
            None
        }
    }
}
pub struct Session {
    admin: u32,
    io: u32,
    nsid: u32,
    cid: u16,
    pub sectors: u64,
    max_sectors: u32,
    failed: bool,
}
impl Session {
    pub fn connect(ip: [u8; 4], port: u16, nqn: &str, nsid: u32) -> Result<Self, &'static str> {
        if nqn.is_empty() || nqn.len() > 223 || nqn.bytes().any(|b| b == 0) || nsid == 0 {
            return Err("Invalid NVMe target");
        }
        let (admin, id) = channel(ip, port, nqn, 0, 0xffff).ok_or("NVMe admin connect failed")?;
        let mut s = Self {
            admin,
            io: u32::MAX,
            nsid,
            cid: 2,
            sectors: 0,
            max_sectors: 128,
            failed: false,
        };
        let mut p = [0; 64];
        p[0] = 0x7f;
        p[2] = 2;
        p[44..48].copy_from_slice(&0x14u32.to_le_bytes());
        p[48..56].copy_from_slice(&0x460001u64.to_le_bytes());
        nv_cmd(admin, &p, &[])
            .and_then(|_| nv_complete(admin, 2, 0))
            .ok_or("NVMe enable failed")?;
        reset(admin);
        let mut ready = false;
        for _ in 0..128 {
            let mut get = [0; 64];
            get[0] = 0x7f;
            get[2] = 4;
            get[4] = 4;
            get[44..48].copy_from_slice(&0x1cu32.to_le_bytes());
            nv_cmd(admin, &get, &[]).ok_or("CSTS send failed")?;
            let r = nv_pdu(admin).ok_or("CSTS read failed")?;
            if r.len() != 24
                || r[0] != 5
                || r[20..22] != [4, 0]
                || u16::from_le_bytes([r[22], r[23]]) >> 1 != 0
            {
                return Err("CSTS command failed");
            }
            let value = le32(&r, 8).ok_or("CSTS missing")?;
            if value & 2 != 0 {
                return Err("Controller fatal status");
            }
            if value & 1 != 0 {
                ready = true;
                break;
            }
        }
        if !ready {
            return Err("Controller not ready");
        }
        reset(admin);
        let mut identify = [0; 64];
        identify[0] = 6;
        identify[1] = 0x40;
        identify[2] = 5;
        identify[32..36].copy_from_slice(&4096u32.to_le_bytes());
        identify[39] = 0x5a;
        identify[40] = 1;
        nv_cmd(admin, &identify, &[]).ok_or("Identify controller send failed")?;
        let controller = nv_complete(admin, 5, 4096).ok_or("Identify controller failed")?;
        if controller[512] & 15 != 6 || controller[513] & 15 != 4 {
            return Err("Unsupported queue entry sizes");
        }
        let mdts = controller[77];
        if mdts != 0 {
            s.max_sectors = (8u32.checked_shl(mdts as u32).unwrap_or(u32::MAX)).min(128);
        }
        reset(admin);
        let mut c = [0; 64];
        c[0] = 6;
        c[1] = 0x40;
        c[2] = 3;
        c[4..8].copy_from_slice(&nsid.to_le_bytes());
        c[32..36].copy_from_slice(&4096u32.to_le_bytes());
        c[39] = 0x5a;
        nv_cmd(admin, &c, &[]).ok_or("Identify send failed")?;
        let d = nv_complete(admin, 3, 4096).ok_or("Identify namespace failed")?;
        let f = (d[26] & 15) as usize;
        let off = 128 + f * 4;
        let shift = d[off + 2];
        let metadata = u16::from_le_bytes([d[off], d[off + 1]]);
        if shift != 9 || metadata != 0 {
            return Err("NVMe requires 512-byte namespace without metadata");
        }
        s.sectors = u64::from_le_bytes(d[..8].try_into().unwrap());
        if s.sectors == 0 {
            return Err("Empty namespace");
        }
        reset(admin);
        let mut queues = [0; 64];
        queues[0] = 9;
        queues[2] = 6;
        queues[40] = 7;
        nv_cmd(admin, &queues, &[]).ok_or("Queue negotiation send failed")?;
        let allocation = nv_pdu(admin).ok_or("Queue negotiation response failed")?;
        if allocation.len() != 24
            || allocation[0] != 5
            || allocation[20..22] != [6, 0]
            || u16::from_le_bytes([allocation[22], allocation[23]]) >> 1 != 0
        {
            return Err("Queue negotiation failed");
        }
        // Requested one submission/completion queue (zero-based counts). Every successful allocation supports qid1.
        let _allocated = le32(&allocation, 8).ok_or("Queue allocation missing")?;
        s.io = channel(ip, port, nqn, 1, id)
            .ok_or("NVMe IO queue failed")?
            .0;
        tcp::util::own_by_descriptor(s.admin);
        tcp::util::own_by_descriptor(s.io);
        Ok(s)
    }
    fn command(
        &mut self,
        op: u8,
        lba: u64,
        count: u32,
        input: &[u8],
        wanted: usize,
    ) -> Option<Vec<u8>> {
        if self.failed || count > self.max_sectors || lba.checked_add(count as u64)? > self.sectors
        {
            return None;
        }
        reset(self.io);
        self.cid = self.cid.wrapping_add(1);
        let cid = self.cid;
        let mut c = [0; 64];
        c[0] = op;
        c[1] = 0x40;
        c[2..4].copy_from_slice(&cid.to_le_bytes());
        c[4..8].copy_from_slice(&self.nsid.to_le_bytes());
        c[40..48].copy_from_slice(&lba.to_le_bytes());
        if count > 0 {
            c[48..50].copy_from_slice(&((count - 1) as u16).to_le_bytes());
        }
        let len = if op == 1 { input.len() } else { wanted };
        c[32..36].copy_from_slice(&(len as u32).to_le_bytes());
        c[39] = 0x5a;
        let r = if op == 1 {
            nv_write(self.io, &c, input, cid)
        } else {
            nv_cmd(self.io, &c, &[]).and_then(|_| nv_complete(self.io, cid, wanted))
        };
        if r.is_none() {
            self.failed = true;
        }
        r
    }
    pub fn read(&mut self, lba: u64, count: u32, out: &mut [u8]) -> bool {
        let n = count as usize * 512;
        if count == 0 || out.len() != n {
            return false;
        }
        match self.command(2, lba, count, &[], n) {
            Some(d) => {
                out.copy_from_slice(&d);
                true
            }
            None => false,
        }
    }
    pub fn write(&mut self, lba: u64, count: u32, input: &[u8]) -> bool {
        if count == 0 || input.len() != count as usize * 512 {
            return false;
        }
        self.command(1, lba, count, input, 0).is_some()
    }
    pub fn flush(&mut self) -> bool {
        self.command(0, 0, 0, &[], 0).is_some()
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        if self.io != u32::MAX {
            retire(self.io);
        }
        retire(self.admin);
    }
}
