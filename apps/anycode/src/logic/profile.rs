//! Reads and evaluates the recordings of `profiler`.
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

const HEAD: &[u8] = b"anyOSprofile 1\n\0";
/// Used by the program itself, see `anyos_std::debug::IN_PROGRAM`.
const IN_PROGRAM: u32 = u32::MAX;

/// Numbers of x86-64 Linux, from zero on.
const LINUX_CALLS: &str = "read write open close stat fstat lstat poll lseek mmap mprotect munmap brk rt_sigaction \
    rt_sigprocmask rt_sigreturn ioctl pread64 pwrite64 readv writev access pipe select sched_yield \
    mremap msync mincore madvise shmget shmat shmctl dup dup2 pause nanosleep getitimer alarm \
    setitimer getpid sendfile socket connect accept sendto recvfrom sendmsg recvmsg shutdown bind \
    listen getsockname getpeername socketpair setsockopt getsockopt clone fork vfork execve exit \
    wait4 kill uname semget semop semctl shmdt msgget msgsnd msgrcv msgctl fcntl flock fsync \
    fdatasync truncate ftruncate getdents getcwd chdir fchdir rename mkdir rmdir creat link unlink \
    symlink readlink chmod fchmod chown fchown lchown umask gettimeofday getrlimit getrusage \
    sysinfo times ptrace getuid syslog getgid setuid setgid geteuid getegid setpgid getppid \
    getpgrp setsid setreuid setregid getgroups setgroups setresuid getresuid setresgid getresgid \
    getpgid setfsuid setfsgid getsid capget capset rt_sigpending rt_sigtimedwait rt_sigqueueinfo \
    rt_sigsuspend sigaltstack utime mknod uselib personality ustat statfs fstatfs sysfs \
    getpriority setpriority sched_setparam sched_getparam sched_setscheduler sched_getscheduler \
    sched_get_priority_max sched_get_priority_min sched_rr_get_interval mlock munlock mlockall \
    munlockall vhangup modify_ldt pivot_root _sysctl prctl arch_prctl adjtimex setrlimit chroot \
    sync acct settimeofday mount umount2 swapon swapoff reboot sethostname setdomainname iopl \
    ioperm create_module init_module delete_module get_kernel_syms query_module quotactl \
    nfsservctl getpmsg putpmsg afs_syscall tuxcall security gettid readahead setxattr lsetxattr \
    fsetxattr getxattr lgetxattr fgetxattr listxattr llistxattr flistxattr removexattr \
    lremovexattr fremovexattr tkill time futex sched_setaffinity sched_getaffinity set_thread_area \
    io_setup io_destroy io_getevents io_submit io_cancel get_thread_area lookup_dcookie \
    epoll_create epoll_ctl_old epoll_wait_old remap_file_pages getdents64 set_tid_address \
    restart_syscall semtimedop fadvise64 timer_create timer_settime timer_gettime timer_getoverrun \
    timer_delete clock_settime clock_gettime clock_getres clock_nanosleep exit_group epoll_wait \
    epoll_ctl tgkill utimes vserver mbind set_mempolicy get_mempolicy mq_open mq_unlink \
    mq_timedsend mq_timedreceive mq_notify mq_getsetattr kexec_load waitid add_key request_key \
    keyctl ioprio_set ioprio_get inotify_init inotify_add_watch inotify_rm_watch migrate_pages \
    openat mkdirat mknodat fchownat futimesat newfstatat unlinkat renameat linkat symlinkat \
    readlinkat fchmodat faccessat pselect6 ppoll unshare set_robust_list get_robust_list splice \
    tee sync_file_range vmsplice move_pages utimensat epoll_pwait signalfd timerfd_create eventfd \
    fallocate timerfd_settime timerfd_gettime accept4 signalfd4 eventfd2 epoll_create1 dup3 pipe2 \
    inotify_init1 preadv pwritev rt_tgsigqueueinfo perf_event_open recvmmsg fanotify_init \
    fanotify_mark prlimit64 name_to_handle_at open_by_handle_at clock_adjtime syncfs sendmmsg \
    setns getcpu process_vm_readv process_vm_writev kcmp finit_module sched_setattr sched_getattr \
    renameat2 seccomp getrandom memfd_create kexec_file_load bpf execveat userfaultfd membarrier \
    mlock2 copy_file_range preadv2 pwritev2 pkey_mprotect pkey_alloc pkey_free statx io_pgetevents \
    rseq";

