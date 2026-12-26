// SPDX-License-Identifier: MIT
// One sound of a program, in either direction.
#include "server.h"
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>

enum {
    MOST = 4 << 20,        // bytes in the buffer of a stream
    LARGEST = 64 << 10,    // fragment of a recording
    SHORTEST_MS = 100,     // the mixer takes up to 60 ms at once
    USUAL_MS = 500, REQUEST_MS = 20, FRAGMENT_MS = 50,
    REQUEST = 61, OVERFLOW = 62, UNDERFLOW = 63, STARTED = 86,
};

struct stream *streams[MAX_STREAMS];

static uint32_t bytes_for(struct spec s, unsigned ms) {
    uint32_t frames = (uint32_t)((uint64_t)s.rate * ms / 1000);
    return (frames ? frames : 1) * frame_size(s);
}

static uint32_t whole_frames(const struct stream *s, uint32_t bytes) { return bytes - bytes % frame_size(s->spec); }

static void notify(struct stream *s, uint32_t command) {
    struct writer *w = packet(s->client, command, WIRE_NONE);
    put_u32(w, s->channel);
    send_packet(s->client, w);
}

struct stream *find_stream(struct client *c, uint32_t channel, bool record) {
    for (unsigned i = 0; i < MAX_STREAMS; ++i) {
        struct stream *s = streams[i];
        if (s && s->client == c && s->channel == channel && s->record == record) return s;
    }
    return NULL;
}

struct stream *stream_by_index(uint32_t index, bool record) {
    for (unsigned i = 0; i < MAX_STREAMS; ++i)
        if (streams[i] && streams[i]->index == index && streams[i]->record == record) return streams[i];
    return NULL;
}

void close_stream(struct stream *s) {
    for (unsigned i = 0; i < MAX_STREAMS; ++i)
        if (streams[i] == s) streams[i] = NULL;
    send_event((s->record ? ON_OUTPUT : ON_INPUT) | REMOVED, s->index);
    resampler_close(&s->rate);
    free(s->ring);
    free(s);
}

// The buffer never shrinks, because it may hold sound.
static bool grow(struct stream *s, uint32_t room) {
    if (room <= s->room) return true;
    uint8_t *ring = malloc(room);
    if (!ring) return false;
    for (int64_t at = s->read; s->ring && at < s->written;) {
        uint32_t from = at % s->room, to = at % room, n = s->room - from;
        if (n > room - to) n = room - to;
        if (n > s->written - at) n = (uint32_t)(s->written - at);
        memcpy(ring + to, s->ring + from, n);
        at += n;
    }
    free(s->ring);
    s->ring = ring;
    s->room = room;
    return true;
}

void set_buffer(struct stream *s, uint32_t most, uint32_t length, uint32_t prebuffer, uint32_t request) {
    uint32_t frame = frame_size(s->spec), shortest = bytes_for(s->spec, SHORTEST_MS);
    if (s->record) {
        uint32_t fragment = length == WIRE_NONE ? bytes_for(s->spec, FRAGMENT_MS) : length;
        if (fragment > LARGEST) fragment = LARGEST;
        fragment = whole_frames(s, fragment);
        s->fragment = fragment ? fragment : frame;
        // What may wait for the program, before it loses sound.
        if (most > MOST) most = MOST;
        if (most < s->fragment * 4) most = s->fragment * 4;
        s->length = whole_frames(s, most);
        return;
    }
    if (most > MOST) most = MOST;
    if (most < shortest * 2) most = shortest * 2;
    most = whole_frames(s, most);
    if (!grow(s, most)) most = s->room;
    if (length == WIRE_NONE) length = bytes_for(s->spec, USUAL_MS);
    if (length < shortest) length = shortest;
    if (length > most) length = most;
    s->length = whole_frames(s, length);
    if (request == WIRE_NONE || !request) request = bytes_for(s->spec, REQUEST_MS);
    if (request > s->length / 4) request = s->length / 4;
    request = whole_frames(s, request);
    s->request = request ? request : frame;
    // One request less, or a program that fills only what was asked for
    // could wait for ever.
    uint32_t full = s->length - s->request;
    s->prebuffer = prebuffer > full ? full : whole_frames(s, prebuffer);
}

void put_buffer(struct stream *s, struct writer *w) {
    if (s->record) {
        put_u32(w, s->length);
        put_u32(w, s->fragment);
        return;
    }
    put_u32(w, s->room);
    put_u32(w, s->length);
    put_u32(w, s->prebuffer);
    put_u32(w, s->request);
}

