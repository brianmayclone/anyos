//! rustc --edition 2021 --test tests/drivers/realtek_patch.rs
//! With PATCHES=FOLDER also the files of firmware.sha256 there.
extern crate alloc;
#[path = "../../drivers/network/realtek/patch.rs"]
mod patch;
use patch::*;

#[derive(Default)]
struct Log {
    answers: Vec<u16>,
    reads: usize,
    writes: Vec<(Unit, u16, u16)>,
    waited: u32,
    /// The port is gone after so many writes.
    dead_after: Option<usize>,
}
impl Target for Log {
    fn read(&mut self, _: Unit, _: u16) -> u16 {
        self.reads += 1;
        self.answers.get(self.reads - 1).or(self.answers.last()).copied().unwrap_or(0)
    }
    fn write(&mut self, unit: Unit, reg: u16, value: u16) {
        self.writes.push((unit, reg, value));
    }
    fn wait_ms(&mut self, ms: u16) {
        self.waited += u32::from(ms);
    }
    fn failed(&self) -> bool {
        self.dead_after.is_some_and(|writes| self.writes.len() >= writes)
    }
}
fn bytes(steps: &[u32]) -> Vec<u8> {
    steps.iter().flat_map(|step| step.to_le_bytes()).collect()
}
fn with_head(steps: &[u32]) -> Vec<u8> {
    let mut file = vec![0; 48];
    file[4..8].copy_from_slice(b"test");
    file[36] = 48;
    file[40] = steps.len() as u8;
    file.extend(bytes(steps));
    let sum = file.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    file[44] = sum.wrapping_neg();
    file
}
fn run(steps: &[u32], answers: &[u16]) -> (bool, Log) {
    let mut log = Log { answers: answers.to_vec(), ..Log::default() };
    let done = Patch::read(&bytes(steps)).unwrap().apply(&mut log);
    (done, log)
}

#[test]
fn registers_are_changed_in_both_units() {
    let steps = [0x801f_0a43, 0x0010_0000, 0x1000_00f0, 0x2000_00ff, 0xc011_0000, 0x4000_0001, 0x8c20_1234, 0x4000_0000, 0x8001_0002, 0xe000_0014];
    for file in [bytes(&steps), with_head(&steps)] {
        let mut log = Log { answers: vec![0xab05], ..Log::default() };
        assert!(Patch::read(&file).unwrap().apply(&mut log));
        assert_eq!(log.writes, [(Unit::Port, 0x1f, 0x0a43), (Unit::Port, 0x11, 0xf5), (Unit::Mac, 0xc20, 0x1234), (Unit::Port, 1, 2)]);
        assert_eq!(log.waited, 20);
    }
}
#[test]
fn it_waits_for_an_answer_and_gives_up_after_enough_reads() {
    // Ask until the answer is 5, at most three times.
    let steps = [0x0010_0000, 0xa002_0005, 0x9000_0003, 0x3003_0000, 0x8001_0001];
    for (answers, reads) in [(&[5][..], 1), (&[1, 5], 2), (&[1], 3)] {
        let (done, log) = run(&steps, answers);
        assert!(done);
        assert_eq!((log.reads, log.writes.len()), (reads, 1));
    }
    let (_, log) = run(&[0x0010_0000, 0xb001_0005, 0x8001_0001, 0xd001_0000, 0x8001_0002, 0x8001_0003], &[5]);
    assert_eq!(log.writes.iter().map(|w| w.2).collect::<Vec<_>>(), [1, 3]);
    let (_, log) = run(&[0x0010_0000, 0x7000_0000, 0x0010_0000, 0x9000_0001, 0x8001_0001, 0x8001_0002], &[]);
    assert_eq!(log.writes.len(), 1);
}
#[test]
fn steps_without_an_end_are_given_up() {
    assert!(!run(&[0x0010_0000, 0x3001_0000], &[]).0);
    // Wait and go back: over after two seconds
    let (done, log) = run(&[0xe000_01f4, 0x3001_0000], &[]);
    assert_eq!((done, log.waited), (false, 2000));
    assert_eq!(run(&[0xe000_ffff], &[]).1.waited, 0);
}
#[test]
fn nothing_follows_once_the_port_is_gone() {
    let mut log = Log { dead_after: Some(1), ..Log::default() };
    let steps = [0x8001_0001, 0xe000_0014, 0x0010_0000, 0x8001_0002];
    assert!(!Patch::read(&bytes(&steps)).unwrap().apply(&mut log));
    assert_eq!((log.writes.len(), log.reads, log.waited), (1, 0, 0));
}
#[test]
fn a_damaged_file_is_not_used_at_all() {
    let good = with_head(&[0x8001_0001, 0x8001_0002]);
    assert!(Patch::read(&good).is_some());
    for at in 4..good.len() {
        let mut bad = good.clone();
        bad[at] ^= 0x10;
        assert!(Patch::read(&bad).is_none(), "{at}");
    }
    for len in 0..good.len() {
        assert!(Patch::read(&good[..len]).is_none(), "{len}");
    }
    for step in [0x5000_0000, 0x6000_0000, 0xf000_0000, 0x4000_0002, 0x3001_0000, 0x9000_0000, 0xa000_0000, 0xd000_0000] {
        assert!(Patch::read(&bytes(&[step])).is_none(), "{step:x}");
    }
    assert!(Patch::read(&[1, 0, 0]).is_none());
}
#[test]
fn every_known_file_can_be_read() {
    let Ok(folder) = std::env::var("PATCHES") else {
        return println!("PATCHES is not set");
    };
    for entry in include_str!("../../drivers/network/realtek/firmware.sha256").lines() {
        let path = std::path::Path::new(&folder).join(entry.split_whitespace().nth(1).unwrap());
        let patch = Patch::read(&std::fs::read(&path).unwrap()).unwrap_or_else(|| panic!("{path:?}"));
        for answer in [0, 0xffff] {
            let mut log = Log { answers: vec![answer], ..Log::default() };
            let done = patch.apply(&mut log);
            println!("{:?} answer {answer:x}: done {done}, {} writes, {} ms", path.file_name().unwrap(), log.writes.len(), log.waited);
        }
    }
}
