// SPDX-License-Identifier: MIT
// Between the samples of a program and the 48 kHz stereo floats of the mixer.
#ifndef LXE_SOUND_CONVERT_H
#define LXE_SOUND_CONVERT_H
#include "wire.h"

enum { RATE = 48000, TAPS = 32, PHASES = 256 };

// 0 if the format is not supported.
unsigned sample_size(uint8_t format);
bool spec_valid(struct spec s);
unsigned frame_size(struct spec s);
// Number in the protocol for a name such as "s16le", 255 if unknown.
uint8_t format_number(const char *name);

float read_sample(const uint8_t *p, uint8_t format);
void write_sample(uint8_t *p, uint8_t format, float v);
// Silence is not zero in every format.
void silence(uint8_t *p, uint8_t format, size_t bytes);

struct gains { // to stereo, and back to the channels of the program
    float left[WIRE_CHANNELS], right[WIRE_CHANNELS];
};
void mix_down(struct gains *g, const uint8_t *map, unsigned channels);
void mix_up(struct gains *g, const uint8_t *map, unsigned channels);

// Stereo from one rate to another. Feed a frame, then take what is ready.
struct resampler {
    uint32_t from, to;
    double at; // position of the next output frame, relative to the newest input
    float history[TAPS * 2][2];
    unsigned next;
    float *table; // NULL if both rates are the same
};
bool resampler_open(struct resampler *r, uint32_t from, uint32_t to);
void resampler_close(struct resampler *r);
void resampler_feed(struct resampler *r, const float in[2]);
bool resampler_take(struct resampler *r, float out[2]);
#endif
