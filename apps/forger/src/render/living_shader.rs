//! Light on whatever lives. No loops and no derivatives, the compiler of
//! anyOS has neither.

use super::gpu_shaders::lamp;

pub const VS_LIVING: &str = "attribute vec3 aPosition;
attribute float aLight;
attribute vec3 aNormal;
attribute vec4 aGrain;
attribute vec3 aTone;
attribute vec2 aWay;
uniform mat4 uMVP;
uniform mat4 uLightMVP;
uniform float uShell;
uniform vec3 uSway;
uniform float uWet;
varying vec3 vWorld;
varying vec3 vNormal;
varying vec4 vGrain;
varying vec4 vTone;
varying vec2 vWay;
varying vec3 vShadow;
void main() {
    // Sheets of hair lie over the skin, each a little further along the
    // strands. Tips give way to the wind.
    float long = fract(aGrain.w) * 0.2 * (1.0 - 0.6 * clamp(uWet, 0.0, 1.0));
    float tip = uShell * uShell;
    vec3 blown = vec3(uSway.x, -0.35, uSway.y) * (0.5 + 0.3 * sin(uSway.z + dot(aPosition, vec3(5.0, 3.0, 4.0))));
    vec4 world = vec4(aPosition + (aNormal * uShell + aGrain.xyz * tip * 1.3 + blown * tip) * long, 1.0);
    gl_Position = uMVP * world;
    if (uShell > 0.0 && long < 0.0005) gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    vWorld = world.xyz;
    vNormal = aNormal;
    vGrain = aGrain;
    vTone = vec4(aTone, aLight);
    vWay = aWay;
    vec4 shadow = uLightMVP * world;
    vShadow = vec3(shadow.x * 0.5 + 0.5, 0.5 - shadow.y * 0.5, shadow.z * 0.5 + 0.5);
}
";

macro_rules! shade_tap {
    ($x:literal, $y:literal) => {
        concat!("        lit += step(vShadow.z - 0.0012, texture2D(uShadowMap, vShadow.xy + vec2(", $x, ", ", $y, ") * uShadowTexel).r) * 0.25;\n")
    };
}

