// SPDX-License-Identifier: MIT
// What programs can ask the server to do.
#include "server.h"
#include <string.h>
#include <sys/time.h>

enum {
    CREATE_PLAYBACK = 3, DELETE_PLAYBACK, CREATE_RECORD, DELETE_RECORD, EXIT, AUTH, CLIENT_NAME,
    LOOKUP_SINK, LOOKUP_SOURCE, DRAIN, STAT, PLAYBACK_LATENCY,
    SUBSCRIBE = 35, SINK_VOLUME, INPUT_VOLUME, SOURCE_VOLUME, SINK_MUTE, SOURCE_MUTE,
    CORK_PLAYBACK, FLUSH_PLAYBACK, TRIGGER, DEFAULT_SINK, DEFAULT_SOURCE, PLAYBACK_NAME, RECORD_NAME,
    KILL_CLIENT, KILL_INPUT, KILL_OUTPUT,
    RECORD_LATENCY = 57, CORK_RECORD, FLUSH_RECORD, PREBUFFER,
    PLAYBACK_KILLED = 64, RECORD_KILLED = 65,
    MOVE_INPUT = 67, MOVE_OUTPUT, INPUT_MUTE, SUSPEND_SINK, SUSPEND_SOURCE,
    PLAYBACK_BUFFER, RECORD_BUFFER, PLAYBACK_RATE, RECORD_RATE,
    RECORD_PROPERTIES = 80, PLAYBACK_PROPERTIES, CLIENT_PROPERTIES,
    RECORD_FORGET, PLAYBACK_FORGET, CLIENT_FORGET,
    EXTENSION = 87, OUTPUT_VOLUME = 98, OUTPUT_MUTE = 99,
    OLDEST = 13, // older clients send other packets
};

static void read_name(void *context, const char *key, const char *value) {
    struct client *c = context;
    if (!strcmp(key, "application.name")) copy_text(c->name, sizeof c->name, value);
}

static void read_title(void *context, const char *key, const char *value) {
    struct stream *s = context;
    if (!strcmp(key, "media.name")) copy_text(s->name, sizeof s->name, value);
}

static void introduce(struct client *c, uint32_t command, uint32_t tag, struct reader *r) {
    if (command == AUTH) {
        c->version = get_u32(r) & 0xffff;
        // The socket is in a directory of the user, so the cookie adds nothing.
        get_blob(r);
        if (r->failed || c->version < OLDEST) {
            send_error(c, tag, PROTOCOL);
            c->broken = true;
            return;
        }
        if (c->version > VERSION) c->version = VERSION;
        struct writer *w = packet(c, 2, tag);
        put_u32(w, VERSION); // without shared memory
        send_packet(c, w);
        return;
    }
    if (command != CLIENT_NAME || !c->version) {
        send_error(c, tag, ACCESS);
        return;
    }
    get_properties(r, read_name, c);
    if (r->failed) {
        send_error(c, tag, PROTOCOL);
        return;
    }
    bool first = !c->known;
    c->known = true;
    struct writer *w = packet(c, 2, tag);
    put_u32(w, c->index);
    send_packet(c, w);
    send_event(ON_CLIENT | (first ? CREATED : CHANGED), c->index);
}

static void latency(struct client *c, uint32_t tag, struct stream *s, struct reader *r) {
    uint32_t sent[2];
    get_time(r, sent);
    struct timeval now;
    gettimeofday(&now, NULL);
    uint32_t here[2] = {(uint32_t)now.tv_sec, (uint32_t)now.tv_usec};
    struct writer *w = packet(c, 2, tag);
    put_usec(w, s->record ? 0 : output_delay());
    put_usec(w, s->record ? 10000 : 0);
    put_bool(w, s->record ? !s->corked : s->running && !s->corked);
    put_time(w, sent);
    put_time(w, here);
    put_s64(w, s->record ? s->written + s->held : s->written);
    put_s64(w, s->record ? s->written : s->read);
    if (!s->record) {
        put_u64(w, 0); // since the last lack of sound
        put_u64(w, s->running ? (uint64_t)s->read : 0);
    }
    send_packet(c, w);
}

static void change_rate(struct client *c, uint32_t tag, struct stream *s, uint32_t rate) {
    struct spec wish = {s->spec.format, s->spec.channels, rate};
    struct resampler next;
    if (!spec_valid(wish) || s->peak) {
        send_error(c, tag, INVALID);
        return;
    }
    if (!resampler_open(&next, s->record ? RATE : rate, s->record ? rate : RATE)) {
        send_error(c, tag, INTERNAL);
        return;
    }
    resampler_close(&s->rate);
    s->rate = next;
    s->spec.rate = rate;
    acknowledge(c, tag);
}

