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

/// The shader of the land with traced light, `None` if it has changed so
/// that this does not fit any more.
pub fn shader(land: &str) -> Option<String> {
    CHANGES.iter().try_fold(String::from(land), |text, (from, to)| {
        (text.matches(from).count() == 1).then(|| text.replace(from, to))
    })
}
