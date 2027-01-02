// SPDX-License-Identifier: MIT
//! An explicitly empty effect list suppresses shadows inherited from a master.
use alloc::string::ToString;
use libopc::{
    xml::{Reader, Writer},
    Error,
};
use libslides::{length, Shadow, TURN};

pub fn read(r: &mut Reader) -> Result<Option<Shadow>, Error> {
    let mut shadow = None;
    r.children::<Error>(|r, t| {
        if t.key() == ("a", "outerShdw") {
            let value = |k| t.attr("", k).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
            if let Some(ink) = crate::ink::solid(r)? {
                shadow = Some(Shadow {
                    ink,
                    blur: value("blurRad").clamp(0, length::LARGEST),
                    away: value("dist").clamp(0, length::LARGEST),
                    turn: value("dir").rem_euclid(i64::from(TURN)) as i32,
                });
            }
        }
        Ok(())
    })?;
    Ok(shadow)
}

pub fn write(w: &mut Writer, shadow: &Option<Option<Shadow>>) {
    let Some(effect) = shadow else { return };
    w.start("a:effectLst");
    if let Some(s) = effect {
        w.start("a:outerShdw");
        w.attr("blurRad", &s.blur.clamp(0, length::LARGEST).to_string());
        w.attr("dist", &s.away.clamp(0, length::LARGEST).to_string());
        w.attr("dir", &s.turn.rem_euclid(TURN).to_string());
        crate::ink::write_colour(w, s.ink);
        w.end();
    }
    w.end();
}

#[cfg(test)]
mod tests {
    use super::*;
    use libslides::{Ink, Slot};

    #[test]
    fn inherited_empty_and_explicit_shadow() {
        let mut w = Writer::fragment();
        write(&mut w, &None);
        assert!(w.finish().is_empty());
        for shadow in [
            None,
            Some(Shadow {
                ink: Ink::theme(Slot::Accent2).clear(123),
                blur: 42500,
                away: 82100,
                turn: 5400000,
            }),
        ] {
            let mut w = crate::package::root("p:spPr");
            write(&mut w, &Some(shadow.clone()));
            let bytes = w.finish();
            let mut r = Reader::new(core::str::from_utf8(&bytes).unwrap(), crate::package::NAMES);
            r.root().unwrap();
            assert_eq!(r.root().unwrap().key(), ("a", "effectLst"));
            assert_eq!(read(&mut r).unwrap(), shadow);
        }
    }
}
