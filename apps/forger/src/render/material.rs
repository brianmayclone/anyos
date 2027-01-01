//! What the shader of the land does with the third picture of a material, see
//! `textures/stuff.rs`: it lies deep or high, mirrors or is dull, its joints
//! are dark, and water stands in them after rain. Only for cards that have
//! layers and take long programs, see `gpu_shaders::furnished`.

use alloc::string::String;

/// Texture unit of the third picture.
pub const UNIT: u32 = 10;

const SAMPLER: [&str; 2] = ["uniform sampler2DArray uNormalMap;", "uniform sampler2DArray uNormalMap;
uniform sampler2DArray uStuff;
uniform vec3 uRain;
uniform sampler2D uBasin;
uniform vec3 uBasinFrom;
uniform float uFloor;
// Height of the land from above, see `hollows.rs`.
float topmost(vec2 at) {
    vec2 cell = clamp(floor((at - uBasinFrom.xy) * 2.0), 0.0, 191.0);
    vec4 b = texelFetch(uBasin, ivec2(cell), 0);
    return b.b * 255.0 + b.a * 0.99609375;
}
// Rings of a drop that falls into a cell of water now and then.
vec2 ring(vec2 p, float seed) {
    vec2 cell = floor(p);
    float chance = fract(sin(dot(cell, vec2(12.9898, 78.233)) + seed) * 43758.5);
    float age = fract(uRain.x * 1.3 + chance);
    vec2 away = p - cell - 0.5 - 0.3 * vec2(chance - 0.5, fract(chance * 7.0) - 0.5);
    float far = max(length(away), 0.001);
    float wave = sin((far - age * 0.42) * 62.0) * clamp(1.0 - abs(far - age * 0.42) * 14.0, 0.0, 1.0) * (1.0 - age);
    return away / far * wave * step(chance, uRain.y);
}
// Drops that stand on what does not soak them up.
vec2 bead(vec2 p) {
    vec2 cell = floor(p);
    float chance = fract(sin(dot(cell, vec2(39.346, 11.135))) * 43758.5);
    vec2 away = p - cell - 0.5 - 0.5 * vec2(chance - 0.5, fract(chance * 7.0) - 0.5);
    float size = 0.10 + 0.24 * fract(chance * 13.0);
    return away / size * step(length(away), size) * step(0.45, chance);
}"];

/// How much water a material takes up, from its picture. Blades and leaves
/// count as porous, or the meadow would turn pale.
const SOAK: [&str; 2] = ["    float soak = vSurface.y < -0.05 ? 0.0 : 0.9;", "    // Snow lies in soft waves of fine grains, and is round where it ends.
    vec2 drift = vec2(0.0);
    float grain = 0.5;
    if (snow > 0.01) {
        vec2 lie = vWorld.xz;
        float here = texture2D(uVariation, fract(lie * 0.19)).r;
        drift = vec2(here - texture2D(uVariation, fract(lie * 0.19 + vec2(0.012, 0.0))).r, here - texture2D(uVariation, fract(lie * 0.19 + vec2(0.0, 0.012))).r) * 3.6;
        float fine = clamp(1.3 - vSurface.z * 0.10, 0.0, 1.0);
        grain = mix(0.5, fract(sin(dot(floor(lie * 130.0), vec2(12.9898, 78.233))) * 43758.5), fine);
        float other = mix(0.5, fract(sin(dot(floor(lie * 130.0), vec2(39.346, 11.135))) * 43758.5), fine);
        drift += (vec2(grain, other) - 0.5) * 0.30;
        if (uBasinFrom.z > 0.5) {
            float top = vWorld.y - 0.35;
            float edge = 0.13 + 0.05 * here;
            drift += vec2(step(topmost(lie + vec2(edge, 0.0)), top) - step(topmost(lie - vec2(edge, 0.0)), top), step(topmost(lie + vec2(0.0, edge)), top) - step(topmost(lie - vec2(0.0, edge)), top)) * 0.6;
        }
    }
    // What has fallen from the trees covers the meadow below them.
    if (uFloor * uBasinFrom.z * green * level > 0.01 && vSurface.y > -0.01 && vSurface.y < 0.09) {
        vec2 span = (vWorld.xz - uBasinFrom.xy) / 96.0;
        vec2 brink = abs(span - 0.5);
        float mottle = texture2D(uVariation, fract(vWorld.xz * 0.31)).r;
        float crumb = texture2D(uVariation, fract(vWorld.xz * 1.7)).r;
        float shelter = texture2D(uBasin, span).g * clamp((0.5 - max(brink.x, brink.y)) * 12.0, 0.0, 1.0);
        float litter = clamp((shelter * 1.5 + (mottle - 0.45) * 0.9 + (crumb - 0.45) * 0.45 - 0.42) * 1.5, 0.0, 0.93) * clamp(green * 2.0, 0.0, 1.0) * level * (1.0 - snow);
        if (litter > 0.01) {
            vec3 fallen = vec3(0.060, 0.040, 0.022) * (0.55 + crumb);
            vec3 sheet = vec3(0.088, 0.061, 0.030) * (0.6 + 0.9 * mottle);
            float seen4 = clamp(1.5 - vSurface.z * 0.07, 0.0, 1.0);
            vec2 tip = vec2(0.0);
            if (seen4 > 0.01) {
                for (int i = 0; i < 4; i++) {
                    float k = float(i);
                    vec2 p = mat2(0.8, 0.6, -0.6, 0.8) * vWorld.xz * (5.5 + k * 1.3) + k * 3.71;
                    if (i > 1) p = p.yx * vec2(1.0, -1.0);
                    vec2 cell = floor(p);
                    vec4 luck = fract(sin(vec4(dot(cell, vec2(12.9898, 78.233)), dot(cell, vec2(39.346, 11.135)), dot(cell, vec2(73.156, 52.235)), dot(cell, vec2(27.17, 91.73))) + k) * 43758.5);
                    vec2 q = p - cell - 0.5 - (luck.xy - 0.5) * 0.35;
                    float turn4 = luck.z * 6.2832;
                    q = vec2(q.x * cos(turn4) + q.y * sin(turn4), q.y * cos(turn4) - q.x * sin(turn4)) / (0.30 + 0.09 * luck.w);
                    // Lobes along the rim, pointed at both ends.
                    float broad = 0.48 * (1.0 - q.x * q.x) * (0.84 + 0.16 * sin(q.x * 15.0));
                    float leaf = clamp((broad - abs(q.y)) * 9.0, 0.0, 1.0);
                    fallen *= 1.0 - 0.35 * clamp((broad + 0.22 - abs(q.y + 0.1)) * 4.0, 0.0, 1.0) * step(abs(q.x), 1.0);
                    vec3 dry = mix(vec3(0.085, 0.045, 0.020), mix(vec3(0.25, 0.125, 0.036), vec3(0.21, 0.15, 0.065), luck.x), luck.w);
                    dry *= 0.8 + 0.4 * luck.y - 0.28 * clamp(1.0 - abs(q.y) * 16.0, 0.0, 1.0);
                    fallen = mix(fallen, dry, leaf);
                    tip = mix(tip, (luck.xy - 0.5) * 0.9 + vec2(-sin(turn4), cos(turn4)) * q.y * 0.9, leaf);
                }
            }
            albedo = mix(albedo, mix(sheet, fallen, seen4), litter);
            bumped = normalize(mix(bumped, normalize(n + vec3(tip.x, 0.0, tip.y)), litter * seen4));
            stuff.g = mix(stuff.g, 0.85, litter);
        }
    }
    // Moss grows on stems where the sun does not come, first in the furrows,
    // and lichen in pale spots on what stands out.
    bool stem = brought && (abs(layers.x - BARK) < 0.5 || abs(layers.x - SCALES) < 0.5);
    if (stem && open > 0.01) {
        vec2 round = vec2(vWorld.x + vWorld.z, vWorld.y);
        float tree = texture2D(uVariation, fract(floor(vWorld.xz * 0.25 + 0.5) * 0.37)).r;
        float blot = texture2D(uVariation, fract(round * vec2(0.31, 0.17) + vWorld.zx * 0.11)).r;
        float tuft = texture2D(uVariation, fract(round * 2.3)).r;
        float shady = clamp(0.35 - n.z * 0.75 + max(n.y, 0.0) * 1.3, 0.0, 1.0);
        float moss = clamp((shady * 0.62 + blot * 0.9 + (0.5 - stuff.r) * 0.35 + (tuft - 0.5) * 0.5 + tree * 0.4 - 1.02) * 4.0, 0.0, 1.0) * open;
        float crust = clamp((texture2D(uVariation, fract(round * 0.83 + 0.4)).r + stuff.r * 0.22 - 0.80 + (tuft - 0.5) * 0.3) * 7.0, 0.0, 1.0) * (1.0 - moss) * open;
        albedo = mix(albedo, vec3(0.235, 0.262, 0.205) * (0.8 + 0.4 * tuft), crust * 0.38);
        albedo = mix(albedo, vec3(0.055, 0.092, 0.022) * (0.55 + 1.1 * tuft), moss * 0.88);
        vec2 nap = vec2(tuft - texture2D(uVariation, fract(round * 2.3 + vec2(0.02, 0.0))).r, tuft - texture2D(uVariation, fract(round * 2.3 + vec2(0.0, 0.02))).r);
        bumped = normalize(mix(bumped, n + right * nap.x * 2.2 + down * nap.y * 2.2, moss * 0.8 * near));
        stuff.g = mix(stuff.g, 1.0, max(moss, crust * 0.5));
    }
    float soak = vSurface.y < -0.05 ? 0.0 : vSurface.y > 0.1 ? 0.95 : clamp(stuff.g * 3.2 - 1.3, 0.0, 1.0) * (1.0 - stuff.a);"];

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
const GLOSS: [&str; 2] = ["    float gloss = pow(max(dot(bumped, halfway), 0.001), 28.0) * (1.0 - material.a * 0.75) * 0.35 * polish;", "    bumped = normalize(bumped + vec3(drift.x, 0.0, drift.y) * snow);
    albedo *= mix(1.0, 0.66 + 0.14 * grain, snow);
    // Water gathers in the hollows of the ground, the lowest first. They fill
    // and dry up from there.
    vec2 basin = (vWorld.xz - uBasinFrom.xy) / 96.0;
    vec2 border = abs(basin - 0.5);
    float flatly = clamp(n.y * 12.0 - 11.0, 0.0, 1.0) * open * (1.0 - snow) * uBasinFrom.z * (vSurface.y > 0.1 ? 0.0 : 1.0) * clamp((0.5 - max(border.x, border.y)) * 20.0, 0.0, 1.0);
    float water = (texture2D(uBasin, basin).r - 0.502) * 0.16 - 0.015 - 0.035 * (1.0 - uRain.z) - (stuff.r - 0.6) * 0.012 - 0.004 * texture2D(uVariation, fract(vWorld.zx * 0.23)).r;
    float pool = clamp(water * 260.0, 0.0, 1.0) * flatly * clamp(uRain.z * 4.0, 0.0, 1.0);
    // Mud and sand are darkest around the water, and below it.
    albedo *= 1.0 - 0.35 * soak * wet * flatly * clamp(water * 50.0 + 1.0, 0.0, 1.0);
    albedo *= 1.0 - pool * (0.10 + clamp(water * 12.0, 0.0, 0.35));
    float rough = mix(mix(stuff.g, 0.75, snow), 0.05, max(pool, wet * (0.75 - 0.7 * soak)));
    bumped = normalize(mix(bumped, n, pool * 0.97));
    float seen = clamp(1.4 - vSurface.z * 0.09, 0.0, 1.0);
    float ripple = 0.0;
    if (pool * seen * uRain.y > 0.01) {
        vec2 rings = ring(vWorld.xz * 2.7, 0.0) + ring(vWorld.zx * 3.9 + 5.3, 2.0);
        bumped = normalize(bumped + vec3(rings.x, 0.0, rings.y) * 0.3 * pool * seen * uRain.y);
        ripple = (rings.x + rings.y) * pool * seen * uRain.y;
    }
    float drops = wet * (1.0 - soak) * (1.0 - pool) * seen;
    if (drops > 0.05) {
        vec2 drop = bead((abs(n.y) > 0.6 ? vWorld.xz : vec2(vWorld.x + vWorld.z, vWorld.y)) * 34.0);
        bumped = normalize(bumped + (right * drop.x + down * drop.y) * 0.55 * drops);
    }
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
    airy = mix(airy, 1.0, snow);
    shaded *= 1.0 - snow;
    sky *= airy * airy;
    // Light gets into snow. What comes out of its shade is blue.
    sky *= mix(vec3(1.0), vec3(0.86, 0.93, 1.04), snow);
    lit *= 1.0 - shaded;
    vec3 light = sky + sun * lit * (direct + through)"];

/// The sky in what is smooth: puddles, ice, metal and polished stone.
const MIRROR: [&str; 2] = ["    // Polished things have a negative value here", "    float glance = 1.0 - max(-dot(ray, bumped), 0.0);
    float back = (1.0 - rough) * (1.0 - rough) * (0.04 + 0.05 * pool + 0.88 * glance * glance * glance * glance * glance);
    vec3 thrown = ray - bumped * (2.0 * dot(ray, bumped));
    vec3 over = mix(uBounce * 0.7, uSkyLight * 1.1, clamp(thrown.y * 4.0 + 0.5, 0.0, 1.0)) * min(vSurface.x * vSurface.x, 1.0) * airy;
    // A puddle shows the slopes and walls around it, and above them the clouds.
    vec3 shown = vec3(0.0);
    if (pool > 0.01) {
        vec2 away = vWorld.xz + thrown.xz * (80.0 / max(thrown.y, 0.05));
        float cloud = texture2D(uVariation, fract(away * vec2(0.0024, 0.0032))).r;
        shown = uSkyLight * (0.85 + 0.9 * clamp((cloud - 0.35) * 2.0, 0.0, 1.0));
        float step = 0.45;
        for (int i = 0; i < 18; i++) {
            vec3 p = vWorld + thrown * step;
            float over_it = topmost(p.xz) - p.y;
            if (over_it > 0.05) {
                float mottled = 0.7 + 0.6 * texture2D(uVariation, fract(p.xz * 0.11 + p.y * 0.17)).r;
                shown = mix(shown, mix(uBounce, uSkyLight, 0.35) * vec3(0.20, 0.27, 0.13) * mottled, clamp(over_it * 6.0, 0.0, 1.0) * clamp((48.0 - step) * 0.1, 0.0, 1.0));
                break;
            }
            step *= 1.3;
        }
        shown *= min(vSurface.x, 1.0);
    }
    over = mix(over, shown, pool);
    color += over * back * (1.0 - snow) + uSkyLight * ripple * 0.16;
    color = mix(color, albedo * (over * 1.7 + sun * lit * gloss * 6.0 + vec3(1.0, 0.46, 0.15) * warm) + color * 0.25, stuff.a * (vSurface.y < -0.05 ? 0.0 : 1.0));
    // Polished things have a negative value here"];

/// The land with all this. `None` if its source has changed.
/// `stems` are the layers of the bark of an oak and of a spruce.
pub fn rich(layered: &str, stems: [usize; 2]) -> Option<String> {
    let [bark, scales] = stems.map(|layer| alloc::format!("{layer}.0"));
    [SAMPLER, DEPTH, SOAK, GLOSS, JOINTS, MIRROR].into_iter().chain(COLOURS).try_fold(String::from(layered), |text, [from, to]| {
        (text.matches(from).count() == 1).then(|| text.replace(from, &to.replace("DEPTH", "0.13").replace("BARK", &bark).replace("SCALES", &scales)))
    })
}