uint32_t missing(struct stream *s) {
    int64_t want = s->length - (s->written - s->read) - s->asked;
    if (want < s->request) return 0;
    uint32_t n = whole_frames(s, want > MOST ? MOST : (uint32_t)want);
    s->asked += n;
    return n;
}

static void request_more(struct stream *s) {
    uint32_t n = missing(s);
    if (!n) return;
    struct writer *w = packet(s->client, REQUEST, WIRE_NONE);
    put_u32(w, s->channel);
    put_u32(w, n);
    send_packet(s->client, w);
}

static void begin(struct stream *s) {
    if (s->running) return;
    s->running = true;
    s->told = false;
    notify(s, STARTED);
}

static void start_when_full(struct stream *s) {
    int64_t held = s->written - s->read;
    if (!s->running && held >= s->prebuffer && (held > 0 || !s->prebuffer)) begin(s);
}

void start(struct stream *s, bool now) {
    if (!now) s->running = false;
    else if (s->written > s->read) begin(s);
}

void cork(struct stream *s, bool stop) {
    bool again = s->corked && !stop;
    s->corked = stop;
    if (s->record && again && s->source == MICROPHONE) microphone_wanted();
    if (s->record) s->held = 0;
    else if (again) {
        start_when_full(s);
        request_more(s);
    }
    send_event((s->record ? ON_OUTPUT : ON_INPUT) | CHANGED, s->index);
}

void flush(struct stream *s) {
    s->held = 0;
    if (s->record) return;
    s->written = s->read;
    s->running = s->prebuffer == 0;
    if (s->draining) {
        s->draining = false;
        acknowledge(s->client, s->drain_tag);
    }
    request_more(s);
}

void drain(struct stream *s, uint32_t tag) {
    if (s->draining) acknowledge(s->client, s->drain_tag);
    s->draining = s->written > s->read;
    s->drain_tag = tag;
    if (s->draining) begin(s);
    else acknowledge(s->client, tag);
}

static void store(struct stream *s, int64_t at, const uint8_t *data, int64_t size) {
    while (size > 0) {
        uint32_t to = at % s->room, n = s->room - to;
        if (n > size) n = (uint32_t)size;
        if (data) {
            memcpy(s->ring + to, data, n);
            data += n;
        } else {
            silence(s->ring + to, s->spec.format, n);
        }
        at += n;
        size -= n;
    }
}

void receive(struct client *c, uint32_t channel, int64_t offset, uint32_t seek, const uint8_t *data, size_t size) {
    struct stream *s = find_stream(c, channel, false);
    if (!s) return; // still on its way when the stream was closed
    size = whole_frames(s, (uint32_t)size);
    s->asked -= size < s->asked ? size : s->asked;
    int64_t base = seek == 1 ? 0 : seek == 2 ? s->read : s->written;
    if (offset > MOST * 256ll || offset < -MOST * 256ll) {
        // Only positions in a stream of days are so large, and only absolute.
        if (seek != 1 || offset < 0 || offset - s->read > MOST * 256ll) return;
    }
    int64_t at = base + offset;
    at -= at % (int64_t)frame_size(s->spec);
    int64_t end = at + (int64_t)size, limit = s->read + s->room;
    if (at > s->written) {
        int64_t from = s->written > s->read ? s->written : s->read;
        store(s, from, NULL, (at < limit ? at : limit) - from);
    }
    int64_t late = at < s->read ? s->read - at : 0; // was to be heard before now
    int64_t last = end < limit ? end : limit;
    if (at + late < last) store(s, at + late, data + late, last - at - late);
    s->written = last;
    if (end > limit) notify(s, OVERFLOW);
    if (!s->corked) start_when_full(s);
    request_more(s);
}

static void ran_dry(struct stream *s) {
    if (s->draining) {
        s->draining = false;
        acknowledge(s->client, s->drain_tag);
    }
    if (!s->told) notify(s, UNDERFLOW);
    s->told = true;
    if (s->prebuffer) s->running = false;
}