pub struct Sample {
    /// Microseconds since the start.
    pub time: u64,
    pub thread: u32,
    /// Milliseconds of processor time.
    pub ticks: u32,
    pub call: u32,
    stack: u32,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Call {
    pub number: u32,
    pub name: String,
    pub count: u32,
    /// Microseconds, with the time spent waiting.
    pub time: u64,
    pub longest: u64,
    /// Milliseconds of processor time.
    pub ticks: u64,
}

/// A mapped part of a program file.
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    start: u64,
    end: u64,
    offset: u64,
    pub file: String,
}

#[derive(Default)]
pub struct Profile {
    pub samples: Vec<Sample>,
    /// Addresses from the inside to the outside.
    stacks: Vec<Vec<u64>>,
    pub calls: Vec<Call>,
    pub modules: Vec<Module>,
    /// Milliseconds since the start and KiB.
    pub memory: Vec<(u32, u32)>,
    /// Milliseconds that could not be recorded.
    pub lost: u64,
}

/// Where an address belongs, from the inside to the outside if the compiler
/// has put functions into each other.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Place {
    pub function: String,
    pub file: String,
    pub line: u32,
}

pub type Places = BTreeMap<u64, Vec<Place>>;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Function {
    pub name: String,
    pub file: String,
    /// Where it used the most time.
    pub line: u32,
    /// Milliseconds in the function itself.
    pub own: u64,
    /// Milliseconds with everything it has called.
    pub total: u64,
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.bytes(8)?.try_into().ok()?))
    }
}

impl Profile {
    /// The file may end anywhere, if the recording was ended by force.
    pub fn parse(data: &[u8]) -> Option<Self> {
        let mut file = Reader(data.strip_prefix(HEAD)?);
        let mut profile = Self::default();
        let mut known = BTreeMap::new();
        let mut names = BTreeMap::new();
        while let (Some(kind), Some(size)) = (file.u32(), file.u32()) {
            let Some(block) = file.bytes(size as usize) else { break };
            let mut block = Reader(block);
            match kind {
                1 => while profile.sample(&mut block, &mut known).is_some() {},
                2 => {
                    profile.lost = block.u64().unwrap_or(0);
                    profile.calls.clear();
                    while let Some(call) = call(&mut block) {
                        profile.calls.push(call);
                    }
                }
                3 => profile.modules = String::from_utf8_lossy(block.0).lines().filter_map(module).collect(),
                4 => {
                    if let (Some(time), Some(size)) = (block.u32(), block.u32()) {
                        profile.memory.push((time, size));
                    }
                }
                5 => {
                    for line in String::from_utf8_lossy(block.0).lines() {
                        if let Some((number, name)) = line.split_once(' ') {
                            names.insert(number.parse().unwrap_or(0), String::from(name));
                        }
                    }
                }
                _ => {}
            }
        }
        for call in &mut profile.calls {
            call.name = match names.get(&call.number) {
                Some(name) => name.clone(),
                None if names.is_empty() => linux_call(call.number),
                None => format!("{}", call.number),
            };
            call.ticks = profile.samples.iter().filter(|s| s.call == call.number).map(|s| s.ticks as u64).sum();
        }
        profile.calls.sort_by(|a, b| b.time.cmp(&a.time));
        Some(profile)
    }

    fn sample(&mut self, block: &mut Reader, known: &mut BTreeMap<Vec<u64>, u32>) -> Option<()> {
        let (time, thread, ticks, call) = (block.u64()?, block.u32()?, block.u32()?, block.u32()?);
        let depth = block.u32()?;
        let mut stack = Vec::new();
        for i in 0..depth {
            // A caller goes on behind its call. The call itself is meant.
            stack.push(block.u64()?.saturating_sub((i > 0) as u64));
        }
        let stack = *known.entry(stack).or_insert_with_key(|stack| {
            self.stacks.push(stack.clone());
            self.stacks.len() as u32 - 1
        });
        self.samples.push(Sample { time, thread, ticks, call, stack });
        Some(())
    }

    /// Every address that needs a name.
    pub fn addresses(&self) -> BTreeSet<u64> {
        self.stacks.iter().flatten().copied().collect()
    }

    /// Microseconds from the first to the last known moment.
    pub fn length(&self) -> u64 {
        let samples = self.samples.last().map_or(0, |s| s.time);
        samples.max(self.memory.last().map_or(0, |m| m.0 as u64 * 1000)).max(1)
    }

    /// Milliseconds of processor time in this part, in microseconds.
    pub fn ticks(&self, part: (u64, u64)) -> u64 {
        self.within(part).map(|s| s.ticks as u64).sum()
    }

