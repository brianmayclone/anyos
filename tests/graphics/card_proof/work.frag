#version 450
// SPDX-License-Identifier: MIT
layout(push_constant) uniform K { mat4 clip; uint rounds; uint seed; } k;
layout(location = 0) out uint result;
void main() {
    uint h = uint(gl_FragCoord.y) * 1024 + uint(gl_FragCoord.x) + k.seed;
    for (uint i = 0; i < k.rounds; i++) { h = h * 1664525 + 1013904223; h ^= h >> 13; }
    result = h;
}