void play_into(struct stream *s, float (*sum)[2], unsigned frames) {
    unsigned channels = s->spec.channels, size = sample_size(s->spec.format);
    float left[WIRE_CHANNELS], right[WIRE_CHANNELS];
    for (unsigned c = 0; c < channels; ++c) {
        float v = s->muted ? 0 : loudness(s->volume[c]);
        left[c] = s->gains.left[c] * v;
        right[c] = s->gains.right[c] * v;
    }
    bool dry = false;
    for (unsigned i = 0; i < frames; ++i) {
        float out[2];
        while (!resampler_take(&s->rate, out)) {
            float in[2] = {0};
            if (s->read < s->written) {
                const uint8_t *p = s->ring + s->read % s->room;
                for (unsigned c = 0; c < channels; ++c) {
                    float v = read_sample(p + c * size, s->spec.format);
                    in[0] += v * left[c];
                    in[1] += v * right[c];
                }
            } else {
                dry = true;
                if (s->prebuffer) goto done;
            }
            s->read += size * channels;
            resampler_feed(&s->rate, in);
        }
        sum[i][0] += out[0];
        sum[i][1] += out[1];
    }
done:
    if (dry) ran_dry(s);
    else s->told = false;
    request_more(s);
}

static void deliver(struct stream *s, const float in[2]) {
    unsigned size = sample_size(s->spec.format);
    for (unsigned c = 0; c < s->spec.channels; ++c) {
        float v = in[0] * s->gains.left[c] + in[1] * s->gains.right[c];
        write_sample(s->ring + s->held, s->spec.format, v * loudness(s->volume[c]));
        s->held += size;
    }
    if (s->held < s->fragment) return;
    // A program that does not read loses sound instead of filling the memory.
    if (s->client->out.size - s->client->sent < s->length) {
        send_data(s->client, s->channel, s->ring, s->held);
        s->written += s->held;
    }
    s->held = 0;
}

static float larger(float peak, float v) {
    v = v < 0 ? -v : v;
    return v > peak ? v : peak;
}

void record_from(struct stream *s, const float (*frames)[2], unsigned count) {
    const struct output *o = s->source == MONITOR ? &monitor : &microphone;
    float left = o->muted || s->muted ? 0 : loudness(o->volume[0]);
    float right = o->muted || s->muted ? 0 : loudness(o->volume[1]);
    for (unsigned i = 0; i < count; ++i) {
        float in[2] = {frames[i][0] * left, frames[i][1] * right}, out[2];
        if (s->peak) {
            s->loudest = larger(larger(s->loudest, in[0]), in[1]);
            s->rate.at += (double)s->spec.rate / RATE;
            if (s->rate.at < 1) continue;
            s->rate.at -= 1;
            out[0] = out[1] = s->loudest;
            s->loudest = 0;
            deliver(s, out);
            continue;
        }
        resampler_feed(&s->rate, in);
        while (resampler_take(&s->rate, out)) deliver(s, out);
    }
}

static void read_wish(void *context, const char *key, const char *value) {
    struct spec *s = context;
    char name[16] = "";
    if (!strcmp(key, "format.sample_format") && value[0] == '"') {
        copy_text(name, sizeof name, value + 1);
        name[strcspn(name, "\"")] = 0;
        s->format = format_number(name);
    } else if (!strcmp(key, "format.rate")) {
        s->rate = (uint32_t)strtoul(value, NULL, 10);
    } else if (!strcmp(key, "format.channels")) {
        unsigned long n = strtoul(value, NULL, 10);
        s->channels = n > 255 ? 255 : (uint8_t)n;
    }
}

// Newer clients can offer several formats. The first with samples counts.
static void read_formats(struct reader *r, struct spec *spec) {
    bool found = false;
    for (unsigned n = get_u8(r); n && !r->failed; --n) {
        struct spec offer = {3, 2, RATE};
        if (r->at >= r->size || r->data[r->at++] != 'f') r->failed = true;
        bool samples = get_u8(r) == 1;
        get_properties(r, read_wish, &offer);
        if (samples && !found) {
            found = true;
            *spec = offer;
        }
    }
}

static void read_name(void *context, const char *key, const char *value) {
    if (!strcmp(key, "media.name")) copy_text(context, sizeof ((struct stream *)0)->name, value);
}

static void usual_map(uint8_t *map, unsigned channels) {
    static const uint8_t SURROUND[] = {1, 2, 3, 7, 5, 6, 10, 11};
    for (unsigned i = 0; i < channels; ++i)
        map[i] = channels == 1 ? 0 : channels == 4 && i >= 2 ? SURROUND[i + 2] : i < 8 ? SURROUND[i] : 12 + i;
}

