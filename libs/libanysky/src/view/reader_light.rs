//! Light in the reader's workshop. The window and the fill panel are evaluated
//! along the reflected ray so they move across the teeth as the wheels turn.
//! The direct light uses GGX, Schlick Fresnel and Smith masking. As in the
//! island shader, the paint is approximately sRGB and the lighting is linear.

pub const FRAGMENT: &str = "varying vec3 vNormal;
varying vec3 vPoint;
varying vec3 vTool;
varying vec4 vPaint;
void main() {
    vec3 eye = normalize(vec3(0.0, 0.0, 1600.0) - vPoint);
    float glow = clamp(vPaint.a - 1.0, 0.0, 1.0);
    float metal = vPaint.a <= 1.0 ? vPaint.a : 0.0;
    vec3 base = vPaint.rgb * vPaint.rgb;

    // Fine tool marks break up the reflections. The broad grain also dulls
    // patches of brass and deepens the colour of the lacquer between them.
    float bands = sin(vTool.y * 2.17 + vTool.z * 0.42 + vTool.x * 0.032);
    float grain = sin(dot(vTool, vec3(0.113, 0.53, 0.19))) * sin(dot(vTool, vec3(0.042, 0.125, 0.37)));
    float fleck = fract(sin(dot(floor(vTool), vec3(2.31, 7.17, 1.71))) * 71.7) - 0.5;
    vec3 n = normalize(vNormal + vec3(fleck, bands, grain) * (0.011 + 0.013 * metal));
    base = base * (1.0 + 0.075 * grain + 0.042 * bands + 0.085 * fleck);
    float rough = clamp(mix(0.66, 0.265, metal) + 0.058 * grain + 0.095 * fleck, 0.22, 0.8);

    vec3 sun = normalize(vec3(-0.72, 0.84, 0.61));
    vec3 halfWay = normalize(sun + eye);
    float nv = max(0.015, dot(n, eye));
    float nl = max(0.0, dot(n, sun));
    float nh = max(0.0, dot(n, halfWay));
    float vh = max(0.0, dot(eye, halfWay));
    float a2 = rough * rough * rough * rough;
    float d = nh * nh * (a2 - 1.0) + 1.00001;
    float distribution = a2 / (3.141593 * d * d);
    float k = (rough + 1.0) * (rough + 1.0) * 0.125;
    float visibility = 0.25 / ((nv * (1.0 - k) + k) * (nl * (1.0 - k) + k));
    vec3 f0 = mix(vec3(0.04, 0.04, 0.04), base, metal);
    float grazing = 1.0 - vh;
    vec3 fresnel = f0 + (1.0 - f0) * (grazing * grazing * grazing * grazing * grazing);
    vec3 diffuse = base * (1.0 - metal) * (1.0 - fresnel);
    vec3 color = (diffuse * 0.31831 + fresnel * distribution * visibility) * nl * vec3(3.4, 2.84, 2.34);

    // Approximate a rough reflection of the workshop by widening the edges
    // of its rectangular lights and softening the mullions.
    vec3 ray = reflect(eye * -1.0, n);
    float sky = clamp(ray.y * 1.6 + 0.4, 0.0, 1.0);
    vec3 room = mix(vec3(0.14, 0.074, 0.04), vec3(0.52, 0.47, 0.43), sky);
    vec2 pane = ray.xy + vec2(0.53, -0.40) + vPoint.xy * 0.00044;
    float blur = 0.02 + 0.38 * rough * rough;
    float window = clamp(0.5 + min(0.36 - abs(pane.x), 0.42 - abs(pane.y)) / blur, 0.0, 1.0);
    float bars = clamp(min(abs(pane.x), abs(pane.y)) / blur, 0.0, 1.0);
    float rim = clamp(0.5 + min(0.10 - abs(ray.x - 0.77), 0.68 - abs(ray.y)) / blur, 0.0, 1.0);
    room = room + (window * (0.26 + 0.74 * bars) * vec3(4.4, 3.8, 3.1) + rim * vec3(1.24, 1.51, 1.81)) * max(0.0, ray.z * 2.0);
    float rimAngle = 1.0 - nv;
    vec3 edge = f0 + (1.0 - f0) * (rimAngle * rimAngle * rimAngle * rimAngle * rimAngle);
    vec3 bounce = mix(vec3(0.22, 0.12, 0.068), vec3(0.71, 0.66, 0.60), n.y * 0.5 + 0.5);
    color = color + diffuse * bounce + edge * room * (1.0 - 0.65 * rough);
    color = color + base * glow * (0.75 + 2.25 * nv * nv);

    color = color * (color * 2.51 + 0.03) / (color * (color * 2.43 + 0.59) + 0.14);
    // Undo the initial squaring without the software renderer's approximate power curve.
    gl_FragColor = vec4(sqrt(clamp(color, 0.0, 1.0)), 1.0);
}
";
