// SPDX-License-Identifier: MIT
// What the card has to draw, and the same calculated on the processor.
//
// The scene has 27 cubes with checked faces around a camera that turns. Its
// pixels are found with rays here and with triangles and a depth buffer on the
// card, so both ways have only the numbers below in common.
// The work is a chain of whole numbers for each pixel. It has one right result.
#ifndef SCENE_H
#define SCENE_H
#include <math.h>
#include <stdint.h>
#include <stdlib.h>

enum { WIDTH = 640, HEIGHT = 480, CUBES = 27, CORNERS = 36, WORK_SIDE = 1024, TOLERANCE = 2 };
#define SPACING 1.6f
#define NEAR_PLANE 0.5f
#define FAR_PLANE 30.0f
#define ZOOM 1.8f // one divided by the tangent of half the angle of view

// Goes to the shaders as it is: 16 floats by columns, then four numbers.
typedef struct { float clip[16]; uint32_t rounds, seed, unused[2]; } Constants;
typedef struct { float eye[3], right[3], up[3], ahead[3]; } Camera;

static float dot3(const float *a, const float *b) { return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]; }
static void unit(float *v) {
    float l = sqrtf(dot3(v, v));
    for (int i = 0; i < 3; i++) v[i] /= l;
}
static void cross3(float *o, const float *a, const float *b) {
    o[0] = a[1] * b[2] - a[2] * b[1], o[1] = a[2] * b[0] - a[0] * b[2], o[2] = a[0] * b[1] - a[1] * b[0];
}
static Camera camera(float angle) {
    Camera c = {.eye = {7 * cosf(angle), 3.1f, 7 * sinf(angle)}};
    const float top[3] = {0, 1, 0};
    for (int i = 0; i < 3; i++) c.ahead[i] = -c.eye[i];
    unit(c.ahead);
    cross3(c.right, c.ahead, top), unit(c.right);
    cross3(c.up, c.right, c.ahead);
    return c;
}
// down: 1 where y points down in the picture (Vulkan), otherwise 0.
static inline Constants constants(float angle, int down) {
    Camera c = camera(angle);
    Constants k = {.rounds = 0};
    const float range = FAR_PLANE / (FAR_PLANE - NEAR_PLANE), flip = down ? -1.0f : 1.0f;
    for (int i = 0; i < 3; i++) {
        k.clip[i * 4] = c.right[i] * ZOOM * HEIGHT / WIDTH;
        k.clip[i * 4 + 1] = c.up[i] * ZOOM * flip;
        k.clip[i * 4 + 2] = c.ahead[i] * range;
        k.clip[i * 4 + 3] = c.ahead[i];
    }
    k.clip[12] = -dot3(c.right, c.eye) * ZOOM * HEIGHT / WIDTH;
    k.clip[13] = -dot3(c.up, c.eye) * ZOOM * flip;
    k.clip[14] = (-dot3(c.ahead, c.eye) - NEAR_PLANE) * range;
    k.clip[15] = -dot3(c.ahead, c.eye);
    return k;
}

// What a ray meets: 0 for nothing, else cube, face and field in one number.
static uint32_t meet(const Camera *c, float x, float y) {
    float d[3], best = 1e9f;
    uint32_t found = 0;
    const float h = (x / WIDTH * 2 - 1) / (ZOOM * HEIGHT / WIDTH), v = (1 - y / HEIGHT * 2) / ZOOM;
    for (int i = 0; i < 3; i++) d[i] = c->ahead[i] + c->right[i] * h + c->up[i] * v;
    for (uint32_t cube = 0; cube < CUBES; cube++) {
        const float at[3] = {((int)(cube % 3) - 1) * SPACING, ((int)(cube / 3 % 3) - 1) * SPACING, ((int)(cube / 9) - 1) * SPACING};
        float in = 0, out = 1e9f;
        int axis = 0;
        for (int i = 0; i < 3; i++) {
            float a = (at[i] - 0.5f - c->eye[i]) / d[i], b = (at[i] + 0.5f - c->eye[i]) / d[i];
            if (a > b) { float t = a; a = b, b = t; }
            if (a > in) in = a, axis = i;
            if (b < out) out = b;
        }
        if (in >= out || in >= best || in <= 0) continue;
        best = in;
        float p[3];
        for (int i = 0; i < 3; i++) p[i] = c->eye[i] + d[i] * in - at[i] + 0.5f;
        uint32_t field = ((uint32_t)(int)floorf(p[(axis + 1) % 3] * 4) + (uint32_t)(int)floorf(p[(axis + 2) % 3] * 4)) & 1;
        found = 1 + cube * 16 + axis * 4 + (d[axis] > 0 ? 2 : 0) + field;
    }
    return found;
}
// The color of the shaders, red in the lowest byte.
static uint32_t color(uint32_t met) {
    if (!met) return 0xff331a0d; // 0.05, 0.1, 0.2
    met--;
    const uint32_t cube = met / 16, axis = met / 4 % 4;
    const float light = (met & 2 ? 0.55f : 1.0f) * (1.0f - 0.2f * axis) * (met & 1 ? 0.5f : 1.0f);
    const float part[3] = {0.4f + 0.3f * (cube % 3), 0.4f + 0.3f * (cube / 3 % 3), 0.4f + 0.3f * (cube / 9)};
    uint32_t all = 0xff000000;
    for (int i = 0; i < 3; i++) all |= (uint32_t)(part[i] * light * 255 + 0.5f) << 8 * i;
    return all;
}
static int differs(uint32_t a, uint32_t b) {
    for (int i = 0; i < 32; i += 8)
        if (abs((int)(a >> i & 255) - (int)(b >> i & 255)) > TOLERANCE) return 1;
    return 0;
}

typedef struct { unsigned checked, wrong, cubes; } Result;
// Pixels that an edge passes through can go either way and do not count.
static inline Result compare(const uint32_t *pixels, float angle) {
    const Camera c = camera(angle);
    Result r = {0, 0, 0};
    for (int y = 0; y < HEIGHT; y++) for (int x = 0; x < WIDTH; x++) {
        const float near_by = 0.07f, px = x + 0.5f, py = y + 0.5f;
        uint32_t met = meet(&c, px, py);
        if (meet(&c, px - near_by, py - near_by) != met || meet(&c, px + near_by, py - near_by) != met ||
            meet(&c, px - near_by, py + near_by) != met || meet(&c, px + near_by, py + near_by) != met) continue;
        r.checked++, r.cubes += met != 0;
        r.wrong += differs(pixels[y * WIDTH + x], color(met));
    }
    return r;
}

static uint32_t result(uint32_t x, uint32_t y, uint32_t rounds, uint32_t seed) {
    uint32_t h = y * WORK_SIDE + x + seed;
    for (uint32_t i = 0; i < rounds; i++) h = h * 1664525u + 1013904223u, h ^= h >> 13;
    return h;
}
// One pixel in each field of 8 by 8, a different one in each.
static inline Result compare_work(const uint32_t *pixels, uint32_t rounds, uint32_t seed) {
    Result r = {0, 0, 0};
    for (uint32_t y = 0; y < WORK_SIDE; y += 8) for (uint32_t x = 0; x < WORK_SIDE; x += 8) {
        uint32_t px = x + (x / 8 * 5 + y / 8) % 8, py = y + (y / 8 * 3 + x / 8) % 8;
        r.checked++, r.wrong += pixels[py * WORK_SIDE + px] != result(px, py, rounds, seed);
    }
    return r;
}
#endif
