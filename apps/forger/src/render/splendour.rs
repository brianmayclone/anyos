//! Light for strong cards: the sun in leaves and dust, shadows of the clouds
//! that stand in the sky, small shadows right below things, and air that
//! trembles over hot sand. Each can be switched off, and a card that does not
//! keep up gets less of it by itself. anyOS, browsers and processors leave all
//! of it out, their shaders do not even contain it.

use alloc::string::String;

pub const SHAFTS: u32 = 1;
pub const CLOUDS: u32 = 2;
pub const CONTACT: u32 = 4;
pub const HEAT: u32 = 8;
pub const BLOWN: u32 = 16;
pub const SHEER: u32 = 32;
pub const DEEP: u32 = 64;
pub const FLOOR: u32 = 128;
pub const LAYERS: u32 = 256;
pub const CLEAR: u32 = 512;

/// What the settings show: a bit, its name and what it does.
pub const ALL: [(u32, &str, &str); 10] = [
    (SHAFTS, "Sunbeams", "Light falls through leaves, windows and dust"),
    (CLOUDS, "Clouds with depth", "They tower in the sky and cast shadows on the land"),
    (CONTACT, "Fine shadows", "Dark right below things, soft further away"),
    (HEAT, "Hot air", "Trembles over sand in the sun"),
    (BLOWN, "Carried by the wind", "Leaves, sand, embers and dust in the light"),
    (SHEER, "Glowing leaves", "The sun shines through them from behind"),
    (DEEP, "Deep colours", "Dark shade and clear light instead of haze"),
    (FLOOR, "Forest floor", "Fallen leaves, ferns and high grass"),
    (LAYERS, "Blue distance", "Hills behind one another get paler and bluer"),
    (CLEAR, "Clear water", "Dark where it is deep, a mirror further away"),
];

/// Pictures per second below which there is less of it, and how long.
const SLOW: f32 = 50.0;
const PATIENCE: u8 = 6;

/// What is wished, and how much of it this card gets.
#[derive(Clone, Copy, Default)]
pub struct Splendour {
    wished: u32,
    step: u8,
    seconds: u8,
    /// For films, which are drawn slower than they are shown.
    pub held: bool,
}

impl Splendour {
    pub fn wish(&mut self, off: u32) {
        let wished = !off;
        if self.wished != wished {
            *self = Self { wished, held: self.held, ..Self::default() };
        }
    }

    pub fn second(&mut self, fps: f32) {
        if self.held {
            return;
        }
        self.seconds = if fps < SLOW { self.seconds + 1 } else { self.seconds.saturating_sub(2) };
        if self.seconds >= PATIENCE {
            (self.seconds, self.step) = (0, (self.step + 1).min(2));
        }
    }

    pub fn has(&self, what: u32) -> bool {
        // The others cost next to nothing.
        self.wished & what != 0 && (self.step < 2 || what & (CLOUDS | HEAT | SHEER | DEEP | FLOOR | LAYERS | CLEAR) != 0)
    }

    /// Whether the card still gets what costs much.
    pub fn fine(&self) -> bool {
        self.step < 2
    }

    /// Looks along a ray, half as many where it is tight.
    pub fn looks(&self) -> f32 {
        if self.step == 0 { 28.0 } else { 14.0 }
    }
}

