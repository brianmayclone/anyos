//! The player of this machine: walking, running, swimming and looking around,
//! and which block the eyes rest on.

use crate::block;
use crate::gait::{self, Gait};
use crate::relief::{self, Tread};
use crate::world::World;
use libgl_client as gl;
use libphysics_client as physics;

pub fn floor(x: f32) -> i32 {
    let i = x as i32;
    if (i as f32) > x {
        i - 1
    } else {
        i
    }
}

pub use crate::gait::EYE_HEIGHT;
pub const PLAYER_WIDTH: f32 = 0.6;
pub const PLAYER_HEIGHT: f32 = 1.8;
pub const WALK_SPEED: f32 = 4.317;
pub const FLY_SPEED: f32 = 10.0;
pub const JUMP_VEL: f32 = 8.5;
pub const MOUSE_SENS: f32 = 0.006;
pub const KEY_LOOK_SPEED: f32 = 2.8;
pub const REACH: f32 = 5.0;
/// Gravity of the physics library.
const PULL: f32 = 32.0;

pub struct Player {
    pub body_id: u32,
    pub yaw: f32,
    pub pitch: f32,
    pub selected_block: block::Id,
    pub forward: bool,
    /// Walks or runs.
    pub gait: Gait,
    pub backward: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub descend: bool,
    pub ascend: bool,
    /// Fins on the feet.
    pub fins: bool,
    /// In lava, which is far thicker than water.
    pub sticks: bool,
    pub look_left: bool,
    pub look_right: bool,
    pub look_up: bool,
    pub look_down: bool,
    /// Chosen by the player, 1 is the ordinary speed.
    pub look_speed: f32,
    /// Place of the feet on a craft, and its direction at that moment.
    pub seat: Option<([f32; 3], f32)>,
    /// What a belt or a river adds to the own steps.
    pub carried: [f32; 3],
    /// Velocity out of the way of a vehicle.
    pub shove: [f32; 3],
    /// Height of the platform of a lift below the feet.
    pub floor: Option<f32>,
    /// Lower side of the ice above a diver.
    pub lid: Option<f32>,
    /// Stands on a slope, which the bodies of the library do not know.
    footed: bool,
}

impl Player {
    /// Create a placeholder player (no physics body). Used before physics_init.
    pub fn new_uninit() -> Self {
        Self {
            body_id: u32::MAX,
            yaw: 0.0,
            pitch: 0.0,
            selected_block: block::STONE,
            forward: false,
            gait: Gait::default(),
            backward: false,
            left: false,
            right: false,
            jump: false,
            descend: false,
            ascend: false,
            fins: false,
            sticks: false,
            look_left: false,
            look_right: false,
            look_up: false,
            look_down: false,
            look_speed: 1.0,
            seat: None,
            carried: [0.0; 3],
            shove: [0.0; 3],
            floor: None,
            lid: None,
            footed: false,
        }
    }

    pub fn new(x: f32, y: f32, z: f32) -> Self {
        let body_id = physics::create_player(x, y, z, PLAYER_WIDTH, PLAYER_HEIGHT);
        Self {
            body_id,
            yaw: 0.0,
            pitch: 0.0,
            selected_block: block::STONE,
            forward: false,
            gait: Gait::default(),
            backward: false,
            left: false,
            right: false,
            jump: false,
            descend: false,
            ascend: false,
            fins: false,
            sticks: false,
            look_left: false,
            look_right: false,
            look_up: false,
            look_down: false,
            look_speed: 1.0,
            seat: None,
            carried: [0.0; 3],
            shove: [0.0; 3],
            floor: None,
            lid: None,
            footed: false,
        }
    }

    pub fn position(&self) -> (f32, f32, f32) {
        if let Some(([x, y, z], _)) = self.seat {
            return (x, y, z);
        }
        physics::get_position(self.body_id)
    }

    pub fn eye_position(&self) -> (f32, f32, f32) {
        let (x, y, z) = self.position();
        (x, y + EYE_HEIGHT, z)
    }

