//! The waves of world::sea in the language of the shaders.

/// Waves as in world::sea, for what the shaders of the water have in common:
/// `place` moves up by `swell`, `tilt` is how the surface lies. They end where
/// the distant water with its large faces begins.
macro_rules! swell {
    () => {
        "    float open = clamp(aLight * 1.6, 0.0, 1.0) * (1.0 - clamp(aTexCoord.y, 0.0, 1.0)) * clamp((uSwellEnd - length(aPosition.xz - uEye.xz)) * 0.04, 0.0, 1.0);
    vec3 roll = vec3(dot(aPosition.xz, vec2(0.395, 0.143)), dot(aPosition.xz, vec2(0.475, -0.455)), dot(aPosition.xz, vec2(0.20, 0.98))) - uSwell.xyz;
    vec3 lift = vec3(sin(roll.x) * 0.40, sin(roll.y) * 0.23, sin(roll.z) * 0.13);
    vec3 fall = vec3(cos(roll.x) * 0.40, cos(roll.y) * 0.23, cos(roll.z) * 0.13);
    float swell = (lift.x + lift.y + lift.z) * open * uSwell.w;
    vec2 tilt = vec2(dot(fall, vec3(0.395, 0.475, 0.20)), dot(fall, vec3(0.143, -0.455, 0.98))) * open * uSwell.w;
"
    };
}
pub(crate) use swell;
