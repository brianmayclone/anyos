//! The visit: from the number to the end, in a thread of its own. It answers
//! a fixed list of questions and nothing else.
use alloc::{format, string::String};
use anyos_std::{authorization::Action, driver_visit, ipc, process, sys};
use libassist::{
    end::{hex, End},
    message::{Answer, Device, Phase, Request, Thing, LEVEL},
    pairing::{Fresh, Paired, Tester},
    ticket::Ticket,
};

use crate::{
    drivers, facts,
    kept::Kept,
    lock::Lock,
    relay::{self, Failed, Pass},
    state::{self, Step, Why},
    wifi,
};

/// The next number to try, and whether a thread with the permission waits for it.
static NUMBER: Lock<(Option<Ticket>, bool)> = Lock::new((None, false));
/// The permission ends after ten minutes.
const PERMITTED: u32 = 8 * 60_000;

pub fn start(ticket: Ticket) {
    state::begin();
    state::set_working(true);
    let waits = NUMBER.with(|n| {
        n.0 = Some(ticket);
        core::mem::replace(&mut n.1, true)
    });
    if !waits {
        spawn(prepare);
    }
}
/// In the session of the visit.
pub fn go_on() {
    spawn(run);
}

fn spawn(work: fn()) {
    state::set_working(true);
    match process::Thread::spawn_with_stack(work, 1 << 20, "assist-visit") {
        Ok(thread) => thread.detach(),
        Err(_) => {
            state::set_working(false);
            state::set(Step::Over(Why::NoNetwork));
        }
    }
}

/// None if the kernel has no good random numbers.
fn random<const N: usize>() -> Option<[u8; N]> {
    let mut out = [0; N];
    sys::random_strong(&mut out).then_some(out)
}

fn done(why: Option<Why>) {
    if let Some(why) = why {
        if state::own_session() {
            // Before anything else, so that the next start is an ordinary one.
            driver_visit::end();
        }
        state::set(Step::Over(why));
    }
    state::set_working(false);
}

/// Asks for permission, connects and hands over to a session of its own.
/// Somebody who mistypes the number is not asked for the password again.
fn prepare() {
    // First, so that no number is used up in vain. Holds for this thread.
    let approval = Action::DriverVisit.request();
    let since = sys::uptime_ms();
    if approval.is_err() {
        NUMBER.with(|n| *n = (None, false));
        return done(Some(Why::NotAllowed));
    }
    loop {
        let late = sys::uptime_ms().wrapping_sub(since) > PERMITTED;
        let (ticket, leave) = NUMBER.with(|n| {
            let ticket = n.0.take();
            let leave = late && ticket.is_none();
            n.1 = !leave;
            (ticket, leave)
        });
        match ticket {
            Some(ticket) => done(hand_over(&ticket)),
            None if leave => return,
            None => process::sleep(100),
        }
    }
}
/// None if it goes on there.
fn hand_over(ticket: &Ticket) -> Option<Why> {
    if state::ending() {
        return Some(Why::Here);
    }
    state::set(Step::Connecting);
    let Some(own) = random() else { return Some(Why::NoNetwork) };
    let (paired, pass) = match pair(ticket, own) {
        Some(Ok(done)) => done,
        Some(Err(Failed::No)) => return Some(Why::WrongNumber),
        Some(Err(Failed::Away)) | None => return Some(Why::NoNetwork),
    };
    // Long enough to be read.
    state::set(Step::SigningOut);
    for _ in 0..40 {
        process::sleep(100);
        if state::ending() {
            return Some(Why::Here);
        }
    }
    let kept = Kept { own, paired, pass };
    (!kept.begin()).then_some(Why::NotKept)
}

/// Right after a start the network is still being set up, which cuts
/// connections without a word. The service answers once it has done that.
/// Without the service it goes on as well.
fn await_network() {
    let own = process::getpid();
    let answer = ipc::pipe_create(&format!("networkd-{own}"));
    let mut asked = false;
    for _ in 0..150 {
        let service = if asked { 0 } else { ipc::pipe_open("networkd") };
        if service != 0 {
            ipc::pipe_write(service, format!("{own}\tstatus\n").as_bytes());
            asked = true;
        }
        if matches!(ipc::pipe_read(answer, &mut [0; 512]), 1..=512) {
            break;
        }
        process::sleep(100);
    }
    ipc::pipe_close(answer);
}

fn run() {
    await_network();
    done(Some(Kept::read().and_then(work).unwrap_or(Why::There)));
}

fn work(Kept { own, paired, mut pass }: Kept) -> Option<Why> {
    let mut about = About::default();
    loop {
        match connection(own, &paired, &mut pass, &mut about)? {
            Some(why) => return Some(why),
            None if state::ending() => return Some(Why::Here),
            // Its time is over, or it could not be kept.
            None if driver_visit::restarts().is_none() => return Some(Why::There),
            None => {
                state::set(Step::Interrupted);
                process::sleep(2000);
            }
        }
    }
}

fn pair(ticket: &Ticket, own: [u8; 32]) -> Option<Result<(Paired, Pass), Failed>> {
    let run = hex(&random::<16>()?);
    let fresh = Fresh { own, once: random()?, scalar: random()? };
    let (mut tester, first) = Tester::new(ticket, run.as_bytes(), fresh);
    let steps = || {
        let (answer, _) = relay::knock(ticket.place(), &run, 1, &first)?;
        let proof = tester.answer(&answer).map_err(|_| Failed::No)?;
        let (answer, pass) = relay::knock(ticket.place(), &run, 2, &proof)?;
        Ok((tester.finish(&answer).map_err(|_| Failed::No)?, pass.ok_or(Failed::No)?))
    };
    Some(steps())
}