    pub fn on_ground(&self) -> bool {
        self.footed || physics::is_on_ground(self.body_id)
    }

    pub fn update(&mut self, world: &World, dt: f32, swimming: bool, climbing: bool) {
        let mut look_dx = 0.0f32;
        let mut look_dy = 0.0f32;
        if self.look_left {
            look_dx -= KEY_LOOK_SPEED * dt;
        }
        if self.look_right {
            look_dx += KEY_LOOK_SPEED * dt;
        }
        if self.look_up {
            look_dy -= KEY_LOOK_SPEED * dt;
        }
        if self.look_down {
            look_dy += KEY_LOOK_SPEED * dt;
        }
        if look_dx != 0.0 || look_dy != 0.0 {
            self.look_by(look_dx, look_dy);
        }
        if self.seat.is_some() {
            self.gait.step(false, dt);
            return;
        }

        let fwd_x = gl::sin(self.yaw);
        let fwd_z = -gl::cos(self.yaw);
        let right_x = gl::cos(self.yaw);
        let right_z = gl::sin(self.yaw);

        let mut dx = 0.0f32;
        let mut dz = 0.0f32;

        if self.forward {
            dx += fwd_x;
            dz += fwd_z;
        }
        if self.backward {
            dx -= fwd_x;
            dz -= fwd_z;
        }
        if self.right {
            dx += right_x;
            dz += right_z;
        }
        if self.left {
            dx -= right_x;
            dz -= right_z;
        }

        let len = gl::sqrt(dx * dx + dz * dz);
        if len > 0.0 {
            dx /= len;
            dz /= len;
        }

        let flying = physics::is_flying(self.body_id);
        let fast = self.gait.fast && self.forward && !self.backward;
        self.gait.step(fast && (flying || !(swimming || climbing || self.descend)), dt);
        let speed = if flying {
            FLY_SPEED * if fast { gait::RUSHES } else { 1.0 }
        } else if swimming && self.fins {
            WALK_SPEED * 1.05
        } else if swimming && self.sticks {
            WALK_SPEED * 0.3
        } else if swimming || climbing {
            WALK_SPEED * 0.68
        } else if self.descend {
            // Softly, not to be heard.
            WALK_SPEED * 0.33
        } else if fast {
            WALK_SPEED * gait::RUNS
        } else {
            WALK_SPEED
        };

        let carried = if flying { [0.0; 3] } else { self.carried };
        let mut vx = dx * speed + carried[0] + self.shove[0];
        let mut vz = dz * speed + carried[2] + self.shove[2];

        let vy = if flying {
            let mut v = 0.0f32;
            if self.ascend || self.jump {
                v += FLY_SPEED;
            }
            if self.descend {
                v -= FLY_SPEED;
            }
            v
        } else if swimming && self.sticks {
            if self.jump || self.ascend { 2.4 } else { -0.7 }
        } else if swimming {
            if self.jump || self.ascend {
                4.0
            } else if self.descend {
                -3.0
            } else {
                0.46
            }
        } else if climbing {
            // Up when walking against the wall, down when looking there.
            if self.jump || self.forward && self.pitch < 0.7 {
                3.2
            } else if self.descend || self.backward || self.forward {
                -3.2
            } else {
                0.0
            }
        } else if self.jump && self.on_ground() {
            JUMP_VEL
        } else {
            let (_, cur_vy, _) = physics::get_velocity(self.body_id);
            cur_vy
        };

        let mut vy = vy;
        let (x, y, z) = self.position();
        let at = [x, y, z];
        let next = |vx: f32, vz: f32| [x + vx * dt, y + vy.min(0.0) * dt, z + vz * dt];
        let mut way = relief::tread(world, at, next(vx, vz));
        if way == Tread::Wall {
            // Along the slope, if not up.
            let along = [[vx, 0.0], [0.0, vz], [0.0, 0.0]].into_iter().find(|v| relief::tread(world, at, next(v[0], v[1])) != Tread::Wall);
            [vx, vz] = along.unwrap_or([0.0; 2]);
            way = relief::tread(world, at, next(vx, vz));
        }
        if way == Tread::Wall {
            if let Some([x, y, z]) = relief::way_out(world, at, |feet| relief::room(world, feet, [PLAYER_WIDTH * 0.5, PLAYER_HEIGHT])) {
                return self.move_to(x, y, z);
            }
        }
        let stood = core::mem::replace(&mut self.footed, false);
        let ground = if let Tread::Ground(ground) = way {
            let [nx, _, nz] = next(vx, vz);
            Some(relief::sill(world, [nx, ground, nz], PLAYER_WIDTH * 0.5).unwrap_or(ground))
        } else {
            None
        };
        // The platform of a lift is no block.
        let ground = match (ground, self.floor) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        // Nobody comes up through ice.
        if let Some(lid) = self.lid {
            vy = vy.min(((lid - PLAYER_HEIGHT - y) / dt).max(-2.0));
        }
        let mut rise_after_step = None;
        if let Some(ground) = ground {
            // Down a slope the feet stay on it.
            let holds = stood && vy <= 0.0 && y - ground < 0.3 && !flying && !swimming && !climbing;
            let lands = y + vy.min(0.0) * dt <= ground && vy <= 0.0 || y + vy * dt < ground;
            if holds || lands {
                // Reaching the surface takes one step. Only the player's own
                // upward motion can carry on after it, with gravity applied.
                let pull = if flying { 0.0 } else { PULL * dt };
                rise_after_step = Some((vy - pull).max(0.0));
                self.footed = vy <= pull && !flying;
                vy = (ground - y) / dt + pull;
            }
        }
        // The head keeps away from rock that the body does not touch.
        let [ex, ez] = [x + vx * dt, z + vz * dt];
        let [ax, _, az] = relief::aside(world, [ex, y + vy * dt + EYE_HEIGHT, ez]);
        [vx, vz] = [vx + (ax - ex) / dt, vz + (az - ez) / dt];
        physics::set_velocity(self.body_id, vx, vy, vz);
        physics::step(dt);
        if let Some(rise) = rise_after_step {
            // Keep any collision response, including a ceiling stopping a jump.
            let (vx, vy, vz) = physics::get_velocity(self.body_id);
            physics::set_velocity(self.body_id, vx, vy.clamp(0.0, rise), vz);
        }
    }

