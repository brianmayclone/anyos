varying vec2 vTexCoord;
varying float vLighting;
varying float vDist;
varying vec4 vShadowCoord;
varying float vTranslucency;
varying vec3 vFaceUV;
varying vec3 vTangentSun;
varying vec2 vPatch;
uniform sampler2D uTexture;
uniform sampler2D uNormalMap;
uniform sampler2D uVariation;
uniform sampler2D uShadowMap;
uniform vec3 uFogColor;
uniform float uFogStart;
uniform float uFogEnd;
uniform vec2 uShadowTexelSize;
uniform float uShadowStrength;
void main() {
    vec2 face = floor(vTexCoord * vec2(16.0, 8.0));
    vec2 tiled = (face + fract(vFaceUV.xy) * 0.984375 + 0.0078125) * vec2(0.0625, 0.125);
    if (vTexCoord.x < 0.0) {
        tiled = vec2(-vTexCoord.x, vTexCoord.y);
    }
    vec4 tex = texture2D(uTexture, tiled);
    vec4 material = texture2D(uNormalMap, tiled);
    vec3 n = material.rgb * 2.0 - 1.0;
    float relief = max(dot(n, vTangentSun), 0.0) - vFaceUV.z;
    float close = clamp(1.25 - vDist * 0.065, 0.0, 1.0);
    // Reuse the periodic sky noise at fixed world coordinates to break up
    // repeated tiles. The material mask confines the tint to natural areas.
    float patch = (texture2D(uVariation, fract(vPatch)).r - 0.43) * material.a;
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
    float light = vLighting * visibility * (1.0 + relief * close * 0.56 * visibility);
    float soften = (tex.a - 0.502) * material.a * (1.0 - close);
    vec3 color = (tex.rgb + soften) * tint * light * (vec3(1.0) + vec3(0.70, 0.32, -0.22) * patch);
    float t = clamp((vDist - uFogStart) / (uFogEnd - uFogStart), 0.0, 1.0);
    color = mix(color, uFogColor, t * t * (3.0 - 2.0 * t));
    gl_FragColor = vec4(color, 1.0);
}
