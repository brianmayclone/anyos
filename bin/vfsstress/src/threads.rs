//! A thread has its own references to the open files of its program. They
//! have to go when it ends, however it ends.
use anyos_std::{format, fs, println, process, Vec};

const FILES: usize = 6;

fn short() {
    process::sleep(1);
}

/// End threads while the program closes the same files. A reference that
/// stays behind keeps the exclusive lock of its file until the next start.
pub fn run(rounds: u32) -> bool {
    let dir = "/tmp/vfsstress-threads";
    fs::mkdir(dir);
    let paths: Vec<_> = (0..FILES).map(|i| format!("{}/{}", dir, i)).collect();
    if paths.iter().any(|path| fs::write_bytes(path, b"x").is_err()) {
        println!("vfsstress thread-files FAIL cannot write to {}", dir);
        return false;
    }
    let writers = [0, 1].map(|i| crate::spawn_vfsstress(&format!("--endless-writer {}/other{}", dir, i), i));
    let failure = (0..rounds).find_map(|round| {
        let mut files = Vec::new();
        for path in &paths {
            let fd = fs::open(path, fs::O_WRITE | fs::O_EXLOCK);
            if fd == u32::MAX {
                return Some(format!("{} is still locked in round {}", path, round));
            }
            files.push(fd);
        }
        let Ok(thread) = process::Thread::spawn(short, "short") else {
            return Some(format!("no thread in round {}", round));
        };
        // Every other time it is stopped from outside, at a changing moment
        // around its own end.
        if round % 2 == 1 {
            process::sleep_us(700 + round * 37 % 1500);
            process::kill(thread.tid());
        }
        thread.join();
        for fd in files {
            fs::close(fd);
        }
        None
    });
    for tid in writers {
        process::kill(tid);
    }
    match &failure {
        Some(what) => println!("vfsstress thread-files FAIL {}", what),
        None => println!("vfsstress thread-files PASS rounds={}", rounds),
    }
    failure.is_none()
}
