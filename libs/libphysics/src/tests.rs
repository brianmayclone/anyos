use super::*;

/// Ground below 0 and a wall from x = 3 on, five blocks high.
extern "C" fn yard(x: i32, y: i32, _: i32) -> bool {
    y < 0 || x >= 3 && y < 5
}

fn place(id: u32) -> [f32; 3] {
    let [mut x, mut y, mut z] = [0.0; 3];
    physics_get_position(id, &mut x, &mut y, &mut z);
    [x, y, z]
}

fn speed(id: u32) -> [f32; 3] {
    let [mut x, mut y, mut z] = [0.0; 3];
    physics_get_velocity(id, &mut x, &mut y, &mut z);
    [x, y, z]
}

fn steps(count: u32) {
    (0..count).for_each(|_| physics_step(1.0 / 60.0));
}

/// The library has one world, so this is one test after the other.
#[test]
fn players_fall_stand_walk_and_fly() {
    physics_init(yard);
    let id = physics_create_player(0.5, 4.0, 0.5, 0.6, 1.8);
    assert!(!physics_is_on_ground(id));
    steps(120);
    assert_eq!((place(id), physics_is_on_ground(id)), ([0.5, 0.0, 0.5], true));

    // The wall ends the way, the ground does not.
    for _ in 0..120 {
        physics_set_velocity(id, 4.0, speed(id)[1], 1.0);
        physics_step(1.0 / 60.0);
    }
    let [x, y, z] = place(id);
    assert!((x - 2.7).abs() < 0.001 && y == 0.0 && (z - 2.5).abs() < 0.001, "{x} {y} {z}");
    assert_eq!(speed(id)[0], 0.0);

    // Who flies stays up.
    physics_set_flying(id, true);
    physics_set_velocity(id, 0.0, 6.0, 0.0);
    steps(60);
    assert!(physics_is_flying(id) && !physics_is_on_ground(id));
    assert!((place(id)[1] - 6.0).abs() < 0.001);
    physics_set_flying(id, false);
    physics_set_velocity(id, 0.0, 0.0, 0.0);
    steps(600);
    assert_eq!((place(id)[1], physics_is_on_ground(id)), (0.0, true));

    // Nobody falls faster than this.
    let deep = physics_create_player(-9.0, 1.0e4, 0.0, 0.6, 1.8);
    steps(600);
    assert_eq!(speed(deep)[1], -78.0);

    // A new world knows nobody of the old one.
    physics_init(yard);
    assert_eq!(physics_create_player(0.0, 9.0, 0.0, 0.6, 1.8), 0);
}
