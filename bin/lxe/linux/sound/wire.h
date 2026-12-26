// SPDX-License-Identifier: MIT
// Values of the native PulseAudio protocol: a type byte, then big-endian data.
#ifndef LXE_SOUND_WIRE_H
#define LXE_SOUND_WIRE_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

enum { WIRE_CHANNELS = 32, WIRE_NONE = 0xffffffff };

struct spec {
    uint8_t format, channels;
    uint32_t rate;
};

struct reader {
    const uint8_t *data;
    size_t size, at;
    bool failed; // Every value after a wrong one is zero.
};

struct writer {
    uint8_t *data;
    size_t size, room;
    bool failed;
};

uint32_t get_u32(struct reader *r);
uint8_t get_u8(struct reader *r);
bool get_bool(struct reader *r);
// Stays valid as long as the packet. NULL is a value of its own.
const char *get_string(struct reader *r);
struct spec get_spec(struct reader *r);
// Return the number of channels.
unsigned get_map(struct reader *r, uint8_t map[WIRE_CHANNELS]);
unsigned get_volume(struct reader *r, uint32_t volume[WIRE_CHANNELS]);
void get_time(struct reader *r, uint32_t time[2]);
void get_blob(struct reader *r);
// Called for each entry whose value is text.
typedef void property_fn(void *context, const char *key, const char *value);
void get_properties(struct reader *r, property_fn *each, void *context);

void put_u32(struct writer *w, uint32_t v);
void put_u8(struct writer *w, uint8_t v);
void put_bool(struct writer *w, bool v);
void put_string(struct writer *w, const char *s);
void put_usec(struct writer *w, uint64_t v);
void put_u64(struct writer *w, uint64_t v);
void put_s64(struct writer *w, int64_t v);
void put_base_volume(struct writer *w, uint32_t v);
void put_spec(struct writer *w, struct spec s);
void put_map(struct writer *w, const uint8_t *map, unsigned channels);
void put_volume(struct writer *w, const uint32_t *volume, unsigned channels);
void put_time(struct writer *w, const uint32_t time[2]);
// Pairs of key and value, ended by NULL.
void put_properties(struct writer *w, const char *const *pairs);
void put_format(struct writer *w);
void put_raw(struct writer *w, const void *data, size_t size);
#endif