static void change_buffer(struct client *c, uint32_t tag, struct stream *s, struct reader *r) {
    uint32_t most = get_u32(r), length = get_u32(r);
    uint32_t prebuffer = s->record ? 0 : get_u32(r), request = s->record ? 0 : get_u32(r);
    if (r->failed) {
        send_error(c, tag, PROTOCOL);
        return;
    }
    if (s->record) s->held = 0;
    set_buffer(s, most, length, prebuffer, request);
    struct writer *w = packet(c, 2, tag);
    put_buffer(s, w);
    put_usec(w, s->record ? 10000 : 60000);
    send_packet(c, w);
}

// Commands for a stream of the same client. False if it is none of these.
static bool command_stream(struct client *c, uint32_t command, uint32_t tag, struct reader *r) {
    bool record;
    switch (command) {
    case DELETE_PLAYBACK: case DRAIN: case PLAYBACK_LATENCY: case CORK_PLAYBACK: case FLUSH_PLAYBACK: case TRIGGER:
    case PREBUFFER: case PLAYBACK_NAME: case PLAYBACK_BUFFER: case PLAYBACK_RATE: case PLAYBACK_PROPERTIES:
    case PLAYBACK_FORGET:
        record = false;
        break;
    case DELETE_RECORD: case RECORD_LATENCY: case CORK_RECORD: case FLUSH_RECORD: case RECORD_NAME: case RECORD_BUFFER:
    case RECORD_RATE: case RECORD_PROPERTIES: case RECORD_FORGET:
        record = true;
        break;
    default:
        return false;
    }
    struct stream *s = find_stream(c, get_u32(r), record);
    if (!s) {
        send_error(c, tag, NO_ENTITY);
        return true;
    }
    switch (command) {
    case DELETE_PLAYBACK: case DELETE_RECORD: close_stream(s); break;
    case DRAIN: drain(s, tag); return true;
    case PLAYBACK_LATENCY: case RECORD_LATENCY: latency(c, tag, s, r); return true;
    case CORK_PLAYBACK: case CORK_RECORD: cork(s, get_bool(r)); break;
    case FLUSH_PLAYBACK: case FLUSH_RECORD: flush(s); break;
    case TRIGGER: start(s, true); break;
    case PREBUFFER: start(s, false); break;
    case PLAYBACK_BUFFER: case RECORD_BUFFER: change_buffer(c, tag, s, r); return true;
    case PLAYBACK_RATE: case RECORD_RATE: change_rate(c, tag, s, get_u32(r)); return true;
    case PLAYBACK_NAME: case RECORD_NAME: {
        const char *name = get_string(r);
        if (name) copy_text(s->name, sizeof s->name, name);
        break;
    }
    case PLAYBACK_PROPERTIES: case RECORD_PROPERTIES:
        get_u32(r);
        get_properties(r, read_title, s);
        break;
    }
    acknowledge(c, tag);
    return true;
}

static void set_volume(uint32_t *to, unsigned channels, struct reader *r) {
    uint32_t volume[WIRE_CHANNELS];
    unsigned n = get_volume(r, volume);
    // One value counts for all channels.
    for (unsigned i = 0; n && i < channels; ++i) to[i] = volume[i < n ? i : 0];
}

static void regulate(struct client *c, uint32_t command, uint32_t tag, struct reader *r) {
    uint32_t index = get_u32(r), source = 0, event;
    if (command == INPUT_VOLUME || command == OUTPUT_VOLUME || command == INPUT_MUTE || command == OUTPUT_MUTE) {
        bool record = command == OUTPUT_VOLUME || command == OUTPUT_MUTE;
        struct stream *s = stream_by_index(index, record);
        if (!s) {
            send_error(c, tag, NO_ENTITY);
            return;
        }
        if (command == INPUT_VOLUME || command == OUTPUT_VOLUME) set_volume(s->volume, s->spec.channels, r);
        else s->muted = get_bool(r);
        event = record ? ON_OUTPUT : ON_INPUT;
    } else {
        const char *name = get_string(r);
        bool on_sink = command == SINK_VOLUME || command == SINK_MUTE;
        struct output *o = !on_sink ? find_source(index, name, &source) : find_sink(index, name) ? &sink : NULL;
        if (!o) {
            send_error(c, tag, NO_ENTITY);
            return;
        }
        if (command == SINK_VOLUME || command == SOURCE_VOLUME) set_volume(o->volume, 2, r);
        else o->muted = get_bool(r);
        event = on_sink ? ON_SINK : ON_SOURCE;
        index = on_sink ? SINK : source;
    }
    if (r->failed) {
        send_error(c, tag, PROTOCOL);
        return;
    }
    acknowledge(c, tag);
    send_event(event | CHANGED, index);
}

