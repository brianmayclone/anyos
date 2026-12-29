#version 450
// SPDX-License-Identifier: MIT
// One unit-width line through each row or column of the 64 x 64 target.
void main() {
    if (gl_InstanceIndex == 2) {
        // Two crossing diagonals for the raw sample comparison.
        float x = (gl_VertexIndex & 1) == 0 ? -1.0 : 1.0;
        gl_Position = vec4(x, gl_VertexIndex < 2 ? x : -x, 0.5, 1.0);
        return;
    }
    float center = (float(gl_VertexIndex / 2) + 0.5) / 32.0 - 1.0;
    float endPoint = (gl_VertexIndex & 1) == 0 ? -1.0 : 1.0;
    vec2 p = vec2(endPoint, center);
    gl_Position = vec4(gl_InstanceIndex == 0 ? p : p.yx, 0.5, 1.0);
}