pub const FS_LIVING: &str = concat!(
    "varying vec3 vWorld;
varying vec3 vNormal;
varying vec4 vGrain;
varying vec4 vTone;
varying vec2 vWay;
varying vec3 vShadow;
uniform sampler2D uShadowMap;
uniform float uShadowStrength;
uniform float uShadowTexel;
uniform float uWet;
uniform float uShell;
uniform vec3 uEye;
uniform vec3 uSunDir;
uniform vec3 uSunLight;
uniform vec3 uSkyLight;
uniform vec3 uBounce;
uniform vec3 uFogColor;
uniform vec3 uGlow;
uniform vec2 uFog;
uniform vec4 uLamp0;
uniform vec4 uLamp1;
float speck(vec2 p) {
    return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453);
}
float soft(vec2 p) {
    vec2 c = floor(p);
    vec2 f = p - c;
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(speck(c), speck(c + vec2(1.0, 0.0)), f.x), mix(speck(c + vec2(0.0, 1.0)), speck(c + vec2(1.0, 1.0)), f.x), f.y);
}
void main() {
    float root = 1.0;
    if (uShell > 0.0) {
        // One hair per cell, thinner towards its tip and not all as long.
        vec2 cell = vWay * vec2(190.0, 420.0);
        cell.y += soft(vWay * 60.0) * 1.6;
        vec2 spot = floor(cell);
        float tall = 0.35 + 0.65 * speck(spot) * (0.55 + 0.45 * soft(vWay * 48.0));
        vec2 off = cell - spot - 0.5 - 0.25 * (vec2(speck(spot + 3.0), speck(spot + 9.0)) - 0.5);
        if (length(off) > 0.62 * (1.0 - uShell / tall)) discard;
        root = 0.9 + 0.45 * uShell;
    } else if (fract(vGrain.w) > 0.004) {
        root = 0.72;
    }
    vec3 n = normalize(vNormal);
    vec3 look = vWorld - uEye;
    float range = length(look);
    vec3 view = -look / max(range, 0.001);
    vec3 along = normalize(vGrain.xyz + vec3(0.0, 0.00001, 0.0));
    // At the end of a tube the strands point out of it and have no side.
    vec3 across = cross(along, n);
    across = dot(across, across) > 0.0001 ? normalize(across) : normalize(vec3(n.z + 0.01, n.x, n.y));
    float skin = step(vGrain.w, 1.5);
    float fur = step(4.5, vGrain.w);
    float hair = step(1.5, vGrain.w) * step(vGrain.w, 2.5) + fur;
    float eye = step(2.5, vGrain.w) * step(vGrain.w, 3.5);
    float cloth = step(3.5, vGrain.w) - fur;
    // What is smaller than a point of the picture must not flicker.
    float near = clamp(1.25 - range * 0.16, 0.0, 1.0);
    float close = clamp(1.4 - range * 0.55, 0.0, 1.0);
    vec3 pigment = vTone.rgb * vTone.rgb;
    float wet = clamp(uWet, 0.0, 1.0);
    pigment *= root;

    // Strands: fine ones close by, locks of them from afar.
    // Fur is short, so each tuft ends soon and the next lies beside it.
    vec2 comb = mix(vec2(170.0, 9.0), vec2(95.0, 26.0), fur);
    float wander = soft(vWay * 13.0) * 2.0;
    float lock = mix(0.5, soft(vec2(vWay.y * comb.x + wander, vWay.x * comb.y)), mix(1.0, near, fur));
    float strand = mix(0.5, soft(vec2(vWay.y * 900.0 + lock * 3.0 + wander * 4.0, vWay.x * mix(22.0, 70.0, fur))), near);
    float pore = mix(0.5, soft(vWay * 1500.0), close);
    float blotch = soft(vWay * 55.0 + 7.0);
    float thread = mix(0.5, 0.5 + 0.25 * sin(vWay.x * 2600.0) + 0.25 * sin(vWay.y * 2600.0), clamp(1.7 - range * 1.6, 0.0, 1.0));
    float fold = soft(vec2(vWay.y * 16.0, vWay.x * 7.0));
    n = normalize(n + across * (hair * (((strand - 0.5) * 0.9 + (lock - 0.5) * 0.7) * (1.0 - 0.45 * fur)) + skin * (pore - 0.5) * 0.16 + cloth * (fold - 0.5) * 0.5)
        + along * (skin * (soft(vWay * 1500.0 + 31.0) - 0.5) * 0.16 * close));
    pigment *= mix(1.0, mix((0.45 + 0.55 * strand) * (0.6 + 0.7 * lock), (0.72 + 0.4 * strand) * (0.86 + 0.24 * lock) * (0.9 + 0.1 * wander), fur), hair);
    pigment *= mix(vec3(1.0), mix(vec3(0.97, 0.90, 0.88), vec3(1.05, 1.02, 1.0), blotch) * (0.93 + 0.14 * pore), skin);
    pigment *= mix(1.0, (0.80 + 0.40 * thread) * (0.85 + 0.3 * fold), cloth);
    pigment *= 1.0 - wet * (0.45 * hair + 0.35 * cloth);

    float lit = 1.0;
    if (uShadowStrength > 0.001 && vShadow.x > 0.0 && vShadow.x < 1.0 && vShadow.y > 0.0 && vShadow.y < 1.0 && vShadow.z < 1.0) {
        lit = 0.0;
", shade_tap!("-0.7", "-0.3"), shade_tap!("0.3", "-0.7"), shade_tap!("0.7", "0.3"), shade_tap!("-0.3", "0.7"), "        vec2 rim = abs(vShadow.xy - 0.5) * 2.0;
        lit = 1.0 - 0.86 * uShadowStrength * (1.0 - smoothstep(0.85, 1.0, max(rim.x, rim.y))) * (1.0 - lit);
    }
    float toward = dot(n, uSunDir);
    float facing = max(dot(n, view), 0.0);
    vec3 middle = normalize(uSunDir + view);
    float gloss = max(dot(n, middle), 0.0);
    float edge = 1.0 - facing;
    edge = edge * edge * edge;

    // Red light goes furthest through skin and comes out beyond the edge of
    // the shade.
    vec3 through = clamp((vec3(toward) + vec3(0.34, 0.13, 0.07)) / vec3(1.34, 1.13, 1.07), 0.0, 1.0);
    vec3 direct = mix(vec3(max(toward, 0.0)), through, skin);
    direct = mix(direct, vec3(clamp(toward * 0.6 + 0.4, 0.0, 1.0) * 0.85), hair);
    direct = mix(direct, vec3(clamp(toward * 0.8 + 0.2, 0.0, 1.0)), cloth);
    vec3 ambient = mix(uBounce, uSkyLight, 0.5 + n.y * 0.5);
    vec3 rgb = pigment * vTone.w * (ambient + uSunLight * lit * direct * vec3(1.0, 0.95, 0.86));

    // Skin is a little oily, more on a wet day.
    float oil = pow(gloss, mix(22.0, 90.0, wet)) * mix(0.10, 0.5, wet) + pow(gloss, 7.0) * 0.035;
    rgb += uSunLight * lit * step(0.0, toward) * skin * oil * (0.7 + 0.6 * pore);
    rgb += uSkyLight * skin * edge * 0.10;

    // Two lights run over hair: one from its surface, and a warmer one that
    // was inside a strand.
    float shift = (strand - 0.5) * 0.34 + (lock - 0.5) * 0.22;
    float first = dot(normalize(along + n * (shift - 0.10)), middle);
    float second = dot(normalize(along + n * (shift + 0.16)), middle);
    first = pow(max(1.0 - first * first, 0.0), mix(60.0, 130.0, wet));
    second = pow(max(1.0 - second * second, 0.0), 14.0);
    float open = clamp(toward * 2.0 + 0.6, 0.0, 1.0);
    rgb += uSunLight * lit * hair * open * (vec3(0.10 + 0.25 * wet) * first * (1.0 - 0.7 * fur) + pigment * 0.9 * second * strand * (1.0 - 0.6 * fur));
    float behind = max(dot(-view, uSunDir), 0.0);
    rgb += uSunLight * lit * hair * (pigment * 1.4 + 0.02) * edge * behind * behind * 1.8;

    // An eye is wet: a small hard light and the sky in it.
    vec3 back = reflect(-view, n);
    rgb += eye * (uSunLight * lit * pow(gloss, 420.0) * 3.0 + mix(uBounce, uSkyLight, clamp(back.y * 1.5 + 0.5, 0.0, 1.0)) * (0.05 + 0.5 * edge));
    // Fibres that stand off catch the light at the rim.
    rgb += cloth * pigment * (ambient + uSunLight * lit * 0.5) * edge * 0.8;

    vec3 bumped = n;
    vec3 beam;
    float far;
    float warm = 0.0;
", lamp!("uLamp0"), lamp!("uLamp1"), "
    rgb += pigment * warm * vec3(1.0, 0.46, 0.15);
    float mist = 1.0 - pow(0.36788, range * range * uFog.x * clamp((82.0 - vWorld.y) * 0.03, 0.35, 1.0));
    mist = max(mist, clamp((range / uFog.y - 0.8) * 5.0, 0.0, 1.0));
    float halo = max(dot(-view, uSunDir), 0.0);
    halo *= halo;
    gl_FragColor = vec4(mix(rgb, uFogColor + uGlow * halo * halo, mist), 1.0);
}
"
);