/// How much sun the clouds let through to a place. They lie in the plane the
/// sky draws them in, see `atmosphere!`. `uDrift` has their place, from which
/// density on they count, and how dark their shadow is.
const CLOUDY: &str = "uniform vec3 uDrift;
float cloudy(vec3 place) {
    vec2 above = place.xz + uSunDir.xz * ((152.0 - place.y) / max(uSunDir.y, 0.12));
    float dense = texture2D(uVariation, fract(above * vec2(0.0024, 0.0032) + vec2(uDrift.x, 0.0))).r;
    return 1.0 - uDrift.z * clamp((dense - uDrift.y) * 3.0 + 0.1, 0.0, 1.0);
}
void main() {";

/// A shader of something that stands in the sun, with shadows of clouds.
/// It stays as it is where its source has changed.
pub fn below_clouds(source: &str) -> String {
    let main = "void main() {";
    let fits = source.matches(main).count() == 1 && source.contains("uSunLight") && source.contains("uniform vec3 uSunDir;");
    if !fits {
        return source.into();
    }
    let sampler = if source.contains("uniform sampler2D uVariation;") { "" } else { "uniform sampler2D uVariation;\n" };
    let (head, body) = source.split_once(main).unwrap();
    // One look per point, whoever asks for the sun gets what is left of it.
    alloc::format!("{head}{sampler}{CLOUDY}\n    vec3 sunlight = uSunLight * cloudy(vWorld);{}", body.replace("uSunLight", "sunlight"))
}

/// Leaves and needles with the sun behind them, in the green of light that
/// has gone through.
pub fn sheer(sprays: &str) -> String {
    sprays.replace("uniform vec2 uGround;", "uniform vec2 uGround;\nuniform float uSheer;").replace(
        "    vec3 bumped = n;",
        "    float through = uSheer * leaf * sunlit * back * back * (0.25 + 0.75 * clamp(0.3 - dot(n, uSunDir), 0.0, 1.0));
    rgb += pigment * vSurface.x * vec3(1.25, 1.12, 0.30) * uSunLight * through * 1.5;
    vec3 bumped = n;",
    )
}

/// Shadows of the land are sharp where they begin and get softer the further
/// away the thing is that casts them, as the sun is a disc and no point.
pub fn soft_edges(land: &str) -> String {
    let turn = "        vec2 turn = vec2(cos(angle), sin(angle)) * uShadowTexelSize;\n";
    let wide = "        float penumbra = 1.0;
        if (uSoft > 0.0) {
            vec2 seek = turn * 5.0;
            vec2 aside = vec2(-seek.y, seek.x);
            vec4 over = vec4(texture2D(uShadowMap, vShadow.xy + seek).r, texture2D(uShadowMap, vShadow.xy - seek).r, texture2D(uShadowMap, vShadow.xy + aside * 0.5).r, texture2D(uShadowMap, vShadow.xy - aside * 0.5).r);
            vec4 hides = step(over, vec4(depth - 6.0 * uShadowTexelSize.x));
            float many = dot(hides, vec4(1.0));
            if (many > 0.5) penumbra = clamp((depth - dot(over, hides) / many) * uSoft / uShadowTexelSize.x, 1.0, 5.0);
            turn *= penumbra;
            depth -= uShadowTexelSize.x * 0.8 * (penumbra - 1.0) / max(abs(facing), 0.3);
        }
";
    land.replace("uniform sampler2D uShadowMap;", "uniform sampler2D uShadowMap;\nuniform float uSoft;").replace(turn, &alloc::format!("{turn}{wide}"))
}

/// Shadow right below things, where the map of the sun is too coarse: walk a
/// short way to the sun and see whether something stands in between.
const SMALL: [&str; 3] = ["uniform vec2 uPoint;", "uniform vec2 uPoint;\nuniform vec4 uToSun;", "    vec3 up = dot(normal, here) > 0.0 ? -normal : normal;
    float beneath = 0.0;
    float closely = uToSun.w * clamp(2.0 - z * 0.08, 0.0, 1.0);
    if (closely > 0.01 && raw < 0.99999 && dot(up, uToSun.xyz) > 0.04) {
        float reach3 = 0.16 + 0.035 * z;
        float jitter = fract(52.982 * fract(dot(floor(vUv / uTexel), vec2(0.06711, 0.00584))));
        vec3 from = here + up * (0.006 + 0.0022 * z);
        for (int i = 0; i < 12; i++) {
            float k = (float(i) + jitter) / 12.0;
            vec3 p = from + uToSun.xyz * reach3 * k;
            vec2 at3 = p.xy / (p.z * uLens.xy) + 0.5;
            float front = p.z - uLens.z / (uLens.w - texture2D(uDepth, at3).r);
            if (front > 0.003 + 0.001 * z && front < 0.10 + 0.02 * z) beneath = max(beneath, 1.0 - k * k);
        }
    }
    open *= 1.0 - 0.62 * closely * beneath;
    gl_FragColor ="];

pub fn small_shadows(occlusion: &str) -> String {
    let [from, to, end] = SMALL;
    occlusion.replace(from, to).replace("    gl_FragColor =", end)
}

/// Shade gets dark and colours get clear, where the curve alone leaves a pale
/// veil over the picture. Less of the glow around bright things lies over it.
pub fn deep_colours(picture: &str) -> String {
    picture
        .replace("uniform float uClock;", "uniform float uClock;\nuniform float uDeep;")
        .replace("* 0.35 + texture2D(uWide, vUv).rgb * 0.45;", "* (0.35 - 0.08 * uDeep) + texture2D(uWide, vUv).rgb * (0.45 - 0.25 * uDeep);")
        .replace("    float grey = dot(color, vec3(0.299, 0.587, 0.114));", "    color = mix(color, color * color * (3.0 - 2.0 * color), 0.55 * uDeep);
    // Painted green is louder than any meadow.
    color += vec3(0.24, -0.20, 0.06) * max(color.g - max(color.r, color.b), 0.0) * uDeep;
    float grey = dot(color, vec3(0.299, 0.587, 0.114));")
}

/// Far things tremble over hot ground.
pub fn hot_air(picture: &str) -> String {
    let tremble = "    vec2 look = vUv + swing * min(bend, 0.25) * 0.022;
    float remote = uLens.x / (uLens.y - behind);
    float hot = uHot.x * clamp((remote - 12.0) * 0.035, 0.0, 1.0) * clamp(1.0 - abs(vUv.y - uHot.y) * 3.2, 0.0, 1.0);
    look += vec2(sin(vUv.y * 210.0 + uClock * 6.0) + sin(vUv.y * 330.0 - uClock * 9.0 + vUv.x * 35.0), 1.7 * sin(vUv.x * 90.0 + vUv.y * 60.0 + uClock * 8.0)) * 0.0011 * hot;";
    picture
        .replace("uniform float uClock;", "uniform float uClock;\nuniform vec2 uHot;")
        .replace("    vec2 look = vUv + swing * min(bend, 0.25) * 0.022;", tremble)
}

/// How much of the sun hangs in the air between the eye and what it sees:
/// dust and moisture shine where the sun gets to them. Takes the place of
/// `FS_RAYS`, which only knows what is on the picture.
pub const FS_SHAFTS: &str = "varying vec2 vUv;
uniform sampler2D uDepth;
uniform sampler2D uVariation;
uniform sampler2D uShadowMap;
uniform mat4 uLightMVP;
uniform vec4 uLens;
uniform vec2 uTexel;
uniform vec3 uRight;
uniform vec3 uUp;
uniform vec3 uForward;
uniform vec3 uEye;
uniform vec3 uSunDir;
uniform vec4 uDust;
uniform vec4 uLooks;
uniform vec3 uDrift;
void main() {
    vec3 ray = uForward + uRight * ((vUv.x - 0.5) * uLens.x) - uUp * ((vUv.y - 0.5) * uLens.y);
    float z = min(uLens.z / (uLens.w - texture2D(uDepth, vUv).r), uDust.z);
    float grain = fract(52.982 * fract(dot(floor(vUv / uTexel) + uLooks.y * 5.588, vec2(0.06711, 0.00584))));
    // The map is flat, so the way through it is a straight line as well.
    vec3 from = (uLightMVP * vec4(uEye, 1.0)).xyz;
    vec3 way = (uLightMVP * vec4(ray, 0.0)).xyz;
    vec2 above = uEye.xz + uSunDir.xz * ((152.0 - uEye.y) / max(uSunDir.y, 0.12));
    vec2 drift = ray.xz - uSunDir.xz * (ray.y / max(uSunDir.y, 0.12));
    float sum = 0.0;
    float all = 0.0;
    int count = int(uLooks.x);
    for (int i = 0; i < 28; i++) {
        if (i >= count) break;
        // Closer together near the eye, where beams are seen best.
        float a = (float(i) + grain) / uLooks.x;
        float t = z * a * a;
        float wide = z * 2.0 * a / uLooks.x;
        vec3 at = from + way * t;
        vec3 spot = vec3(at.x * 0.5 + 0.5, 0.5 - at.y * 0.5, at.z * 0.5 + 0.5);
        vec2 rim = abs(spot.xy - 0.5);
        float inside = step(max(rim.x, rim.y), 0.499);
        float free = mix(1.0, step(spot.z - 0.0008, texture2D(uShadowMap, spot.xy).r), inside);
        float dense = texture2D(uVariation, fract((above + drift * t) * vec2(0.0024, 0.0032) + vec2(uDrift.x, 0.0))).r;
        free *= 1.0 - uDrift.z * clamp((dense - uDrift.y) * 3.0 + 0.1, 0.0, 1.0);
        float high = uEye.y + ray.y * t;
        float dust = uDust.x * (0.35 + 0.65 * clamp((uDust.y - high) * 0.045 + 1.0, 0.0, 1.0));
        dust *= wide * (1.0 - 0.7 * t / uDust.z);
        sum += free * dust;
        all += dust;
    }
    float toward = dot(normalize(ray), uSunDir);
    // Air that is bright everywhere is no beam, the haze of the land has it
    // already. Only next to shade does it stand out.
    float shade = clamp((1.0 - sum / max(all, 0.00001)) * 2.6, 0.0, 1.0);
    sum *= mix(0.08 + 0.30 * pow(max(toward, 0.0), 6.0), 5.5, shade);
    // Fine dust throws most of the light on in its old direction.
    float halo = 0.18 + 0.55 / pow(max(1.45 - 1.2 * toward, 0.05), 1.5);
    float seen = 1.0 - exp(-sum * halo);
    gl_FragColor = vec4(vec3(seen * uDust.w), 1.0);
}
";
