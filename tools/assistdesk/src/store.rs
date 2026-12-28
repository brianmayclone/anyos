//! What has to survive a restart of the desk: one private file for each
//! ticket.
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

use libassist::end::valid_run;
use serde_json::{json, Value};

use crate::work::Work;

pub fn hex(bytes: &[u8]) -> String {
    libassist::end::hex(bytes)
}
pub fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let good = text.len() == 2 * N && text.bytes().all(|b| b.is_ascii_hexdigit());
    let bytes: Vec<u8> = (0..N).filter_map(|i| u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()).collect();
    bytes.try_into().ok().filter(|_| good)
}
pub fn random<const N: usize>() -> [u8; N] {
    let mut out = [0; N];
    getrandom::getrandom(&mut out).expect("no random numbers");
    out
}
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

#[derive(Clone)]
pub struct Saved {
    pub id: String,
    pub ticket: String,
    pub note: String,
    pub made: u64,
    pub until: u64,
    pub begun: u32,
    pub wrong: u32,
    /// Own key for this visit.
    pub own: [u8; 32],
    /// Key of the other side and the place of the visit.
    pub paired: Option<([u8; 32], [u8; 16])>,
    /// The newest connection.
    pub run: Option<String>,
    /// Why it is over.
    pub over: Option<String>,
    /// The developer allowed the session to try drivers there.
    pub drivers: bool,
    /// The results are on the screen there, until somebody confirms.
    pub finished: bool,
    pub work: Work,
}

impl Saved {
    fn json(&self) -> Value {
        json!({
            "id": self.id, "ticket": self.ticket, "note": self.note, "made": self.made, "until": self.until,
            "begun": self.begun, "wrong": self.wrong, "own": hex(&self.own), "over": self.over, "drivers": self.drivers, "finished": self.finished, "work": self.work.json(),
            "theirs": self.paired.map(|p| hex(&p.0)), "place": self.paired.map(|p| hex(&p.1)), "run": self.run,
        })
    }
    fn parse(v: &Value) -> Option<Self> {
        let text = |name: &str| v[name].as_str().map(String::from);
        let paired = match (v["theirs"].as_str(), v["place"].as_str()) {
            (Some(k), Some(p)) => Some((unhex(k)?, unhex(p)?)),
            _ => None,
        };
        Some(Self {
            id: text("id").filter(|i| unhex::<8>(i).is_some())?,
            ticket: text("ticket")?,
            note: text("note")?,
            made: v["made"].as_u64()?,
            until: v["until"].as_u64()?,
            begun: v["begun"].as_u64()? as u32,
            wrong: v["wrong"].as_u64()? as u32,
            own: unhex(v["own"].as_str()?)?,
            paired,
            run: text("run").filter(|r| valid_run(r)),
            over: text("over"),
            drivers: v["drivers"] == true,
            finished: v["finished"] == true,
            work: Work::parse(&v["work"]),
        })
    }
}

#[derive(Clone)]
pub struct Store(PathBuf);

impl Store {
    pub fn new(folder: &Path) -> std::io::Result<Self> {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
        Ok(Self(folder.into()))
    }
    pub fn all(&self) -> Vec<Saved> {
        let files = fs::read_dir(&self.0).into_iter().flatten().flatten().map(|f| f.path());
        let files = files.filter(|p| p.extension().is_some_and(|e| e == "json"));
        let mut all: Vec<Saved> = files.filter_map(|p| Saved::parse(&serde_json::from_slice(&fs::read(p).ok()?).ok()?)).collect();
        all.sort_by_key(|s| s.made);
        all
    }
    /// On the disk when it returns.
    pub fn save(&self, saved: &Saved) -> std::io::Result<()> {
        let (path, new) = (self.0.join(format!("{}.json", saved.id)), self.0.join(format!("{}.new", saved.id)));
        let mut file = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new)?;
        file.write_all(saved.json().to_string().as_bytes())?;
        file.sync_all()?;
        fs::rename(new, path)?;
        fs::File::open(&self.0)?.sync_all()
    }
}
