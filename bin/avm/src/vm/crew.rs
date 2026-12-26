//! Processors of a guest that run at the same time, each on a thread of its
//! own. The thread that started the machine carries out the first one and
//! everything that deals with files, because a thread knows only the files that
//! were open when it started.
//!
//! One lock protects the machine. A thread gives it up only while its processor
//! executes the guest or sleeps, so the device model still sees one access after
//! the other. Where the backend cannot end the run of another processor, and
//! under a debugger or a recorder, the processors take turns on one thread as
//! before, see `poll_runtime`.
use super::{background, poll_runtime, smp, step, Debugger, Step, VmError, VmInstance, VmRuntimeEvent};
use alloc::{boxed::Box, vec::Vec};
use anyos_std::{ipc, process, sys};
use core::{
    cell::UnsafeCell,
    ops::{Deref, DerefMut},
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering},
};

const STACK: usize = 256 * 1024;
/// The first thread also looks after the devices, the input and the picture.
const FIRST_SLEEP_MS: u32 = 1;
const SLEEP_MS: u32 = 100;
/// Processors often wake each other within a moment. Waiting for it is faster
/// than to sleep and to be woken.
/// In ticks of the time stamp counter, about 100 microseconds.
const LOOK_TICKS: u64 = 300_000;

/// What a thread does while it does not hold the lock.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// It looks at the machine by itself before it does anything else.
    Here,
    Guest,
    /// It has nothing to do and looks at its bell for a moment.
    Looking,
    Asleep,
}

struct Member {
    place: Place,
    /// Wakes the thread. An event waits until the thread asks for it.
    channel: u32,
    events: u32,
    /// It has executed the guest since it last looked at its bell.
    ran: bool,
}

struct State {
    vm: VmInstance,
    members: Vec<Member>,
    /// The threads have to end.
    over: bool,
    outcome: Option<Result<VmRuntimeEvent, VmError>>,
}

pub struct Crew {
    owner: AtomicU32,
    bells: [AtomicBool; 16],
    state: UnsafeCell<State>,
    threads: Vec<process::Thread>,
}

// Only the owner of the lock reaches the state.
unsafe impl Sync for Crew {}

/// The machine of the threads that are starting, and the number of the next.
static CREW: AtomicPtr<Crew> = AtomicPtr::new(core::ptr::null_mut());
static NEXT: AtomicUsize = AtomicUsize::new(0);
/// Threads of the devices that are about to wake the first processor.
static RINGING: AtomicU32 = AtomicU32::new(0);

/// Access to the machine. The end of the access tells the other processors what
/// came up for them.
pub struct Access<'a> {
    crew: &'a Crew,
    cpu: usize,
}

impl Crew {
    /// `alone` keeps all processors on this thread.
    pub fn new(vm: VmInstance, alone: bool) -> Box<Self> {
        let count = vm.processors.len();
        let kick = libavm::Avm::new().check_extension(libavm::AVM_EXT_KICK).unwrap_or(false);
        let mut members = Vec::new();
        if !alone && kick && count > 1 {
            for cpu in 0..count {
                let name = alloc::format!("avm-cpu-{}-{cpu}", process::getpid());
                let channel = ipc::evt_chan_create(&name);
                if channel == 0 || channel == u32::MAX {
                    break;
                }
                let events = ipc::evt_chan_subscribe(channel, 0);
                members.push(Member { place: Place::Here, channel, events, ran: false });
            }
            if members.len() < count {
                release(&mut members);
            }
        }
        let mut crew = Box::new(Self {
            owner: AtomicU32::new(0),
            bells: [const { AtomicBool::new(false) }; 16],
            state: UnsafeCell::new(State { vm, members, over: false, outcome: None }),
            threads: Vec::new(),
        });
        if crew.state.get_mut().members.is_empty() {
            return crew;
        }
        // Threads end together with the one that started them.
        background::prepare();
        NEXT.store(1, Ordering::Release);
        CREW.store(&mut *crew, Ordering::Release);
        let mut threads = Vec::new();
        for _ in 1..count {
            match process::Thread::spawn_with_stack(serve, STACK, "avm-cpu") {
                Ok(thread) => threads.push(thread),
                Err(_) => break,
            }
        }
        if threads.len() + 1 < count {
            // Not enough threads: back to turns, nothing has run yet.
            crew.dismiss(threads);
        } else {
            crew.threads = threads;
        }
        crew
    }

