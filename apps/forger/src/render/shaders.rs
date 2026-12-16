pub const VS_BLOCK: &str = "attribute vec3 aPosition;
attribute vec2 aTexCoord;
attribute float aLight;
attribute vec3 aNormal;
attribute float aTranslucency;
uniform mat4 uMVP;
uniform mat4 uLightMVP;
uniform float uSunBrightness;
uniform vec3 uSunDir;
varying vec2 vTexCoord;
varying float vLighting;
varying float vDist;
varying vec4 vShadowCoord;
varying float vTranslucency;
varying vec3 vFaceUV;
void main() {
    vec4 worldPos = vec4(aPosition, 1.0);
    gl_Position = uMVP * worldPos;
    vTexCoord = aTexCoord;
    vec3 normal = normalize(aNormal);
    vec3 sunDir = normalize(uSunDir);
    float sunDiffuse = max(dot(normal, sunDir), 0.0);
    vFaceUV = vec3(mix(aPosition.x, aPosition.z, abs(normal.x)),
                    mix(-aPosition.y, aPosition.z, abs(normal.y)), sunDiffuse);
    float sunBack = max(dot(-normal, sunDir), 0.0);
    float ambient = mix(0.28, 0.69, uSunBrightness) + aTranslucency * 0.10;
    float sunTerm = mix(0.08, 0.61, uSunBrightness) * sunDiffuse;
    float transmit = mix(0.04, 0.42, uSunBrightness) * sunBack * aTranslucency;
    float light = mix(aLight, 1.0, clamp((aTranslucency - 0.9) * 10.0, 0.0, 1.0));
    vLighting = clamp((ambient + sunTerm + transmit) * light, 0.12, 1.15);
    vDist = gl_Position.w;
    vShadowCoord = uLightMVP * worldPos;
    vTranslucency = aTranslucency;
}
";

pub const FS_BLOCK: &str = "varying vec2 vTexCoord;
varying float vLighting;
varying float vDist;
varying vec4 vShadowCoord;
varying float vTranslucency;
varying vec3 vFaceUV;
uniform sampler2D uTexture;
uniform sampler2D uShadowMap;
uniform vec3 uFogColor;
uniform float uFogStart;
uniform float uFogEnd;
uniform vec2 uShadowTexelSize;
uniform float uShadowStrength;
void main() {
    vec2 face = floor(vTexCoord * 5.0);
    vec2 tiled = (face + fract(vFaceUV.xy) * 0.999 + 0.0005) * 0.2;
    vec4 tex = texture2D(uTexture, tiled);
    float visibility = 1.0;
    if (uShadowStrength > 0.001) {
        vec3 shadowNdc = vShadowCoord.xyz / max(vShadowCoord.w, 0.0001);
        vec2 shadowUv = vec2(
            shadowNdc.x * 0.5 + 0.5,
            0.5 - shadowNdc.y * 0.5
        );
        float shadowDepth = shadowNdc.z * 0.5 + 0.5;
        if (shadowUv.x >= 0.0 && shadowUv.x <= 1.0 &&
            shadowUv.y >= 0.0 && shadowUv.y <= 1.0 &&
            shadowDepth >= 0.0 && shadowDepth <= 1.0) {
            // Account for the depth change across the PCF footprint at
            // grazing sun angles. Ambient light remains in full shadow.
            float bias = uShadowTexelSize.x * 1.3 / max(vFaceUV.z, 0.24);
            float cmpDepth = shadowDepth - bias;
            vec2 sx = vec2(uShadowTexelSize.x, 0.0);
            vec2 sy = vec2(0.0, uShadowTexelSize.y);
            float lit = 0.0;
            lit += (cmpDepth <= texture2D(uShadowMap, shadowUv).r ? 1.0 : 0.0) * 0.36;
            lit += (cmpDepth <= texture2D(uShadowMap, shadowUv - sx).r ? 1.0 : 0.0) * 0.16;
            lit += (cmpDepth <= texture2D(uShadowMap, shadowUv + sx).r ? 1.0 : 0.0) * 0.16;
            lit += (cmpDepth <= texture2D(uShadowMap, shadowUv - sy).r ? 1.0 : 0.0) * 0.16;
            lit += (cmpDepth <= texture2D(uShadowMap, shadowUv + sy).r ? 1.0 : 0.0) * 0.16;
            float shadow_blocking = (1.0 - vTranslucency * 0.55) * vFaceUV.z * 0.69;
            visibility = 1.0 - uShadowStrength * shadow_blocking * (1.0 - lit);
        }
    }
    vec3 tint = mix(vec3(0.82, 0.90, 1.05), vec3(1.05, 1.01, 0.92),
                    clamp(vLighting * visibility - 0.18, 0.0, 1.0));
    vec3 color = tex.rgb * tint * vLighting * visibility;
    float t = clamp((vDist - uFogStart) / (uFogEnd - uFogStart), 0.0, 1.0);
    color = mix(color, uFogColor, t * t * (3.0 - 2.0 * t));
    gl_FragColor = vec4(color, 1.0);
}
";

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
"
    };
}

