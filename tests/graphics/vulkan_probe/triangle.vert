#version 450
// The lower left half of the picture.
layout(location = 0) out vec2 at;
void main() {
    vec2 p = vec2[](vec2(-1, -1), vec2(-1, 1), vec2(1, 1))[gl_VertexIndex];
    at = p * 0.5 + 0.5;
    gl_Position = vec4(p, 0, 1);
}