    pub fn access(&self) -> Access<'_> {
        self.lock();
        Access { crew: self, cpu: 0 }
    }

    /// Ends the threads and returns the machine.
    pub fn finish(mut self: Box<Self>) -> VmInstance {
        let threads = core::mem::take(&mut self.threads);
        self.dismiss(threads);
        self.state.into_inner().vm
    }

    fn dismiss(&mut self, threads: Vec<process::Thread>) {
        {
            let mut access = self.access();
            let bells = &access.crew.bells;
            let state = access.state();
            state.over = true;
            for (id, member) in state.members.iter_mut().enumerate() {
                member.wake(&state.vm.processors[id], &bells[id]);
            }
        }
        for thread in threads {
            thread.join();
        }
        // No device may reach the machine from here on.
        CREW.store(core::ptr::null_mut(), Ordering::SeqCst);
        while RINGING.load(Ordering::SeqCst) != 0 {
            process::yield_cpu();
        }
        let state = self.state.get_mut();
        release(&mut state.members);
        state.over = false;
        smp::select(&mut state.vm, 0);
    }

    fn lock(&self) {
        let mut tries = 0u32;
        while self.owner.compare_exchange_weak(0, 1, Ordering::Acquire, Ordering::Relaxed).is_err() {
            tries += 1;
            if tries % 256 == 0 {
                // The owner may wait for a processor of this computer.
                process::yield_cpu();
            } else {
                core::hint::spin_loop();
            }
        }
    }
}

/// Wakes the first processor, for a thread outside of the crew that has
/// finished something. `wanted` says if anybody still has to be told: the
/// machine may have noticed by itself, and then waits for this thread to end.
pub(super) fn ring(wanted: impl Fn() -> bool) {
    RINGING.fetch_add(1, Ordering::SeqCst);
    // SAFETY: `dismiss` waits for RINGING before the crew goes away.
    if let Some(crew) = unsafe { CREW.load(Ordering::SeqCst).as_ref() } {
        while wanted() {
            if crew.owner.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed).is_err() {
                process::yield_cpu();
                continue;
            }
            // SAFETY: this thread owns the lock.
            let state = unsafe { &mut *crew.state.get() };
            if let Some(member) = state.members.first_mut() {
                member.wake(&state.vm.processors[0], &crew.bells[0]);
            }
            crew.owner.store(0, Ordering::Release);
            break;
        }
    }
    RINGING.fetch_sub(1, Ordering::SeqCst);
}

fn ticks() -> u64 {
    // SAFETY: every processor that can run AVM has the counter.
    unsafe { core::arch::x86_64::_rdtsc() }
}

fn release(members: &mut Vec<Member>) {
    for member in members.drain(..) {
        ipc::evt_chan_unsubscribe(member.channel, member.events);
        ipc::evt_chan_destroy(member.channel);
    }
}

impl Member {
    fn wake(&mut self, cpu: &smp::Processor, bell: &AtomicBool) {
        match self.place {
            Place::Here => return,
            Place::Guest => {
                let _ = cpu.vcpu().kick();
            }
            Place::Looking => bell.store(true, Ordering::Release),
            Place::Asleep => ipc::evt_chan_emit(self.channel, &[1, 0, 0, 0, 0]),
        }
        // Once is enough, it looks at everything new.
        self.place = Place::Here;
    }
}

