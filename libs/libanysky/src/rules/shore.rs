//! What new ground at the rim has to leave open: the falls of every stream,
//! and the sky beside docks and yards, where ships come and go. Catchers may be
//! walled in: there are many of them, and they would stop an isle from growing.

use alloc::vec::Vec;

use super::island::{index, inside, place, Ground};
use super::kinds::Kind;
use super::land::drains;
use super::world::{Building, World};
use super::Refused;

impl World {
    /// Whether the sky in these fields may be filled. What had no way out
    /// before is not held against it.
    pub(super) fn leaves_open(&self, fields: &[[i32; 2]]) -> Result<(), Refused> {
        let filled: Vec<usize> = fields.iter().filter(|[x, y]| inside(*x, *y) && self.field(*x, *y).ground == Ground::Sky).map(|[x, y]| index(*x, *y)).collect();
        let sky = |[x, y]: [i32; 2], after: bool| self.field(x, y).ground == Ground::Sky && !(after && inside(x, y) && filled.contains(&index(x, y)));
        let open = |b: &Building, after: bool| b.around().any(|(p, _)| sky(p, after));
        if self.all().any(|(_, b)| matches!(b.kind, Kind::Dock | Kind::Yard) && open(b, false) && !open(b, true)) {
            return Err(Refused::Berth);
        }
        // Only where water falls here is it worth following the streams.
        let falls = filled.iter().any(|i| {
            let [x, y] = place(*i);
            (0..4).any(|s| { let [a, b] = World::neighbour(x, y, s); self.field(a, b).ground == Ground::Water })
        });
        if falls {
            let stuck = |list: Vec<(usize, Option<u8>)>| list.iter().filter(|d| d.1.is_none()).count();
            let mut after = self.fields.clone();
            filled.iter().for_each(|i| after[*i].ground = Ground::Deck);
            if stuck(drains(&after)) > stuck(self.drains()) {
                return Err(Refused::Falls);
            }
        }
        Ok(())
    }
}