    /// The same, but only what the system used for the program.
    pub fn system_ticks(&self, part: (u64, u64)) -> u64 {
        self.within(part).filter(|s| s.call != IN_PROGRAM).map(|s| s.ticks as u64).sum()
    }

    pub fn threads(&self) -> usize {
        self.samples.iter().map(|s| s.thread).collect::<BTreeSet<_>>().len()
    }

    fn within(&self, part: (u64, u64)) -> impl Iterator<Item = &Sample> {
        self.samples.iter().filter(move |s| (part.0..part.1).contains(&s.time))
    }

    /// Used processors in each of `count` equal parts of the recording, in
    /// hundredths.
    pub fn load(&self, count: usize) -> Vec<u32> {
        let length = self.length() + 1;
        let mut out = alloc::vec![0u64; count];
        for sample in &self.samples {
            // The time was used before the sample was taken.
            let first = sample.time.saturating_sub(sample.ticks as u64 * 1000);
            let slot = |time: u64| (time as u128 * count as u128 / length as u128) as usize;
            let (from, to) = (slot(first), slot(sample.time).min(count.saturating_sub(1)));
            let parts = (to - from.min(to) + 1) as u64;
            for value in &mut out[from.min(to)..=to] {
                *value += sample.ticks as u64 * 1000 / parts;
            }
        }
        out.iter().map(|used| (used * 100 * count as u64 / length) as u32).collect()
    }

    /// Functions of one part of the recording, the most expensive first.
    pub fn functions(&self, part: (u64, u64), places: &Places) -> Vec<Function> {
        let mut found: BTreeMap<(&str, &str), Function> = BTreeMap::new();
        let mut lines: BTreeMap<(&str, &str), BTreeMap<u32, (u64, u64)>> = BTreeMap::new();
        for sample in self.within(part) {
            let ticks = sample.ticks as u64;
            let mut seen = BTreeSet::new();
            let stack = self.stacks[sample.stack as usize].iter().filter_map(|a| places.get(a)).flatten();
            for (depth, place) in stack.enumerate() {
                let key = (place.function.as_str(), place.file.as_str());
                let function = found.entry(key).or_default();
                if depth == 0 {
                    function.own += ticks;
                }
                // Once for a function that calls itself.
                if seen.insert(key) {
                    function.total += ticks;
                    let line = lines.entry(key).or_default().entry(place.line).or_default();
                    line.0 += if depth == 0 { ticks } else { 0 };
                    line.1 += ticks;
                }
            }
        }
        let mut out: Vec<Function> = found
            .into_iter()
            .map(|(key, function)| Function {
                name: String::from(key.0),
                file: String::from(key.1),
                line: lines[&key].iter().max_by_key(|l| l.1).map_or(0, |l| *l.0),
                ..function
            })
            .collect();
        out.sort_by(|a, b| (b.own, b.total).cmp(&(a.own, a.total)));
        out
    }
}

/// The end of a long Rust or C++ name, without types in angle brackets.
pub fn short_name(name: &str) -> String {
    let mut text = String::new();
    // <Type as Trait>::function belongs to the type.
    let (kind, rest) = match name.strip_prefix('<').and_then(|n| Some(n.split_at(closing(n)?))) {
        Some((kind, rest)) => (kind.split(" as ").next().unwrap_or(kind), &rest[1..]),
        None => ("", name),
    };
    let plain = |part: &str| {
        let (mut out, mut depth, mut last) = (String::new(), 0, ' ');
        for c in part.chars() {
            match c {
                '<' => depth += 1,
                '>' if last != '-' => depth -= 1,
                '(' if depth == 0 && !out.is_empty() && !out.ends_with(':') => break,
                _ if depth == 0 => out.push(c),
                _ => {}
            }
            last = c;
        }
        out
    };
    if !kind.is_empty() {
        text.push_str(plain(kind).rsplit("::").next().unwrap_or(""));
    }
    text.push_str(&plain(rest));
    let parts: Vec<&str> = text.split("::").filter(|p| !p.is_empty()).collect();
    match parts.len() {
        0 => String::from(name),
        n => parts[n.saturating_sub(2)..].join("::"),
    }
}

/// Where the bracket ends that was opened before `text`.
fn closing(text: &str) -> Option<usize> {
    let (mut depth, mut last) = (1, ' ');
    for (i, c) in text.char_indices() {
        match c {
            '<' => depth += 1,
            '>' if last != '-' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some(i);
        }
        last = c;
    }
    None
}

