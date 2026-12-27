//! The relay over HTTPS, or a test relay on this computer.
use std::{
    io::Read,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc::Sender,
        Arc, Mutex,
    },
    time::Duration,
};

use libassist::{
    end::Call,
    relay::{Event, Events},
    service::{token, Service},
};

#[derive(Clone)]
pub struct Relay {
    service: Service,
    secret: String,
    token: Arc<Mutex<String>>,
    agent: ureq::Agent,
    /// Bytes in both directions.
    pub used: Arc<AtomicU64>,
}

/// Without the address, which contains the token.
fn told(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => format!("The relay answered {code}"),
        ureq::Error::Transport(t) => format!("The relay cannot be reached: {}", t.kind()),
    }
}

/// Headers of a request and of its answer, roughly.
const HEADERS: u64 = 600;

impl Relay {
    pub fn new(base: &str, secret: &str) -> Result<Self, String> {
        let service = Service::new(base).ok_or("The relay is firebase or http://127.0.0.1:PORT")?;
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            // Longer than the pause between two signs of life.
            .timeout_read(Duration::from_secs(75))
            .timeout_write(Duration::from_secs(30))
            .redirects(0)
            .build();
        Ok(Self { service, secret: secret.into(), token: Arc::default(), agent, used: Arc::default() })
    }

    /// The same relay with a count of its own.
    pub fn counted(&self) -> Self {
        Self { used: Arc::default(), ..self.clone() }
    }

    /// The function `desk` gives a token to who knows the secret.
    fn sign_in(&self) -> Result<String, String> {
        let body = serde_json::json!({ "secret": self.secret }).to_string();
        let answer = self.post(&self.service.function("desk"), &body)?;
        let (address, body) = self.service.sign_in(answer["token"].as_str().and_then(token).ok_or("The relay gave no token")?);
        let answer = self.post(&address, &body)?;
        let pass = answer["idToken"].as_str().and_then(token).ok_or("The relay gave no pass")?;
        *self.token.lock().unwrap() = pass.into();
        Ok(pass.into())
    }
    fn post(&self, address: &str, body: &str) -> Result<serde_json::Value, String> {
        self.used.fetch_add(body.len() as u64 + 2 * HEADERS, Relaxed);
        let answer = self.agent.post(address).set("Content-Type", "application/json").send_string(body).map_err(told)?;
        let answer = answer.into_string().map_err(|_| "The relay cannot be reached")?;
        serde_json::from_str(&answer).map_err(|_| "The relay answered nonsense".into())
    }
    fn token(&self) -> Result<String, String> {
        let token = self.token.lock().unwrap().clone();
        if token.is_empty() { self.sign_in() } else { Ok(token) }
    }
    /// Once more with a new token if the old one is not valid any more.
    fn send(&self, call: &Call) -> Result<(), String> {
        let send = |token: &str| {
            let request = self.agent.request(call.method, &self.service.place(&call.path, token, true));
            if call.body.is_empty() { request.call() } else { request.send_string(&call.body) }
        };
        match send(&self.token()?) {
            Err(ureq::Error::Status(401, _)) => send(&self.sign_in()?).map(drop).map_err(told),
            done => done.map(drop).map_err(told),
        }
    }

    pub fn call(&self, call: &Call) -> Result<(), String> {
        self.used.fetch_add(call.body.len() as u64 + HEADERS, Relaxed);
        self.send(call)
    }

    /// Reports texts below `path` until `stop`, also after interruptions.
    pub fn listen(&self, path: String, stop: Arc<AtomicBool>, texts: Sender<(String, String)>) {
        let relay = self.clone();
        std::thread::spawn(move || {
            while !stop.load(Relaxed) {
                relay.hear(&path, &stop, &texts);
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }
    fn hear(&self, path: &str, stop: &AtomicBool, texts: &Sender<(String, String)>) -> Option<()> {
        self.used.fetch_add(HEADERS, Relaxed);
        let answer = self.agent.get(&self.service.place(path, &self.token().ok()?, false)).set("Accept", "text/event-stream").call();
        if let Err(ureq::Error::Status(401, _)) = answer {
            self.token.lock().unwrap().clear();
        }
        let answer = answer.ok()?;
        let mut stream = answer.into_reader();
        let mut events = Events::default();
        let mut buf = [0; 16 << 10];
        while !stop.load(Relaxed) {
            let n = stream.read(&mut buf).ok().filter(|&n| n > 0)?;
            self.used.fetch_add(n as u64, Relaxed);
            for event in events.feed(&buf[..n])? {
                match event {
                    Event::Texts(all) => all.into_iter().try_for_each(|t| texts.send(t)).ok()?,
                    Event::Alive => {}
                    Event::Over => return None,
                }
            }
        }
        Some(())
    }
}
