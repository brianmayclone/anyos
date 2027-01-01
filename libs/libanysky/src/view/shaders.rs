//! The two views. The works show brass in warm light. The signal view keeps
//! only outlines and lets signs run down over them.
//!
//! Written for OpenGL ES 2.0 without loops and arrays, so the renderer
//! without a graphics card can run them too. The compiler of anyOS takes
//! functions it does not know for zero, `tools/anysky-host/tests/shaders.rs`
//! holds the list of those it has. `step` and `smoothstep` are not among them.

/// The compiler of anyOS knows no functions of our own either, so these are
/// put in as text. Reads one level of the page of surfaces into `$to`.
/// Very close by, a second and smaller copy of the surface, or fine grain on
/// what is laid or sewn, takes the place of the next level.
macro_rules! skin {
    ($to:literal, $level:literal, $cell:literal, $at:literal) => {
        concat!("    float ", $to, "k = pow(0.5, ", $level, ");
    vec2 ", $to, "f = ", $level, " <= 0.5 ? vec2(0.0, 0.0) : vec2(0.5, 1.0 - 2.0 * ", $to, "k);
    vec4 ", $to, " = texture2D(uSkin, ", $to, "f + (", $cell, " + 0.03125 + ", $at, " * 0.9375) * 0.25 * vec2(0.5 * ", $to, "k, ", $to, "k));
")
    };
}
/// 1 where the sun reaches this height, else 0.
macro_rules! open {
    ($to:literal, $x:literal, $y:literal) => {
        concat!("    vec4 ", $to, "s = texture2D(uShade, spot + vec2(", $x, ", ", $y, "));
    float ", $to, " = (", $to, "s.r + ", $to, "s.g * 0.0039216) * 16.0 - 1.6 <= y ? 1.0 : 0.0;
")
    };
}
/// Clouds of three sizes.
macro_rules! heap {
    ($to:literal, $at:literal) => {
        concat!("    ", $to, " = texture2D(uCloud, ", $at, ").r * 0.58 + texture2D(uCloud, (", $at, ") * 2.7 + 0.37).r * 0.28 + texture2D(uCloud, (", $at, ") * 8.3 + 0.11).r * 0.14;
")
    };
}

pub const SOLID: &[(&str, i32)] = &[("aPos", 3), ("aNormal", 3), ("aPaint", 4), ("aSkin", 4)];
pub const SPRITE: &[(&str, i32)] = &[("aPos", 3), ("aUv", 2), ("aColor", 4)];
pub const PLATE: &[(&str, i32)] = &[("aPos", 2), ("aUv", 2), ("aColor", 4)];

pub const SOLID_VS: &str = "attribute vec3 aPos;
attribute vec3 aNormal;
attribute vec4 aPaint;
uniform mat4 uView;
uniform vec4 uPlace;
uniform vec2 uTurn;
uniform float uRise;
varying vec3 vPos;
varying vec3 vNormal;
varying vec4 vPaint;
void main() {
    vec3 p = vec3(aPos.x * uTurn.x - aPos.z * uTurn.y, (aPos.y + aPos.x * uRise) * uPlace.w, aPos.x * uTurn.y + aPos.z * uTurn.x) + uPlace.xyz;
    vPos = p;
    vNormal = vec3(aNormal.x * uTurn.x - aNormal.z * uTurn.y, aNormal.y, aNormal.x * uTurn.y + aNormal.z * uTurn.x);
    vPaint = aPaint;
    gl_Position = uView * vec4(p, 1.0);
}
";

/// The works: every corner also carries its place on a surface of `skin`.
pub const WORKS_VS: &str = "attribute vec3 aPos;
attribute vec3 aNormal;
attribute vec4 aPaint;
attribute vec4 aSkin;
uniform mat4 uView;
uniform vec4 uPlace;
uniform vec2 uTurn;
uniform float uRise;
varying vec3 vPos;
varying vec3 vNormal;
varying vec3 vAcross;
varying vec4 vPaint;
varying vec3 vSkin;
void main() {
    vec3 p = vec3(aPos.x * uTurn.x - aPos.z * uTurn.y, (aPos.y + aPos.x * uRise) * uPlace.w, aPos.x * uTurn.y + aPos.z * uTurn.x) + uPlace.xyz;
    vec3 a = abs(aNormal.y) <= 0.99 ? normalize(vec3(aNormal.z, 0.0, 0.0 - aNormal.x)) : vec3(1.0, 0.0, 0.0);
    a = a * cos(aSkin.w) + cross(aNormal, a) * sin(aSkin.w);
    vPos = p;
    vNormal = vec3(aNormal.x * uTurn.x - aNormal.z * uTurn.y, aNormal.y, aNormal.x * uTurn.y + aNormal.z * uTurn.x);
    vAcross = vec3(a.x * uTurn.x - a.z * uTurn.y, a.y, a.x * uTurn.y + a.z * uTurn.x);
    vPaint = aPaint;
    vSkin = aSkin.xyz;
    gl_Position = uView * vec4(p, 1.0);
}
";

/// Light is counted as it is in nature and pressed into the range of the
/// screen at the end. uShade holds how high above each spot of the ground, as
/// the sun sees it, the highest thing stands, so everything can lie in shadow.
pub const WORKS_FS: &str = concat!("varying vec3 vPos;
varying vec3 vNormal;
varying vec3 vAcross;
varying vec4 vPaint;
varying vec3 vSkin;
uniform vec3 uEye;
uniform vec3 uSun;
uniform vec3 uSunColor;
uniform vec3 uSky;
uniform vec3 uFog;
uniform vec3 uTop;
uniform float uNight;
uniform float uDim;
uniform float uWet;
uniform float uFine;
uniform float uTime;
uniform sampler2D uShade;
uniform sampler2D uSkin;
uniform sampler2D uCloud;
uniform sampler2D uSigns;
uniform float uLie;
void main() {
    vec4 under = texture2D(uShade, vPos.xz * 0.015625);
    float above = vPos.y + 1.6 - under.a * 8.0;
    vec3 n = normalize(vNormal);
    vec3 look = vPos - uEye;
    float far = length(look);
    look = look / far;
    float kind = floor(vSkin.z + 0.5);
    float size = far * uFine / sqrt(max(0.0 - dot(n, look), 0.15));
    float level = clamp(size - 1.0, 0.0, 1.0) + clamp(size * 0.5 - 1.0, 0.0, 1.0) + clamp(size * 0.25 - 1.0, 0.0, 1.0) + clamp(size * 0.125 - 1.0, 0.0, 0.999);
    vec2 cell = vec2(kind - 4.0 * floor(kind * 0.25), floor(kind * 0.25));
    vec2 at = fract(vSkin.xy);
    float level0 = floor(level);
    float close = clamp(1.4 - size * 1.6, 0.0, 1.0);
    float level1 = close > 0.0 ? 0.0 : level0 + 1.0;
    float loose = (kind >= 10.5 && kind <= 12.5) || kind >= 14.5 ? 1.0 : 0.0;
    vec2 cell1 = cell * (close > 0.0 ? loose : 1.0);
    vec2 at1 = close > 0.0 ? fract(vec2(vSkin.x * 3.3 - vSkin.y * 1.7, vSkin.x * 1.7 + vSkin.y * 3.3)) : at;
", skin!("s0", "level0", "cell", "at"), skin!("s1", "level1", "cell1", "at1"), "    vec4 s = mix(s0, s1, close > 0.0 ? 0.0 : fract(level));
    s = vec4(s.rg + (s1.rg - 0.50196) * close * 0.6, s.b * (1.0 + (s1.b * 2.2 - 1.0) * close * 0.55), s.a);
    vec2 slope = (s.rg - 0.50196) * (kind >= 10.5 && kind <= 11.5 ? 1.2 : 2.4);
    vec3 across = normalize(vAcross - n * dot(vAcross, n));
    vec3 flat0 = n;
    n = normalize(n + across * slope.x + cross(n, across) * slope.y);

    float glass = vPaint.a >= 2.0 ? 1.0 : 0.0;
    float clear = vPaint.a >= 3.0 ? 1.0 : 0.0;
    float metal = vPaint.a <= 1.0 ? vPaint.a : 0.0;
    float old = s.a * (kind >= 1.0 ? 1.0 : 0.0);
    float broad = texture2D(uCloud, vPos.xz * 0.041 + vPos.y * 0.03).g;
    vec3 base = vPaint.rgb * vPaint.rgb * (s.b * 2.3) * (0.72 + broad * 0.56);
    float copper = (kind >= 2.5 && kind <= 3.5) || (kind >= 13.5 && kind <= 14.5) ? 1.0 : 0.0;
    vec3 crust = mix(vec3(0.105, 0.050, 0.026), vec3(0.085, 0.215, 0.180), copper) * (0.5 + s.b);
    float age = old * (0.45 + 0.55 * broad) * (metal >= 0.3 ? 1.0 : 0.0);
    base = mix(base * (1.0 - 0.40 * old * (1.0 - metal)), crust, age * 0.85);
    metal = metal * (1.0 - age * 0.8);
    float rough = mix(0.86, 0.24 + 0.30 * s.b, metal) + age * 0.2;
    float walls = 1.0 - abs(flat0.y);
    base = base * mix(1.0, 0.55 + 0.45 * clamp(above * 2.2, 0.0, 1.0), walls * (above >= 0.0 ? 1.0 - uLie : 0.0));
    float wet = uWet * clamp(flat0.y * 1.4, 0.15, 1.0);
    base = base * (1.0 - 0.42 * wet * (1.0 - metal));
    float pool = wet * clamp((broad - 0.42) * 5.0, 0.0, 1.0) * (flat0.y >= 0.9 ? 1.0 : 0.0) * (above <= 0.1 ? 1.0 : 0.0);
    rough = mix(rough, 0.30, wet * 0.65);
    rough = mix(rough, 0.10, max(glass, pool * 0.9));
    n = normalize(mix(n, flat0, max(pool * 0.85, glass)));
    base = mix(base, vec3(0.018, 0.022, 0.024), glass);

    vec3 lift = vPos + flat0 * 0.05;
    vec2 spot = (lift.xz - uSun.xz * (lift.y / uSun.y)) * 32.0 - 0.5;
    vec2 part = fract(spot);
    spot = (floor(spot) + 0.5) * 0.00048828;
    float y = lift.y + 0.03;
", open!("o0", "0.0", "0.0"), open!("o1", "0.00048828", "0.0"), open!("o2", "0.0", "0.00048828"), open!("o3", "0.00048828", "0.00048828"), "    float lit = mix(mix(o0, o1, part.x), mix(o2, o3, part.x), part.y);
    float near = mix(1.0, under.b, clamp(1.0 - above * 1.3, 0.0, 1.0) * (above >= -0.2 ? 1.0 : 0.0));

    float ndl = max(dot(n, uSun), 0.0) * lit * clamp(dot(flat0, uSun) * 6.0 + 0.6, 0.0, 1.0);
    float ndv = max(0.0 - dot(n, look), 0.03);
    vec3 h = normalize(uSun - look);
    float ndh = max(dot(n, h), 0.0);
    float ldh = max(dot(uSun, h), 0.1);
    float a2 = rough * rough * rough * rough;
    float d = ndh * ndh * (a2 - 1.0) + 1.0001;
    float spot2 = min(a2 / (d * d) / (4.0 * ldh * ldh * (rough + 0.5)), 24.0);
    vec3 shine = mix(vec3(0.04, 0.04, 0.04), base, metal) + vec3(0.12, 0.13, 0.13) * glass;
    float edge = 1.0 - ndv;
    edge = edge * edge * edge * edge * edge;

    vec3 r = look - n * (2.0 * dot(look, n));
    float sharp = 1.0 - rough;
    float veil = texture2D(uCloud, r.xz / (abs(r.y) + 0.4) * 0.16 + vPos.xz * 0.004).g;
    float high = clamp(r.y * (1.0 + sharp * 2.0) + 0.45, 0.0, 1.0);
    vec3 room = mix(uSky * vec3(0.16, 0.14, 0.11), mix(uFog * 3.2, uTop * 3.4, clamp(r.y * 1.3, 0.0, 1.0)) * mix(1.0, 0.10 + veil * veil * 2.6, sharp), high);
    vec3 dome = uSky * mix(vec3(0.34, 0.31, 0.26), vec3(1.0, 1.0, 1.0), n.y * 0.5 + 0.5);
    vec3 color = base * (1.0 - metal) * (dome * near + uSunColor * ndl);
    color = color + (shine * (1.0 - 0.5 * rough) + edge * sharp * 0.7) * room * near + shine * spot2 * uSunColor * ndl;

    vec3 light = vPaint.rgb * vPaint.rgb;
    float always = vPaint.a <= 2.0 ? clamp(vPaint.a - 1.0, 0.0, 1.0) : 0.0;
    color = color + light * always * (0.35 + always * 1.6) * (0.35 + 0.65 * ndv) * (0.9 + uNight * 0.6);
    color = color + light * glass * clamp(vPaint.a - 2.0, 0.0, 1.0) * (1.0 - clear) * uDim * (0.035 + 1.6 * uNight);
    float cover = mix(1.0, vPaint.a - 3.0, clear);
    color = color + light * clear * cover * (0.10 + 0.75 * ndv * ndv) * (0.55 + 0.45 * dome + uSunColor * 0.12);
    cover = clamp(cover + clear * (edge * 0.5 + spot2 * ndl * 0.05), 0.0, 1.0);
    float skinned = kind >= 13.5 && kind <= 14.5 ? 1.0 : 0.0;
    vec2 text = vec2(vSkin.x * 21.0, 0.0 - vSkin.y * 21.0);
    float luck = fract(sin(floor(text.x) * 12.9898) * 437.58);
    float trail = fract(text.y * 0.045 - uTime * (0.03 + luck * 0.05) + luck * 7.0);
    float mark = texture2D(uSigns, text * 0.0625).r * trail * trail * (luck >= 0.55 ? 1.0 : 0.0);
    color = color + vec3(0.05, 0.80, 0.30) * mark * skinned * (0.30 + 0.9 * uNight);

    float haze = clamp(far * 0.0066 - 0.22, 0.0, 1.0);
    color = mix(color, uFog, haze * haze);
    color = mix(vec3(0.94, 1.0, 1.0) * dot(color, vec3(0.30, 0.59, 0.11)), color, 0.86);
    color = color * (color * 2.51 + 0.03) / (color * (color * 2.43 + 0.59) + 0.14);
    gl_FragColor = vec4(pow(clamp(color, 0.0, 1.0), vec3(0.4545, 0.4545, 0.4545)), cover);
}
");

pub const SIGNAL_FS: &str = "varying vec3 vPos;
varying vec3 vNormal;
varying vec4 vPaint;
uniform vec3 uEye;
uniform vec4 uTint;
uniform float uTime;
uniform float uLie;
uniform sampler2D uSigns;
void main() {
    vec3 n = normalize(vNormal);
    vec3 look = vPos - uEye;
    float far = length(look);
    float rim = 1.0 - abs(dot(n, look) / far);
    float level = abs(n.y) >= 0.6 ? 1.0 : 0.0;
    vec2 uv = mix(vec2(vPos.x * n.z - vPos.z * n.x, -vPos.y), vPos.xz, level) * 3.0;
    float row = floor(uv.x);
    float luck = fract(sin(row * 12.9898) * 43758.547);
    float run = uTime * (0.6 + luck) * uTint.a;
    float mark = texture2D(uSigns, vec2(uv.x, uv.y - floor(run * 3.0)) * 0.0625).r;
    float trail = fract(uv.y * 0.07 - run * 0.21 + luck * 7.0);
    trail = trail * trail * trail;
    float quiet = 1.0 - 0.75 * level * uLie;
    // Lines of the same height run around the hills.
    float gap = abs(fract(vPos.y * 2.5) - 0.5);
    float ring = uLie * (1.0 - clamp(gap * 14.0, 0.0, 1.0)) * clamp((1.0 - n.y) * 30.0, 0.0, 1.0) * (vPos.y >= -1.6 ? 1.0 : 0.0);
    vec3 color = uTint.rgb * (0.035 + rim * rim * 0.30) + uTint.rgb * mark * (0.08 + trail * 1.3) * quiet * min(uTint.a, 1.0);
    color = color + vec3(0.7, 1.0, 0.8) * mark * clamp(trail * 14.3 - 13.3, 0.0, 1.0) * quiet * min(uTint.a, 1.0);
    color = color + vec3(0.05, 0.42, 0.18) * ring;
    gl_FragColor = vec4(color * clamp(1.43 - far * 0.0071, 0.0, 1.0), 1.0);
}
";

pub const SKY_VS: &str = "attribute vec2 aPos;
attribute vec2 aUv;
attribute vec4 aColor;
varying vec2 vUv;
varying vec4 vColor;
void main() {
    vUv = aUv;
    vColor = aColor;
    gl_Position = vec4(aPos, 0.9999, 1.0);
}
";
/// The whole background: aUv is unused, vColor holds the ray through the pixel.
/// Above two sheets of storm clouds, below a sea of heaps seen with some depth.
pub const SKY_FS: &str = concat!("varying vec2 vUv;
varying vec4 vColor;
uniform vec3 uTop;
uniform vec3 uFog;
uniform vec3 uSun;
uniform vec3 uSunColor;
uniform vec3 uEye;
uniform float uTime;
uniform float uSignal;
uniform sampler2D uCloud;
void main() {
    vec3 ray = normalize(vColor.xyz);
    float glow = max(dot(ray, uSun), 0.0);
    vec2 wind = vec2(uTime * 0.0006, uTime * 0.0002);

    vec2 up = ray.xz / (max(ray.y, 0.0) + 0.16) * 0.085 + wind;
    float veil = texture2D(uCloud, up * 0.7).g;
", heap!("float dark", "up + veil * 0.06"), "", heap!("float dark2", "up + veil * 0.06 + uSun.xz * 0.012"), "    float gap = clamp(1.65 - dark * 1.5 - veil * 0.8, 0.0, 1.0);
    vec3 over = uFog * (0.12 + 1.15 * dark) * mix(0.65, 1.25, veil) + uSunColor * (dark - dark2) * 0.30;
    over = mix(over, uTop * 0.8 + uFog * 0.9 + uSunColor * 0.10, gap * 0.75);
    over = over + uSunColor * (glow * glow * glow * glow * 0.05 + pow(glow, 40.0) * 0.22);
    over = mix(uFog, over, clamp(ray.y * 9.0, 0.0, 1.0));

    float down = max(0.0 - ray.y, 0.012);
    vec2 slide = ray.xz / down;
    vec2 at = (uEye.xz + slide * (uEye.y + 26.0)) * 0.0040 + wind;
    vec2 deep = slide * 0.0040;
", heap!("float h", "at"), "    at = at + deep * (1.0 - h) * 4.0 * clamp(down * 2.5, 0.0, 1.0);
", heap!("h", "at"), "    at = at + deep * (1.0 - h) * 2.0 * clamp(down * 2.5, 0.0, 1.0);
", heap!("h", "at"), "", heap!("float side", "at + uSun.xz * 0.013"), "    float body = clamp(h * 1.9 - 0.45, 0.0, 1.0);
    vec3 under = mix(uTop * 0.35 + uFog * 0.40, uFog * 1.0, body * body * (3.0 - 2.0 * body));
    under = under + uSunColor * clamp((h - side) * 1.6, -0.06, 0.5) * (0.25 + body) * 0.55 + uSunColor * body * body * 0.06;
    under = mix(uFog, under, clamp(down * 3.2 - 0.35, 0.0, 1.0));

    vec3 color = max(ray.y >= 0.0 ? over : under, 0.0);
    color = color * (color * 2.51 + 0.03) / (color * (color * 2.43 + 0.59) + 0.14);
    color = pow(clamp(color, 0.0, 1.0), vec3(0.4545, 0.4545, 0.4545));
    vec3 quiet = vec3(0.0, 0.012, 0.008) + vec3(0.0, 0.05, 0.025) * clamp(h * 5.0 - 2.75, 0.0, 1.0) * clamp(down * 10.0 - 0.2, 0.0, 1.0);
    gl_FragColor = vec4(mix(color, quiet, uSignal), 1.0);
}
");

pub const SPRITE_VS: &str = "attribute vec3 aPos;
attribute vec2 aUv;
attribute vec4 aColor;
uniform mat4 uView;
varying vec2 vUv;
varying vec4 vColor;
void main() {
    vUv = aUv;
    vColor = aColor;
    gl_Position = uView * vec4(aPos, 1.0);
}
";
pub const PLATE_VS: &str = "attribute vec2 aPos;
attribute vec2 aUv;
attribute vec4 aColor;
varying vec2 vUv;
varying vec4 vColor;
void main() {
    vUv = aUv;
    vColor = aColor;
    gl_Position = vec4(aPos, 0.0, 1.0);
}
";
/// Letters, signs, smoke and light: a mask times a colour.
pub const MASK_FS: &str = "varying vec2 vUv;
varying vec4 vColor;
uniform sampler2D uMask;
void main() {
    gl_FragColor = vec4(vColor.rgb, vColor.a * texture2D(uMask, vUv).r);
}
";
/// Smoke and mist: red of the picture covers, green is its light.
pub const PUFF_FS: &str = "varying vec2 vUv;
varying vec4 vColor;
uniform sampler2D uMask;
void main() {
    vec4 s = texture2D(uMask, vUv);
    gl_FragColor = vec4(vColor.rgb * (0.45 + s.g * 0.85), vColor.a * s.r);
}
";
/// Pictures with colours of their own.
pub const PICTURE_FS: &str = "varying vec2 vUv;
varying vec4 vColor;
uniform sampler2D uMask;
void main() {
    vec4 c = texture2D(uMask, vUv);
    gl_FragColor = vec4(c.rgb * vColor.rgb, c.a * vColor.a);
}
";

/// The works for computers without a graphics card: light at the corners only.
pub const PLAIN_VS: &str = "attribute vec3 aPos;
attribute vec3 aNormal;
attribute vec4 aPaint;
uniform mat4 uView;
uniform vec4 uPlace;
uniform vec2 uTurn;
uniform float uRise;
uniform vec3 uSun;
uniform vec3 uSunColor;
uniform vec3 uSky;
uniform float uNight;
uniform float uDim;
uniform float uLie;
uniform float uFoot;
varying vec3 vBase;
varying vec3 vSun;
varying vec3 vUv;
void main() {
    vec3 p = vec3(aPos.x * uTurn.x - aPos.z * uTurn.y, (aPos.y + aPos.x * uRise) * uPlace.w, aPos.x * uTurn.y + aPos.z * uTurn.x) + uPlace.xyz;
    vec3 n = vec3(aNormal.x * uTurn.x - aNormal.z * uTurn.y, aNormal.y, aNormal.x * uTurn.y + aNormal.z * uTurn.x);
    float glow = aPaint.a <= 1.0 ? 0.0 : (aPaint.a <= 2.0 ? aPaint.a - 1.0 : (aPaint.a - 2.0) * uNight * uDim);
    vBase = aPaint.rgb * mix(uSky * (0.675 + 0.325 * n.y), vec3(1.25, 1.25, 1.25), glow);
    vSun = aPaint.rgb * uSunColor * (max(dot(n, uSun), 0.0) * (1.0 - glow));
    vUv = vec3(p.x * 0.015625, p.z * 0.015625, max(uLie, uFoot * clamp(1.0 - (p.y - uPlace.y) * 1.6, 0.0, 1.0)));
    gl_Position = uView * vec4(p, 1.0);
}
";
pub const PLAIN_FS: &str = "varying vec3 vBase;
varying vec3 vSun;
varying vec3 vUv;
uniform sampler2D uShade;
void main() {
    vec4 shade = texture2D(uShade, vUv.xy);
    gl_FragColor = vec4(vBase * mix(1.0, shade.g, vUv.z) + vSun * mix(1.0, shade.r, vUv.z), 1.0);
}
";
/// Its sky: colours at the corners of a grid, alpha says how much is cloud.
pub const HAZE_FS: &str = "varying vec2 vUv;
varying vec4 vColor;
uniform sampler2D uCloud;
void main() {
    float cloud = texture2D(uCloud, vUv).r;
    gl_FragColor = vec4(vColor.rgb * (1.0 + (cloud * 1.5 - 0.95) * vColor.a), 1.0);
}
";

/// Light times a picture. The renderer of anyOS without a graphics card knows
/// this one by the names of its varyings and draws it many times faster than
/// any other, so ground, buildings and clouds are all made to fit it.
pub const SWIFT_FS: &str = "varying vec3 vLighting;
varying vec2 vTexCoord;
uniform sampler2D uPicture;
void main() {
    gl_FragColor = vec4(vLighting * texture2D(uPicture, vTexCoord).rgb, 1.0);
}
";
/// Only what lies on the ground (`uLie`) takes its shadows from the picture,
/// everything else gets darker towards its foot.
pub const SWIFT_VS: &str = "attribute vec3 aPos;
attribute vec3 aNormal;
attribute vec4 aPaint;
uniform mat4 uView;
uniform vec4 uPlace;
uniform vec2 uTurn;
uniform float uRise;
uniform vec3 uSun;
uniform vec3 uSunColor;
uniform vec3 uSky;
uniform float uNight;
uniform float uDim;
uniform float uLie;
uniform float uFoot;
varying vec3 vLighting;
varying vec2 vTexCoord;
void main() {
    vec3 p = vec3(aPos.x * uTurn.x - aPos.z * uTurn.y, (aPos.y + aPos.x * uRise) * uPlace.w, aPos.x * uTurn.y + aPos.z * uTurn.x) + uPlace.xyz;
    vec3 n = vec3(aNormal.x * uTurn.x - aNormal.z * uTurn.y, aNormal.y, aNormal.x * uTurn.y + aNormal.z * uTurn.x);
    float glow = aPaint.a <= 1.0 ? 0.0 : (aPaint.a <= 2.0 ? aPaint.a - 1.0 : (aPaint.a - 2.0) * uNight * uDim);
    float foot = mix(clamp(0.62 + (p.y - uPlace.y) * 0.9, 0.0, 1.0), 1.0, max(max(uLie, 1.0 - uFoot), glow));
    vec3 light = uSky * (0.675 + 0.325 * n.y) + uSunColor * max(dot(n, uSun), 0.0);
    vLighting = aPaint.rgb * mix(light, vec3(1.25, 1.25, 1.25), glow) * foot;
    vTexCoord = uLie * vec2(clamp(p.x * 0.015625, 0.0, 0.999), clamp(p.z * 0.015625, 0.0, 0.999));
    gl_Position = uView * vec4(p, 1.0);
}
";
pub const SWIFT_SKY_VS: &str = "attribute vec2 aPos;
attribute vec2 aUv;
attribute vec4 aColor;
varying vec3 vLighting;
varying vec2 vTexCoord;
void main() {
    vLighting = aColor.rgb;
    vTexCoord = aUv;
    gl_Position = vec4(aPos, 0.9999, 1.0);
}
";

pub use super::reader_light::FRAGMENT as READER_FS;

macro_rules! reader_projection {
    () => {"    float w = 1.0 - p.z / 1600.0;
    gl_Position = vec4(p.xy * uLens.xy + uLens.zw * w, -p.z * 0.0008, w);
}
"};
}
pub const READER_VS:&str=concat!("attribute vec3 aPos;
attribute vec3 aNormal;
attribute vec4 aPaint;
uniform mat4 uModel;
uniform vec4 uLens;
varying vec3 vNormal;
varying vec3 vPoint;
varying vec3 vTool;
varying vec4 vPaint;
void main() {
    vec3 p = (uModel * vec4(aPos, 1.0)).xyz;
    vNormal = (uModel * vec4(aNormal, 0.0)).xyz;
    vPoint = p;
    vTool = aPos;
    vPaint = aPaint;
",reader_projection!());

pub const PRINT_VS:&str=concat!("attribute vec2 aPos;
attribute vec2 aUv;
attribute vec4 aColor;
uniform mat4 uModel;
uniform vec4 uLens;
uniform vec2 uSheet;
varying vec2 vUv;
varying vec4 vColor;
void main() {
    vec3 p = (uModel * vec4((aPos - uLens.zw) * uSheet, 0.2, 1.0)).xyz;
    vUv = aUv;
    vColor = aColor;
",reader_projection!());