impl Access<'_> {
    fn state(&mut self) -> &mut State {
        // SAFETY: this access owns the lock.
        unsafe { &mut *self.crew.state.get() }
    }

    fn tell(&mut self) {
        let (own, bells) = (self.cpu, &self.crew.bells);
        let state = self.state();
        let current = state.vm.vcpu_id as usize;
        for (id, member) in state.members.iter_mut().enumerate() {
            let fresh = state.vm.processors[id].take_news()
                | (id == current && state.vm.apic.lapic.take_news());
            if fresh && id != own {
                member.wake(&state.vm.processors[id], &bells[id]);
            }
        }
    }

    /// Carry out `work` while others use the machine.
    fn outside<R>(&mut self, place: Place, work: impl FnOnce() -> R) -> R {
        self.tell();
        let cpu = self.cpu;
        self.state().members[cpu].place = place;
        self.crew.owner.store(0, Ordering::Release);
        let result = work();
        self.crew.lock();
        self.state().members[cpu].place = Place::Here;
        smp::select(&mut self.state().vm, cpu);
        result
    }

    /// Let the guest run for a while. An event ends the machine.
    pub fn poll(&mut self, debugger: Option<&mut Debugger>) -> Result<Option<VmRuntimeEvent>, VmError> {
        if self.state().members.is_empty() {
            return poll_runtime(self, debugger);
        }
        background::tidy(true);
        smp::select(self, 0);
        for _ in 0..32 {
            if let Some(outcome) = self.state().outcome.take() {
                return outcome.map(Some);
            }
            if self.halted || self.powered_off() || self.reset_requested() {
                break;
            }
            match self.turn()? {
                Step::Ran => {}
                // The caller has work as well.
                Step::Idle | Step::Debug => break,
                Step::Event(event) => return Ok(Some(event)),
            }
        }
        Ok(None)
    }

    /// One run of the own processor, or a rest if it has nothing to do.
    fn turn(&mut self) -> Result<Step, VmError> {
        let result = step(self, None, |access, vcpu, exit, window| {
            access.outside(Place::Guest, || if window { vcpu.run_to_window(exit) } else { vcpu.run(exit) })
        })?;
        if matches!(result, Step::Idle) {
            let limit = if self.cpu == 0 { FIRST_SLEEP_MS } else { SLEEP_MS };
            let time = self.apic.lapic.rest_ms(sys::uptime_ms()).clamp(1, limit);
            let (cpu, bell) = (self.cpu, &self.crew.bells[self.cpu]);
            if core::mem::take(&mut self.state().members[cpu].ran) {
                bell.store(false, Ordering::Release);
                let rung = self.outside(Place::Looking, || {
                    let start = ticks();
                    while !bell.load(Ordering::Acquire) && ticks().wrapping_sub(start) < LOOK_TICKS {
                        (0..32).for_each(|_| core::hint::spin_loop());
                    }
                    bell.load(Ordering::Acquire)
                });
                // Others may have found news for it after the last look.
                if rung || bell.load(Ordering::Acquire) {
                    return Ok(Step::Ran);
                }
            }
            let Member { channel, events, .. } = self.state().members[cpu];
            self.outside(Place::Asleep, || {
                ipc::evt_chan_wait(channel, events, time);
                while ipc::evt_chan_poll(channel, events, &mut [0; 5]) {}
            });
        }
        if matches!(result, Step::Ran) {
            let cpu = self.cpu;
            self.state().members[cpu].ran = true;
        }
        Ok(result)
    }
}

impl Deref for Access<'_> {
    type Target = VmInstance;
    fn deref(&self) -> &VmInstance {
        // SAFETY: this access owns the lock.
        unsafe { &(*self.crew.state.get()).vm }
    }
}

impl DerefMut for Access<'_> {
    fn deref_mut(&mut self) -> &mut VmInstance {
        &mut self.state().vm
    }
}

impl Drop for Access<'_> {
    fn drop(&mut self) {
        self.tell();
        self.crew.owner.store(0, Ordering::Release);
    }
}

fn serve() {
    let cpu = NEXT.fetch_add(1, Ordering::AcqRel);
    // SAFETY: the crew waits for its threads before it goes away.
    let crew = unsafe { &*CREW.load(Ordering::Acquire) };
    crew.lock();
    let mut access = Access { crew, cpu };
    loop {
        if access.state().over || access.halted {
            return;
        }
        smp::select(&mut access, cpu);
        let outcome = match access.turn() {
            Ok(Step::Event(event)) => Ok(event),
            Ok(_) => continue,
            Err(error) => Err(error),
        };
        access.halted = true;
        access.state().outcome.get_or_insert(outcome);
        return;
    }
}
