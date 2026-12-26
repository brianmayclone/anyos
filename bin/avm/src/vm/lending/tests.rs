use super::*;
use core::cell::RefCell;

/// Echoes on endpoint 2 what it got on endpoint 1. Endpoint 3 is silent,
/// endpoint 4 refuses.
struct Echo {
    log: RefCell<Vec<String>>,
    state: RefCell<State>,
    stored: RefCell<Vec<u8>>,
    asked: RefCell<Vec<(u8, usize)>>,
}

impl Loan for Echo {
    fn ask(number: u32) -> Option<Self> {
        (number != 9).then(|| Self {
            log: RefCell::default(),
            state: RefCell::new(State::Waiting),
            stored: RefCell::default(),
            asked: RefCell::default(),
        })
    }
    fn state(&self) -> State {
        *self.state.borrow()
    }
    fn control(&self, setup: [u8; 8], _: &[u8]) -> Result<(), Progress> {
        self.asked.borrow_mut().push((0, u16::from_le_bytes([setup[6], setup[7]]) as usize));
        Ok(())
    }
    fn send(&self, endpoint: u8, data: &[u8]) -> Result<(), Progress> {
        if endpoint == 4 {
            return Err(Progress::Refused);
        }
        assert!(data.len() <= PIECE);
        self.stored.borrow_mut().extend_from_slice(data);
        self.asked.borrow_mut().push((endpoint, data.len()));
        Ok(())
    }
    fn receive(&self, endpoint: u8, length: usize) -> Result<(), Progress> {
        assert!(length <= PIECE);
        self.asked.borrow_mut().push((endpoint, length));
        Ok(())
    }
    fn progress(&self, endpoint: u8, out: &mut [u8]) -> Progress {
        if endpoint == 0x83 {
            return Progress::Waiting;
        }
        let mut asked = self.asked.borrow_mut();
        let at = asked.iter().position(|a| a.0 == endpoint).expect("nothing started");
        let (_, length) = asked.remove(at);
        if endpoint != 0x82 {
            return Progress::Done(length);
        }
        let mut stored = self.stored.borrow_mut();
        let bytes = length.min(stored.len());
        out[..bytes].copy_from_slice(&stored[..bytes]);
        stored.drain(..bytes);
        Progress::Done(bytes)
    }
    fn cancel(&self, endpoint: u8) {
        self.log.borrow_mut().push(format!("cancel {endpoint:x}"));
    }
    fn reset(&self) {
        self.log.borrow_mut().push("reset".into());
        *self.state.borrow_mut() = State::Waiting;
    }
}

fn ready() -> Lender<Echo> {
    let mut lender = Lender::new();
    assert_eq!(lender.step(vec![Order::Lend(5)]), []);
    set(&lender, State::Ready(Speed::High));
    assert_eq!(lender.step(vec![]), [News::Here(5, Speed::High)]);
    assert_eq!(lender.step(vec![]), []);
    assert!(!lender.busy());
    lender
}

fn set(lender: &Lender<Echo>, state: State) {
    *lender.devices[0].loan.state.borrow_mut() = state;
}

#[test]
fn long_transfers_go_in_pieces() {
    let mut lender = ready();
    let data: Vec<u8> = (0..PIECE * 2 + 70).map(|n| (n % 251) as u8).collect();
    let send = Ask::Send { endpoint: 1, data: data.clone() };
    assert_eq!(lender.step(vec![Order::Do(5, 1, send)]), [News::Answer(1, Answer::Sent(data.len()))]);
    // More room than there is data
    let receive = Ask::Receive { endpoint: 0x82, length: PIECE * 3 };
    assert_eq!(lender.step(vec![Order::Do(5, 2, receive.clone())]), [News::Answer(2, Answer::Received(data))]);
    assert_eq!(lender.step(vec![Order::Do(5, 3, receive)]), [News::Answer(3, Answer::Received(vec![]))]);
    // An empty packet is a transfer, too.
    let empty = Ask::Send { endpoint: 1, data: vec![] };
    assert_eq!(lender.step(vec![Order::Do(5, 4, empty)]), [News::Answer(4, Answer::Sent(0))]);
}

