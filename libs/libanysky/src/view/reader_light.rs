//! Light in the workshop of the island newspaper. The sun comes through the
//! window with soft shadows, everything else is mirrored from a picture of the
//! room (`reader_room`). How much of the room a corner sees travels in the
//! fraction of its kind of surface (`reader_bake`).

/// What the compiler of anyOS lacks is put in as text, see `shaders`.
macro_rules! sunny {
    ($to:literal, $x:literal, $y:literal) => {
        concat!("    vec4 ", $to, "t = texture2D(uShade, spot + vec2(", $x, ", ", $y, "));
    float ", $to, " = ", $to, "t.r * 0.99610 + ", $to, "t.g * 0.0038911 <= deep ? 1.0 : 0.0;
")
    };
}

pub const SOLID_VS: &str = "attribute vec3 aPos;
attribute vec3 aNormal;
attribute vec4 aPaint;
attribute vec4 aSkin;
uniform mat4 uModel;
uniform mat4 uView;
uniform mat4 uSunView;
uniform vec4 uLens;
varying vec3 vPoint;
varying vec3 vNormal;
varying vec3 vAcross;
varying vec3 vSun;
varying vec4 vPaint;
varying vec3 vSkin;
void main() {
    vec3 at = (uModel * vec4(aPos, 1.0)).xyz;
    vec3 a = abs(aNormal.y) <= 0.99 ? normalize(vec3(aNormal.z, 0.0, 0.0 - aNormal.x)) : vec3(1.0, 0.0, 0.0);
    a = a * cos(aSkin.w) + cross(aNormal, a) * sin(aSkin.w);
    vPoint = at;
    vNormal = (uModel * vec4(aNormal, 0.0)).xyz;
    vAcross = (uModel * vec4(a, 0.0)).xyz;
    vSun = (uSunView * vec4(at + normalize(vNormal) * 2.2, 1.0)).xyz;
    vPaint = aPaint;
    vSkin = aSkin.xyz;
    vec3 p = (uView * vec4(at, 1.0)).xyz;
    float w = 1.0 - p.z * 0.000625;
    gl_Position = vec4(p.xy * uLens.xy + uLens.zw * w, 0.0 - p.z * 0.0004, w);
}
";

pub const SOLID_FS: &str = concat!("varying vec3 vPoint;
varying vec3 vNormal;
varying vec3 vAcross;
varying vec3 vSun;
varying vec4 vPaint;
varying vec3 vSkin;
uniform vec3 uEye;
uniform vec3 uSun;
uniform vec4 uTubes;
uniform vec3 uTube;
uniform sampler2D uShade;
uniform sampler2D uSkin;
uniform sampler2D uPicture;
void main() {
    vec3 flat0 = normalize(vNormal);
    vec3 eye = normalize(uEye - vPoint);
    float kind = floor(vSkin.z);
    float open = vSkin.z - kind;
    float clear = vPaint.a >= 3.0 ? 1.0 : 0.0;
    float metal = vPaint.a <= 1.0 ? vPaint.a : 0.0;
    float wood = kind >= 5.5 && kind <= 6.5 ? 1.0 : 0.0;
    float cast = (kind >= 0.5 && kind <= 1.5) || kind >= 14.5 ? 1.0 : 0.0;
    float copper = kind >= 2.5 && kind <= 3.5 ? 1.0 : 0.0;
    float plain = kind <= 0.5 || (kind >= 9.5 && kind <= 10.5) ? 1.0 : 0.0;

    vec2 at = vSkin.xy * 0.00235;
    vec4 wide = texture2D(uSkin, at);
    vec2 next = at * (2.7 + cast * 1.6) + 0.31;
    vec4 fine = texture2D(uSkin, next);
    vec2 slope = vec2(texture2D(uSkin, next + vec2(0.0024, 0.0)).a - fine.a, texture2D(uSkin, next + vec2(0.0, 0.0024)).a - fine.a) * cast * 0.55;
    vec2 long0 = vec2(0.0, texture2D(uSkin, at + vec2(0.0, 0.0024)).b - wide.b) * wood * 1.1;
    vec2 brush = vec2(0.0, fine.r - 0.42) * (1.0 - cast) * (1.0 - wood) * (1.0 - plain) * 0.16;
    vec2 dent = (texture2D(uSkin, at * 0.6).ga - 0.5) * 0.10 * metal;
    slope = slope + long0 + brush + dent;
    vec3 across = normalize(vAcross - flat0 * dot(vAcross, flat0));
    vec3 n = normalize(flat0 + across * slope.x + cross(flat0, across) * slope.y);

    // Dirt stays where nobody wipes, edges and heads of screws are polished.
    vec3 base = vPaint.rgb * vPaint.rgb;
    float stain = wide.g;
    float dirt = clamp(1.25 - open * 1.35 + (stain - 0.5) * 0.55, 0.0, 1.0) * (1.0 - plain * 0.7);
    vec3 grime = mix(vec3(0.030, 0.019, 0.011), vec3(0.035, 0.050, 0.038), copper * clamp(stain * 2.0 - 0.9, 0.0, 1.0));
    base = base * mix(1.0, 0.66 + stain * 0.56, 1.0 - plain);
    base = base * mix(1.0, 0.34 + wide.b * 1.20, wood);
    base = base * mix(1.0, 0.80 + fine.r * 0.45, metal);
    base = mix(base, grime, dirt * 0.80);
    metal = metal * (1.0 - dirt * 0.65);
    float rough = mix(0.62, 0.235, metal) + (stain - 0.4) * 0.22 + fine.r * 0.10 + dirt * 0.28 + cast * 0.14;
    rough = rough + wood * (wide.r * 0.24 - 0.20) + plain * (vPaint.a <= 0.02 ? 0.16 : 0.0);
    rough = clamp(rough, 0.14, 0.92) * (1.0 - 0.9 * clear);

    // Nine looks at the picture of depths, each between four of its pixels.
    vec2 spot = vSun.xy * 1024.0 - 0.5;
    vec2 part = fract(spot);
    spot = (floor(spot) + 0.5) * 0.0009765625;
    float deep = vSun.z + 0.0016;
", sunny!("a0", "-0.00097656", "-0.00097656"), sunny!("a1", "0.0", "-0.00097656"), sunny!("a2", "0.00097656", "-0.00097656"),
sunny!("b0", "-0.00097656", "0.0"), sunny!("b1", "0.0", "0.0"), sunny!("b2", "0.00097656", "0.0"),
sunny!("c0", "-0.00097656", "0.00097656"), sunny!("c1", "0.0", "0.00097656"), sunny!("c2", "0.00097656", "0.00097656"), "    vec2 less = 1.0 - part;
    float lit = (a0 * less.x + a1 + a2 * part.x) * less.y + b0 * less.x + b1 + b2 * part.x + (c0 * less.x + c1 + c2 * part.x) * part.y;
    lit = lit * 0.25;

    float nv = max(dot(n, eye), 0.02);
    float nl = max(dot(n, uSun), 0.0) * lit * clamp(dot(flat0, uSun) * 8.0 + 0.4, 0.0, 1.0);
    vec3 h = normalize(uSun + eye);
    float nh = max(dot(n, h), 0.0);
    float vh = max(dot(eye, h), 0.1);
    float a2f = rough * rough * rough * rough;
    float d = nh * nh * (a2f - 1.0) + 1.00002;
    float shine = min(a2f / (d * d) / (4.0 * vh * vh * (rough + 0.5)), 20.0);
    vec3 f0 = mix(vec3(0.045, 0.045, 0.045), base, metal);
    vec3 sun = vec3(4.3, 3.55, 2.55);

    // The room, out of a picture with four kinds of polish.
    vec3 r = reflect(0.0 - eye, n);
    vec2 cell = vec2(0.5, 0.5) + 0.45 * r.xz / (1.0 + abs(r.y));
    cell = vec2(cell.x * 0.5 + (r.y >= 0.0 ? 0.0 : 0.5), cell.y * 0.25);
    float level = clamp(rough * 3.6 - 0.35, 0.0, 2.0);
    float level0 = floor(level);
    vec3 m0 = texture2D(uPicture, cell + vec2(0.0, level0 * 0.25)).rgb;
    vec3 m1 = texture2D(uPicture, cell + vec2(0.0, level0 * 0.25 + 0.25)).rgb;
    vec3 room = mix(m0 * m0, m1 * m1, level - level0) * 6.0;
    vec2 wall = vec2(0.5, 0.5) + 0.45 * n.xz / (1.0 + abs(n.y));
    vec3 dome = texture2D(uPicture, vec2(wall.x * 0.5 + (n.y >= 0.0 ? 0.0 : 0.5), wall.y * 0.25 + 0.75)).rgb;
    dome = dome * dome * 6.0;
    float shut = open * open * (1.6 - 0.6 * open);
    float edge = 1.0 - nv;
    edge = edge * edge * edge * edge * edge * (1.0 - rough);

    vec3 color = base * (1.0 - metal) * (dome * shut * 1.15 + sun * nl * 0.62);
    color = color + (f0 * (1.0 - 0.25 * rough) + edge * 0.8) * room * shut * 1.25 + f0 * shine * sun * nl;

    // The tube that is switched on shines on its neighbours.
    vec3 lamp = uTube - vPoint;
    float off = dot(lamp, lamp);
    float near = max(dot(n, lamp) / sqrt(off), 0.0) / (1.0 + off * 0.0006);
    color = color + vec3(3.4, 1.35, 0.32) * near * uTubes.a * (base * (1.0 - metal * 0.5) + f0 * 0.6) * open;
    float glow = clamp(vPaint.a - 1.0, 0.0, 1.0) * (1.0 - clear);
    float which = kind >= 3.5 && kind <= 4.5 ? uTubes.x : kind >= 4.5 && kind <= 5.5 ? uTubes.y : kind >= 6.5 && kind <= 7.5 ? uTubes.z : 1.0;
    vec3 cold = vPaint.rgb * vPaint.rgb;
    color = color + mix(vec3(0.10, 0.20, 0.27), cold * 7.0, which) * glow * (0.5 + 0.5 * nv);

    float cover = 1.0;
    float rim = 1.0 - nv;
    vec3 glass = room * (0.10 + 0.9 * edge) + vec3(1.0, 1.0, 1.0) * shine * nl * 0.5 + cold * (0.05 + rim * 0.28);
    color = mix(color, glass, clear);
    cover = mix(1.0, clamp((vPaint.a - 3.0) + rim * rim * 0.55 + shine * nl * 0.1 + dot(room, vec3(0.05, 0.05, 0.05)), 0.0, 1.0), clear);

    // Air between the camera and the back of the bench.
    color = mix(color, vec3(0.16, 0.115, 0.075), clamp((0.0 - vPoint.z - 260.0) * 0.0006, 0.0, 0.3));
    color = color * (color * 2.51 + 0.03) / (color * (color * 2.43 + 0.59) + 0.14);
    gl_FragColor = vec4(sqrt(clamp(color, 0.0, 1.0)), cover);
}
");

/// For computers without a graphics card. The paint is lit before.
pub const LIT_VS: &str = "attribute vec3 aPos;
attribute vec3 aNormal;
attribute vec4 aPaint;
uniform mat4 uModel;
uniform mat4 uView;
uniform vec4 uLens;
varying vec3 vLighting;
varying vec2 vTexCoord;
void main() {
    vec3 p = (uView * (uModel * vec4(aPos, 1.0))).xyz;
    vLighting = aPaint.rgb;
    vTexCoord = vec2(0.002, 0.002);
    float w = 1.0 - p.z * 0.000625;
    gl_Position = vec4(p.xy * uLens.xy + uLens.zw * w, 0.0 - p.z * 0.0004, w);
}
";

/// Names, steam and the room behind the bench, anywhere in the workshop.
pub const MARK_VS: &str = "attribute vec3 aPos;
attribute vec2 aUv;
attribute vec4 aColor;
uniform mat4 uModel;
uniform mat4 uView;
uniform vec4 uLens;
varying vec2 vUv;
varying vec4 vColor;
void main() {
    vec3 p = (uView * (uModel * vec4(aPos, 1.0))).xyz;
    vUv = aUv;
    vColor = aColor;
    float w = 1.0 - p.z * 0.000625;
    gl_Position = vec4(p.xy * uLens.xy + uLens.zw * w, 0.0 - p.z * 0.0004, w);
}
";

/// The type of the sheet, places are those of a flat picture.
pub const PRINT_VS: &str = "attribute vec2 aPos;
attribute vec2 aUv;
attribute vec4 aColor;
uniform mat4 uModel;
uniform mat4 uView;
uniform vec4 uLens;
uniform vec4 uSheet;
varying vec2 vUv;
varying vec4 vColor;
void main() {
    vec3 p = (uView * (uModel * vec4((aPos.x - uSheet.x) * uSheet.z, (aPos.y - uSheet.y) * uSheet.w, 0.5, 1.0))).xyz;
    vUv = aUv;
    vColor = aColor;
    float w = 1.0 - p.z * 0.000625;
    gl_Position = vec4(p.xy * uLens.xy + uLens.zw * w, 0.0 - p.z * 0.0004, w);
}
";

/// Cut into metal: dark in the depth, the edge away from the window is bright.
pub const PRINT_FS: &str = "varying vec2 vUv;
varying vec4 vColor;
uniform sampler2D uMask;
uniform float uSoft;
void main() {
    float ink = texture2D(uMask, vUv + vec2(uSoft, uSoft)).a + texture2D(uMask, vUv - vec2(uSoft, uSoft)).a;
    ink = (ink + texture2D(uMask, vUv + vec2(uSoft, 0.0 - uSoft)).a + texture2D(uMask, vUv + vec2(0.0 - uSoft, uSoft)).a) * 0.25;
    float lit = clamp(texture2D(uMask, vUv - 0.00125).a - ink, 0.0, 1.0) * 0.55;
    float cover = max(ink, lit);
    gl_FragColor = vec4(mix(vec3(1.0, 0.80, 0.58), vColor.rgb, ink / (ink + lit + 0.001)), cover * vColor.a);
}
";
