// SPDX-License-Identifier: MIT
// Media types and enumerators of the DirectShow filters for sound files.
#include "audio_filters.h"

#define GUID_TAIL 0x11ce524f, 0x2000539f, 0x70a70baf
#define WAVE_TAIL 0x00100000, 0xaa000080, 0x719b3800
static const u32 stream[4] = {0xe436eb83, GUID_TAIL}, audio[4] = {0x73647561, WAVE_TAIL};
static const u32 wave_format[4] = {0x05589f81, 0x11cec356, 0xaa0001bf, 0x5a595500};
static const u32 subtypes[5][4] = {
    {0}, {0xe436eb87, GUID_TAIL}, {0xe436eb8b, GUID_TAIL}, {0x55, WAVE_TAIL}, {1, WAVE_TAIL},
};
// AM_MEDIA_TYPE in 32-bit words
enum { MAJOR = 0, MINOR = 4, FIXED = 8, TEMPORAL, SAMPLE, FORMAT, OWNER = 15, BYTES, DATA, WORDS };

int media_type_fits(const u32 *type, u32 carried) {
    static const u32 any[4] = {0};
    if (!type) return 1;
    const u32 *major = carried <= WAVE_FILE ? stream : audio;
    return carried && (same(type, any) || same(type, major)) && (same(type + MINOR, any) || same(type + MINOR, subtypes[carried]));
}
u32 media_type_fill(const Filter *filter, u32 carried, u32 *type) {
    const SoundFormat *f = &filter->format;
    __builtin_memset(type, 0, WORDS * 4);
    __builtin_memcpy(type + MAJOR, carried <= WAVE_FILE ? stream : audio, 16);
    __builtin_memcpy(type + MINOR, subtypes[carried], 16);
    type[SAMPLE] = 1;
    if (carried <= WAVE_FILE) return 0;
    // WAVEFORMATEX, for MP3 with the fields of MPEGLAYER3WAVEFORMAT
    u16 *w = malloc(32);
    if (!w) return OOM;
    __builtin_memset(w, 0, 32);
    u32 align = carried == SAMPLES ? f->channels * f->bits / 8 : 1;
    u32 speed = carried == SAMPLES ? f->rate * align : 16000;
    w[0] = carried == SAMPLES ? 1 : 0x55;
    w[1] = (u16)f->channels;
    __builtin_memcpy(w + 2, &f->rate, 4);
    __builtin_memcpy(w + 4, &speed, 4);
    w[6] = (u16)align;
    if (carried == SAMPLES) w[7] = (u16)f->bits;
    else w[8] = 12, w[9] = 1, w[10] = 2, w[12] = 1, w[13] = 1;
    type[FIXED] = carried == SAMPLES;
    type[SAMPLE] = align;
    __builtin_memcpy(type + FORMAT, wave_format, 16);
    type[BYTES] = carried == SAMPLES ? 18 : 30;
    type[DATA] = U(w);
    return 0;
}

// One enumerator serves pins, filters and media types.
typedef struct {
    void *const *vt;
    u32 refs, at, count, kind, carried;
    Filter owner; // only the format is used
    Object *item[MAX_FILTERS];
} List;
static void *const list_vt[7];
static u32 list_new(u32 kind, Object *const *items, u32 count, u32 at, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    List *l = malloc(sizeof *l);
    if (!l) return OOM;
    __builtin_memset(l, 0, sizeof *l);
    l->vt = list_vt, l->kind = kind, l->refs = 1, l->count = count, l->at = at;
    for (u32 i = 0; items && i < count; ++i) {
        l->item[i] = items[i];
        M(items[i], 1)(items[i]);
    }
    *out = l;
    return 0;
}
u32 list_make(u32 kind, Object *const *items, u32 count, void **out) { return list_new(kind, items, count, 0, out); }
u32 media_types(const Filter *filter, u32 carried, void **out) {
    u32 result = list_new(LIST_TYPES, NULL, carried != NOTHING, 0, out);
    if (!result) ((List *)*out)->carried = carried, ((List *)*out)->owner.format = filter->format;
    return result;
}
static u32 CALL list_retain(List *l) { return __atomic_add_fetch(&l->refs, 1, __ATOMIC_RELAXED); }
static u32 CALL list_release(List *l) {
    u32 left = __atomic_sub_fetch(&l->refs, 1, __ATOMIC_ACQ_REL);
    if (left) return left;
    for (u32 i = 0; i < l->count && l->item[i]; ++i) M(l->item[i], 2)(l->item[i]);
    free(l);
    return 0;
}
static u32 CALL list_query(List *l, const u32 *iid, void **out) {
    static const u32 unknown[4] = {0, 0, 0xc0, 0x46000000};
    static const u32 enums[3][4] = {{0x56a86892, 0x11ce0ad4, 0x20003ab0, 0x70a70baf},  // IEnumPins
                                    {0x56a86893, 0x11ce0ad4, 0x20003ab0, 0x70a70baf},  // IEnumFilters
                                    {0x89c31040, 0x11ce846b, 0xaa00d397, 0x5a595500}}; // IEnumMediaTypes
    if (!iid || !out) return POINTER;
    *out = NULL;
    if (!same(iid, unknown) && !same(iid, enums[l->kind])) return NO_INTERFACE;
    list_retain(l);
    *out = l;
    return 0;
}
static u32 CALL list_next(List *l, u32 wanted, void **out, u32 *got) {
    u32 n = 0, result = 0;
    if (!out || (wanted != 1 && !got)) return POINTER;
    for (; n < wanted && l->at < l->count; ++n, ++l->at) {
        if (l->kind == LIST_TYPES) {
            u32 *type = malloc(WORDS * 4);
            if (!type || (result = media_type_fill(&l->owner, l->carried, type))) {
                free(type);
                result = OOM;
                break;
            }
            out[n] = type;
        } else {
            out[n] = l->item[l->at];
            M(l->item[l->at], 1)(l->item[l->at]);
        }
    }
    if (got) *got = n;
    return result ? result : n < wanted;
}
static u32 CALL list_skip(List *l, u32 count) {
    u32 left = l->count - l->at;
    l->at += count < left ? count : left;
    return count > left;
}
static u32 CALL list_reset(List *l) { return l->at = 0, 0; }
static u32 CALL list_clone(List *l, void **out) {
    u32 result = list_new(l->kind, l->kind == LIST_TYPES ? NULL : l->item, l->count, l->at, out);
    if (!result) ((List *)*out)->carried = l->carried, ((List *)*out)->owner.format = l->owner.format;
    return result;
}
static void *const list_vt[7] = {
    list_query, list_retain, list_release, list_next, list_skip, list_reset, list_clone,
};
