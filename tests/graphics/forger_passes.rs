//! Every pass of a picture that draws with the corners of the land takes them
//! first: what comes before, such as creatures, has switched them off. Without
//! them all corners fall on one point and the water is gone.

const FRAME: &str = include_str!("../../apps/forger/src/render/frame.rs");

/// The text of a function of the renderer.
fn body(name: &str) -> &'static str {
    let begin = FRAME.find(&format!("    fn {name}(")).unwrap_or_else(|| panic!("no {name}"));
    let end = FRAME[begin..].find("\n    }\n").expect("its end");
    &FRAME[begin..begin + end]
}

#[test]
fn water_and_glass_take_the_corners_whatever_was_drawn_before() {
    for name in ["draw_water", "draw_glass"] {
        let text = body(name);
        let takes = text.find("self.take_corners();").unwrap_or_else(|| panic!("{name} does not take the corners"));
        let draws = text.find("self.draw_").expect("it draws");
        assert!(takes < draws, "{name} draws before it takes the corners");
    }
    // Water has to do so in every picture, not only with some effect.
    let text = body("draw_water");
    let first = text.lines().nth(2).expect("a second line").trim();
    assert_eq!(first, "self.take_corners();");
    assert_eq!(body("take_corners").matches("self.a_").count(), 5);
}
