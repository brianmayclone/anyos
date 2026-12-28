//! A trip by ship from a lighthouse out on the water, and back to its light
//! in the dark. Rules only.

/// Seconds somebody may be off the ship.
const OFF: f32 = 60.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Trip {
    from: [f32; 2],
    /// The farthest from the light, in metres.
    pub far: f32,
    off: f32,
    told: bool,
}

/// What is known at one moment.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    pub at: [f32; 2],
    /// On a ship that floats.
    pub ship: bool,
    /// The lighthouse beside somebody, if its lamp burns.
    pub light: Option<[f32; 2]>,
    pub dark: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum News {
    Begun,
    /// Far enough, now back.
    Out,
    Home,
    /// Back, but it is still day.
    Early,
    GivenUp,
}

pub fn step(trip: &mut Option<Trip>, m: &Moment, need: f32, dt: f32) -> Option<News> {
    let Some(t) = trip else {
        let from = m.light.filter(|_| m.ship)?;
        *trip = Some(Trip { from, far: 0.0, off: 0.0, told: false });
        return Some(News::Begun);
    };
    t.off = if m.ship { 0.0 } else { t.off + dt };
    if t.off > OFF {
        *trip = None;
        return Some(News::GivenUp);
    }
    let way = [m.at[0] - t.from[0], m.at[1] - t.from[1]];
    let far = way[0] * way[0] + way[1] * way[1];
    let was = t.far >= need;
    if m.ship {
        t.far = t.far.max(crate::math::sqrt(far));
    }
    if !was {
        return (t.far >= need).then_some(News::Out);
    }
    if m.light != Some(t.from) || !m.ship {
        return None;
    }
    if m.dark {
        *trip = None;
        return Some(News::Home);
    }
    (!core::mem::replace(&mut t.told, true)).then_some(News::Early)
}
