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
const DEPTH: [&str; 2] = ["    vec4 tex = mix(texture2DArray(uTexture, vec3(uv, layers.x), uFine)", "    // Neighbours on the screen may see far apart places of the relief, and in
    // a loop a card does not know how far apart they are. So each picture is
    // told how fine it has to be.
    bool grown = vTexCoord.x < 0.0 && vSurface.y > 0.01 && vSurface.y < 0.085;
    vec2 base = vTexCoord.x >= 0.0 || grown ? flat : inner;
    // Worn rock, trunks and furniture bring their own place on a tile. How the
    // picture lies on them follows from their neighbours on the screen.
    bool brought = vTexCoord.x < 0.0 && vSurface.y > -0.05 && vSurface.y < 0.01;
    vec3 rightward = right;
    vec3 downward = down;
    float size = 1.0;
    if (brought) {
        vec3 px = dFdx(vWorld);
        vec3 py = dFdy(vWorld);
        vec2 ux = dFdx(inner);
        vec2 uy = dFdy(inner);
        float turn = ux.x * uy.y - ux.y * uy.x;
        brought = abs(turn) > 0.0000000001;
        if (brought) {
            rightward = (px * uy.y - py * ux.y) / turn;
            downward = (py * ux.x - px * uy.x) / turn;
            right = normalize(rightward);
            down = normalize(downward);
            size = clamp(length(rightward), 0.02, 1.0);
            rightward /= max(dot(rightward, rightward), 0.0001);
            downward /= max(dot(downward, downward), 0.0001);
        }
    }
    float finer = exp2(uFine);
    vec2 stepX = dFdx(base) * finer;
    vec2 stepY = dFdy(base) * finer;
    vec2 large = vec2(abs(layers.x - 1.0) < 0.5 || abs(layers.x - 93.0) < 0.5, abs(layers.y - 1.0) < 0.5 || abs(layers.y - 93.0) < 0.5) * (grown ? 1.0 : 0.0);
    large = mix(vec2(1.0), vec2(0.29), large);
    float wide3 = bare > 0.5 ? (sandy > 0.5 ? 1.0 : 0.29) : share > 0.5 ? large.y : large.x;
    vec2 pickX = stepX * wide3;
    vec2 pickY = stepY * wide3;
    vec3 pick = bare > 0.5 ? (sandy > 0.5 ? vec3(grit, 31.0) : vec3(ledge, 1.0)) : share > 0.5 ? vec3(beside, layers.y) : vec3(uv, layers.x);
    float relieved = vTexCoord.x >= 0.0 || grown || brought ? clamp(1.3 - vSurface.z * 0.085, 0.0, 1.0) : 0.0;
    // Grass has blades of its own, and grown land turns from one side of a tile to another.
    float firm = abs(pick.z - 3.0) < 0.5 ? 0.0 : grown ? 0.6 : 1.0;
    relieved *= firm;
    float shaded = 0.0;
    if (relieved > 0.01) {
        vec3 look = normalize(vWorld - uEye);
        float steep = max(-dot(look, n), 0.24);
        vec2 slide = vec2(dot(look, rightward), dot(look, downward)) / steep * DEPTH * size * relieved;
        // Few wide steps until the ray is below the surface, then halves.
        float fine = clamp(0.5 * log2(max(max(dot(pickX, pickX), dot(pickY, pickY)) * 262144.0, 1.0)), 0.0, 9.0);
        float low = 0.0;
        float level = 0.0;
        float high = textureLod(uStuff, pick, fine).r;
        for (int i = 0; i < 8; i++) {
            if (1.0 - level <= high) break;
            low = level;
            level += 0.125;
            high = textureLod(uStuff, vec3(pick.xy + slide * level, pick.z), fine).r;
        }
        for (int i = 0; i < 4 && level > 0.0; i++) {
            float half = (low + level) * 0.5;
            if (1.0 - half <= textureLod(uStuff, vec3(pick.xy + slide * half, pick.z), fine).r) level = half; else low = half;
        }
        vec2 gone = slide * level;
        uv += gone;
        beside += gone;
        ledge += gone;
        grit += gone;
        pick.xy += gone;
        // The same way towards the sun: what stands out throws a shadow.
        float climb = dot(uSunDir, n);
        if (climb > 0.05) {
            vec2 rise = vec2(dot(uSunDir, rightward), dot(uSunDir, downward)) / max(climb, 0.2) * DEPTH * size * relieved;
            float from = textureLod(uStuff, pick, fine).r;
            float left = 1.0 - from;
            for (int i = 1; i < 6; i++) {
                float k = float(i) * 0.19 * left;
                float stands = textureLod(uStuff, vec3(pick.xy + rise * k, pick.z), fine).r - from - k;
                shaded = max(shaded, stands * 7.0 * (1.1 - float(i) * 0.16));
            }
            shaded = clamp(shaded, 0.0, 0.9) * relieved * firm;
        }
    }
    vec4 stuff = textureGrad(uStuff, pick, pickX, pickY);
    vec4 tex = mix(textureGrad(uTexture, vec3(uv, layers.x), stepX * large.x, stepY * large.x)"];

/// The steps are known, so a material that has no share here costs nothing.
const COLOURS: [[&str; 2]; 4] = [
    ["texture2DArray(uTexture, vec3(beside, layers.y), uFine)", "(share > 0.002 ? textureGrad(uTexture, vec3(beside, layers.y), stepX * large.y, stepY * large.y) : vec4(0.0))"],
    ["texture2DArray(uTexture, vec3(ledge, 1.0), uFine)", "(bare > 0.002 && sandy < 0.998 ? textureGrad(uTexture, vec3(ledge, 1.0), stepX * 0.29, stepY * 0.29) : vec4(0.5))"],
    ["texture2DArray(uTexture, vec3(grit, 31.0), uFine)", "(bare > 0.002 && sandy > 0.002 ? textureGrad(uTexture, vec3(grit, 31.0), stepX, stepY) : vec4(0.5))"],
    ["texture2DArray(uNormalMap, bare > 0.5 ? (sandy > 0.5 ? vec3(grit, 31.0) : vec3(ledge, 1.0)) : share > 0.5 ? vec3(beside, layers.y) : vec3(uv, layers.x), uFine)", "textureGrad(uNormalMap, pick, pickX, pickY)"],
];

/// How a surface gives light back: a lobe as wide as it is rough, brighter at a
/// flat angle, and of its own colour if it is metal.
const GLOSS: [&str; 2] = ["    float gloss = pow(max(dot(bumped, halfway), 0.001), 28.0) * (1.0 - material.a * 0.75) * 0.35 * polish * (1.0 + wet * 3.0);", "    // Water fills the joints first, then it stands in the hollows of level
    // ground, where it is as smooth as a mirror.
    float hollow = texture2D(uVariation, fract(vWorld.xz * 0.061 + 0.37)).r * 0.75 + texture2D(uVariation, fract(vWorld.zx * 0.23)).r * 0.25;
    float pool = clamp((wet * 0.31 - hollow - (stuff.r - 0.6) * 0.10) * 16.0, 0.0, 1.0) * clamp(n.y * 12.0 - 11.0, 0.0, 1.0) * polish * (vSurface.y > 0.1 ? 0.0 : 1.0);
    albedo *= 1.0 - 0.35 * pool;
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
const JOINTS: [&str; 2] = ["    vec3 light = sky + sun * lit * (direct + through)", "    // Blades, leaves and needles have only the colour of a tile.
    float airy = mix(1.0, stuff.b, clamp(1.4 - vSurface.z * 0.02, 0.0, 1.0) * firm * (vSurface.y > 0.1 ? 0.0 : 1.0));
    sky *= airy * airy;
    lit *= 1.0 - shaded;
    vec3 light = sky + sun * lit * (direct + through)"];

/// The sky in what is smooth: puddles, ice, metal and polished stone.
const MIRROR: [&str; 2] = ["    // Polished things have a negative value here", "    float glance = 1.0 - max(-dot(ray, bumped), 0.0);
    float back = (1.0 - rough) * (1.0 - rough) * (mix(0.04, 0.10, pool) + 0.9 * glance * glance * glance * mix(glance * glance, 1.0, pool));
    vec3 thrown = ray - bumped * (2.0 * dot(ray, bumped));
    vec3 over = mix(uBounce * 0.7, uSkyLight * 1.1, clamp(thrown.y * 4.0 + 0.5, 0.0, 1.0)) * min(vSurface.x * vSurface.x, 1.0) * airy;
    color += over * back * (1.0 - snow);
    color = mix(color, albedo * (over * 1.7 + sun * lit * gloss * 6.0 + vec3(1.0, 0.46, 0.15) * warm) + color * 0.25, stuff.a * (vSurface.y < -0.05 ? 0.0 : 1.0));
    // Polished things have a negative value here"];

/// The land with all this. `None` if its source has changed.
pub fn rich(layered: &str) -> Option<String> {
    [SAMPLER, DEPTH, GLOSS, JOINTS, MIRROR].into_iter().chain(COLOURS).try_fold(String::from(layered), |text, [from, to]| {
        (text.matches(from).count() == 1).then(|| text.replace(from, &to.replace("DEPTH", "0.13")))
    })
}