static void skip_flags(struct reader *r, unsigned n) {
    while (n--) get_bool(r);
}

void create_stream(struct client *c, uint32_t tag, struct reader *r, bool record) {
    unsigned slot = 0, v = c->version;
    while (slot < MAX_STREAMS && streams[slot]) ++slot;
    struct stream *s = slot < MAX_STREAMS ? calloc(1, sizeof *s) : NULL;
    if (!s) {
        send_error(c, tag, TOO_LARGE);
        return;
    }
    copy_text(s->name, sizeof s->name, c->name);
    s->spec = get_spec(r);
    unsigned mapped = get_map(r, s->map), volumes = 0;
    uint32_t device = get_u32(r);
    const char *device_name = get_string(r);
    uint32_t most = get_u32(r), prebuffer = 0, request = 0;
    s->corked = get_bool(r);
    uint32_t length = get_u32(r);
    if (!record) {
        prebuffer = get_u32(r);
        request = get_u32(r);
        get_u32(r); // streams that start together
        volumes = get_volume(r, s->volume);
    }
    skip_flags(r, 7);
    bool volume_set = true, muted = false, muted_set = true;
    if (record) s->peak = get_bool(r);
    else muted = get_bool(r);
    get_bool(r); // adjust_latency
    get_properties(r, read_name, s->name);
    if (record) get_u32(r); // only the sound of one stream
    if (v >= 14 && !record) volume_set = get_bool(r);
    if (v >= 14) get_bool(r); // early requests
    if (v >= 15 && !record) muted_set = get_bool(r);
    if (v >= 15) skip_flags(r, 2);
    if (v >= 17 && !record) get_bool(r);
    if (v >= 18 && !record) get_bool(r);
    if (v >= (record ? 22 : 21)) read_formats(r, &s->spec);
    if (v >= 22 && record) {
        volumes = get_volume(r, s->volume);
        muted = get_bool(r);
        volume_set = get_bool(r);
        muted_set = get_bool(r);
        skip_flags(r, 2);
    }
    uint32_t source = MONITOR;
    struct output *from = record ? find_source(device, device_name, &source) : NULL;
    enum error wrong = r->failed ? PROTOCOL : !spec_valid(s->spec) ? INVALID
        : (record ? !from : !find_sink(device, device_name)) ? NO_ENTITY : 0;
    if (wrong) {
        free(s);
        send_error(c, tag, wrong);
        return;
    }
    s->client = c;
    s->record = record;
    s->source = source;
    s->muted = muted && muted_set;
    if (mapped != s->spec.channels) usual_map(s->map, s->spec.channels);
    for (unsigned i = 0; i < s->spec.channels; ++i)
        if (!volume_set || volumes != s->spec.channels) s->volume[i] = FULL;
    (record ? mix_up : mix_down)(&s->gains, s->map, s->spec.channels);
    set_buffer(s, most, length, prebuffer, request);
    // Whole frames of a fragment, so no recording writes past this.
    if (record) s->ring = malloc(s->room = LARGEST);
    bool ok = resampler_open(&s->rate, record ? RATE : s->spec.rate, record ? s->spec.rate : RATE);
    if (!s->ring || !ok) {
        resampler_close(&s->rate);
        free(s->ring);
        free(s);
        send_error(c, tag, INTERNAL);
        return;
    }
    if (s->peak) s->rate.at = 0;
    s->index = next_index();
    s->channel = s->index;
    s->running = !record && !s->prebuffer;
    streams[slot] = s;
    // anyOS shows this name for the sound and in its question for consent.
    prctl(PR_SET_NAME, c->name[0] ? c->name : "Linux", 0, 0, 0);

    struct writer *w = packet(c, 2, tag);
    put_u32(w, s->channel);
    put_u32(w, s->index);
    if (!record) put_u32(w, missing(s));
    put_buffer(s, w);
    put_spec(w, s->spec);
    put_map(w, s->map, s->spec.channels);
    put_u32(w, record ? source : SINK);
    put_string(w, !record ? SINK_NAME : source == MONITOR ? MONITOR_NAME : MICROPHONE_NAME);
    put_bool(w, false); // suspended
    put_usec(w, record ? 10000 : 60000);
    if (v >= (record ? 22 : 21)) put_format(w);
    send_packet(c, w);
    send_event((record ? ON_OUTPUT : ON_INPUT) | CREATED, s->index);
    if (record && source == MICROPHONE && !s->corked) microphone_wanted();
}
