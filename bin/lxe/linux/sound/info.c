// SPDX-License-Identifier: MIT
// What programs can ask about the devices, and about each other.
#include "server.h"
#include <string.h>

enum {
    SERVER_INFO = 20, SINK_INFO, SINK_LIST, SOURCE_INFO, SOURCE_LIST, MODULE_INFO, MODULE_LIST,
    CLIENT_INFO, CLIENT_LIST, INPUT_INFO, INPUT_LIST, OUTPUT_INFO, OUTPUT_LIST, SAMPLE_INFO, SAMPLE_LIST,
    CARD_INFO = 88, CARD_LIST = 89,
    HAS_LATENCY = 2, HARDWARE = 4, DECIBEL = 0x20,
};

static const struct spec NATIVE = {3, 2, RATE};
static const uint8_t STEREO[2] = {1, 2};
static const char DRIVER[] = "anyOS";

struct output sink = {{FULL, FULL}, false};
struct output microphone = {{FULL, FULL}, false};
struct output monitor = {{FULL, FULL}, false};

static bool usual(const char *name, const char *alias) {
    return !name || !name[0] || !strcmp(name, alias);
}

bool find_sink(uint32_t index, const char *name) {
    if (index != WIRE_NONE) return index == SINK;
    return usual(name, "@DEFAULT_SINK@") || !strcmp(name, SINK_NAME);
}

struct output *find_source(uint32_t index, const char *name, uint32_t *found) {
    if (index == WIRE_NONE) {
        if (usual(name, "@DEFAULT_SOURCE@") || !strcmp(name, MICROPHONE_NAME)) index = MICROPHONE;
        else if (!strcmp(name, MONITOR_NAME) || !strcmp(name, "@DEFAULT_MONITOR@")) index = MONITOR;
    }
    if (index != MICROPHONE && index != MONITOR) return NULL;
    *found = index;
    return index == MICROPHONE ? &microphone : &monitor;
}

// The end of both kinds of devices is the same.
static void put_device_end(struct client *c, struct writer *w, uint64_t latency, const char *class, bool formats) {
    const char *const properties[] = {"device.class", class, "device.api", "anyos", NULL};
    put_usec(w, latency);
    put_string(w, DRIVER);
    put_u32(w, HAS_LATENCY | HARDWARE | DECIBEL);
    put_properties(w, properties);
    put_usec(w, latency);
    if (c->version >= 15) {
        put_base_volume(w, FULL);
        put_u32(w, 0); // running
        put_u32(w, FULL + 1);
        put_u32(w, WIRE_NONE); // card
    }
    if (c->version >= 16) {
        put_u32(w, 0); // ports
        put_string(w, NULL);
    }
    if (formats) {
        put_u8(w, 1);
        put_format(w);
    }
}

static void put_sink(struct client *c, struct writer *w) {
    put_u32(w, SINK);
    put_string(w, SINK_NAME);
    put_string(w, "anyOS");
    put_spec(w, NATIVE);
    put_map(w, STEREO, 2);
    put_u32(w, WIRE_NONE);
    put_volume(w, sink.volume, 2);
    put_bool(w, sink.muted);
    put_u32(w, MONITOR);
    put_string(w, MONITOR_NAME);
    put_device_end(c, w, output_delay(), "sound", c->version >= 21);
}

static void put_source(struct client *c, struct writer *w, uint32_t index) {
    bool listens = index == MONITOR;
    const struct output *o = listens ? &monitor : &microphone;
    put_u32(w, index);
    put_string(w, listens ? MONITOR_NAME : MICROPHONE_NAME);
    put_string(w, listens ? "Monitor of anyOS" : "anyOS Microphone");
    put_spec(w, NATIVE);
    put_map(w, STEREO, 2);
    put_u32(w, WIRE_NONE);
    put_volume(w, o->volume, 2);
    put_bool(w, o->muted);
    put_u32(w, listens ? SINK : WIRE_NONE);
    put_string(w, listens ? SINK_NAME : NULL);
    put_device_end(c, w, 10000, listens ? "monitor" : "sound", c->version >= 22);
}

static void put_client(struct writer *w, const struct client *c) {
    const char *const properties[] = {"application.name", c->name, NULL};
    put_u32(w, c->index);
    put_string(w, c->name);
    put_u32(w, WIRE_NONE);
    put_string(w, DRIVER);
    put_properties(w, properties);
}

static uint64_t held_usec(const struct stream *s) {
    int64_t bytes = s->record ? s->held : s->written - s->read;
    return bytes <= 0 ? 0 : (uint64_t)bytes / frame_size(s->spec) * 1000000 / s->spec.rate;
}

