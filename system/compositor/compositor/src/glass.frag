// Both inputs are the real scene behind the panel, in top-down UVs.
// surface = width, height, corner radius, dark appearance (0..1).
// light = local pointer xy in pixels, lens strength (0..1), motion (0..1).
precision highp float;
varying vec2 uv;
uniform vec4 surface;
uniform vec4 light;
uniform vec4 material; // x = fraction of diffuse light, 0.1..0.6
uniform sampler2D scene;
uniform sampler2D frost;

void main() {
    vec2 size = surface.xy;
    vec2 pos = uv * size;
    vec2 p = pos - size * 0.5;
    // Window geometry sets the silhouette. The short side of the glass
    // controls both the lens width and its optical thickness independently
    // of the corner radius. Cap both for large panes.
    vec2 inset = size * 0.5 - abs(p);
    float band = min(76.0, 0.375 * min(size.x, size.y));
    float inner = min(inset.x, inset.y);
    float r = surface.z;
    vec2 corner = max(vec2(r) - inset, vec2(0.0));
    float radial = sqrt(corner.x * corner.x + corner.y * corner.y + 0.0001);
    float depth = max(r - radial, 0.0) + max(inner - r, 0.0);
    // Widen normals toward the interior so a tight corner never cuts
    // the refraction off at the client radius or exposes a diagonal seam.
    float curve = r + max(band - r, 0.0) * clamp(inner / band, 0.0, 1.0);
    vec2 slope = max(vec2(curve) - inset, vec2(0.0));
    vec2 normal = slope * clamp(p, -1.0, 1.0) / sqrt(slope.x*slope.x + slope.y*slope.y + 0.0001);

    // Normal to the quartic profile s^4 + z^4 = 1. Its centre is
    // tangent to the flat interior. Trace the refracted view ray into the
    // actual desktop using Snell's law, with an air/glass ratio of 1/1.49.
    float s = clamp(1.0 - depth / band, 0.0, 1.0);
    float z = sqrt(sqrt(max(1.0 - s*s*s*s, 0.000001)));
    float a = s*s*s;
    float b = z*z*z;
    float inv = 1.0 / sqrt(a*a + b*b);
    float si = a * inv;
    float ci = b * inv;
    float st = si / 1.49;
    float ct = sqrt(1.0 - st*st);
    float shift = (si*ct - ci*st) / (ci*ct + si*st);
    float bend = si*si * light.z;
    float thickness = band * (1.34 + 0.28 * clamp((band - 12.0) / 12.0, 0.0, 1.0) + 0.24 * light.w);
    vec2 delta = normal * (shift * thickness * light.z) / size;

    // Spectral spread follows the refracted ray and vanishes on the flat.
    float spread = min(0.108, 3.8 / band);
    vec2 redUV = uv - delta * (1.0 - spread);
    vec2 blueUV = uv - delta * (1.0 + spread);
    float red = texture2D(scene, redUV).r;
    float green = texture2D(scene, uv - delta).g;
    float blue = texture2D(scene, blueUV).b;
    vec3 sharp = vec3(red, green, blue);
    vec3 soft = texture2D(frost, uv).rgb;
    float luma = dot(soft, vec3(0.2126, 0.7152, 0.0722));
    vec3 color = mix(sharp, soft, material.x * (1.0 - bend));
    vec3 tint = mix(vec3(0.97, 0.98, 1.0), vec3(0.04, 0.05, 0.08), surface.w);
    float contrast = mix(1.0 - luma, luma, surface.w);
    color = mix(color, tint, (max(contrast - 0.57, 0.0) * 0.55) * (1.0 - bend));

    // Pointer-driven key light, with a subtler opposite reflection.
    vec2 ray = light.xy - pos;
    vec2 direction = ray / sqrt(ray.x * ray.x + ray.y * ray.y + 900.0);
    float facing = normal.x * direction.x + normal.y * direction.y;
    float specular = facing * facing;
    specular = specular * specular * (0.68 + 0.32 * facing);
    float rim = clamp(1.0 - depth / 2.4, 0.0, 1.0);
    float grazing = max(1.0 - ci, 0.0);
    float fresnel = 0.04 + 0.96 * grazing*grazing*grazing*grazing*grazing;
    float shine = (0.16 + 0.84 * specular) * (rim + fresnel * si + bend * 0.30);
    // Soft light from a bright neighbour enters the narrow convergence
    // band. No bloom or colour separation is applied to client content.
    float intensity = dot(sharp, vec3(0.2126, 0.7152, 0.0722));
    float glow = (intensity * 0.11 + max(luma - intensity, 0.0) * 0.19) * 4.0 * si * (1.0 - si);
    color = mix(color * (1.0 - bend * 0.14), vec3(1.0), clamp((shine + glow) * light.z, 0.0, 1.0));
    gl_FragColor = vec4(color, 1.0);
}
