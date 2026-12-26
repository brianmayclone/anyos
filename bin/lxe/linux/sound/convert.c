// SPDX-License-Identifier: MIT
#define _GNU_SOURCE
#include "convert.h"
#include <math.h>
#include <stdlib.h>
#include <string.h>

enum kind { NONE, UNSIGNED, INTEGER, FLOAT };

// In the order of the protocol. `skip` are unused high bytes of a sample.
static const struct {
    const char *name;
    uint8_t size, skip;
    enum kind kind;
    bool big;
} FORMATS[] = {
    {"u8", 1, 0, UNSIGNED, false},
    {"aLaw", 0, 0, NONE, false},
    {"uLaw", 0, 0, NONE, false},
    {"s16le", 2, 0, INTEGER, false},
    {"s16be", 2, 0, INTEGER, true},
    {"float32le", 4, 0, FLOAT, false},
    {"float32be", 4, 0, FLOAT, true},
    {"s32le", 4, 0, INTEGER, false},
    {"s32be", 4, 0, INTEGER, true},
    {"s24le", 3, 0, INTEGER, false},
    {"s24be", 3, 0, INTEGER, true},
    {"s24-32le", 4, 1, INTEGER, false},
    {"s24-32be", 4, 1, INTEGER, true},
};
enum { COUNT = sizeof FORMATS / sizeof *FORMATS };

unsigned sample_size(uint8_t format) { return format < COUNT ? FORMATS[format].size : 0; }
unsigned frame_size(struct spec s) { return sample_size(s.format) * s.channels; }

bool spec_valid(struct spec s) {
    return sample_size(s.format) && s.channels >= 1 && s.channels <= WIRE_CHANNELS &&
           s.rate >= 1 && s.rate <= 384000;
}

uint8_t format_number(const char *name) {
    for (unsigned i = 0; i < COUNT; ++i)
        if (FORMATS[i].size && !strcmp(name, FORMATS[i].name)) return i;
    return 255;
}

float read_sample(const uint8_t *p, uint8_t format) {
    if (FORMATS[format].kind == UNSIGNED) return (p[0] - 128) / 128.0f;
    unsigned size = FORMATS[format].size, bits = 8 * (size - FORMATS[format].skip);
    uint32_t v = 0;
    for (unsigned i = 0; i < size; ++i)
        v |= (uint32_t)p[FORMATS[format].big ? size - 1 - i : i] << 8 * i;
    if (FORMATS[format].kind == FLOAT) {
        float f;
        memcpy(&f, &v, sizeof f);
        return isfinite(f) ? f : 0;
    }
    return (int32_t)(v << (32 - bits)) / 2147483648.0f;
}

void write_sample(uint8_t *p, uint8_t format, float f) {
    f = f > 1 ? 1 : f < -1 ? -1 : f;
    if (FORMATS[format].kind == UNSIGNED) {
        p[0] = (uint8_t)lrintf(128 + f * 127);
        return;
    }
    unsigned size = FORMATS[format].size, bits = 8 * (size - FORMATS[format].skip);
    uint32_t v;
    if (FORMATS[format].kind == FLOAT)
        memcpy(&v, &f, sizeof v);
    else
        v = (uint32_t)(int32_t)llrint((double)f * ((1u << (bits - 1)) - 1));
    for (unsigned i = 0; i < size; ++i)
        p[FORMATS[format].big ? size - 1 - i : i] = v >> 8 * i;
}

void silence(uint8_t *p, uint8_t format, size_t bytes) {
    memset(p, FORMATS[format].kind == UNSIGNED ? 128 : 0, bytes);
}

