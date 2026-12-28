//! One ticket, from its number to the end of the visit. Each has a thread.
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    time::Duration,
};

use libassist::{
    end::{delete, hex, place, put, valid_run, Call, End},
    message::{Answer, Device, Request},
    pairing::{Attempts, Developer, Fresh, Paired, Wrong},
    relay::{decode, encode, piece},
    ticket::Ticket,
};

use crate::{
    net::Relay,
    store::{now, random, Saved, Store},
    work::Work as List,
};

/// A visit never moves more than this through the relay.
pub const BYTES: u64 = 60 << 20;
/// Without a sign of the tester's computer it counts as away.
const QUIET: u64 = 90_000;
/// Text that is kept of the log.
const LOG: usize = 256 << 10;

/// What the page shows.
#[derive(Default)]
pub struct Seen {
    pub connected: bool,
    pub heard: u64,
    pub version: String,
    pub kernel: String,
    /// Number of the visit there. None if that version tries no drivers.
    pub number: Option<[u8; 16]>,
    pub crashed: Option<String>,
    pub devices: Option<Answer>,
    pub log: String,
    /// How far the log was read.
    pub position: u64,
    /// What the app there can do.
    pub level: u8,
    pub trouble: String,
    pub events: Vec<(u64, &'static str)>,
}

pub struct Visit {
    pub saved: Mutex<Saved>,
    pub seen: Mutex<Seen>,
    pub relay: Relay,
    asks: Mutex<Option<Sender<Ask>>>,
}
struct Ask(Request, Sender<Result<Answer, String>>);

type Texts = Receiver<(String, String)>;

impl Visit {
    pub fn start(saved: Saved, relay: &Relay, store: Store) -> Arc<Self> {
        let (asks, inbox) = mpsc::channel();
        let over = saved.over.is_some();
        let visit = Arc::new(Self {
            saved: Mutex::new(saved),
            seen: Mutex::default(),
            relay: relay.counted(),
            asks: Mutex::new((!over).then_some(asks)),
        });
        if !over {
            let visit = visit.clone();
            std::thread::spawn(move || Work { visit: &visit, store }.run(inbox));
        }
        visit
    }

    pub fn open(&self) -> bool {
        self.saved.lock().unwrap().over.is_none()
    }

    /// Asks the tester's computer and waits.
    pub fn ask(&self, request: Request) -> Result<Answer, String> {
        let (tell, answer) = mpsc::channel();
        let asks = self.asks.lock().unwrap().clone().ok_or("The visit is over")?;
        asks.send(Ask(request, tell)).map_err(|_| "The visit is over")?;
        answer.recv_timeout(Duration::from_secs(120)).unwrap_or(Err("No answer".into()))
    }

    /// Place of a device in the list that the tester's computer sent.
    pub fn number(&self, at: [u8; 3]) -> Option<u16> {
        match &self.seen.lock().unwrap().devices {
            Some(Answer::Devices { pci, .. }) => pci.iter().position(|d| d.at == at).map(|n| n as u16),
            _ => None,
        }
    }

    pub fn device(&self, at: [u8; 3]) -> Option<Device> {
        match &self.seen.lock().unwrap().devices {
            Some(Answer::Devices { pci, .. }) => pci.iter().find(|d| d.at == at).cloned(),
            _ => None,
        }
    }

    pub fn end(&self) {
        if let Some(asks) = &*self.asks.lock().unwrap() {
            let _ = asks.send(Ask(Request::End, mpsc::channel().0));
        }
    }

    /// Changes the list of what there is to do and keeps it.
    pub fn work(&self, store: &Store, change: impl FnOnce(&mut List) -> Result<(), String>) -> Result<(), String> {
        let mut saved = self.saved.lock().unwrap();
        change(&mut saved.work)?;
        store.save(&saved).map_err(|e| format!("The list could not be saved: {e}"))
    }

    /// See `LEVEL`.
    pub fn level(&self) -> u8 {
        self.seen.lock().unwrap().level
    }
    pub fn set_finished(&self, store: &Store, finished: bool) -> Result<(), String> {
        let mut saved = self.saved.lock().unwrap();
        if saved.finished != finished {
            saved.finished = finished;
            store.save(&saved).map_err(|e| format!("The ticket could not be saved: {e}"))?;
        }
        Ok(())
    }

    pub fn event(&self, what: &'static str) {
        let mut seen = self.seen.lock().unwrap();
        seen.events.push((now(), what));
        let more = seen.events.len().saturating_sub(100);
        seen.events.drain(..more);
    }
}

struct Work<'a> {
    visit: &'a Visit,
    store: Store,
}

/// Stops a listener when it goes out of use.
struct Ear(Arc<AtomicBool>, Texts);
impl Ear {
    fn new(relay: &Relay, path: String) -> Self {
        let (stop, (tell, texts)) = (Arc::new(AtomicBool::new(false)), mpsc::channel());
        relay.listen(path, stop.clone(), tell);
        Self(stop, texts)
    }
}
impl Drop for Ear {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}
/// "/RUN/PIECE"
fn split(path: &str) -> Option<(&str, &str)> {
    path.strip_prefix('/')?.split_once('/').filter(|(run, _)| valid_run(run))
}

