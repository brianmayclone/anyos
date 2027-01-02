//! Fusion chambers grew from four to five fields. One from an older game
//! takes the new size where there is room, otherwise it stays as it was.

use super::kinds::Kind;
use super::world::World;

/// Width and depth of a chamber from an older game.
pub const SMALL: [i32; 2] = [4, 4];

impl World {
    pub fn widen_chambers(&mut self) {
        let small: alloc::vec::Vec<u16> = self.all().filter(|(_, b)| b.small).map(|(n, _)| n).collect();
        for n in small {
            self.widen_chamber(n);
        }
    }

    fn widen_chamber(&mut self, n: u16) {
        let Some(old) = self.building(n) else { return };
        let (x, y, turn, floor) = (old.x, old.y, old.turn, self.floor(old));
        self.mark(n, 0);
        // Only free ground is taken, so every road, pipe and cable beside it stays.
        let place = [[0, 0], [-1, 0], [0, -1], [-1, -1]].map(|[dx, dy]| [x + dx, y + dy]).into_iter().find(|[x, y]| {
            let fields = super::world::Building::new(Kind::Fusion, *x, *y, turn);
            self.can_place(Kind::Fusion, *x, *y, turn, 0).is_ok() && self.floor_for(Kind::Fusion, fields.fields()) == Ok(floor)
        });
        if let (Some([x, y]), Some(b)) = (place, self.building_mut(n)) {
            (b.x, b.y, b.small) = (x, y, false);
            let b = b.clone();
            self.level_floor(&b);
        }
        self.mark(n, n + 1);
    }

    /// Write on the fields below a building who stands there.
    fn mark(&mut self, n: u16, who: u16) {
        let fields: alloc::vec::Vec<[i32; 2]> = self.building(n).map_or(Default::default(), |b| b.fields().collect());
        for [x, y] in fields {
            self.fields[super::island::index(x, y)].building = who;
        }
    }
}
