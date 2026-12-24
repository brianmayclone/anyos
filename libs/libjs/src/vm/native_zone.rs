//! Local time of scripts: the time zone of the system, see
//! `anyos_std::timezone`.
use alloc::string::String;
use anyos_std::timezone::{self, Zone};

use super::native_date::{compute_epoch_ms, decompose};
use super::Vm;

/// A new choice of the user is noticed after this time.
const RELOAD_MS: f64 = 3000.0;
/// Before this year there was hardly any summer time under today's rules.
const FIRST_SUMMER: i64 = 1981;

#[derive(Clone, Copy)]
pub(super) struct Rules(Zone);

pub struct LocalZone {
    pub(super) name: String,
    pub(super) rules: Rules,
    /// Time of reading, None if the zone was set by the host.
    read_at: Option<f64>,
}

impl Rules {
    /// The offset without summer time, in milliseconds east of UTC.
    pub fn standard(self) -> f64 {
        let at = |month| {
            let ms = compute_epoch_ms(1990.0, month, 1.0, 0.0, 0.0, 0.0, 0.0);
            self.0.offset_at((ms / 1000.0) as i64)
        };
        at(0.0).min(at(6.0)) as f64 * 1000.0
    }

    /// Milliseconds east of UTC at a time.
    pub fn offset(self, ms: f64) -> f64 {
        if !ms.is_finite() || decompose(ms).0 < FIRST_SUMMER {
            return self.standard();
        }
        self.0.offset_at((ms as i64).div_euclid(1000)) as f64 * 1000.0
    }

    pub fn to_local(self, ms: f64) -> f64 {
        ms + self.offset(ms)
    }

    pub fn to_utc(self, local: f64) -> f64 {
        // Out of range, the caller turns it into an invalid date.
        if !local.is_finite() || local.abs() > 9e15 {
            return local;
        }
        if decompose(local).0 < FIRST_SUMMER {
            return local - self.standard();
        }
        let seconds = (local as i64).div_euclid(1000);
        local + (self.0.to_utc(seconds) - seconds) as f64 * 1000.0
    }
}

impl Vm {
    pub(super) fn local_zone(&mut self) -> &LocalZone {
        self.time_zone.get_or_insert_with(|| LocalZone {
            name: timezone::system_id(),
            rules: Rules(timezone::system()),
            read_at: Some(f64::NEG_INFINITY),
        })
    }

    pub(super) fn local_rules(&mut self) -> Rules {
        self.local_zone().rules
    }

    /// Scripts asked for the current time: read the zone again if it is old.
    pub(super) fn refresh_zone(&mut self, now: f64) {
        match &mut self.time_zone {
            Some(LocalZone { read_at: Some(at), .. }) if at.is_infinite() => *at = now,
            Some(LocalZone { read_at: Some(at), .. }) if (now - *at).abs() > RELOAD_MS => self.time_zone = None,
            _ => {}
        }
    }

    /// Use this zone instead of the one of the system. `line` is a name, a
    /// tab and a rule in POSIX notation.
    pub fn set_time_zone(&mut self, line: &str) -> bool {
        let Some((name, zone)) = timezone::parse_line(line) else { return false };
        self.time_zone = Some(LocalZone { name: name.into(), rules: Rules(zone), read_at: None });
        true
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    fn eval(zone: &str, code: &str) -> String {
        let mut engine = crate::JsEngine::new();
        assert!(engine.vm().set_time_zone(zone));
        engine.eval(code).to_js_string()
    }

    const BERLIN: &str = "Europe/Berlin\tCET-1CEST,M3.5.0,M10.5.0/3";
    const SYDNEY: &str = "Australia/Sydney\tAEST-10AEDT,M10.1.0,M4.1.0/3";

    #[test]
    fn dates_show_local_time_with_summer_time() {
        assert_eq!(eval(BERLIN, "
            const w = new Date(Date.UTC(2026, 11, 24, 18, 30)), s = new Date(Date.UTC(2026, 6, 1, 22, 30));
            [w.getHours(), w.getUTCHours(), w.getTimezoneOffset(), s.getHours(), s.getDate(), s.getUTCDate(), s.getDay(),
             s.getUTCDay(), s.getTimezoneOffset(), new Date(0).getHours()].join()"), "19,18,-60,0,2,1,4,3,-120,1");
        assert_eq!(eval(BERLIN, "String(new Date(Date.UTC(2026, 11, 24, 18, 30)))"),
            "Thu Dec 24 2026 19:30:00 GMT+0100 (Central European Standard Time)");
        assert_eq!(eval(BERLIN, "new Date(Date.UTC(2026, 11, 24, 18, 30)).toUTCString()"), "Thu, 24 Dec 2026 18:30:00 GMT");
        assert_eq!(eval(SYDNEY, "[new Date(Date.UTC(2026, 0, 1)).getTimezoneOffset(), new Date(Date.UTC(2026, 6, 1)).getTimezoneOffset()].join()"), "-660,-600");
        assert_eq!(eval("UTC\tUTC0", "String(new Date(0))"), "Thu Jan 01 1970 00:00:00 GMT+0000 (Coordinated Universal Time)");
    }

    #[test]
    fn components_and_texts_mean_local_time() {
        assert_eq!(eval(BERLIN, "[new Date(2026, 6, 1), new Date('2026-07-01T00:00'), new Date('2026-07-01'), new Date('Jul 1, 2026'),
            new Date('Jul 1, 2026 GMT'), new Date('2026-07-01T00:00Z')].map(d => d.toISOString().slice(0, 16)).join()"),
            "2026-06-30T22:00,2026-06-30T22:00,2026-07-01T00:00,2026-06-30T22:00,2026-07-01T00:00,2026-07-01T00:00");
        assert_eq!(eval(BERLIN, "
            const d = new Date(2026, 2, 28, 12), text = String(d); d.setDate(29); const h = d.getHours(), o = d.getTimezoneOffset();
            const u = new Date(d); u.setUTCHours(0); d.setHours(0, 0, 0, 0);
            [h, o, u.getHours(), d.toISOString(), +new Date(text) === +new Date(2026, 2, 28, 12), new Date(NaN).getTimezoneOffset()].join()"),
            "12,-120,1,2026-03-28T23:00:00.000Z,true,NaN");
        assert_eq!(eval(BERLIN, "[new Date(2026, 2, 29, 2, 30).getHours(), new Date(2026, 9, 25, 2, 30).toISOString(), String(new Date(8.64e15, 0)), +new Date(8.64e15).setHours(30)].join()"),
            "3,2026-10-25T00:30:00.000Z,Invalid Date,NaN");
    }

    #[test]
    fn formats_use_the_zone_of_the_system() {
        assert_eq!(eval(BERLIN, "const d = new Date(Date.UTC(2026, 6, 1, 22, 30));
            [Intl.DateTimeFormat().resolvedOptions().timeZone, d.toLocaleString('de-DE'), d.toLocaleTimeString('de-DE', { timeZone: 'UTC' }),
             d.toLocaleTimeString('de-DE', { timeZoneName: 'short' })].join('|')"), "Europe/Berlin|2.7.2026, 00:30:00|22:30:00|00:30:00 MESZ");
        assert_eq!(eval("Asia/Yangon\t<+0630>-6:30", "const d = new Date(Date.UTC(2026, 6, 1, 22, 30));
            [Intl.DateTimeFormat().resolvedOptions().timeZone, d.toLocaleTimeString('de-DE'), d.getTimezoneOffset()].join('|')"), "Asia/Yangon|05:00:00|-390");
    }
}