    pub fn clear_keys(&mut self) {
        self.gait.stop();
        self.forward = false;
        self.backward = false;
        self.left = false;
        self.right = false;
        self.ascend = false;
        self.descend = false;
        self.jump = false;
        self.look_up = false;
        self.look_down = false;
        self.look_left = false;
        self.look_right = false;
    }

    pub fn mouse_move(&mut self, dx: f32, dy: f32) {
        self.look_by(dx * MOUSE_SENS * self.look_speed, dy * MOUSE_SENS * self.look_speed);
    }

    pub fn look_by(&mut self, dx: f32, dy: f32) {
        self.yaw += dx;
        self.pitch += dy;
        if self.pitch < -1.5 {
            self.pitch = -1.5;
        }
        if self.pitch > 1.5 {
            self.pitch = 1.5;
        }
    }

    pub fn move_to(&mut self, x: f32, y: f32, z: f32) {
        let flying = self.is_flying();
        physics::physics_init(crate::state::world_query);
        self.body_id = physics::create_player(x, y, z, PLAYER_WIDTH, PLAYER_HEIGHT);
        self.set_flying(flying);
    }

    pub fn toggle_fly(&mut self) {
        let flying = physics::is_flying(self.body_id);
        physics::set_flying(self.body_id, !flying);
    }

    pub fn set_flying(&mut self, flying: bool) {
        physics::set_flying(self.body_id, flying);
    }

    pub fn is_flying(&self) -> bool {
        physics::is_flying(self.body_id)
    }
}

/// Somebody on the deck of a ship at anchor goes up and down with it.
#[derive(Default)]
pub struct Sway {
    pub shift: [f32; 3],
    way: [f32; 3],
    /// Stepping on and off takes a moment.
    share: f32,
}

