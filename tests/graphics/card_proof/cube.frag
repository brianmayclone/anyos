#version 450
// SPDX-License-Identifier: MIT
layout(location = 0) in vec3 place;
layout(location = 1) flat in uint what;
layout(location = 0) out vec4 color;
void main() {
    uint n = what / 16, axis = what / 4 % 4;
    vec2 q = axis == 0 ? place.yz : axis == 1 ? place.zx : place.xy;
    ivec2 field = ivec2(floor(q * 4.0));
    float light = ((what & 2) != 0 ? 1.0 : 0.55) * (1.0 - 0.2 * float(axis)) * (((field.x + field.y) & 1) != 0 ? 0.5 : 1.0);
    color = vec4((0.4 + 0.3 * vec3(n % 3, n / 3 % 3, n / 9)) * light, 1.0);
}
