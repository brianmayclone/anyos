//! What new ground at the rim has to leave open: the falls of every stream,
//! and the sky beside docks and yards, where ships come and go. Catchers may be
//! walled in: there are many of them, and they would stop an isle from growing.

use alloc::vec::Vec;

use super::island::{index, inside, place, Field, Ground};
use super::kinds::Kind;
use super::land::drains;
use super::world::{Building, World};
use super::Refused;

/// A field of sky that becomes ground, or with a level the bed of a stream.
pub type Plot = (u16, Option<u8>);

/// The ground as it would be with these fields filled.
pub(super) fn filled(fields: &[Field], plots: &[Plot]) -> Vec<Field> {
    let mut after = fields.to_vec();
    for (i, bed) in plots {
        let f = &mut after[usize::from(*i)];
        if f.ground == Ground::Sky {
            (f.ground, f.level) = bed.map_or((Ground::Deck, f.level), |level| (Ground::Water, level));
        }
    }
    after
}
/// Fields of streams that have no way out.
pub(super) fn stuck(fields: &[Field]) -> Vec<usize> {
    drains(fields).into_iter().filter(|d| d.1.is_none()).map(|d| d.0).collect()
}

impl World {
    /// Whether the sky in these fields may be filled.
    pub(super) fn leaves_open(&self, fields: &[[i32; 2]]) -> Result<(), Refused> {
        let plots: Vec<Plot> = fields.iter().filter(|[x, y]| inside(*x, *y)).map(|[x, y]| (index(*x, *y) as u16, None)).collect();
        self.stays_open(&plots)
    }
    /// The same with beds in it. What had no way out before is not held against it.
    pub(super) fn stays_open(&self, plots: &[Plot]) -> Result<(), Refused> {
        let after = filled(&self.fields, plots);
        self.berths(&after)?;
        // Only where water falls here is it worth following the streams.
        let falls = plots.iter().any(|(i, bed)| {
            let [x, y] = place(usize::from(*i));
            bed.is_some() || (0..4).any(|s| { let [a, b] = World::neighbour(x, y, s); self.field(a, b).ground == Ground::Water })
        });
        if falls && stuck(&after).len() > stuck(&self.fields).len() {
            return Err(Refused::Falls);
        }
        Ok(())
    }
    /// Whether ships still reach every dock and yard that they reach now.
    pub(super) fn berths(&self, after: &[Field]) -> Result<(), Refused> {
        let sky = |fields: &[Field], [x, y]: [i32; 2]| !inside(x, y) || fields[index(x, y)].ground == Ground::Sky;
        let open = |b: &Building, fields: &[Field]| b.around().any(|(p, _)| sky(fields, p));
        if self.all().any(|(_, b)| matches!(b.kind, Kind::Dock | Kind::Yard) && open(b, &self.fields) && !open(b, after)) {
            return Err(Refused::Berth);
        }
        Ok(())
    }
}
