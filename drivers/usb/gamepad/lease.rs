//! An attachment belongs to one worker thread for one connection lifetime.
//! A new attachment gets no buffered input from the previous owner.
#[derive(Default)]
pub(super) struct Lease {
    owner: Option<u32>,
    report: Option<Packet>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Packet {
    pub bytes: [u8; 64],
    pub length: usize,
}

impl Lease {
    pub fn free(&self) -> bool {
        self.owner.is_none()
    }
    pub fn claim(&mut self, tid: u32) -> bool {
        if tid == 0 || !self.free() {
            return false;
        }
        self.owner = Some(tid);
        true
    }
    pub fn release(&mut self, tid: u32) -> bool {
        if self.owner != Some(tid) {
            return false;
        }
        *self = Self::default();
        true
    }
    pub fn publish(&mut self, packet: Packet) {
        if !self.free() {
            self.report = Some(packet);
        }
    }
    pub fn take(&mut self, tid: u32) -> Option<Option<Packet>> {
        (self.owner == Some(tid)).then(|| self.report.take())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusive_attachment_has_no_cross_owner_input() {
        let p = Packet {
            bytes: [7; 64],
            length: 3,
        };
        let mut lease = Lease::default();
        lease.publish(p);
        assert!(lease.claim(31));
        assert_eq!(lease.take(31), Some(None));
        assert!(!lease.claim(32));
        lease.publish(p);
        assert_eq!(lease.take(32), None);
        assert!(!lease.release(32));
        assert_eq!(lease.take(31), Some(Some(p)));
        lease.publish(p);
        assert!(lease.release(31));
        assert!(lease.claim(32));
        assert_eq!(lease.take(32), Some(None));
        assert_eq!(lease.take(31), None);
    }
}
