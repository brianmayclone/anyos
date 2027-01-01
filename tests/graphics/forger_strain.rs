//! When the game takes a cheaper way to smooth edges by itself.
#[path = "../../apps/forger/src/render/strain.rs"]
mod strain;
use strain::Strain;

fn after(strain: &mut Strain, fps: &[f32]) -> u8 {
    fps.iter().for_each(|f| {
        strain.second(*f);
    });
    strain.step
}

#[test]
fn only_a_card_that_stays_slow_gets_less_to_do() {
    let mut s = Strain::default();
    assert_eq!(after(&mut s, &[60.0; 100]), 0);
    // While the land loads.
    assert_eq!(after(&mut s, &[20.0; 7]), 0);
    assert_eq!(after(&mut s, &[60.0; 10]), 0);
    assert_eq!(after(&mut s, &[30.0; 8]), 1);
    // It is fast now and stays as it is.
    assert_eq!(after(&mut s, &[60.0; 100]), 1);
    assert_eq!(after(&mut s, &[25.0; 200]), 3);
}