fn call(block: &mut Reader) -> Option<Call> {
    Some(Call {
        number: block.u32()?,
        count: block.u32()?,
        time: block.u64()?,
        longest: block.u64()?,
        ..Default::default()
    })
}

fn linux_call(number: u32) -> String {
    match LINUX_CALLS.split_whitespace().nth(number as usize) {
        Some(name) => String::from(name),
        None => match number {
            435 => String::from("clone3"),
            436 => String::from("close_range"),
            439 => String::from("faccessat2"),
            441 => String::from("epoll_pwait2"),
            _ => format!("{number}"),
        },
    }
}

fn module(line: &str) -> Option<Module> {
    let mut parts = line.splitn(4, ' ');
    let mut number = || u64::from_str_radix(parts.next()?, 16).ok();
    let (start, end, offset) = (number()?, number()?, number()?);
    let file = String::from(parts.next()?);
    file.starts_with('/').then_some(Module { start, end, offset, file })
}

/// Where the parts of an ELF file belong: offset, address and size.
pub fn segments(elf: &[u8]) -> Vec<(u64, u64, u64)> {
    let number = |at: usize, size: usize| {
        let mut value = [0; 8];
        value[..size].copy_from_slice(elf.get(at..at + size)?);
        Some(u64::from_le_bytes(value))
    };
    if !elf.starts_with(b"\x7fELF\x02\x01") {
        return Vec::new();
    }
    let (Some(table), Some(size), Some(count)) = (number(32, 8), number(54, 2), number(56, 2)) else {
        return Vec::new();
    };
    (0..count)
        .filter_map(|i| {
            let at = table.checked_add(i * size)? as usize;
            const LOAD: u64 = 1;
            (number(at, 4)? == LOAD).then_some((number(at + 8, 8)?, number(at + 16, 8)?, number(at + 40, 8)?))
        })
        .collect()
}

/// What the file calls the address, `None` if it lies elsewhere. `segments`
/// belong to the file of the module.
pub fn file_address(address: u64, module: &Module, segments: &[(u64, u64, u64)]) -> Option<u64> {
    if !(module.start..module.end).contains(&address) {
        return None;
    }
    let offset = address - module.start + module.offset;
    let segment = segments.iter().find(|s| offset >= s.0 && offset - s.0 < s.2)?;
    Some(offset - segment.0 + segment.1)
}

/// Whether the address belongs to a program that lies where its file says.
pub fn fixed_address(address: u64, segments: &[(u64, u64, u64)]) -> bool {
    segments.iter().any(|s| address >= s.1 && address - s.1 < s.2)
}