static void put_stream(struct client *c, struct writer *w, const struct stream *s) {
    const char *const properties[] = {"media.name", s->name, "application.name", s->client->name, NULL};
    put_u32(w, s->index);
    put_string(w, s->name);
    put_u32(w, WIRE_NONE);
    put_u32(w, s->client->index);
    put_u32(w, s->record ? s->source : SINK);
    put_spec(w, s->spec);
    put_map(w, s->map, s->spec.channels);
    if (!s->record) put_volume(w, s->volume, s->spec.channels);
    put_usec(w, held_usec(s));
    put_usec(w, s->record ? 10000 : output_delay());
    put_string(w, NULL);
    put_string(w, DRIVER);
    if (!s->record) put_bool(w, s->muted);
    put_properties(w, properties);
    if (c->version >= 19) put_bool(w, s->corked);
    if (!s->record) {
        if (c->version >= 20) {
            put_bool(w, true);
            put_bool(w, true);
        }
        if (c->version >= 21) put_format(w);
    } else if (c->version >= 22) {
        put_volume(w, s->volume, s->spec.channels);
        put_bool(w, s->muted);
        put_bool(w, true);
        put_bool(w, true);
        put_format(w);
    }
}

static void put_server(struct client *c, struct writer *w) {
    put_string(w, "PulseAudio (on anyOS)");
    put_string(w, "15.0.0");
    put_string(w, "user");
    put_string(w, "anyos");
    put_spec(w, NATIVE);
    put_string(w, SINK_NAME);
    put_string(w, MICROPHONE_NAME);
    put_u32(w, 0x616e794f);
    if (c->version >= 15) put_map(w, STEREO, 2);
}

static bool one(struct client *c, uint32_t command, uint32_t tag, struct reader *r) {
    uint32_t index = get_u32(r), source = 0;
    bool named = command == SINK_INFO || command == SOURCE_INFO;
    const char *name = named ? get_string(r) : NULL;
    const struct client *other = NULL;
    const struct stream *stream = NULL;
    bool found = false;
    if (command == SINK_INFO) found = find_sink(index, name);
    if (command == SOURCE_INFO) found = find_source(index, name, &source) != NULL;
    for (unsigned i = 0; command == CLIENT_INFO && i < MAX_CLIENTS; ++i)
        if (clients[i] && clients[i]->index == index) other = clients[i];
    if (command == INPUT_INFO || command == OUTPUT_INFO) stream = stream_by_index(index, command == OUTPUT_INFO);
    if (r->failed || !(found || other || stream)) {
        send_error(c, tag, r->failed ? PROTOCOL : NO_ENTITY);
        return true;
    }
    struct writer *w = packet(c, 2, tag);
    if (command == SINK_INFO) put_sink(c, w);
    else if (command == SOURCE_INFO) put_source(c, w, source);
    else if (other) put_client(w, other);
    else put_stream(c, w, stream);
    send_packet(c, w);
    return true;
}

bool inform(struct client *c, uint32_t command, uint32_t tag, struct reader *r) {
    switch (command) {
    case SINK_INFO: case SOURCE_INFO: case CLIENT_INFO: case INPUT_INFO: case OUTPUT_INFO:
        return one(c, command, tag, r);
    case MODULE_INFO: case SAMPLE_INFO: case CARD_INFO:
        send_error(c, tag, NO_ENTITY);
        return true;
    case SERVER_INFO: case SINK_LIST: case SOURCE_LIST: case CLIENT_LIST: case INPUT_LIST: case OUTPUT_LIST:
    case MODULE_LIST: case SAMPLE_LIST: case CARD_LIST:
        break;
    default:
        return false;
    }
    struct writer *w = packet(c, 2, tag);
    if (command == SERVER_INFO) put_server(c, w);
    if (command == SINK_LIST) put_sink(c, w);
    if (command == SOURCE_LIST) {
        put_source(c, w, MICROPHONE);
        put_source(c, w, MONITOR);
    }
    for (unsigned i = 0; command == CLIENT_LIST && i < MAX_CLIENTS; ++i)
        if (clients[i] && clients[i]->known) put_client(w, clients[i]);
    for (unsigned i = 0; i < MAX_STREAMS; ++i)
        if (streams[i] && command == (streams[i]->record ? OUTPUT_LIST : INPUT_LIST)) put_stream(c, w, streams[i]);
    send_packet(c, w);
    return true;
}
