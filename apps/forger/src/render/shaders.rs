//! The programs for the basic picture, which also run on the processor.
//! `gpu_shaders` has those that need a graphics card.

pub const VS_BLOCK: &str = "attribute vec3 aPosition;
attribute vec2 aTexCoord;
attribute float aLight;
attribute vec3 aNormal;
attribute float aTranslucency;
uniform mat4 uMVP;
uniform mat4 uLightMVP;
uniform float uSunBrightness;
uniform vec3 uSunDir;
uniform vec3 uWind;
uniform vec3 uGale;
uniform vec2 uGround;
varying vec2 vTexCoord;
varying float vLighting;
varying float vDist;
varying vec4 vShadowCoord;
varying float vTranslucency;
varying vec3 vFaceUV;
varying vec3 vTangentSun;
varying vec2 vPatch;
void main() {
    vec4 worldPos = vec4(aPosition, 1.0);
    // Boughs have shorter normals and swing in the wind, see `VS_TERRAIN`.
    if (aTexCoord.x < 0.0 && (aTranslucency < 0.005 || aTranslucency > 0.085)) {
        float less = clamp(5.0 - length(aNormal) * 5.0, 0.0, 1.0);
        if (less > 0.004) {
            float gust = 0.6 + 0.4 * sin(uWind.x - aPosition.x * 0.16 - aPosition.z * 0.07);
            float swing = sin(uWind.y - aPosition.x * 0.41 + aPosition.z * 0.33) * gust;
            worldPos += vec4(uGale.x, 0.0, uGale.y, 0.0) * less * (0.30 * gust + 0.12 * swing);
        }
    }
    gl_Position = uMVP * worldPos;
    vTexCoord = aTexCoord;
    vec3 normal = normalize(aNormal);
    vec3 sunDir = normalize(uSunDir);
    float sunDiffuse = max(dot(normal, sunDir), 0.0);
    vFaceUV = vec3(mix(aPosition.x, aPosition.z, abs(normal.x)),
                    mix(-aPosition.y, aPosition.z, abs(normal.y)), sunDiffuse);
    // Project the light onto the same U and V axes used for tiling.
    // Negative U selects explicit UVs on rounded tree and plant meshes.
    float tangent = mix(sunDir.x, sunDir.z, abs(normal.x));
    if (aTexCoord.x < 0.0) {
        tangent = normal.z * sunDir.x - normal.x * sunDir.z;
    }
    vTangentSun = vec3(tangent, mix(-sunDir.y, sunDir.z, abs(normal.y)),
                       dot(normal, sunDir));
    vPatch = aPosition.xz * 0.047 + aPosition.y * vec2(0.012, 0.017);
    float sunBack = max(dot(-normal, sunDir), 0.0);
    float ambient = mix(0.28, 0.69, uSunBrightness) + max(aTranslucency, 0.0) * 0.10;
    float sunTerm = mix(0.08, 0.61, uSunBrightness) * sunDiffuse;
    float transmit = mix(0.04, 0.42, uSunBrightness) * sunBack * max(aTranslucency, 0.0);
    // Above the light of the sky stands that of fire, see mesh/firelight.rs.
    float fire = max(floor(aLight * 0.125), 0.0);
    float own = aLight - fire * 8.0;
    float light = mix(own, 1.0, clamp((aTranslucency - 0.9) * 10.0, 0.0, 1.0));
    // The waves keep the shore wet and dark, see `FS_TERRAIN`. Caves and
    // dry pits stay as they are, see mesh/damp.rs.
    light *= 1.0 - clamp(own * 6.0 - 3.6, 0.0, 1.0) * clamp(65.65 - aPosition.y, 0.0, 0.45) * clamp(1.0 + aTranslucency * 250.0, 0.0, 1.0);
    // Rain darkens what lies open and is not polished.
    light *= 1.0 - 0.34 * uGround.y * clamp(own * 6.0 - 3.6, 0.0, 1.0) * clamp(1.0 + aTranslucency * 20.0, 0.0, 1.0);
    vLighting = clamp((ambient + sunTerm + transmit) * light + fire * 0.0175, 0.12, 1.15);
    vDist = gl_Position.w;
    vShadowCoord = uLightMVP * worldPos;
    vTranslucency = aTranslucency;
    if (aTranslucency <= -4.0 && aTranslucency > -5.0 && own > 2.4) {
        float key = -4.0 - aTranslucency;
        float on = clamp((0.18 - key * 0.30 - uSunDir.y) * 18.0, 0.0, 1.0);
        vLighting = mix(0.24, 0.68 + 0.45 * fract(key * 13.0), on);
        vTranslucency = 0.0;
    }
}
";

// The same source identifies the optimized CPU rasterizer in libgl.
pub const FS_BLOCK: &str = include_str!("../../../../libs/libgl/src/rasterizer/terrain.glsl");

