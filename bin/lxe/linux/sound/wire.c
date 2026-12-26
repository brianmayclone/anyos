// SPDX-License-Identifier: MIT
#include "wire.h"
#include <stdlib.h>
#include <string.h>

static const uint8_t *take(struct reader *r, size_t n) {
    if (r->failed || r->size - r->at < n) {
        r->failed = true;
        return NULL;
    }
    const uint8_t *p = r->data + r->at;
    r->at += n;
    return p;
}

static bool type(struct reader *r, char want) {
    const uint8_t *p = take(r, 1);
    if (!p || *p != (uint8_t)want) r->failed = true;
    return !r->failed;
}

static uint32_t word(struct reader *r) {
    const uint8_t *p = take(r, 4);
    return p ? (uint32_t)p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3] : 0;
}

static uint8_t byte(struct reader *r) {
    const uint8_t *p = take(r, 1);
    return p ? *p : 0;
}

uint32_t get_u32(struct reader *r) { return type(r, 'L') ? word(r) : 0; }
uint8_t get_u8(struct reader *r) { return type(r, 'B') ? byte(r) : 0; }

bool get_bool(struct reader *r) {
    uint8_t v = byte(r);
    if (v != '1' && v != '0') r->failed = true;
    return !r->failed && v == '1';
}

const char *get_string(struct reader *r) {
    uint8_t kind = byte(r);
    if (kind == 'N' && !r->failed) return NULL;
    const uint8_t *start = r->data + r->at;
    const uint8_t *end = r->failed || kind != 't' ? NULL : memchr(start, 0, r->size - r->at);
    if (!end) {
        r->failed = true;
        return NULL;
    }
    r->at += end - start + 1;
    return (const char *)start;
}

struct spec get_spec(struct reader *r) {
    struct spec s = {0};
    if (type(r, 'a')) {
        s.format = byte(r);
        s.channels = byte(r);
        s.rate = word(r);
    }
    return s;
}

static unsigned count(struct reader *r, char kind) {
    unsigned n = type(r, kind) ? byte(r) : 0;
    if (n > WIRE_CHANNELS) r->failed = true;
    return r->failed ? 0 : n;
}

unsigned get_map(struct reader *r, uint8_t map[WIRE_CHANNELS]) {
    unsigned n = count(r, 'm');
    for (unsigned i = 0; i < n; ++i) map[i] = byte(r);
    return r->failed ? 0 : n;
}

unsigned get_volume(struct reader *r, uint32_t volume[WIRE_CHANNELS]) {
    unsigned n = count(r, 'v');
    for (unsigned i = 0; i < n; ++i) volume[i] = word(r);
    return r->failed ? 0 : n;
}

void get_time(struct reader *r, uint32_t time[2]) {
    bool ok = type(r, 'T');
    time[0] = ok ? word(r) : 0;
    time[1] = ok ? word(r) : 0;
}

static const uint8_t *blob(struct reader *r, uint32_t *size) {
    *size = type(r, 'x') ? word(r) : 0;
    return take(r, *size);
}

void get_blob(struct reader *r) {
    uint32_t size;
    blob(r, &size);
}

void get_properties(struct reader *r, property_fn *each, void *context) {
    if (!type(r, 'P')) return;
    for (const char *key; (key = get_string(r)) && !r->failed;) {
        uint32_t length = get_u32(r), size;
        const uint8_t *value = blob(r, &size);
        if (r->failed || size != length) {
            r->failed = true;
            return;
        }
        if (each && size && !value[size - 1]) each(context, key, (const char *)value);
    }
}

void put_raw(struct writer *w, const void *data, size_t size) {
    if (w->failed) return;
    if (w->room - w->size < size) {
        size_t room = (w->size + size) * 2 + 256;
        uint8_t *grown = realloc(w->data, room);
        if (!grown) {
            w->failed = true;
            return;
        }
        w->data = grown;
        w->room = room;
    }
    if (size) memcpy(w->data + w->size, data, size);
    w->size += size;
}

static void put_byte(struct writer *w, uint8_t v) { put_raw(w, &v, 1); }

static void put_word(struct writer *w, uint32_t v) {
    uint8_t b[4] = {v >> 24, v >> 16, v >> 8, v};
    put_raw(w, b, 4);
}

static void put_long(struct writer *w, char kind, uint64_t v) {
    put_byte(w, kind);
    put_word(w, v >> 32);
    put_word(w, (uint32_t)v);
}

void put_u32(struct writer *w, uint32_t v) { put_byte(w, 'L'); put_word(w, v); }
void put_u8(struct writer *w, uint8_t v) { put_byte(w, 'B'); put_byte(w, v); }
void put_bool(struct writer *w, bool v) { put_byte(w, v ? '1' : '0'); }
void put_usec(struct writer *w, uint64_t v) { put_long(w, 'U', v); }
void put_u64(struct writer *w, uint64_t v) { put_long(w, 'R', v); }
void put_s64(struct writer *w, int64_t v) { put_long(w, 'r', (uint64_t)v); }
void put_base_volume(struct writer *w, uint32_t v) { put_byte(w, 'V'); put_word(w, v); }

void put_string(struct writer *w, const char *s) {
    put_byte(w, s ? 't' : 'N');
    if (s) put_raw(w, s, strlen(s) + 1);
}

void put_spec(struct writer *w, struct spec s) {
    put_byte(w, 'a');
    put_byte(w, s.format);
    put_byte(w, s.channels);
    put_word(w, s.rate);
}

void put_map(struct writer *w, const uint8_t *map, unsigned channels) {
    put_byte(w, 'm');
    put_byte(w, channels);
    put_raw(w, map, channels);
}

void put_volume(struct writer *w, const uint32_t *volume, unsigned channels) {
    put_byte(w, 'v');
    put_byte(w, channels);
    for (unsigned i = 0; i < channels; ++i) put_word(w, volume[i]);
}

void put_time(struct writer *w, const uint32_t time[2]) {
    put_byte(w, 'T');
    put_word(w, time[0]);
    put_word(w, time[1]);
}

void put_properties(struct writer *w, const char *const *pairs) {
    put_byte(w, 'P');
    for (; pairs && pairs[0]; pairs += 2) {
        uint32_t size = strlen(pairs[1]) + 1;
        put_string(w, pairs[0]);
        put_u32(w, size);
        put_byte(w, 'x');
        put_word(w, size);
        put_raw(w, pairs[1], size);
    }
    put_byte(w, 'N');
}

void put_format(struct writer *w) {
    put_byte(w, 'f');
    put_u8(w, 1); // PCM
    put_properties(w, NULL);
}
