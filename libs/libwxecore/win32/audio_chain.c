// SPDX-License-Identifier: MIT
// The filters of a DirectShow graph for sound files and how they are joined, see audio_filters.h.
#include "audio_filters.h"

#define CALL_FILTER(f, n, ...) M((Object *)(f), n, ##__VA_ARGS__)

u32 chain_add(Chain *c, void *graph, Filter *f, const u16 *name) {
    if (f->graph) return UNEXPECTED;
    if (c->count == MAX_FILTERS) return OOM;
    c->filter[c->count++] = f;
    CALL_FILTER(f, 1)((Object *)f);
    return CALL_FILTER(f, 13, void *, const u16 *)((Object *)f, graph, name);
}
u32 chain_remove(Chain *c, Filter *f) {
    u32 i = 0;
    while (i < c->count && c->filter[i] != f) ++i;
    if (i == c->count) return NOT_FOUND;
    for (--c->count; i < c->count; ++i) c->filter[i] = c->filter[i + 1];
    pin_part(f->pin + IN);
    pin_part(f->pin + OUT);
    CALL_FILTER(f, 13, void *, const u16 *)((Object *)f, NULL, NULL);
    CALL_FILTER(f, 2)((Object *)f);
    return 0;
}
// A filter of the graph that waits for these data, or a new one
static u32 next_filter(Chain *c, void *graph, u32 carried, Filter **out) {
    static const u8 kinds[] = {KINDS, MPEG_SPLITTER, WAVE_PARSER, MEDIA_OBJECT, SOUND_OUTPUT};
    for (u32 i = 0; i < c->count; ++i) {
        Pin *in = c->filter[i]->pin + IN;
        if (!in->peer && pin_takes(in) == carried) return *out = c->filter[i], 0;
    }
    if (!carried) return CANNOT_CONNECT;
    u32 result = filter_make(kinds[carried], out);
    if (result) return result;
    (*out)->ready = 1;
    result = chain_add(c, graph, *out, NULL);
    CALL_FILTER(*out, 2)((Object *)*out);
    return result;
}
u32 chain_join(Pin *out, Pin *in, Steps *steps) {
    u32 result = pin_join(out, in);
    if (!result) steps->joined[steps->count++] = out;
    return result;
}
void chain_undo(Chain *c, Steps *steps) {
    while (steps->count) pin_part(steps->joined[--steps->count]);
    for (; steps->added; --steps->added) chain_remove(c, c->filter[c->count - 1]);
}
u32 chain_connect(Chain *c, void *graph, Pin *out, Pin *in, Steps *steps) {
    if (out != out->filter->pin + OUT || (in && in != in->filter->pin + IN)) return WRONG_DIRECTION;
    if (out->peer || (in && in->peer)) return ALREADY_CONNECTED;
    for (;;) {
        Filter *next;
        const u32 offered = pin_offers(out), before = c->count;
        u32 result;
        if (in && offered && offered == pin_takes(in)) {
            // A filter from the graph may lead somewhere else already.
            if (!chain_join(out, in, steps)) return 0;
            break;
        }
        // Samples are the end of every way, and only the sound output takes them.
        if (in && offered == SAMPLES) result = CANNOT_CONNECT;
        else result = next_filter(c, graph, offered, &next);
        steps->added += c->count - before;
        if (!result) result = chain_join(out, next->pin + IN, steps);
        if (result) break;
        // The rest of the way may still be there from the file before.
        for (Pin *on; !in && (on = next->pin[OUT].peer); next = on->filter) on->filter->format = next->format;
        if (next->kind == SOUND_OUTPUT) return 0;
        out = next->pin + OUT;
    }
    chain_undo(c, steps);
    return in ? CANNOT_CONNECT : CANNOT_RENDER;
}
const u16 *chain_file(const Chain *c) {
    for (u32 i = 0; i < c->count; ++i) {
        const Filter *f = c->filter[i];
        if (f->kind != SOUND_OUTPUT) continue;
        while (f->kind != SOURCE && f->pin[IN].peer) f = f->pin[IN].peer->filter;
        if (f->kind == SOURCE && f->path) return f->path;
    }
    return NULL;
}
