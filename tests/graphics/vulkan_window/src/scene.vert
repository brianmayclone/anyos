#version 450
layout(location = 0) in vec3 place;
layout(location = 1) in vec3 normal;
layout(push_constant) uniform Turn { mat4 all; };
layout(location = 0) out vec3 n;
layout(location = 1) out vec3 p;
void main() { gl_Position = all * vec4(place, 1.0); n = normal; p = place; }
