// The first output sample sits on the first input, not a quarter texel
// before it. Truncate each horizontal mean before vertical interpolation.
precision highp float;
varying vec2 uv;
uniform vec4 sizes;
uniform sampler2D image;
void main() {
    vec2 pos = floor(uv * sizes.zw) * 0.5;
    vec2 part = fract(pos);
    vec2 origin = floor(pos) + vec2(0.5);
    vec3 a = texture2D(image, origin / sizes.xy).rgb;
    vec3 b = texture2D(image, (origin + vec2(1.0, 0.0)) / sizes.xy).rgb;
    vec3 c = texture2D(image, (origin + vec2(0.0, 1.0)) / sizes.xy).rgb;
    vec3 d = texture2D(image, (origin + vec2(1.0)) / sizes.xy).rgb;
    vec3 top = floor(mix(a, b, part.x) * 255.0 + 0.0001);
    vec3 bottom = floor(mix(c, d, part.x) * 255.0 + 0.0001);
    gl_FragColor = vec4(floor(mix(top, bottom, part.y)) / 255.0, 1.0);
}
