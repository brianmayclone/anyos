// sizes.xy is the source size, sizes.zw the destination size.
precision highp float;
varying vec2 uv;
uniform vec4 sizes;
uniform sampler2D image;
void main() {
    vec2 origin = floor(uv * sizes.zw) * 2.0 + vec2(0.5);
    // Clamp repeats an unpaired row or column on odd-sized inputs.
    vec3 a = texture2D(image, origin / sizes.xy).rgb;
    vec3 b = texture2D(image, (origin + vec2(1.0, 0.0)) / sizes.xy).rgb;
    vec3 c = texture2D(image, (origin + vec2(0.0, 1.0)) / sizes.xy).rgb;
    vec3 d = texture2D(image, (origin + vec2(1.0)) / sizes.xy).rgb;
    gl_FragColor = vec4(floor((a + b + c + d) * 63.75 + 0.0001) / 255.0, 1.0);
}