/// Reads the answer of `addr2line -a -i -f -C`.
pub fn places(answer: &str) -> Places {
    let mut out = Places::new();
    let mut address = None;
    let mut lines = answer.lines();
    while let Some(line) = lines.next() {
        if let Some(new) = line.strip_prefix("0x").and_then(|h| u64::from_str_radix(h, 16).ok()) {
            address = Some(new);
            continue;
        }
        // Remarks about damaged files come in between.
        if line.contains("addr2line: ") {
            continue;
        }
        let (Some(address), Some(place)) = (address, lines.next()) else { break };
        if line == "??" {
            continue;
        }
        let place = place.split(" (discriminator").next().unwrap_or(place);
        let (file, line_number) = place.rsplit_once(':').unwrap_or((place, "0"));
        out.entry(address).or_default().push(Place {
            function: String::from(line),
            file: String::from(if file == "??" { "" } else { file }),
            line: line_number.parse().unwrap_or(0),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(kind: u32, data: &[u8]) -> Vec<u8> {
        [&kind.to_le_bytes()[..], &(data.len() as u32).to_le_bytes(), data].concat()
    }

    fn sample(time: u64, thread: u32, ticks: u32, call: u32, stack: &[u64]) -> Vec<u8> {
        let mut out = time.to_le_bytes().to_vec();
        for n in [thread, ticks, call, stack.len() as u32] {
            out.extend(n.to_le_bytes());
        }
        stack.iter().for_each(|a| out.extend(a.to_le_bytes()));
        out
    }

    fn recording() -> Vec<u8> {
        let samples = [
            sample(1000, 7, 1, IN_PROGRAM, &[0x10, 0x21, 0x31]),
            sample(2000, 7, 1, IN_PROGRAM, &[0x10, 0x21, 0x31]),
            sample(9000, 8, 2, 1, &[0x20, 0x31]),
        ];
        let mut totals = 5u64.to_le_bytes().to_vec();
        for n in [1u32, 3] {
            totals.extend(n.to_le_bytes());
        }
        for n in [900u64, 500] {
            totals.extend(n.to_le_bytes());
        }
        [HEAD.to_vec(), block(1, &samples.concat()), block(2, &totals), block(4, &[10, 0, 0, 0, 64, 0, 0, 0])].concat()
    }

    fn place(function: &str, line: u32) -> Place {
        Place { function: function.into(), file: "/a.c".into(), line }
    }

    #[test]
    fn a_recording_is_evaluated() {
        let data = recording();
        let profile = Profile::parse(&data).unwrap();
        assert_eq!((profile.samples.len(), profile.stacks.len(), profile.threads(), profile.lost), (3, 2, 2, 5));
        assert_eq!((profile.length(), profile.memory[0]), (10000, (10, 64)));
        assert_eq!(profile.calls[0].name, "write");
        assert_eq!((profile.calls[0].count, profile.calls[0].longest, profile.calls[0].ticks), (3, 500, 2));
        assert_eq!(profile.addresses().into_iter().collect::<Vec<_>>(), [0x10, 0x20, 0x30]);
        let all = (0, u64::MAX);
        assert_eq!((profile.ticks(all), profile.system_ticks(all), profile.ticks((0, 1500))), (4, 2, 1));

        let places = Places::from([
            (0x10, alloc::vec![place("inner", 3), place("outer", 9)]),
            (0x20, alloc::vec![place("outer", 8)]),
            (0x30, alloc::vec![place("main", 20)]),
        ]);
        let functions = profile.functions(all, &places);
        let seen: Vec<_> = functions.iter().map(|f| (f.name.as_str(), f.own, f.total, f.line)).collect();
        assert_eq!(seen, [("outer", 2, 4, 8), ("inner", 2, 2, 3), ("main", 0, 4, 20)]);
    }

    #[test]
    fn a_recording_may_end_anywhere() {
        let data = recording();
        assert!(Profile::parse(b"something else").is_none());
        for end in HEAD.len()..data.len() {
            Profile::parse(&data[..end]).unwrap();
        }
    }

    #[test]
    fn load_is_spread_over_the_time_it_took() {
        let data = [HEAD.to_vec(), block(1, &sample(10_000, 1, 5, IN_PROGRAM, &[]))].concat();
        let load = Profile::parse(&data).unwrap().load(10);
        assert!(load[..4].iter().all(|l| *l == 0) && load[6..].iter().all(|l| *l > 70), "{load:?}");
    }

    #[test]
    fn addresses_become_places() {
        let module = module("7f00001000 7f00005000 1000 /usr/lib/a b.so").unwrap();
        assert_eq!(module.file, "/usr/lib/a b.so");
        let segments = [(0, 0, 0x800), (0x1000, 0x2000, 0x3000)];
        assert_eq!(file_address(0x7f00001010, &module, &segments), Some(0x2010));
        assert_eq!(file_address(0x7f00005000, &module, &segments), None);
        assert!(fixed_address(0x2010, &segments) && !fixed_address(0x900, &segments));

        let answer = "0x0000000000002010\ninner\n/a.c:3 (discriminator 2)\nouter\n/a.c:9\n0x0000000000000005\n??\n??:0\n0x0000000000000006\nputs\n??:?\n";
        let places = places(answer);
        assert_eq!(places[&0x2010], [place("inner", 3), place("outer", 9)]);
        assert!(!places.contains_key(&5));
        assert_eq!(places[&6], [Place { function: "puts".into(), ..Default::default() }]);
    }

    #[test]
    fn calls_have_their_numbers() {
        let numbers = [(0, "read"), (59, "execve"), (202, "futex"), (230, "clock_nanosleep"), (334, "rseq"), (435, "clone3")];
        for (number, name) in numbers {
            assert_eq!(linux_call(number), name);
        }
    }

    #[test]
    fn long_names_become_short() {
        let names = [
            ("spin", "spin"),
            ("app::events::count", "events::count"),
            ("<core::ops::ControlFlow<(), ()> as core::ops::Try>::branch", "ControlFlow::branch"),
            ("core::iter::Iterator::fold::<u32, app::run::{closure#1}>", "Iterator::fold"),
            ("app::run::{closure#0}", "run::{closure#0}"),
            ("std::vector<int, std::allocator<int> >::push_back(int&&)", "vector::push_back"),
            ("<fn(u8) -> u8 as app::Call>::go", "fn::go"),
            ("(anonymous namespace)::work(int)", "(anonymous namespace)::work"),
        ];
        for (long, short) in names {
            assert_eq!(short_name(long), short);
        }
    }
}
