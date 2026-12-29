//! FidelityFX Super Resolution 1.0: EASU makes a picture larger along its
//! edges, RCAS sharpens it. Written anew in GLSL without loops and functions
//! after the original, whose licence follows.
//!
//! Copyright (c) 2021 Advanced Micro Devices, Inc. All rights reserved.
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy
//! of this software and associated documentation files (the "Software"), to deal
//! in the Software without restriction, including without limitation the rights
//! to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
//! copies of the Software, and to permit persons to whom the Software is
//! furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in
//! all copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//! IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//! FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//! LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//! OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
//! THE SOFTWARE.

macro_rules! read {
    ($name:literal, $x:literal, $y:literal) => {
        concat!("    vec3 ", $name, " = texture2D(uScene, (base + vec2(", $x, ", ", $y, ")) * uTexel).rgb;
    float l", $name, " = ", $name, ".b * 0.5 + ", $name, ".r * 0.5 + ", $name, ".g;
")
    };
}

/// Direction and length of the edge at one of the four points around.
macro_rules! edge {
    ($weight:literal, $up:literal, $left:literal, $middle:literal, $right:literal, $down:literal) => {
        concat!("    part = ", $weight, ";
    way = vec2(l", $right, " - l", $left, ", l", $down, " - l", $up, ");
    most = max(max(abs(l", $right, " - l", $middle, "), abs(l", $middle, " - l", $left, ")), 0.00001);
    long = clamp(abs(way.x) / most, 0.0, 1.0);
    len += long * long * part;
    most = max(max(abs(l", $down, " - l", $middle, "), abs(l", $middle, " - l", $up, ")), 0.00001);
    long = clamp(abs(way.y) / most, 0.0, 1.0);
    len += long * long * part;
    dir += way * part;
")
    };
}

macro_rules! tap {
    ($name:literal, $x:literal, $y:literal) => {
        concat!("    off = vec2(", $x, ", ", $y, ") - pp;
    off = vec2(dot(off, dir), dot(off, vec2(dir.y * -1.0, dir.x))) * len2;
    d2 = min(dot(off, off), clip);
    wb = 0.4 * d2 - 1.0;
    wa = lob * d2 - 1.0;
    part = (1.5625 * wb * wb - 0.5625) * wa * wa;
    sum += vec4(", $name, " * part, part);
")
    };
}

pub const FS_EASU: &str = concat!("varying vec2 vUv;
uniform sampler2D uScene;
uniform vec2 uTexel;
void main() {
    vec2 pp = vUv / uTexel - 0.5;
    vec2 base = floor(pp);
    pp = pp - base;
    base = base + 0.5;
", read!("b", "0.0", "-1.0"), read!("c", "1.0", "-1.0"), read!("e", "-1.0", "0.0"), read!("f", "0.0", "0.0"), read!("g", "1.0", "0.0"), read!("h", "2.0", "0.0"),
read!("i", "-1.0", "1.0"), read!("j", "0.0", "1.0"), read!("k", "1.0", "1.0"), read!("l", "2.0", "1.0"), read!("n", "0.0", "2.0"), read!("o", "1.0", "2.0"),
"    vec2 dir = vec2(0.0);
    vec2 way = vec2(0.0);
    float len = 0.0;
    float part = 0.0;
    float most = 0.0;
    float long = 0.0;
", edge!("(1.0 - pp.x) * (1.0 - pp.y)", "b", "e", "f", "g", "j"), edge!("pp.x * (1.0 - pp.y)", "c", "f", "g", "h", "k"), edge!("(1.0 - pp.x) * pp.y", "f", "i", "j", "k", "n"), edge!("pp.x * pp.y", "g", "j", "k", "l", "o"),
"    float size = dot(dir, dir);
    dir = size < 0.0000305 ? vec2(1.0, 0.0) : dir * inversesqrt(max(size, 0.0000305));
    len = len * 0.5;
    len = len * len;
    float stretch = 1.0 / max(abs(dir.x), abs(dir.y));
    vec2 len2 = vec2(1.0 + (stretch - 1.0) * len, 1.0 - 0.5 * len);
    float lob = 0.5 - 0.29 * len;
    float clip = 1.0 / lob;
    vec4 sum = vec4(0.0);
    vec2 off = vec2(0.0);
    float d2 = 0.0;
    float wa = 0.0;
    float wb = 0.0;
", tap!("b", "0.0", "-1.0"), tap!("c", "1.0", "-1.0"), tap!("i", "-1.0", "1.0"), tap!("j", "0.0", "1.0"), tap!("f", "0.0", "0.0"), tap!("e", "-1.0", "0.0"),
tap!("k", "1.0", "1.0"), tap!("l", "2.0", "1.0"), tap!("h", "2.0", "0.0"), tap!("g", "1.0", "0.0"), tap!("o", "1.0", "2.0"), tap!("n", "0.0", "2.0"),
"    vec3 low = min(min(f, g), min(j, k));
    vec3 high = max(max(f, g), max(j, k));
    gl_FragColor = vec4(clamp(sum.rgb / sum.a, low, high), 1.0);
}
");

pub const FS_RCAS: &str = "varying vec2 vUv;
uniform sampler2D uScene;
uniform vec2 uTexel;
uniform float uSharp;
void main() {
    vec3 e = texture2D(uScene, vUv).rgb;
    vec3 b = texture2D(uScene, vUv - vec2(0.0, uTexel.y)).rgb;
    vec3 d = texture2D(uScene, vUv - vec2(uTexel.x, 0.0)).rgb;
    vec3 f = texture2D(uScene, vUv + vec2(uTexel.x, 0.0)).rgb;
    vec3 h = texture2D(uScene, vUv + vec2(0.0, uTexel.y)).rgb;
    vec3 low = min(min(b, d), min(f, h));
    vec3 high = max(max(b, d), max(f, h));
    vec3 dark = min(low, e) / max(high * 4.0, vec3(0.0001));
    vec3 lit = (vec3(1.0) - max(high, e)) / min(low * 4.0 - 4.0, vec3(-0.0001));
    vec3 lobes = max(dark * -1.0, lit);
    float lobe = clamp(max(max(lobes.r, lobes.g), lobes.b), -0.1875, 0.0) * uSharp;
    gl_FragColor = vec4((lobe * (b + d + h + f) + e) / (4.0 * lobe + 1.0), 1.0);
}
";
