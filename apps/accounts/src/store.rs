use alloc::{format, string::String, vec::Vec};
use anyos_std::json::Value;
pub struct Entry {
    pub id: String,
    pub email: String,
    pub enabled: u8,
    pub refresh: String,
}
pub struct Store {
    pub revision: u64,
    pub entries: Vec<Entry>,
}
pub fn valid_email(email: &str) -> bool {
    let Some((a, b)) = email.split_once('@') else {
        return false;
    };
    !a.is_empty()
        && !b.is_empty()
        && !b.contains('@')
        && email.len() <= 254
        && email.bytes().all(|b| b.is_ascii_graphic() && b != b'|')
}
impl Store {
    pub fn parse(body: &str) -> Option<Self> {
        let (v, rows) = body.split_once('\n')?;
        let revision = v.parse().ok()?;
        let mut entries: Vec<Entry> = Vec::new();
        for line in rows.lines() {
            let row = Value::parse(line).ok()?;
            let id = row["id"].as_str()?;
            let email = row["email"].as_str()?;
            let refresh = row["refresh"].as_str()?;
            let enabled = row["services"].as_i64()?;
            if !(1..=7).contains(&enabled)
                || !valid_email(email)
                || id.len() != 32
                || !id.bytes().all(|b| b.is_ascii_hexdigit())
                || refresh.is_empty()
                || entries
                    .iter()
                    .any(|e| e.id == id || e.email.eq_ignore_ascii_case(email))
            {
                return None;
            }
            entries.push(Entry {
                id: id.into(),
                email: email.into(),
                enabled: enabled as u8,
                refresh: refresh.into(),
            });
        }
        Some(Self { revision, entries })
    }
    pub fn encode(&self) -> String {
        let mut s = format!("{}\n", self.revision);
        for e in &self.entries {
            let mut v = Value::new_object();
            v.set("id", e.id.clone().into());
            v.set("email", e.email.clone().into());
            v.set("services", (e.enabled as i64).into());
            v.set("refresh", e.refresh.clone().into());
            s.push_str(&v.to_json_string());
            s.push('\n');
        }
        s
    }
    pub fn list(&self, service: u8) -> Option<String> {
        if !matches!(service, 1 | 2 | 4) {
            return None;
        }
        let mut s = String::new();
        for e in self.entries.iter().filter(|e| e.enabled & service != 0) {
            s.push_str(&format!("{}\t{}\n", e.id, e.email));
        }
        Some(s)
    }
    pub fn find(&mut self, service: u8, id: &str) -> Option<&mut Entry> {
        if !matches!(service, 1 | 2 | 4) {
            return None;
        }
        self.entries
            .iter_mut()
            .find(|e| e.id == id && e.enabled & service != 0)
    }
}