#[derive(Default)]
struct About {
    log: facts::Log,
    devices: alloc::vec::Vec<Device>,
}

/// Until it ends (with the reason) or is interrupted (without).
fn connection(own: [u8; 32], paired: &Paired, pass: &mut Pass, about: &mut About) -> Option<Option<Why>> {
    let run = hex(&random::<16>()?);
    let mut end = End::new(false, &run, own, random()?, paired);
    relay::listen(end.listens(), pass);
    let mut renewed = 0;
    let mut greeted = false;
    let begun = sys::uptime_ms();
    loop {
        for call in end.calls() {
            match relay::call(&call, pass) {
                Ok(()) => {}
                Err(Failed::No) => return Some(Some(Why::There)),
                Err(Failed::Away) => return Some(None),
            }
        }
        if state::ending() {
            if end.ready() && end.send(&Answer::End.write()).is_ok() {
                end.calls().iter().for_each(|c| drop(relay::call(c, pass)));
            }
            return Some(Some(Why::Here));
        }
        if end.ready() && !greeted {
            greeted = true;
            if end.send(&hello().write()).is_err() {
                return Some(None);
            }
            // Only now is it proved that the developer is on the other side.
            driver_visit::connected();
            state::set(Step::Visit(Phase::Looking, String::new()));
            continue;
        }
        if !greeted && sys::uptime_ms().wrapping_sub(begun) > 60_000 {
            return Some(None);
        }
        let (path, text) = match relay::heard() {
            Ok(Some(text)) => text,
            Ok(None) => {
                process::sleep(50);
                continue;
            }
            // The pass ran out, or the visit is over.
            Err(Failed::No) if sys::uptime_ms().wrapping_sub(renewed) > 60_000 || renewed == 0 => {
                renewed = sys::uptime_ms().max(1);
                match relay::listen_again(end.listens(), pass) {
                    Ok(()) => continue,
                    Err(Failed::No) => return Some(Some(Why::There)),
                    Err(Failed::Away) => return Some(None),
                }
            }
            Err(Failed::No) => return Some(Some(Why::There)),
            Err(Failed::Away) => return Some(None),
        };
        let Ok(messages) = end.take(path.trim_start_matches('/'), &text) else { return Some(None) };
        for message in messages {
            let Ok(request) = Request::read(&message) else { return Some(None) };
            let restart = matches!(request, Request::Restart | Request::Graphics(_));
            let Some(answer) = answer(request, about) else { return Some(Some(Why::There)) };
            if end.send(&answer.write()).is_err() {
                return Some(None);
            }
            if restart && answer == Answer::Done {
                end.calls().iter().for_each(|c| drop(relay::call(c, pass)));
                state::set(Step::Visit(Phase::Restarting, String::new()));
                process::sleep(3000);
                if !state::ending() {
                    driver_visit::restart();
                }
            }
        }
    }
}

fn hello() -> Answer {
    let kernel = sys::kernel_source().map_or(String::new(), |k| k.id);
    Answer::Hello { version: option_env!("ANYOS_VERSION").unwrap_or("").into(), kernel, visit: drivers::number(), crashed: drivers::crashed(), level: LEVEL }
}

/// None ends the visit.
fn answer(request: Request, about: &mut About) -> Option<Answer> {
    let refused = |why: &str| Answer::Refused(why.into());
    Some(match request {
        Request::Devices => {
            let answer = facts::devices();
            if let Answer::Devices { pci, .. } = &answer {
                state::add_sent(state::DEVICES);
                about.devices = pci.clone();
            }
            answer
        }
        Request::Log(from) => {
            state::add_sent(state::MESSAGES);
            about.log.read(from)
        }
        Request::Status => drivers::status(),
        Request::Say(phase, device) => {
            let device = device.and_then(|n| about.devices.get(n as usize));
            state::set(Step::Visit(phase, device.map_or("", facts::kind).into()));
            Answer::Done
        }
        Request::Results(all) => {
            if about.devices.is_empty() {
                // This program started again since they were read.
                if let Answer::Devices { pci, .. } = facts::devices() {
                    about.devices = pci;
                }
            }
            let name = |(thing, works): (Thing, bool)| (facts::name(thing, &about.devices), works);
            state::set(Step::Finished(all.into_iter().map(name).collect()));
            Answer::Done
        }
        Request::Wifi(true) if !wifi::available() => refused("anyOS has no wireless adapter there that it can use"),
        Request::Wifi(true) => {
            wifi::ask();
            Answer::Done
        }
        Request::Wifi(false) => Answer::Wifi(wifi::result()),
        Request::End => return None,
        Request::Restart => match driver_visit::restarts() {
            Some(1..) => {
                drivers::leave();
                Answer::Done
            }
            _ => refused("no restarts are left"),
        },
        Request::Graphics(name) => match driver_visit::restarts() {
            Some(1..) if driver_visit::test_graphics(&name) => {
                drivers::leave();
                Answer::Done
            }
            Some(1..) => refused("this version of anyOS does not contain this driver"),
            _ => refused("no restarts are left"),
        },
        Request::Config(at) => driver_visit::config(at).map_or(refused("there is no such device"), Answer::Bytes),
        Request::Table(name, n) => driver_visit::table(name, n).map_or(refused("there is no such table"), Answer::Bytes),
        Request::Load { permit, signature, driver } => drivers::load(&permit, &signature, &driver),
        Request::Unload(name) => drivers::unload(&name),
        Request::Computer => drivers::computer().map_or(refused("this version of anyOS keeps no drivers"), |(number, interface)| Answer::Computer(number, interface)),
        Request::Keep { permit, signature, driver } => drivers::keep(&permit, &signature, &driver),
    })
}
