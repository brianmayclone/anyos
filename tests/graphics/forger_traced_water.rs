//! Whether all water of the game can take the light of rays.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../apps/forger/src/render/swell.rs"]
mod swell;
#[path = "../../apps/forger/src/render/gpu_shaders.rs"]
mod gpu_shaders;
#[path = "../../apps/forger/src/render/shaders.rs"]
mod shaders;
#[path = "../../apps/forger/src/render/traced_shader.rs"]
mod traced_shader;

/// The game quietly shows water without traced light if the text of a shader
/// has changed. Whoever changes the water has to change `WET` as well.
#[test]
fn every_water_takes_traced_light() {
    for (name, text) in [("plain", shaders::FS_WATER), ("reflecting", shaders::FS_REFLECT), ("mirroring", shaders::FS_MIRRORED)] {
        assert!(traced_shader::water(text).is_some(), "{name}");
        // As `Water::linear` does it.
        let linear = gpu_shaders::linear_water(text);
        assert!(linear != text && traced_shader::water(&linear).is_some(), "{name}, linear");
    }
}
