//! The shader of the land with light from `traced.rs`. Only cards that can
//! follow rays get it, for all others it stays as it is.

use alloc::string::String;

/// What changes in the shader of the land, each exactly once.
const CHANGES: [(&str, &str); 4] = [
    ("uniform vec3 uFloodFrom;\n", "uniform vec3 uFloodFrom;\nuniform sampler2D uTraced;\nuniform sampler2D uTracedLamps;\nuniform vec3 uTracing;\n"),
    (
        "    vec3 beam;\n    float far;\n    float warm = 0.0;\n",
        "    vec4 traced = texture2D(uTraced, gl_FragCoord.xy * uTracing.xy);
    vec4 reach = texture2D(uTracedLamps, gl_FragCoord.xy * uTracing.xy);
    lit = mix(lit, traced.a, uTracing.z);
    sun = mix(sun, uSunLight * reach.gba, uTracing.z);
    vec3 beam;\n    float far;\n    float warm = 0.0;\n",
    ),
    ("    vec3 spot = vWorld + n * 0.5;\n", "    float free = warm * reach.r;\n    vec3 spot = vWorld + n * 0.5;\n"),
    (
        "    vec3 light = sky + sun * lit",
        "    warm = mix(warm, free, uTracing.z);
    // The bumps of the surface still turn towards the sky or away from it.
    vec3 bent = mix(uBounce, uSkyLight, bumped.y * 0.5 + 0.5) / max(mix(uBounce, uSkyLight, n.y * 0.5 + 0.5), vec3(0.001));
    sky = mix(sky, traced.rgb * bent + sky * 0.08, uTracing.z);
    vec3 light = sky + sun * lit",
    ),
];

/// What changes in the shaders of the water. It lets light through, so what is
/// known at its ground tells how much there is in the room. Only where the sky
/// hardly reaches, or steps in the bed of a lake would show as dark patches.
const WET: [(&str, &str); 2] = [
    ("void main() {\n", "uniform sampler2D uTraced;\nuniform vec3 uTracing;\nuniform vec3 uOutside;\nvoid main() {\n"),
    (
        "    vec3 color = (mix(water, sky, fresnel) + sparkle * 0.56) * min(1.0 + vBed, 1.0);",
        "    vec4 traced = texture2D(uTraced, gl_FragCoord.xy * uTracing.xy);
    vec3 room = clamp((traced.rgb + uOutside * traced.a * 0.6) * 1.3 / uOutside, 0.03, 1.0);
    vec3 color = (mix(water, sky, fresnel) + sparkle * 0.56) * mix(vec3(min(1.0 + vBed, 1.0)), sqrt(room), uTracing.z * clamp(vBed * -3.0, 0.0, 1.0));",
    ),
];

/// The shader of the land with traced light, `None` if it has changed so
/// that this does not fit any more.
pub fn shader(land: &str) -> Option<String> {
    changed(land, &CHANGES)
}

/// The same for a shader of the water.
pub fn water(fragment: &str) -> Option<String> {
    changed(fragment, &WET)
}

fn changed(shader: &str, changes: &[(&str, &str)]) -> Option<String> {
    changes.iter().try_fold(String::from(shader), |text, (from, to)| {
        (text.matches(from).count() == 1).then(|| text.replace(from, to))
    })
}
