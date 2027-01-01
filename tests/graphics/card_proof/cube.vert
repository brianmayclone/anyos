#version 450
// SPDX-License-Identifier: MIT
layout(push_constant) uniform K { mat4 clip; uint rounds; uint seed; } k;
layout(location = 0) out vec3 place;
layout(location = 1) flat out uint what;
const vec2 QUAD[6] = vec2[](vec2(0, 0), vec2(1, 0), vec2(1, 1), vec2(0, 0), vec2(1, 1), vec2(0, 1));
void main() {
    uint id = gl_VertexIndex, cube = gl_InstanceIndex, face = id / 6, axis = face / 2, side = face & 1;
    vec2 q = QUAD[id % 6];
    vec3 p = axis == 0 ? vec3(side, q.x, q.y) : axis == 1 ? vec3(q.y, side, q.x) : vec3(q.x, q.y, side);
    vec3 middle = (vec3(cube % 3, cube / 3 % 3, cube / 9) - 1.0) * 1.6;
    place = p, what = cube * 16 + axis * 4 + side * 2;
    gl_Position = k.clip * vec4(middle + p - 0.5, 1.0);
}
