//! The visit: from the number to the end, in a thread of its own. It answers
//! a fixed list of questions and nothing else.
use alloc::{format, string::String};
use anyos_std::{process, sys};
use libassist::{
    end::{hex, End},
    message::{Answer, Device, Phase, Request},
    pairing::{Fresh, Paired, Tester},
    ticket::Ticket,
};

use crate::{
    facts,
    lock::Lock,
    relay::{self, Failed, Pass},
    state::{self, Step, Why},
};

static NUMBER: Lock<Option<Ticket>> = Lock::new(None);

pub fn start(ticket: Ticket) {
    NUMBER.with(|n| *n = Some(ticket));
    state::begin();
    state::set_working(true);
    match process::Thread::spawn_with_stack(run, 1 << 20, "assist-visit") {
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

fn run() {
    let why = NUMBER.with(|n| n.take()).map_or(Why::There, |ticket| work(&ticket).unwrap_or(Why::NoNetwork));
    state::set(Step::Over(why));
    state::set_working(false);
}

fn work(ticket: &Ticket) -> Option<Why> {
    let own = random()?;
    let (paired, mut pass) = match pair(ticket, own)? {
        Ok(done) => done,
        Err(Failed::No) => return Some(Why::WrongNumber),
        Err(Failed::Away) => return Some(Why::NoNetwork),
    };
    let mut about = About::default();
    loop {
        match connection(own, &paired, &mut pass, &mut about)? {
            Some(why) => return Some(why),
            None if state::ending() => return Some(Why::Here),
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
            let Some(answer) = answer(request, about) else { return Some(Some(Why::There)) };
            if end.send(&answer.write()).is_err() {
                return Some(None);
            }
        }
    }
}

fn hello() -> Answer {
    let kernel = sys::kernel_source().map_or(String::new(), |k| k.id);
    Answer::Hello { version: option_env!("ANYOS_VERSION").unwrap_or("").into(), kernel, visit: None, crashed: None }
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
        Request::Status => Answer::Status { state: "no driver loaded".into(), why: String::new(), printed: String::new() },
        Request::Say(phase, device) => {
            let device = device.and_then(|n| about.devices.get(n as usize));
            state::set(Step::Visit(phase, device.map_or("", facts::kind).into()));
            Answer::Done
        }
        Request::End => return None,
        // They need the kernel, which has no visits yet.
        Request::Config(_) | Request::Table(..) => refused("this version cannot read it yet"),
        Request::Load { .. } | Request::Unload | Request::Restart => refused("this version cannot do it yet"),
    })
}