// Positions of the protocol: 0 mono, 1 front left, 2 front right, 3 front
// center, 4 rear center, 5 rear left, 6 rear right, 7 low frequencies,
// 8 and 9 left and right of the center, 10 and 11 side left and right.
static void sides(uint8_t position, float *left, float *right) {
    switch (position) {
    case 1: case 8: *left = 1; *right = 0; break;
    case 2: case 9: *left = 0; *right = 1; break;
    case 5: case 10: *left = 0.7071f; *right = 0; break;
    case 6: case 11: *left = 0; *right = 0.7071f; break;
    case 7: *left = *right = 0; break; // the output has no such speaker
    case 0: *left = *right = 1; break;
    default: *left = *right = 0.7071f;
    }
}

void mix_down(struct gains *g, const uint8_t *map, unsigned channels) {
    float left = 0, right = 0;
    for (unsigned i = 0; i < channels; ++i) {
        sides(map[i], &g->left[i], &g->right[i]);
        left += g->left[i];
        right += g->right[i];
    }
    // Six full channels must not be louder than the output can be.
    float most = left > right ? left : right;
    for (unsigned i = 0; most > 1 && i < channels; ++i) {
        g->left[i] /= most;
        g->right[i] /= most;
    }
}

void mix_up(struct gains *g, const uint8_t *map, unsigned channels) {
    for (unsigned i = 0; i < channels; ++i) {
        sides(map[i], &g->left[i], &g->right[i]);
        float sum = g->left[i] + g->right[i];
        if (g->left[i] > 0 && g->right[i] > 0) {
            g->left[i] /= sum;
            g->right[i] /= sum;
        }
    }
}

bool resampler_open(struct resampler *r, uint32_t from, uint32_t to) {
    memset(r, 0, sizeof *r);
    r->from = from;
    r->to = to;
    if (from == to) return true;
    r->table = malloc(sizeof(float) * TAPS * (PHASES + 1));
    if (!r->table) return false;
    // Windowed sinc. Below the lower of both rates, or tones fold back.
    double cut = from > to ? (double)to / from * 0.95 : 0.95;
    for (unsigned phase = 0; phase <= PHASES; ++phase) {
        double sum = 0;
        float *row = r->table + phase * TAPS;
        for (unsigned i = 0; i < TAPS; ++i) {
            double x = i - (TAPS / 2 - 1) - (double)phase / PHASES;
            double w = x / (TAPS / 2);
            double window = fabs(w) >= 1 ? 0 : 0.42 + 0.5 * cos(M_PI * w) + 0.08 * cos(2 * M_PI * w);
            double sinc = x == 0 ? 1 : sin(M_PI * x * cut) / (M_PI * x * cut);
            row[i] = (float)(sinc * window);
            sum += row[i];
        }
        for (unsigned i = 0; i < TAPS; ++i) row[i] /= (float)sum;
    }
    r->at = 1;
    return true;
}

void resampler_close(struct resampler *r) {
    free(r->table);
    r->table = NULL;
}

void resampler_feed(struct resampler *r, const float in[2]) {
    // Twice, so that the newest frames are always in one piece.
    for (unsigned copy = 0; copy < 2; ++copy)
        memcpy(r->history[r->next + copy * TAPS], in, sizeof(float[2]));
    r->next = (r->next + 1) % TAPS;
    r->at -= 1;
}

bool resampler_take(struct resampler *r, float out[2]) {
    if (!r->table) {
        if (r->at > -1) return false;
        memcpy(out, r->history[(r->next + TAPS - 1) % TAPS], sizeof(float[2]));
        r->at += 1;
        return true;
    }
    if (r->at >= 0) return false;
    // The position lies between two frames in the middle of the history.
    double where = (r->at + 1) * PHASES;
    unsigned phase = (unsigned)where;
    float part = (float)(where - phase);
    const float *a = r->table + phase * TAPS, *b = a + TAPS;
    float (*frames)[2] = r->history + r->next;
    float left = 0, right = 0;
    for (unsigned i = 0; i < TAPS; ++i) {
        float c = a[i] + (b[i] - a[i]) * part;
        left += frames[i][0] * c;
        right += frames[i][1] * c;
    }
    out[0] = left;
    out[1] = right;
    r->at += (double)r->from / r->to;
    return true;
}