pub const VS_SHADOW: &str = "attribute vec3 aPosition;
uniform mat4 uLightMVP;
void main() {
    gl_Position = uLightMVP * vec4(aPosition, 1.0);
}
";

pub const FS_SHADOW: &str = "void main() {
    gl_FragColor = vec4(1.0, 1.0, 1.0, 1.0);
}
";

pub const VS_SKY: &str = "attribute vec2 aPosition;
varying vec2 vPos;
void main() {
    vPos = aPosition;
    gl_Position = vec4(aPosition, 0.999, 1.0);
}
";

// The compiler currently inlines only main(). Share identical sky equations
// in both fragment programs via concat! so the reflected sun and clouds align.
macro_rules! atmosphere {
    () => {
        "
uniform vec3 uSkyTop;
uniform vec3 uSkyHorizon;
uniform vec3 uSkyBottom;
uniform vec3 uSunDir;
uniform vec3 uSunColor;
uniform float uSunSize;
uniform float uSunOpacity;
uniform vec3 uEye;
uniform float uPhase;
uniform float uVeil;
"
    };
}

macro_rules! sky_radiance {
    () => {
        sky_radiance!("    sky = mix(sky, uSkyBottom, clamp(-ray.y * 4.0, 0.0, 1.0));
")
    };
    // Water never mirrors what is below the horizon.
    ($below:expr) => {
        concat!(
            "
    float elevation = clamp(ray.y * 1.45, 0.0, 1.0);
    vec3 sky = mix(uSkyHorizon, uSkyTop, elevation);
",
            $below,
            "    float light = dot(ray, uSunDir);
    float disc = clamp((light - uSunSize) * 1800.0, 0.0, 1.0);
    float glow = clamp((light - 0.91) * 11.1, 0.0, 1.0);
    sky = mix(sky, uSunColor, glow * glow * 0.52 * uSunOpacity);
    sky = mix(sky, vec3(1.0, 0.99, 0.92), disc * uSunOpacity);

    // Trace the ray to the cloud plane. Fade before the horizon to avoid
    // severe minification as the intersection distance tends to infinity.
    float travel = (152.0 - origin.y) / max(ray.y, 0.04);
    vec2 point = origin.xz + ray.xz * max(travel, 0.0);
    vec2 uv = fract(point * vec2(0.0024, 0.0032) + vec2(uPhase, 0.0));
    float density = texture2D(uClouds, uv).r;
    float cover = clamp((density - uVeil) * 3.8, 0.0, 1.0);
    float edge = clamp((ray.y - 0.045) * 5.0, 0.0, 1.0);
    vec3 vapor = mix(uSkyHorizon, uSunColor, 0.62 * uSunOpacity);
    sky = mix(sky, vapor, cover * edge * 0.84 * clamp(travel, 0.0, 1.0));
"
        )
    };
}

pub const FS_SKY: &str = concat!(
    atmosphere!(),
    "uniform sampler2D uClouds;
uniform vec4 uFront;
uniform vec3 uFrontColor;
uniform vec3 uFallFrom;
uniform vec3 uFallTo;
uniform vec2 uFall;
uniform vec2 uCurtain;
varying vec2 vPos;
uniform vec3 uCamFwd;
uniform vec3 uCamRight;
uniform vec3 uCamUp;
uniform float uTanHalfFov;
uniform float uAspect;
void main() {
    vec3 origin = uEye;
    vec3 ray = normalize(uCamFwd
        + vPos.x * uCamRight * uTanHalfFov * uAspect
        + vPos.y * uCamUp * uTanHalfFov);
",
    sky_radiance!(),
    "    // A storm front arches over the horizon it comes from. The same as
    // Weather::arch, with billows at its edge.
    float along = dot(ray.xz, uFront.xy);
    float aside = ray.x * uFront.y - ray.z * uFront.x;
    float up = max(ray.y, 0.0) + 0.03;
    float arch = along / sqrt(along * along + up * up + 0.3 * aside * aside);
    vec2 billow = vec2(aside * 0.30, along * 0.42) / (up + 0.3) + vec2(0.0, uPhase * 5.0);
    float puff = (texture2D(uClouds, fract(billow)).r - 0.58) * 2.6;
    puff += (texture2D(uClouds, fract(billow * 2.3 + 0.31)).r - 0.58) * 1.7;
    float depth = arch + puff * 0.13 - uFront.z;
    float front = clamp(depth * 9.0, 0.0, 1.0) * clamp((uFront.w - arch - puff * 0.13) * 3.0, 0.0, 1.0);
    // Its edge still catches light, below it hangs the rain.
    float edgeLight = clamp(1.0 - abs(depth - 0.09) * 9.0, 0.0, 1.0);
    vec3 storm = uFrontColor * (1.0 + clamp(puff, -0.8, 1.0) * 0.42 + edgeLight * 0.5);
    // Distant land ends in the same grey, see uFrontAir.
    storm = mix(storm, uFrontColor, clamp(0.9 - ray.y * 6.0, 0.0, 0.9));
    sky = mix(sky, storm, front);
    gl_FragColor = vec4(sky, 1.0);
}
"
);

/// Same attributes in the same order as the block pass.
pub const VS_GLASS: &str = "attribute vec3 aPosition;
attribute vec2 aTexCoord;
attribute float aLight;
attribute vec3 aNormal;
attribute float aTranslucency;
uniform mat4 uMVP;
varying vec3 vSurface;
varying vec3 vNormal;
varying vec3 vPlace;
varying vec4 vRim;
void main() {
    gl_Position = uMVP * vec4(aPosition, 1.0);
    vSurface = aPosition;
    vNormal = aNormal;
    vPlace = gl_Position.xyw;
    vRim = vec4(aTexCoord, aLight, aTranslucency);
}
";

macro_rules! glass {
    ($head:expr, $end:expr) => {
        concat!(
            atmosphere!(),
            "uniform sampler2D uClouds;
uniform vec2 uFog;
uniform float uBrightness;
varying vec3 vSurface;
varying vec3 vNormal;
varying vec3 vPlace;
varying vec4 vRim;
",
            $head,
            "void main() {
    vec3 origin = vSurface;
    vec3 eyeRay = normalize(vSurface - uEye);
    vec3 n = normalize(vNormal);
    // One is clear glass, then red, green and amber.
    float kind = length(vNormal);
    float dyed = clamp((kind - 1.4) * 5.0, 0.0, 1.0);
    vec3 dye = mix(vec3(0.86, 0.05, 0.07), vec3(0.10, 0.62, 0.20), clamp((kind - 2.4) * 5.0, 0.0, 1.0));
    dye = mix(vec3(1.0), mix(dye, vec3(0.98, 0.52, 0.07), clamp((kind - 3.4) * 5.0, 0.0, 1.0)), dyed);
    n = dot(n, eyeRay) > 0.0 ? -n : n;
    // Panes are never perfectly even.
    vec3 uneven = vec3(sin(vSurface.y * 1.9 + vSurface.z * 1.3), sin(vSurface.x * 1.7 + vSurface.z * 2.1), sin(vSurface.y * 1.5 - vSurface.x * 1.1));
    vec3 bent = normalize(n + uneven * 0.012);
    vec3 ray = reflect(eyeRay, bent);
",
            sky_radiance!(),
            "    float grazing = 1.0 - clamp(abs(dot(bent, eyeRay)), 0.0, 1.0);
    float square = grazing * grazing;
    float fresnel = 0.05 + 0.95 * square * square * grazing;
    float glint = clamp((dot(ray, uSunDir) - 0.996) * 250.0, 0.0, 1.0) * uSunOpacity;
    float open = clamp(uBrightness * 1.4, 0.15, 1.0);
    // The cut edge of the pane catches the light and looks green.
    vec2 rest = vRim.zw - abs(vRim.xy);
    float rim = clamp(1.0 - min(rest.x, rest.y) * 26.0, 0.0, 1.0);
    vec3 cut = vec3(0.42, 0.72, 0.62) * open;
",
            $end,
            "}
"
        )
    };
}

/// Blended over the picture, without refraction.
pub const FS_GLASS: &str = glass!("", "    float haze = clamp((vPlace.z - uFog.x) / (uFog.y - uFog.x), 0.0, 1.0);
    float alpha = clamp(fresnel * open + 0.07 + dyed * 0.45 + glint + rim * 0.55, 0.0, 1.0) * (1.0 - haze);
    vec3 tint = mix(vec3(0.45, 0.68, 0.62), dye, dyed) * uBrightness;
    vec3 color = mix(tint, sky + uSunColor * glint, clamp((fresnel * open + glint) / (fresnel * open + glint + 0.07 + dyed * 0.45), 0.0, 1.0));
    gl_FragColor = vec4(mix(color, cut, rim), alpha);
");

/// Reads what lies behind the pane from a copy of the scene and shifts it
/// the way a thick pane does.
pub const FS_GLASS_REFRACT: &str = glass!("uniform sampler2D uBehind;
uniform vec3 uCamRight;
uniform vec3 uCamUp;
uniform vec2 uRain;
", "    // Match the radial, height-dependent haze of the opaque building.
    float range = length(vSurface - uEye);
    float low = clamp((82.0 - vSurface.y) * 0.03, 0.35, 1.0);
    float haze = 1.0 - pow(0.36788, range * range * uFog.x * low);
    haze = max(haze, clamp((range - uFog.y * 0.8) / (uFog.y * 0.2), 0.0, 1.0));
    // Drops of rain stand on the pane, each a small lens. Some run down.
    vec2 pane = (abs(n.y) > 0.6 ? vSurface.xz : vec2(vSurface.x + vSurface.z, vSurface.y)) * 17.0;
    float lane = fract(sin(floor(pane.x) * 12.9898) * 43758.5453);
    pane.y += uRain.x * 5.0 * step(0.72, lane) * (1.0 - step(0.6, abs(n.y))) + lane * 9.0;
    vec2 cell = floor(pane);
    float chance = fract(sin(dot(cell, vec2(39.346, 11.135))) * 43758.5453);
    vec2 off = pane - cell - 0.5 - 0.4 * vec2(chance - 0.5, lane - 0.5);
    float size = 0.10 + 0.26 * fract(chance * 13.0);
    float drop = step(length(off), size) * step(1.0 - 0.6 * uRain.y, chance) * clamp(1.5 - vPlace.z * 0.11, 0.0, 1.0) * step(0.05, uRain.y);
    // Where no rain gets to, see `dry` in mesh/shelter.rs.
    drop *= step(0.1, abs(fract(kind) - 0.2));
    off = off / size * drop;
    vec3 aside = (eyeRay - n * dot(eyeRay, n)) * -0.055 + (bent - n) * 1.6;
    vec2 shift = vec2(dot(aside, uCamRight), -dot(aside, uCamUp)) / max(vPlace.z, 0.6) * 0.7;
    vec2 screen = vec2(vPlace.x, -vPlace.y) / vPlace.z * 0.5 + 0.5;
    vec2 at = clamp(screen + shift + off * vec2(-0.05, 0.07), 0.002, 0.998);
    // A long way through the glass takes more red.
    float way = 1.0 / max(1.0 - grazing, 0.3);
    vec3 through = vec3(texture2D(uBehind, at - shift * 0.06).r, texture2D(uBehind, at).g, texture2D(uBehind, at + shift * 0.06).b);
    through *= vec3(1.0) - vec3(0.075, 0.022, 0.035) * way;
    through *= 1.0 - 0.45 * dot(off, off) * max(off.y, 0.0) - 0.12 * drop;
    through += uSunColor * open * drop * clamp(1.0 - length(off - vec2(-0.35, 0.45)) * 5.0, 0.0, 1.0) * 0.5;
    // Light that wanders inside of it shows the colour against the dark too.
    through *= dye;
    through += mix(vec3(0.010, 0.014, 0.014), dye * 0.05, dyed) * open * way;
    fresnel = 0.06 + fresnel * 0.94;
    vec3 mirrored = sky * sky * 1.25 * open + uSunColor * glint * 7.0;
    vec3 color = mix(through, mirrored, fresnel) + uSunColor * glint * 0.6;
    cut *= mix(vec3(1.0), dye * 1.3, dyed);
    color = mix(color, cut * cut + through * 0.35, rim * 0.62);
    // The background already contains the fog. Fade the entire pane,
    // including the red tint and refraction, to that unshifted pixel.
    gl_FragColor = vec4(mix(color, texture2D(uBehind, screen).rgb, haze), 1.0);
");

// Same interleaved layout as the block pass. The third attribute carries
// normalized water-column depth instead of ambient lighting on these quads.
#[path = "swell.rs"]
mod swell;
use swell::swell;

pub const VS_WATER: &str = concat!("attribute vec3 aPosition;
attribute vec2 aTexCoord;
attribute float aLight;
attribute vec3 aNormal;
uniform mat4 uMVP;
uniform float uRise;
uniform vec3 uEye;
uniform float uPhase;
uniform vec4 uSwell;
uniform float uSwellEnd;
uniform vec3 uSunDir;
uniform float uSunOpacity;
varying vec3 vSurface;
varying float vDepth;
varying float vDist;
varying vec3 vWave;
varying vec3 vTilt;
varying float vBed;
varying float vRim;
void main() {
    // The second value of a corner tells how much of high water is lost on
    // its way, 2 is a basin of its own, and more one the sky hardly reaches.
    float lost = clamp(aTexCoord.y, 0.0, 1.0);
    vec3 place = vec3(aPosition.x, aPosition.y + uRise * (1.0 - lost), aPosition.z);
", swell!(), "    gl_Position = uMVP * vec4(place.x, place.y + swell, place.z, 1.0);
    // Mirrored rays begin at the level surface.
    vSurface = place;
    float wave = uPhase * 628.31853;
    vWave = vec3(place.x * 2.2 + place.z * 1.4 + wave, place.z * 3.3 - place.x * 1.2 - wave * 1.4, place.x * 5.6 + place.z * 4.8 + wave * 2.1);
    // A long edge can meet several short ones. Only linear phases travel
    // between corners. The fragment bends the waves after interpolation.
    vTilt = vec3(aNormal.x - tilt.x, aNormal.z - tilt.y, 0.72 * (1.0 + 2.4 * uSwell.w));
    // Its thin edge is clear.
    float moved = uRise * (1.0 - lost);
    float own = aLight < 0.0 ? min(aLight + moved * 2.7, 0.06) : aLight;
    // A low level also leaves ground dry that else lies deeper, see
    // mesh::flood::mark.
    if (moved < 0.0 && aLight >= 0.0) own = min(aLight, (max(aLight * 8.0 - 0.3, 0.0) + moved) * 2.7);
    vDepth = own - lost * clamp(2.0 - aTexCoord.y, 0.0, 1.0) * 0.9;
    // Nothing is left of it where it ends, not even what it mirrors.
    vRim = aTexCoord.y > 1.5 ? 1.0 - max(aNormal.y - 1.0, 0.0) : 2.2 + own * 2.75;
    vDist = gl_Position.w;
    // How strongly the waves gather the sun on the ground. A low sun hardly
    // gets in.
    vBed = (1.0 - max(vDepth, 0.0)) * uSunOpacity * clamp(uSunDir.y * 1.8 - 0.1, 0.0, 1.0);
    // Below zero it tells how dark it is there. Dark water is clear, but
    // nobody should step into it unseen.
    if (aTexCoord.y > 2.0) {
        vBed = max(2.0 - aTexCoord.y, -1.0) * 0.84;
        vDepth += vBed * 0.3;
    }
}
");

/// For water that only has to cover what lies below it.
pub const FS_COVER: &str = "varying vec3 vSurface;
void main() {
    gl_FragColor = vec4(0.0, 0.0, 0.0, 0.0);
}
";

macro_rules! water {
    ($sky:expr) => {
        concat!(
            atmosphere!(),
            "uniform sampler2D uClouds;
uniform sampler2D uTerrain;
uniform sampler2D uBlocks;
uniform float uRayShadows;
uniform vec3 uOffset;
uniform vec2 uFog;
uniform float uBrightness;
varying vec3 vSurface;
varying float vDepth;
varying float vDist;
varying vec3 vWave;
varying vec3 vTilt;
varying float vBed;
varying float vRim;
void main() {
    vec3 origin = vSurface;
    vec2 ripple = vWave.xy;
    float strength = vTilt.z;
    float a = sin(ripple.x);
    float b = cos(ripple.y);
    float c = cos(vWave.z);
    // Reduce short ripples in the distance before they turn into sparkling
    // single pixels. Keep the larger waves and their moving highlights.
    float fine = c * clamp(1.2 - vDist * 0.04, 0.0, 1.0);
    float wind = strength * clamp(1.25 - vDist * 0.016, 0.3, 1.0);
    vec3 n = normalize(vec3((0.058 * a + 0.022 * fine) * wind + vTilt.x, 1.0, (0.046 * b - 0.026 * fine) * wind + vTilt.y));
    vec3 eyeRay = normalize(vSurface - uEye);
    vec3 ray = reflect(eyeRay, n);
    // A downward secondary ray at a grazing angle is hidden by the water.
    // Use the horizon instead of sampling submerged columns as reflectors.
    float openSky = clamp(1.0 + 14.0 * ray.y, 0.0, 1.0);
    ray = normalize(vec3(ray.x, max(ray.y, 0.012), ray.z));
",
            $sky,
            "
    float grazing = 1.0 - clamp(abs(dot(n, eyeRay)), 0.0, 1.0);
    float fresnel = 0.07 + 0.86 * grazing * grazing * grazing;
    vec3 shallow = vec3(0.11, 0.69, 0.68);
    vec3 deep = vec3(0.04, 0.25, 0.47);
    vec3 water = mix(shallow, deep, vDepth) * (0.32 + 0.78 * uBrightness);
    float caustic = max(1.0 - 4.5 * abs(a + b + fine * 0.46), 0.0);
    water += vec3(0.22, 0.27, 0.19) * caustic * caustic * vBed;
    float toward = dot(ray, uSunDir);
    float glint = clamp((toward - 0.987) * 78.0, 0.0, 1.0);
    vec3 sparkle = uSunColor * (glint * glint * uSunOpacity * openSky);
    // Below ground it is as dark as the rock around it.
    vec3 color = (mix(water, sky, fresnel) + sparkle * 0.56) * min(1.0 + vBed, 1.0);
    float haze = clamp((vDist - uFog.x) / (uFog.y - uFog.x), 0.0, 1.0);
    float alpha = min(0.39 + 0.47 * vDepth + fresnel + haze, 1.0) * clamp(vRim, 0.0, 1.0);
    gl_FragColor = vec4(mix(color, uSkyHorizon, haze), alpha);
}
"
        )
    };
}

// The inexpensive pass skips secondary ray intersections and texture reads.
pub const FS_WATER: &str = water!("    vec3 sky = uSkyHorizon;");

// libgl currently has no loop lowering. Each guarded step fetches one
// voxel, stopping on occupancy, leaving the volume or reaching the range.
// With nearest filtering, byte A is zero for a hit or the side length of
// an aligned empty cube. Jump directly to the nearest forward exit plane.
// B stores 128 / side, so multiplying its UNORM sample by 255/128
// recovers the reciprocal. Bias by less than 1/16 to avoid rounding an
// aligned cell down. Absolute distances keep boundary error from accumulating.
macro_rules! step {
    () => {
        "
        if (distance < limit) {
            probe = start + direction * distance;
            cell = floor(probe);
            voxel = texture2D(uTerrain, (cell.xz + 0.5 + layer * cell.y) * scale);
            planes = ((floor(cell * (voxel.b * 1.9921875) + 0.0001) + side) * (voxel.a * 255.0) - start) * inverse;
            distance = voxel.a < 0.001 ? limit : min(min(planes.x, planes.y), planes.z) + 0.0001;
        }
"
    };
}

macro_rules! trace {
    () => {
        "
        side = vec3(direction.x < 0.0 ? 0.0 : 1.0,
                    direction.y < 0.0 ? 0.0 : 1.0,
                    direction.z < 0.0 ? 0.0 : 1.0);
        inverse = (side * 2.0 - 1.0) / max(abs(direction), 0.000001);
        planes = (side * extent - start) * inverse;
        limit = min(min(planes.x, planes.z), min(planes.y, 32.0));
        distance = 0.0001;
        voxel = vec4(1.0);
"
    };
}

macro_rules! four_steps {
    () => {
        concat!(step!(), step!(), step!(), step!())
    };
}

pub const FS_REFLECT: &str = water!(concat!(
    sky_radiance!(""),
    "
    openSky *= 1.0 - cover * edge * 0.8;
    // The local texture stacks 32 horizontal 128x128 slices vertically.
    vec3 extent = vec3(128.0, 32.0, 128.0);
    vec2 scale = vec2(0.0078125, 0.000244140625);
    vec2 layer = vec2(0.0, 128.0);
    // Water tops are horizontal integer planes. Perspective interpolation
    // of world Y can land a few ULP below the base, which would randomly
    // reject fragments along the same plane. Only snap the height.
    vec3 start = vec3(origin.x, floor(origin.y + 0.5), origin.z) - uOffset;
    vec3 direction = ray;
    vec3 side;
    vec3 inverse;
    vec3 planes;
    vec3 probe;
    vec3 cell;
    vec4 voxel;
    float distance;
    float limit;
    if (start.x >= 0.0 && start.x < extent.x &&
        start.y >= 0.0 && start.y < extent.y &&
        start.z >= 0.0 && start.z < extent.z) {
",
    trace!(),
    four_steps!(),
    four_steps!(),
    four_steps!(),
    four_steps!(),
    "
        if (voxel.a < 0.001) {
            // Trace back to the last crossed plane. The reflected ray
            // can enter a side or the underside of an overhang.
            vec3 local = probe - cell;
            vec3 entry = (local + side - 1.0) * inverse;
            float underside = entry.y < min(entry.x, entry.z) ? 1.0 : 0.0;
            float xFace = entry.x < entry.z ? 1.0 : 0.0;
            vec3 normal = (1.0 - side * 2.0)
                * mix(vec3(xFace, 0.0, 1.0 - xFace), vec3(0.0, 1.0, 0.0), underside);
            vec2 wall = vec2(mix(local.x, local.z, xFace), 1.0 - local.y);
            vec2 face = mix(wall, local.xz, underside);
            float material = floor(mix(voxel.r, voxel.g, underside) * 255.0 + 0.5);
            float row = floor(material * 0.0625);
            // The texture repeats, so the column needs no remainder.
            vec3 albedo = texture2D(uBlocks, (vec2(material, row) + face * 0.984375 + 0.0078125) * vec2(0.0625, 0.125)).rgb;
            float fade = clamp((length(probe - start) - 21.0) * 0.09, 0.0, 1.0);
            float facing = max(dot(normal, uSunDir), 0.0) * uSunOpacity;

            // Cast a bounded visibility ray from the lit face, starting
            // just outside it. A blocker removes direct light, not ambient.
            if (uRayShadows > 0.0 && facing > 0.0) {
                start = probe + normal * 0.001;
                direction = uSunDir;
",
    trace!(),
    four_steps!(),
    four_steps!(),
    "
                if (voxel.a < 0.001) {
                    facing = 0.0;
                }
            }
            vec3 ambient = vec3(0.54, 0.62, 0.73) * uBrightness * (1.0 - 0.32 * underside);
            vec3 direct = uSunColor * facing * 0.54;
            sky = mix(albedo * (ambient + direct), sky, fade);
            openSky *= fade;
        }
    }
"
));

/// Water that looks up what it mirrors in a picture, see mirror.rs. Waves push
/// the place about, up and down more than aside.
pub const FS_MIRRORED: &str = water!(concat!(
    sky_radiance!(""),
    "
    openSky *= 1.0 - cover * edge * 0.8;
    vec2 at = vec2(vPlace.x, -vPlace.y) / vPlace.z * 0.5 + 0.5;
    vec3 along = normalize(vec3(eyeRay.x, 0.0, eyeRay.z));
    at += vec2(dot(n, vec3(uAcross.x, 0.0, uAcross.z)) * 0.16, dot(n, along) * 0.42) * clamp(1.4 - vDist * 0.012, 0.25, 1.0);
    vec4 land = texture2D(uMirror, clamp(at, 0.002, 0.998));
    // Basins at another height would show the wrong picture.
    land.a *= clamp(2.0 - abs(vSurface.y - uAcross.y) * 2.0, 0.0, 1.0);
    sky = mix(sky, land.rgb / max(land.a, 0.01), land.a);
    openSky *= 1.0 - land.a;
"
));

/// The land upside down for the water, lit as simply as it is seen there.
pub const VS_MIRROR: &str = "attribute vec3 aPosition;
attribute vec2 aTexCoord;
attribute float aLight;
attribute vec3 aNormal;
uniform mat4 uMVP;
uniform mat4 uLightMVP;
varying vec2 vTexCoord;
varying vec3 vWorld;
varying vec3 vNormal;
varying float vLight;
varying vec3 vShadow;
void main() {
    gl_Position = uMVP * vec4(aPosition, 1.0);
    vTexCoord = aTexCoord;
    vWorld = aPosition;
    vNormal = aNormal;
    vLight = aLight - max(floor(aLight * 0.125), 0.0) * 8.0;
    vec4 shadow = uLightMVP * vec4(aPosition, 1.0);
    vShadow = vec3(shadow.x * 0.5 + 0.5, 0.5 - shadow.y * 0.5, shadow.z * 0.5 + 0.5);
}
";

pub const FS_MIRROR: &str = "uniform sampler2D uBlocks;
uniform sampler2D uShadowMap;
uniform vec3 uEye;
uniform vec3 uSunDir;
uniform vec3 uSunColor;
uniform vec3 uState;
varying vec2 vTexCoord;
varying vec3 vWorld;
varying vec3 vNormal;
varying float vLight;
varying vec3 vShadow;
void main() {
    vec3 n = normalize(vNormal);
    vec3 side = abs(n);
    vec2 cell = vec2(abs(vTexCoord.x), vTexCoord.y) * vec2(16.0, 8.0);
    vec2 laid = side.y > 0.6 ? vWorld.xz : side.x > side.z ? vec2(vWorld.z, -vWorld.y) : vec2(vWorld.x, -vWorld.y);
    vec2 inner = vTexCoord.x < 0.0 ? fract(cell) : fract(laid);
    vec3 albedo = texture2D(uBlocks, (floor(cell) + inner * 0.96 + 0.02) * vec2(0.0625, 0.125)).rgb;
    float white = clamp(uState.y * 2.0, 0.0, 1.0) * clamp(n.y * 4.0 - 2.0, 0.0, 1.0) * clamp(vLight * 6.0 - 3.6, 0.0, 1.0);
    albedo = mix(albedo, vec3(0.82, 0.86, 0.92), white);
    float facing = max(dot(n, uSunDir), 0.0);
    if (uState.z > 0.5 && vShadow.x > 0.0 && vShadow.x < 1.0 && vShadow.y > 0.0 && vShadow.y < 1.0 && vShadow.z < 1.0) {
        facing *= vShadow.z - 0.002 <= texture2D(uShadowMap, vShadow.xy).r ? 1.0 : 0.0;
    }
    vec3 light = vec3(0.54, 0.62, 0.73) * uState.x * clamp(vLight, 0.2, 1.1) + uSunColor * facing * 0.54;
    float fade = clamp((112.0 - length(vWorld.xz - uEye.xz)) * 0.05, 0.0, 1.0);
    gl_FragColor = vec4(albedo * light * fade, fade);
}
";

// Rain and snow, see fall.rs.
pub const VS_FALL: &str = "attribute vec3 aPosition;
attribute vec2 aTexCoord;
uniform mat4 uMVP;
uniform vec3 uEye;
uniform vec3 uCamRight;
uniform vec3 uBox;
uniform vec4 uDrop;
uniform vec4 uTime;
varying vec4 vDrop;
varying vec3 vWorld;
void main() {
    vec3 at = aPosition * uBox;
    at -= vec3(uTime.y, uTime.x, uTime.y * 0.4);
    at.x += sin(uTime.z + aPosition.z * 40.0) * uDrop.z;
    at.z += sin(uTime.z * 1.3 + aPosition.x * 50.0) * uDrop.z;
    vec3 near = fract((at - uEye) / uBox + 0.5) - 0.5;
    vec3 world = near * uBox + uEye;
    vec3 along = vec3(uDrop.w, 1.0, uDrop.w * 0.4) * uDrop.y;
    world += uCamRight * aTexCoord.x * uDrop.x + along * aTexCoord.y;
    float edge = max(abs(near.x), max(abs(near.z), abs(near.y)));
    vDrop = vec4(aTexCoord, clamp(4.0 - edge * 8.0, 0.0, 1.0) * clamp(length(near * uBox) * 0.5 - 0.7, 0.0, 1.0), uTime.w);
    vWorld = world;
    gl_Position = uMVP * vec4(world, 1.0);
}
";

pub const FS_FALL: &str = "uniform sampler2D uRoof;
uniform vec4 uColor;
uniform float uRound;
varying vec4 vDrop;
varying vec3 vWorld;
void main() {
    float roof = texture2D(uRoof, fract((floor(vWorld.xz) + 0.5) * 0.015625)).r * 255.0;
    float open = vWorld.y > roof ? 1.0 : 0.0;
    float far = mix(abs(vDrop.x), length(vDrop.xy), uRound);
    float shape = clamp((1.0 - far) * 2.0, 0.0, 1.0);
    gl_FragColor = vec4(uColor.rgb, uColor.a * shape * open * vDrop.z);
}
";

pub const VS_SMOKE: &str = "attribute vec3 aPosition;
attribute vec4 aPuff;
uniform mat4 uMVP;
varying vec4 vPuff;
void main() {
    vPuff = aPuff;
    gl_Position = uMVP * vec4(aPosition, 1.0);
}
";

/// A bubble: nearly nothing in the middle, light on its rim, the bright
/// surface mirrored above and a small gleam. `vPuff.z` is unused.
pub const FS_BUBBLE: &str = "uniform vec3 uColor;
varying vec4 vPuff;
void main() {
    float far = dot(vPuff.xy, vPuff.xy);
    float disc = clamp((1.0 - far) * 9.0, 0.0, 1.0);
    float rim = far * far * far;
    float above = clamp(vPuff.y * 1.6 - 0.35, 0.0, 1.0) * far;
    vec2 to = vPuff.xy - vec2(-0.36, 0.42);
    float gleam = clamp(1.0 - dot(to, to) * 26.0, 0.0, 1.0);
    vec3 lit = uColor * (0.75 + above * 1.5 + rim * 0.5) + vec3(1.0, 1.0, 0.95) * gleam * 1.2;
    float dense = clamp(0.07 + rim * 0.62 + above * 0.4 + gleam, 0.0, 1.0);
    gl_FragColor = vec4(lit, dense * disc * vPuff.w);
}
";

pub const FS_SMOKE: &str = "uniform vec3 uColor;
varying vec4 vPuff;
void main() {
    float far = dot(vPuff.xy, vPuff.xy);
    float soft = clamp(1.0 - far, 0.0, 1.0);
    vec3 lit = uColor * vPuff.z * (1.0 + vPuff.y * 0.22);
    float heat = clamp((vPuff.z - 4.0) * 0.7 + soft * 0.45 - 0.1, 0.0, 1.0);
    vec3 flame = mix(vec3(0.9, 0.09, 0.01), vec3(2.6, 1.25, 0.3), heat * heat);
    lit = mix(lit, flame, clamp((vPuff.z - 3.5) * 9.0, 0.0, 1.0));
    lit = mix(lit, vec3(1.7, 0.45, 1.9), clamp((vPuff.z - 7.0) * 9.0, 0.0, 1.0));
    // The beam of a lighthouse.
    lit = mix(lit, vec3(1.9, 1.7, 1.25), clamp((vPuff.z - 9.0) * 9.0, 0.0, 1.0));
    // A firefly.
    lit = mix(lit, vec3(1.25, 1.9, 0.28), clamp((vPuff.z - 11.0) * 9.0, 0.0, 1.0));
    // Below zero it is the blue light around a core in water.
    lit = mix(lit, vec3(0.03, 0.42, 2.1) + soft * soft * vec3(0.08, 0.5, 0.9), clamp(vPuff.z * -9.0, 0.0, 1.0));
    gl_FragColor = vec4(lit, vPuff.w * soft * soft * (3.0 - 2.0 * soft));
}
";
