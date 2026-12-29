//! The two views. The works show brass in warm light. The signal view keeps
//! only outlines and lets signs run down over them.
//!
//! Written for OpenGL ES 2.0 without loops and arrays, so the renderer
//! without a graphics card can run them too. The compiler of anyOS takes
//! functions it does not know for zero, `tools/anysky-host/tests/shaders.rs`
//! holds the list of those it has. `step` and `smoothstep` are not among them.

pub const SOLID: &[(&str, i32)] = &[("aPos", 3), ("aNormal", 3), ("aPaint", 4)];
pub const SPRITE: &[(&str, i32)] = &[("aPos", 3), ("aUv", 2), ("aColor", 4)];
pub const PLATE: &[(&str, i32)] = &[("aPos", 2), ("aUv", 2), ("aColor", 4)];

pub const SOLID_VS: &str = "attribute vec3 aPos;
attribute vec3 aNormal;
attribute vec4 aPaint;
uniform mat4 uView;
uniform vec4 uPlace;
uniform vec2 uTurn;
varying vec3 vPos;
varying vec3 vNormal;
varying vec4 vPaint;
void main() {
    vec3 p = vec3(aPos.x * uTurn.x - aPos.z * uTurn.y, aPos.y * uPlace.w, aPos.x * uTurn.y + aPos.z * uTurn.x) + uPlace.xyz;
    vPos = p;
    vNormal = vec3(aNormal.x * uTurn.x - aNormal.z * uTurn.y, aNormal.y, aNormal.x * uTurn.y + aNormal.z * uTurn.x);
    vPaint = aPaint;
    gl_Position = uView * vec4(p, 1.0);
}
";

pub const WORKS_FS: &str = "varying vec3 vPos;
varying vec3 vNormal;
varying vec4 vPaint;
uniform vec3 uEye;
uniform vec3 uSun;
uniform vec3 uSunColor;
uniform vec3 uSky;
uniform vec3 uFog;
uniform float uNight;
uniform float uDim;
uniform sampler2D uShade;
void main() {
    vec3 n = normalize(vNormal);
    vec3 look = vPos - uEye;
    float far = length(look);
    look = look / far;
    float sun = max(dot(n, uSun), 0.0);
    float up = n.y * 0.5 + 0.5;
    float near = clamp(1.0 - vPos.y * 1.6, 0.0, 1.0) * (vPos.y >= -0.04 ? 1.0 : 0.0);
    vec4 shade = texture2D(uShade, vPos.xz * 0.015625);
    sun = sun * mix(1.0, shade.r, near);
    vec3 light = uSky * (0.35 + 0.65 * up) * mix(1.0, shade.g, near) + uSunColor * sun;
    float metal = clamp(vPaint.a, 0.0, 1.0);
    vec3 r = look - n * (2.0 * dot(look, n));
    float high = clamp(r.y + 0.25, 0.0, 1.0);
    float bright = high * high * (3.0 - 2.0 * high) * 0.75 + clamp(0.857 - abs(r.y) * 7.14, 0.0, 1.0) * 0.35;
    float spark = pow(max(dot(r, uSun), 0.0), 20.0);
    vec3 dull = vPaint.rgb * light;
    vec3 shine = vPaint.rgb * (light * 0.45 + (uSky + uSunColor * 0.35) * bright) + uSunColor * spark * 0.8 * (vPaint.rgb + 0.2);
    vec3 color = mix(dull, shine, vPaint.a <= 1.0 ? metal : 0.0);
    float always = vPaint.a <= 2.0 ? clamp(vPaint.a - 1.0, 0.0, 1.0) : 0.0;
    float lamps = clamp(vPaint.a - 2.0, 0.0, 1.0) * uNight * uDim;
    color = mix(color, vPaint.rgb * 1.25, max(always, lamps));
    color = mix(color, uFog, clamp(far * 0.0053 - 0.37, 0.0, 1.0));
    gl_FragColor = vec4(color, 1.0);
}
";