impl Work<'_> {
    fn saved(&self) -> Saved {
        self.visit.saved.lock().unwrap().clone()
    }
    fn change(&self, change: impl FnOnce(&mut Saved)) -> Result<(), String> {
        let mut saved = self.visit.saved.lock().unwrap();
        change(&mut saved);
        self.store.save(&saved).map_err(|e| format!("The ticket could not be saved: {e}"))
    }
    /// The relay may be away for a while.
    fn calls(&self, calls: Vec<Call>) -> Result<(), String> {
        for call in calls {
            let mut tries = 0;
            while let Err(why) = self.visit.relay.call(&call) {
                self.visit.seen.lock().unwrap().trouble = why.clone();
                tries += 1;
                if tries > 5 {
                    return Err(why);
                }
                std::thread::sleep(Duration::from_millis(300 << tries));
            }
            self.visit.seen.lock().unwrap().trouble.clear();
        }
        Ok(())
    }
    /// Why it has to end now.
    fn limit(&self) -> Option<&'static str> {
        if now() >= self.saved().until {
            Some("time")
        } else {
            (self.visit.relay.used.load(Relaxed) > BYTES).then_some("size")
        }
    }

    fn run(&self, asks: Receiver<Ask>) {
        let why = match self.pair(&asks) {
            Ok(paired) => self.visit(paired, &asks),
            Err(why) => why,
        };
        *self.visit.asks.lock().unwrap() = None;
        self.visit.seen.lock().unwrap().connected = false;
        let _ = self.change(|s| s.over = Some(why));
        self.visit.event("over");
        // Nothing stays at the relay.
        let saved = self.saved();
        let mut calls = vec![delete(format!("pair/{}", &saved.ticket[..4]))];
        calls.extend(saved.paired.map(|(_, p)| delete(place(&p))));
        let _ = self.calls(calls);
    }

    fn pair(&self, asks: &Receiver<Ask>) -> Result<Paired, String> {
        let saved = self.saved();
        if let Some((theirs, place)) = saved.paired {
            return Ok(Paired { theirs, place });
        }
        let ticket = Ticket::read(&saved.ticket).ok_or("damaged")?;
        let place = format!("pair/{}", ticket.place());
        let body = format!("{{\"until\":{}}}", saved.until);
        self.calls(vec![delete(place.clone()), Call { method: "PUT", path: format!("{place}/run"), body: body.clone() }])?;
        let ear = Ear::new(&self.visit.relay, format!("{place}/up"));
        self.visit.event("waiting");
        let mut attempts = Attempts::with(saved.begun, saved.wrong);
        let mut tries: HashMap<String, Developer> = HashMap::new();
        let mut known = HashSet::new();
        loop {
            if let Some(why) = self.limit() {
                return Err(why.into());
            }
            match asks.try_recv() {
                Ok(Ask(Request::End, _)) => return Err("ended here".into()),
                Ok(Ask(_, tell)) => drop(tell.send(Err("Nobody is connected yet".into()))),
                Err(_) => {}
            }
            let Ok((path, text)) = ear.1.recv_timeout(Duration::from_millis(300)) else { continue };
            let (Some((run, name)), Some(message)) = (split(&path), decode(&text)) else { continue };
            let fresh = || Fresh { own: saved.own, once: random(), scalar: random() };
            let down = |n| format!("{place}/down/{run}/{}", piece(n));
            if name == piece(1) && known.insert(run.to_string()) {
                let going = attempts.begin();
                self.change(|s| s.begun = attempts.begun())?;
                if !going {
                    return Err("guesses".into());
                }
                if let Ok((developer, answer)) = Developer::new(&ticket, run.as_bytes(), &message, fresh()) {
                    tries.insert(run.into(), developer);
                    self.calls(vec![put(down(1), &encode(&answer))])?;
                }
            } else if name == piece(2) {
                let Some(developer) = tries.remove(run) else { continue };
                let link: [u8; 16] = random();
                let result = developer.finish(&message, link);
                if let Err(Wrong::Broken) = result {
                    continue;
                }
                let good = attempts.end(result.is_ok());
                self.change(|s| {
                    s.wrong = attempts.wrong();
                    s.paired = result.as_ref().ok().filter(|_| good).map(|(p, _)| (p.theirs, p.place));
                })?;
                match result {
                    Ok((paired, answer)) if good => {
                        self.visit.event("paired");
                        // Only the grant makes the relay give a token.
                        let set = |path, body| Call { method: "PUT", path, body };
                        self.calls(vec![
                            set(format!("{}/run", libassist::end::place(&link)), body),
                            set(format!("{place}/grant/{run}"), format!("{{\"link\":\"{}\"}}", hex(&link))),
                            put(down(2), &encode(&answer)),
                        ])?;
                        return Ok(paired);
                    }
                    _ => self.visit.event("wrong"),
                }
                if !attempts.open() {
                    return Err("guesses".into());
                }
            }
        }
    }

    fn visit(&self, paired: Paired, asks: &Receiver<Ask>) -> String {
        let saved = self.saved();
        let ear = Ear::new(&self.visit.relay, format!("{}/up", place(&paired.place)));
        let mut end: Option<(String, End)> = None;
        let base = place(&paired.place);
        if let Some(run) = &saved.run {
            // The desk was started again and has lost the keys of this
            // connection, which the computer cannot see. Something that makes no
            // sense there lets it connect anew.
            let _ = self.calls(vec![put(format!("{base}/down/{run}/{}", piece(99_999_999)), "AA")]);
        }
        let mut known = HashSet::new();
        let mut waiting: VecDeque<Sender<Result<Answer, String>>> = VecDeque::new();
        let mut cleared = false;
        loop {
            if let Some(why) = self.limit() {
                self.say_end(&mut end);
                return why.into();
            }
            if now().saturating_sub(self.visit.seen.lock().unwrap().heard) > QUIET {
                self.visit.seen.lock().unwrap().connected = false;
            }
            while let Ok(Ask(request, tell)) = asks.try_recv() {
                if request == Request::End {
                    self.say_end(&mut end);
                    return "ended here".into();
                }
                let ready = end.as_mut().filter(|e| e.1.ready() && self.visit.seen.lock().unwrap().connected);
                let Some((_, e)) = ready else {
                    let _ = tell.send(Err("The computer is not connected".into()));
                    continue;
                };
                match e.send(&request.write()).map_err(|_| "Too long".to_string()).and_then(|()| self.calls(e.calls())) {
                    Ok(()) => waiting.push_back(tell),
                    Err(why) => drop(tell.send(Err(why))),
                }
            }
            let (path, text) = match ear.1.recv_timeout(Duration::from_millis(200)) {
                Ok(text) => text,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return "relay".into(),
            };
            let Some((run, name)) = split(&path) else { continue };
            if end.as_ref().is_none_or(|e| e.0 != run) {
                // A new connection replaces the old one. Late pieces of an old
                // one do not bring it back.
                if known.insert(run.to_string()) {
                    let fresh = End::new(true, run, saved.own, random(), &paired);
                    end = Some((run.into(), fresh));
                    let before = self.saved().run;
                    let _ = self.change(|s| s.run = Some(run.into()));
                    if let Some(old) = before.filter(|old| old != run) {
                        let _ = self.calls(["up", "down"].map(|d| delete(format!("{base}/{d}/{old}"))).into());
                    }
                    waiting.drain(..).for_each(|t| drop(t.send(Err("The connection was interrupted".into()))));
                } else {
                    continue;
                }
            }
            let Some((_, e)) = &mut end else { continue };
            let messages = e.take(name, &text);
            let sent = self.calls(e.calls());
            let (Ok(messages), Ok(())) = (messages, sent) else {
                // Whoever that was did not have the key, or something was
                // changed. The right one connects again.
                self.visit.event("broken");
                self.visit.seen.lock().unwrap().connected = false;
                end = None;
                continue;
            };
            if e.ready() && !cleared {
                cleared = true;
                let _ = self.calls(vec![delete(format!("pair/{}", &saved.ticket[..4]))]);
            }
            for message in messages {
                self.visit.seen.lock().unwrap().heard = now();
                match Answer::read(&message) {
                    Ok(Answer::Hello { version, kernel, crashed, visit: number, level }) => {
                        let mut seen = self.visit.seen.lock().unwrap();
                        (seen.version, seen.kernel, seen.crashed, seen.connected, seen.number) = (version, kernel, crashed, true, number);
                        // The computer may have started again.
                        (seen.position, seen.level) = (0, level);
                        drop(seen);
                        self.visit.event("connected");
                        // After an interruption or a restart the results are
                        // still what the person has to see.
                        let saved = self.saved();
                        if saved.finished && level >= 1 && e.send(&Request::Results(saved.work.results()).write()).is_ok() {
                            let _ = self.calls(e.calls());
                            waiting.push_back(mpsc::channel().0);
                        }
                    }
                    Ok(Answer::End) => return "ended there".into(),
                    Ok(answer) => {
                        self.keep(&answer);
                        // Answers come in the order of the requests.
                        if let Some(tell) = waiting.pop_front() {
                            let _ = tell.send(Ok(answer));
                        }
                    }
                    Err(_) => return "nonsense".into(),
                }
            }
        }
    }

    fn keep(&self, answer: &Answer) {
        let mut seen = self.visit.seen.lock().unwrap();
        match answer {
            Answer::Devices { .. } => seen.devices = Some(answer.clone()),
            Answer::Log(next, text) => {
                seen.position = *next;
                seen.log.push_str(text);
                let mut cut = seen.log.len().saturating_sub(LOG);
                while !seen.log.is_char_boundary(cut) {
                    cut += 1;
                }
                seen.log.drain(..cut);
            }
            _ => {}
        }
    }

    fn say_end(&self, end: &mut Option<(String, End)>) {
        if let Some((_, e)) = end.as_mut().filter(|e| e.1.ready()) {
            let _ = e.send(&Request::End.write());
            let _ = self.calls(e.calls());
            // It should see that before its place is gone.
            std::thread::sleep(Duration::from_secs(2));
        }
    }
}