macro_rules! sky_radiance {
    () => {
        "
    float elevation = clamp(ray.y * 1.45, 0.0, 1.0);
    vec3 sky = mix(uSkyHorizon, uSkyTop, elevation);
    sky = mix(sky, uSkyBottom, clamp(-ray.y * 4.0, 0.0, 1.0));
    float light = dot(ray, uSunDir);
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
    float cover = clamp((density - 0.49) * 3.8, 0.0, 1.0);
    float edge = clamp((ray.y - 0.045) * 5.0, 0.0, 1.0);
    vec3 vapor = mix(uSkyHorizon, uSunColor, 0.62 * uSunOpacity);
    sky = mix(sky, vapor, cover * edge * 0.84 * clamp(travel, 0.0, 1.0));
"
    };
}

pub const FS_SKY: &str = concat!(
    atmosphere!(),
    "uniform sampler2D uClouds;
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
    "    gl_FragColor = vec4(sky, 1.0);
}
"
);

// Same interleaved layout as the block pass. The third attribute carries
// normalized water-column depth instead of ambient lighting on these quads.
pub const VS_WATER: &str = "attribute vec3 aPosition;
attribute vec2 aTexCoord;
attribute float aLight;
uniform mat4 uMVP;
varying vec3 vSurface;
varying float vDepth;
varying float vDist;
void main() {
    gl_Position = uMVP * vec4(aPosition, 1.0);
    vSurface = aPosition;
    vDepth = aLight;
    vDist = gl_Position.w;
}
";

macro_rules! water {
    ($sky:expr) => {
        concat!(
            atmosphere!(),
            "uniform sampler2D uClouds;
uniform sampler2D uTerrain;
uniform vec2 uOffset;
uniform vec2 uFog;
uniform float uBrightness;
varying vec3 vSurface;
varying float vDepth;
varying float vDist;
void main() {
    vec3 origin = vSurface;
    float wave = uPhase * 628.31853;
    float a = sin(vSurface.x * 2.2 + vSurface.z * 1.4 + wave);
    float b = cos(vSurface.z * 3.3 - vSurface.x * 1.2 - wave * 1.4);
    float c = cos(vSurface.x * 5.6 + vSurface.z * 4.8 + wave * 2.1);
    // Reduce short ripples in the distance before they turn into sparkling
    // single pixels. Keep the larger waves and their moving highlights.
    float fine = c * clamp(1.2 - vDist * 0.04, 0.0, 1.0);
    vec3 n = normalize(vec3(0.058 * a + 0.022 * fine, 1.0, 0.046 * b - 0.026 * fine));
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
    float caustic = clamp(1.0 - 4.5 * abs(a + b + fine * 0.46), 0.0, 1.0);
    water += vec3(0.22, 0.27, 0.19) * caustic * caustic * (1.0 - vDepth) * uSunOpacity;
    float glint = clamp((dot(ray, uSunDir) - 0.987) * 78.0, 0.0, 1.0);
    vec3 color = mix(water, sky, fresnel) + uSunColor * glint * glint * uSunOpacity * openSky * 0.56;
    float haze = clamp((vDist - uFog.x) / (uFog.y - uFog.x), 0.0, 1.0);
    float alpha = clamp(0.39 + 0.47 * vDepth + fresnel + haze, 0.0, 1.0);
    gl_FragColor = vec4(mix(color, uSkyHorizon, haze), alpha);
}
"
        )
    };
}

// The inexpensive pass skips secondary ray intersections and texture reads.
pub const FS_WATER: &str = water!("    vec3 sky = uSkyHorizon;");
// libgl does not lower GLSL loops yet. Unroll the bounded traversal with
// guards so the interpreter and VirGL can stop sampling after the first hit.
// The terrain sampler must use NEAREST. See surface::encode_clearance.
macro_rules! advance {
    () => {
        "
    if (height < probe.y && distance < 32.0) {
        probe = start + delta * distance;
        column = texture2D(uTerrain, clamp(probe.xz, 0.00390625, 0.99609375));
        height = column.a * 255.0;
        distance += max(32.0 - height, 0.65);
    }
"
    };
}
pub const FS_REFLECT: &str = water!(concat!(
    sky_radiance!(),
    "
    openSky *= 1.0 - cover * edge * 0.8;
    // Keep XZ in texture coordinates and Y in world units during traversal.
    vec3 scale = vec3(0.0078125, 1.0, 0.0078125);
    vec3 start = (origin - vec3(uOffset.x, 0.0, uOffset.y)) * scale;
    vec3 delta = ray * scale;
    vec3 probe = start;
    vec4 column = vec4(0.0);
    float height = 0.0;
    float distance = 0.05;
",
    advance!(),
    advance!(),
    advance!(),
    advance!(),
    advance!(),
    advance!(),
    advance!(),
    advance!(),
    advance!(),
    advance!(),
    "
    if (height >= probe.y) {
        // A reflected bank faces the viewer. Approximate its diffuse light
        // with that horizontal normal, retaining cool ambient light at dusk.
        float facing = max(ray.y * uSunDir.y - light, 0.0);
        vec3 ambient = vec3(0.54, 0.62, 0.73) * uBrightness;
        vec3 direct = uSunColor * facing * uSunOpacity * 0.54;
        vec3 bank = column.rgb * (ambient + direct);
        float fade = clamp((distance - 21.0) * 0.09, 0.0, 1.0);
        sky = mix(bank, sky, fade);
        openSky *= fade;
    }
"
));
