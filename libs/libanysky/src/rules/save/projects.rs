//! What the town office looks after in this season and in the next one.

use super::{In, Out, World, MOST};
use crate::rules::goods::Good;
use crate::rules::projects::{Project, Projects, Short};

fn write_project(o: &mut Out, p: Option<Project>) {
    let (what, at) = p.map_or((0, 0), |p| { let (what, at) = p.parts(); (what + 1, at) });
    o.num(u64::from(what));
    if what > 0 { o.num(u64::from(at)); }
}
fn read_project(i: &mut In) -> Option<Option<Project>> {
    let what = i.upto(255)? as u8;
    if what == 0 { return Some(None); }
    Project::from(what - 1, i.small(65535)?).map(Some)
}

pub(super) fn write(o: &mut Out, p: &Projects) {
    p.planned.iter().chain(&p.active).for_each(|p| write_project(o, *p));
    for s in &p.short {
        write_project(o, s.map(|s| s.project));
        if let Some(s) = s {
            o.num(s.crowns as u64);
            o.good(s.good);
        }
    }
    o.num(u64::from(p.asked));
}

pub(super) fn read(i: &mut In, w: &World) -> Option<Projects> {
    let mut p = Projects::default();
    for slot in p.planned.iter_mut().chain(&mut p.active) { *slot = read_project(i)?; }
    for slot in &mut p.short {
        if let Some(project) = read_project(i)? {
            let crowns = i.upto(MOST as u64)? as i64;
            let good: Option<(Good, u16)> = i.load()?;
            *slot = Some(Short { project, crowns, good });
        }
    }
    p.asked = i.upto(1)? == 1;
    p.sound(w).then_some(p)
}