pub const SIGNAL_FS: &str = "varying vec3 vPos;
varying vec3 vNormal;
varying vec4 vPaint;
uniform vec3 uEye;
uniform vec4 uTint;
uniform float uTime;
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
    float quiet = vPos.y <= 0.12 ? 1.0 - 0.75 * level : 1.0;
    vec3 color = uTint.rgb * (0.035 + rim * rim * 0.30) + uTint.rgb * mark * (0.08 + trail * 1.3) * quiet * min(uTint.a, 1.0);
    color = color + vec3(0.7, 1.0, 0.8) * mark * clamp(trail * 14.3 - 13.3, 0.0, 1.0) * quiet * min(uTint.a, 1.0);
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
pub const SKY_FS: &str = "varying vec2 vUv;
varying vec4 vColor;
uniform vec3 uTop;
uniform vec3 uFog;
uniform vec3 uSun;
uniform vec3 uSunColor;
uniform vec3 uEye;
uniform float uTime;
uniform float uNight;
uniform float uSignal;
uniform sampler2D uCloud;
void main() {
    vec3 ray = normalize(vColor.xyz);
    float glow = max(dot(ray, uSun), 0.0);
    vec3 color = mix(uFog, uTop, clamp(ray.y * 1.8, 0.0, 1.0)) + uSunColor * (pow(glow, 8.0) * 0.12 + pow(glow, 220.0) * 0.9);
    float down = max(-ray.y, 0.015);
    vec2 at = uEye.xz + ray.xz * ((uEye.y + 30.0) / down);
    float a = texture2D(uCloud, at * 0.0045 + vec2(uTime * 0.0012, 0.0)).r;
    float b = texture2D(uCloud, at * 0.0163 - vec2(uTime * 0.0021, uTime * 0.0008)).r;
    float cloud = a * 0.68 + b * 0.32;
    float side = texture2D(uCloud, at * 0.0045 + vec2(uTime * 0.0012 + 0.012, 0.012)).r;
    vec3 deep = uFog * 0.50;
    float heap = clamp(cloud * 2.38 - 0.714, 0.0, 1.0);
    heap = heap * heap * (3.0 - 2.0 * heap);
    vec3 lit = mix(deep, uFog * 1.02 + uSunColor * 0.12, heap) + uSunColor * (a - side) * 0.7;
    float sea = clamp(ray.y * -10.0, 0.0, 1.0);
    color = mix(color, lit, sea);
    vec3 dark = vec3(0.0, 0.012, 0.008) + vec3(0.0, 0.05, 0.025) * clamp(cloud * 5.0 - 2.75, 0.0, 1.0) * sea;
    gl_FragColor = vec4(mix(color, dark, uSignal), 1.0);
}
";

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
uniform vec3 uSun;
uniform vec3 uSunColor;
uniform vec3 uSky;
uniform float uNight;
uniform float uDim;
varying vec3 vBase;
varying vec3 vSun;
varying vec3 vUv;
void main() {
    vec3 p = vec3(aPos.x * uTurn.x - aPos.z * uTurn.y, aPos.y * uPlace.w, aPos.x * uTurn.y + aPos.z * uTurn.x) + uPlace.xyz;
    vec3 n = vec3(aNormal.x * uTurn.x - aNormal.z * uTurn.y, aNormal.y, aNormal.x * uTurn.y + aNormal.z * uTurn.x);
    float glow = aPaint.a <= 1.0 ? 0.0 : (aPaint.a <= 2.0 ? aPaint.a - 1.0 : (aPaint.a - 2.0) * uNight * uDim);
    vBase = aPaint.rgb * mix(uSky * (0.675 + 0.325 * n.y), vec3(1.25, 1.25, 1.25), glow);
    vSun = aPaint.rgb * uSunColor * (max(dot(n, uSun), 0.0) * (1.0 - glow));
    vUv = vec3(p.x * 0.015625, p.z * 0.015625, p.y >= -0.04 ? clamp(1.0 - p.y * 1.6, 0.0, 1.0) : 0.0);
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
