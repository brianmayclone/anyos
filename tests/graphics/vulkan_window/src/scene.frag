#version 450
layout(location = 0) in vec3 n;
layout(location = 1) in vec3 p;
layout(location = 0) out vec4 color;
void main() {
  float light = 0.35 + 0.65 * max(dot(normalize(n), vec3(0.48, 0.80, 0.36)), 0.0);
  color = vec4((0.5 + 0.5 * sin(p * 1.7)) * light, 1.0);
}
