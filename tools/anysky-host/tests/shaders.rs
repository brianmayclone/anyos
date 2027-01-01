//! The shaders may only use what the compiler of anyOS knows
//! (`libs/libgl/src/compiler/lower.rs`), it does not complain itself.

use libanysky::view::shaders::*;

const KNOWN: [&str; 26] = [
    "float", "vec2", "vec3", "vec4", "mat4", "mat3", "texture2D", "normalize", "dot", "cross", "length", "clamp", "mix", "min", "max", "abs", "pow", "sqrt",
    "inversesqrt", "sin", "cos", "reflect", "floor", "fract", "main", "if",
];

#[test]
fn shaders_use_known_functions_only() {
    for text in [
        SOLID_VS, WORKS_VS, WORKS_FS, PUFF_FS, SIGNAL_FS, PLAIN_VS, PLAIN_FS, HAZE_FS, SKY_VS, SKY_FS, SPRITE_VS, PLATE_VS,
        MASK_FS, PICTURE_FS, SWIFT_FS, SWIFT_VS, SWIFT_SKY_VS, READER_VS, READER_FS, READER_LIT_VS, READER_MARK_VS, PRINT_VS, PRINT_FS,
    ] {
        for (i, _) in text.match_indices('(') {
            let name = text[..i].rsplit(|c: char| !c.is_alphanumeric()).next().unwrap();
            assert!(name.is_empty() || KNOWN.contains(&name), "{name} in\n{text}");
        }
        assert!(!text.contains("precision") && !text.contains("for ") && !text.contains('['));
    }
}