static void lookup(struct client *c, uint32_t command, uint32_t tag, struct reader *r) {
    const char *name = get_string(r);
    uint32_t index = SINK;
    bool found = command == LOOKUP_SINK ? find_sink(WIRE_NONE, name) : find_source(WIRE_NONE, name, &index) != NULL;
    if (!found) {
        send_error(c, tag, NO_ENTITY);
        return;
    }
    struct writer *w = packet(c, 2, tag);
    put_u32(w, index);
    send_packet(c, w);
}

static void kill_stream(struct client *c, uint32_t command, uint32_t tag, struct reader *r) {
    struct stream *s = stream_by_index(get_u32(r), command == KILL_OUTPUT);
    if (!s) {
        send_error(c, tag, NO_ENTITY);
        return;
    }
    struct writer *w = packet(s->client, s->record ? RECORD_KILLED : PLAYBACK_KILLED, WIRE_NONE);
    put_u32(w, s->channel);
    send_packet(s->client, w);
    close_stream(s);
    acknowledge(c, tag);
}

static void move_stream(struct client *c, uint32_t command, uint32_t tag, struct reader *r) {
    bool record = command == MOVE_OUTPUT;
    struct stream *s = stream_by_index(get_u32(r), record);
    uint32_t device = get_u32(r), source = 0;
    const char *name = get_string(r);
    bool found = record ? find_source(device, name, &source) != NULL : find_sink(device, name);
    if (!s || !found) {
        send_error(c, tag, NO_ENTITY);
        return;
    }
    // Another source can need a consent, which only a new recording asks for.
    if (record && source != s->source) {
        send_error(c, tag, UNSUPPORTED);
        return;
    }
    acknowledge(c, tag);
}

void handle(struct client *c, const uint8_t *data, size_t size) {
    struct reader reader = {data, size, 0, false}, *r = &reader;
    uint32_t command = get_u32(r), tag = get_u32(r);
    if (r->failed) {
        c->broken = true;
        return;
    }
    if (command == AUTH || command == CLIENT_NAME || !c->known) {
        introduce(c, command, tag, r);
        return;
    }
    if (inform(c, command, tag, r) || command_stream(c, command, tag, r)) return;
    switch (command) {
    case CREATE_PLAYBACK: case CREATE_RECORD: create_stream(c, tag, r, command == CREATE_RECORD); break;
    case LOOKUP_SINK: case LOOKUP_SOURCE: lookup(c, command, tag, r); break;
    case SINK_VOLUME: case SOURCE_VOLUME: case INPUT_VOLUME: case OUTPUT_VOLUME:
    case SINK_MUTE: case SOURCE_MUTE: case INPUT_MUTE: case OUTPUT_MUTE: regulate(c, command, tag, r); break;
    case KILL_INPUT: case KILL_OUTPUT: kill_stream(c, command, tag, r); break;
    case MOVE_INPUT: case MOVE_OUTPUT: move_stream(c, command, tag, r); break;
    case SUBSCRIBE:
        c->subscribed = get_u32(r);
        acknowledge(c, tag);
        break;
    case CLIENT_PROPERTIES:
        get_u32(r);
        get_properties(r, read_name, c);
        acknowledge(c, tag);
        break;
    case STAT: {
        struct writer *w = packet(c, 2, tag);
        for (unsigned i = 0; i < 5; ++i) put_u32(w, 0);
        send_packet(c, w);
        break;
    }
    // There is only one device of each kind, and it never sleeps.
    case DEFAULT_SINK: case DEFAULT_SOURCE: case SUSPEND_SINK: case SUSPEND_SOURCE: case CLIENT_FORGET:
        acknowledge(c, tag);
        break;
    case EXIT: case KILL_CLIENT: send_error(c, tag, ACCESS); break;
    case EXTENSION: send_error(c, tag, NO_EXTENSION); break;
    default: send_error(c, tag, UNSUPPORTED);
    }
}