impl Sway {
    /// `ship` is how far the deck below the feet is from its blocks.
    pub fn follow(&mut self, ship: Option<[f32; 3]>, dt: f32) {
        self.share = (self.share + if ship.is_some() { dt } else { -dt } * 4.0).clamp(0.0, 1.0);
        self.way = ship.unwrap_or(self.way);
        self.shift = self.way.map(|v| v * self.share);
    }
}

pub struct RayHit {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub prev_x: i32,
    pub prev_y: i32,
    pub prev_z: i32,
}

/// The ice somebody looks at, if it is nearer than a block.
pub fn ice_ahead(world: &World, eye: [f32; 3], yaw: f32, pitch: f32, hit: Option<&RayHit>) -> Option<RayHit> {
    let way = [gl::sin(yaw) * gl::cos(pitch), -gl::sin(pitch), -gl::cos(yaw) * gl::cos(pitch)];
    let before = hit.map_or(REACH, |h| crate::math::length(crate::math::sub([h.x as f32 + 0.5, h.y as f32 + 0.5, h.z as f32 + 0.5], eye)) - 0.3);
    let [x, y, z] = world.ice_ahead(eye, way, before)?;
    Some(RayHit { x, y, z, prev_x: x, prev_y: y + 1, prev_z: z })
}

pub fn raycast(world: &World, ox: f32, oy: f32, oz: f32, yaw: f32, pitch: f32) -> Option<RayHit> {
    let dir_x = gl::sin(yaw) * gl::cos(pitch);
    let dir_y = -gl::sin(pitch);
    let dir_z = -gl::cos(yaw) * gl::cos(pitch);

    let mut x = floor(ox);
    let mut y = floor(oy);
    let mut z = floor(oz);

    let step_x: i32 = if dir_x > 0.0 { 1 } else { -1 };
    let step_y: i32 = if dir_y > 0.0 { 1 } else { -1 };
    let step_z: i32 = if dir_z > 0.0 { 1 } else { -1 };

    let t_delta_x = if dir_x != 0.0 {
        (1.0 / dir_x).abs()
    } else {
        f32::MAX
    };
    let t_delta_y = if dir_y != 0.0 {
        (1.0 / dir_y).abs()
    } else {
        f32::MAX
    };
    let t_delta_z = if dir_z != 0.0 {
        (1.0 / dir_z).abs()
    } else {
        f32::MAX
    };

    let mut t_max_x = if dir_x == 0.0 {
        f32::MAX
    } else if dir_x > 0.0 {
        ((x as f32 + 1.0) - ox) * t_delta_x
    } else {
        (ox - x as f32) * t_delta_x
    };
    let mut t_max_y = if dir_y == 0.0 {
        f32::MAX
    } else if dir_y > 0.0 {
        ((y as f32 + 1.0) - oy) * t_delta_y
    } else {
        (oy - y as f32) * t_delta_y
    };
    let mut t_max_z = if dir_z == 0.0 {
        f32::MAX
    } else if dir_z > 0.0 {
        ((z as f32 + 1.0) - oz) * t_delta_z
    } else {
        (oz - z as f32) * t_delta_z
    };

    let mut prev_x = x;
    let mut prev_y = y;
    let mut prev_z = z;

    loop {
        let b = world.get_block(x, y, z);
        if block::is_solid(b) || block::is_shaped(b) {
            return Some(RayHit {
                x,
                y,
                z,
                prev_x,
                prev_y,
                prev_z,
            });
        }

        if t_max_x.min(t_max_y).min(t_max_z) > REACH {
            return None;
        }
        prev_x = x;
        prev_y = y;
        prev_z = z;

        if t_max_x < t_max_y {
            if t_max_x < t_max_z {
                x += step_x;
                t_max_x += t_delta_x;
            } else {
                z += step_z;
                t_max_z += t_delta_z;
            }
        } else if t_max_y < t_max_z {
            y += step_y;
            t_max_y += t_delta_y;
        } else {
            z += step_z;
            t_max_z += t_delta_z;
        }
    }
}
