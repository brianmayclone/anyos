//! What people read when a Windows program cannot start.
#[path = "../libs/libwxecore/src/program_check.rs"]
mod program_check;

fn say(data: &[u8]) -> Option<&'static str> {
    program_check::problem(data.len() as u64, |at, out| {
        let Some(part) = data.get(at as usize..at as usize + out.len()) else { return false };
        out.copy_from_slice(part);
        true
    })
}

fn put(data: &mut [u8], at: usize, value: u32, bytes: usize) {
    data[at..at + bytes].copy_from_slice(&value.to_le_bytes()[..bytes]);
}

/// One section with 512 bytes at 512, and a signature behind it
fn program(machine: u32) -> Vec<u8> {
    let mut data = vec![0; 1024 + 128];
    data[..2].copy_from_slice(b"MZ");
    put(&mut data, 4, 1, 2);
    put(&mut data, 0x18, 0x40, 2);
    put(&mut data, 0x3c, 128, 4);
    data[128..132].copy_from_slice(b"PE\0\0");
    put(&mut data, 132, machine, 2);
    put(&mut data, 134, 1, 2);
    let wide = machine != 0x14c;
    put(&mut data, 148, if wide { 240 } else { 224 }, 2);
    put(&mut data, 152, if wide { 0x20b } else { 0x10b }, 2);
    put(&mut data, 152 + 68, 2, 2);
    let signature = 152 + if wide { 112 } else { 96 } + 32;
    put(&mut data, signature, 1024, 4);
    put(&mut data, signature + 4, 128, 4);
    let section = 152 + if wide { 240 } else { 224 };
    for (at, value) in [(8, 512), (16, 512), (20, 512)] {
        put(&mut data, section + at, value, 4);
    }
    data
}

#[test]
fn programs_start() {
    assert_eq!(say(&program(0x8664)), None);
    assert_eq!(say(&program(0x14c)), None);
    // The last section may be longer in the header than its content.
    let mut data = program(0x8664);
    put(&mut data, 152 + 240 + 16, 1 << 20, 4);
    assert_eq!(say(&data), None);
}

#[test]
fn an_interrupted_download() {
    let whole = program(0x8664);
    for size in [0, 200, 300, 420, 700, 1100, whole.len() - 1] {
        let text = say(&whole[..size]).unwrap();
        assert!(text.contains("interrupted"), "{size}: {text}");
    }
}

#[test]
fn other_programs() {
    let text = |data: &[u8]| say(data).unwrap();
    assert!(text(&program(0xaa64)).contains("ARM"));
    assert!(text(&program(0x200)).contains("another processor"));
    assert!(text(b"<html>not found</html>").contains("damaged"));
    assert!(text(&[7; 5000]).contains("damaged"));
    let mut data = program(0x14c);
    put(&mut data, 150, 0x2000, 2);
    assert!(text(&data).contains("a part of a Windows program"));
    let mut data = program(0x14c);
    put(&mut data, 152 + 68, 1, 2);
    assert!(text(&data).contains("driver"));
    // A DOS program has no second header, a 16-bit one has another.
    let mut data = vec![0x90; 3000];
    data[..2].copy_from_slice(b"MZ");
    put(&mut data, 0x18, 0x1c, 2);
    assert!(text(&data).contains("16-bit"));
    let mut data = program(0x14c);
    data[128..132].copy_from_slice(b"NE\x05\x0a");
    assert!(text(&data).contains("16-bit"));
}

#[test]
fn no_size_is_trusted() {
    // Every byte of the headers once at its largest value
    for machine in [0x14c, 0x8664] {
        let whole = program(machine);
        for at in 2..440 {
            let mut data = whole.clone();
            data[at] = 0xff;
            say(&data);
        }
    }
}