#[test]
fn refusals_and_cancelled_requests() {
    let mut lender = ready();
    let refused = Ask::Send { endpoint: 4, data: vec![1] };
    assert_eq!(lender.step(vec![Order::Do(5, 1, refused)]), [News::Answer(1, Answer::Refused)]);
    assert_eq!(lender.step(vec![Order::Do(5, 2, Ask::Receive { endpoint: 0x83, length: 8 })]), []);
    assert!(lender.busy());
    // Number 7 was never there.
    assert_eq!(lender.step(vec![Order::Do(5, 0, Ask::Cancel(7)), Order::Do(5, 0, Ask::Cancel(2))]), []);
    assert!(!lender.busy());
    assert_eq!(*lender.devices[0].loan.log.borrow(), ["cancel 83"]);
    assert_eq!(lender.step(vec![Order::Do(6, 8, Ask::Reset)]), [News::Answer(8, Answer::Failed)]);
}

#[test]
fn requests_wait_for_the_end_of_a_reset() {
    let mut lender = ready();
    lender.step(vec![Order::Do(5, 1, Ask::Receive { endpoint: 0x83, length: 8 })]);
    let setup = [0x80, 6, 0, 1, 0, 0, 0, 0];
    let orders = vec![Order::Do(5, 0, Ask::Reset), Order::Do(5, 2, Ask::Control { setup, data: vec![] })];
    assert_eq!(lender.step(orders), [News::Answer(1, Answer::Failed)]);
    assert_eq!(lender.step(vec![]), []);
    set(&lender, State::Ready(Speed::High));
    assert_eq!(lender.step(vec![]), [News::Answer(2, Answer::Received(vec![]))]);
    assert_eq!(*lender.devices[0].loan.log.borrow(), ["cancel 83", "reset"]);
}

#[test]
fn devices_come_and_go() {
    let mut lender = ready();
    assert_eq!(lender.step(vec![Order::Lend(9)]), [News::Gone(9)]);
    // Once is enough.
    assert_eq!(lender.step(vec![Order::Lend(5)]), []);
    // A restarted machine finds the device again.
    lender.step(vec![Order::Do(5, 1, Ask::Receive { endpoint: 0x83, length: 8 })]);
    assert_eq!(lender.step(vec![Order::NewMachine]), []);
    set(&lender, State::Ready(Speed::High));
    assert_eq!(lender.step(vec![]), [News::Here(5, Speed::High)]);
    set(&lender, State::Gone);
    assert_eq!(lender.step(vec![]), [News::Gone(5)]);
    assert!(lender.devices.is_empty());
    lender.step(vec![Order::Lend(6)]);
    assert_eq!(lender.step(vec![Order::Back(6)]), [News::Gone(6)]);
}

#[test]
fn the_second_protocol_of_drives_has_no_name() {
    let mut raw = vec![9, 2, 60, 0, 1, 1, 0, 0x80, 50];
    raw.extend([9, 4, 0, 0, 2, 8, 6, 0x50, 0]);
    raw.extend([7, 5, 0x81, 2, 0, 2, 0]);
    raw.extend([9, 4, 0, 1, 4, 8, 6, 0x62, 0]);
    let mut wanted = raw.clone();
    let at = raw.len() - 4;
    wanted[at..at + 3].copy_from_slice(&[0xff, 0, 0]);
    let mut whole = raw.clone();
    hide_uas(&mut whole);
    assert_eq!(whole, wanted);
    for end in 0..raw.len() {
        let mut part = raw[..end].to_vec();
        hide_uas(&mut part);
        assert_eq!(part, raw[..end]);
    }
    hide_uas(&mut [0; 7]);
}
