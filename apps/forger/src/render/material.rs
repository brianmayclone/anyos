//! What the shader of the land does with the third picture of a material, see
//! `textures/stuff.rs`: it lies deep or high, mirrors or is dull, its joints
//! are dark, and water stands in them after rain. Only for cards that have
//! layers and take long programs, see `gpu_shaders::furnished`.

use alloc::string::String;

/// Texture unit of the third picture.
pub const UNIT: u32 = 10;

const SAMPLER: [&str; 2] = ["uniform sampler2DArray uNormalMap;", "uniform sampler2DArray uNormalMap;
uniform sampler2DArray uStuff;"];

/// `DEPTH` stands for how deep a relief is, in parts of a tile.
///
/// Look along the ray into the relief. What lies deep moves with the eye and is
/// hidden behind what stands out. Leaves, things and worn rock with pictures of
/// their own keep them level.
const DEPTH: [&str; 2] = ["    vec4 tex = mix(texture2DArray(uTexture, vec3(uv, layers.x), uFine)", "    vec3 pick = bare > 0.5 ? (sandy > 0.5 ? vec3(grit, 31.0) : vec3(ledge, 1.0)) : share > 0.5 ? vec3(beside, layers.y) : vec3(uv, layers.x);
    float relieved = vTexCoord.x >= 0.0 || (vSurface.y > 0.01 && vSurface.y < 0.085) ? clamp(1.25 - vSurface.z * 0.07, 0.0, 1.0) : 0.0;
    float shaded = 0.0;
    if (relieved > 0.01) {
        vec3 look = normalize(vWorld - uEye);
        float steep = max(-dot(look, n), 0.24);
        vec2 slide = vec2(dot(look, right), dot(look, down)) / steep * DEPTH * relieved;
        float level = 0.0;
        float high = texture2DArray(uStuff, pick, uFine).r;
        float before = high;
        vec2 gone = vec2(0.0);
        for (int i = 0; i < 26; i++) {
            if (1.0 - level <= high) break;
            before = high;
            level += 0.0384615;
            gone = slide * level;
            high = texture2DArray(uStuff, vec3(pick.xy + gone, pick.z), uFine).r;
        }
        // Between the last two steps the ray met the surface.
        float over = high - (1.0 - level);
        float under = (1.0 - level + 0.0384615) - before;
        gone -= slide * 0.0384615 * clamp(over / max(over + under, 0.0001), 0.0, 1.0) * (level > 0.0 ? 1.0 : 0.0);
        uv += gone;
        beside += gone;
        ledge += gone;
        grit += gone;
        pick.xy += gone;
        // The same way towards the sun: what stands out throws a shadow.
        float climb = dot(uSunDir, n);
        if (climb > 0.05) {
            vec2 rise = vec2(dot(uSunDir, right), dot(uSunDir, down)) / max(climb, 0.2) * DEPTH * relieved;
            float from = texture2DArray(uStuff, pick, uFine).r;
            float left = 1.0 - from;
            for (int i = 1; i < 9; i++) {
                float k = float(i) * 0.125 * left;
                float stands = texture2DArray(uStuff, vec3(pick.xy + rise * k, pick.z), uFine).r - from - k;
                shaded = max(shaded, stands * 7.0 * (1.1 - float(i) * 0.1));
            }
            shaded = clamp(shaded, 0.0, 0.9) * relieved;
        }
    }
    vec4 stuff = texture2DArray(uStuff, pick, uFine);
    vec4 tex = mix(texture2DArray(uTexture, vec3(uv, layers.x), uFine)"];

/// How a surface gives light back: a lobe as wide as it is rough, brighter at a
/// flat angle, and of its own colour if it is metal.
const GLOSS: [&str; 2] = ["    float gloss = pow(max(dot(bumped, halfway), 0.001), 28.0) * (1.0 - material.a * 0.75) * 0.35 * polish * (1.0 + wet * 3.0);", "    // Water fills the joints first, there it is as smooth as a mirror.
    float pool = clamp(wet * 1.6 - stuff.r * 0.9, 0.0, 1.0) * level * polish;
    float rough = mix(stuff.g, 0.12, max(pool, wet * 0.35));
    bumped = normalize(mix(bumped, n, pool * 0.85));
    float tight = rough * rough;
    tight *= tight;
    float meet = max(dot(bumped, halfway), 0.0);
    float lobe = meet * meet * (tight - 1.0) + 1.0;
    float facet = 1.0 - max(dot(halfway, -ray), 0.0);
    float fresnel = 0.04 + 0.96 * facet * facet * facet * facet * facet;
    float gloss = min(tight / (lobe * lobe) * fresnel * 0.25 / max(rough * 0.6 + 0.4 * max(-dot(ray, bumped), 0.0), 0.1), 6.0);"];

/// Joints get less light from the sky, and hardly any from a low sun.
const JOINTS: [&str; 2] = ["    vec3 light = sky + sun * lit * (direct + through)", "    float airy = mix(1.0, stuff.b, clamp(1.4 - vSurface.z * 0.02, 0.0, 1.0));
    sky *= airy * airy;
    lit *= 1.0 - shaded;
    vec3 light = sky + sun * lit * (direct + through)"];

/// The sky in what is smooth: puddles, ice, metal and polished stone.
const MIRROR: [&str; 2] = ["    // Polished things have a negative value here", "    float glance = 1.0 - max(-dot(ray, bumped), 0.0);
    float back = (1.0 - rough) * (1.0 - rough) * (0.04 + 0.96 * glance * glance * glance * glance * glance);
    vec3 thrown = ray - bumped * (2.0 * dot(ray, bumped));
    vec3 over = mix(uBounce * 0.7, uSkyLight * 1.1, clamp(thrown.y * 4.0 + 0.5, 0.0, 1.0)) * min(vSurface.x, 1.0) * airy;
    color += over * back * (1.0 - snow);
    color = mix(color, albedo * (over * 1.7 + sun * lit * gloss * 6.0 + vec3(1.0, 0.46, 0.15) * warm) + color * 0.25, stuff.a * (vSurface.y < -0.05 ? 0.0 : 1.0));
    // Polished things have a negative value here"];

/// The land with all this. `None` if its source has changed.
pub fn rich(layered: &str) -> Option<String> {
    [SAMPLER, DEPTH, GLOSS, JOINTS, MIRROR].into_iter().try_fold(String::from(layered), |text, [from, to]| {
        (text.matches(from).count() == 1).then(|| text.replace(from, &to.replace("DEPTH", "0.13")))
    })
}
