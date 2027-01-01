// stepRadius.xy is one texel along the current axis, z the radius.
precision highp float;
varying vec2 uv;
uniform vec4 stepRadius;
uniform sampler2D image;
void main() {
    vec2 delta = stepRadius.xy;
    float radius = stepRadius.z;
    vec3 total = texture2D(image, uv).rgb;
    // PAIRS
    // Restore the integer sum before division. Like the desktop box filter
    // each axis truncates independently, even before the next pass.
    vec3 bytes = floor(total * 255.0 + 0.5);
    gl_FragColor = vec4(floor(bytes / (2.0 * radius + 1.0) + 0.0001) / 255.0, 1.0);
}
