// SPDX-License-Identifier: MIT
// Sound for Linux programs that speak the native protocol of PulseAudio. Each
// desktop session of a program has its own server, so that anyOS can show and
// regulate it as one program.
#ifndef LXE_SOUND_SERVER_H
#define LXE_SOUND_SERVER_H
#include "convert.h"

enum {
    VERSION = 22, // of the protocol. Clients use the lower one of both.
    SINK = 0, MICROPHONE = 0, MONITOR = 1, // the only devices, by index
    MAX_CLIENTS = 32, MAX_STREAMS = 64,
    FULL = 0x10000, // volume without a change
};
#define SINK_NAME "anyos_output"
#define MONITOR_NAME "anyos_output.monitor"
#define MICROPHONE_NAME "anyos_input"

enum error { ACCESS = 1, UNKNOWN = 2, INVALID = 3, NO_ENTITY = 5, PROTOCOL = 7, INTERNAL = 10, BAD_STATE = 15, TOO_LARGE = 18, UNSUPPORTED = 19, NO_EXTENSION = 21 };

enum events { ON_SINK = 0, ON_SOURCE = 1, ON_INPUT = 2, ON_OUTPUT = 3, ON_CLIENT = 5, ON_SERVER = 7,
              CREATED = 0, CHANGED = 0x10, REMOVED = 0x20 };

struct client {
    int fd;
    uint32_t index, version, subscribed;
    bool known, broken; // has introduced itself, and has to go
    char name[128];
    uint8_t *in;
    size_t in_size, in_room;
    struct writer out;
    size_t sent;
};

struct stream {
    struct client *client;
    uint32_t channel, index;
    bool record, corked, muted, peak;
    uint32_t source; // of a recording
    char name[128];
    struct spec spec;
    uint8_t map[WIRE_CHANNELS];
    uint32_t volume[WIRE_CHANNELS];
    struct gains gains;
    struct resampler rate;
    // Playback: bytes since the start, kept in a ring of `room` bytes.
    uint8_t *ring;
    int64_t written, read;
    uint32_t room, length, prebuffer, request, asked;
    bool running, told; // over the prebuffer, and has reported its end
    bool draining;
    uint32_t drain_tag;
    // Recording: bytes that wait for a whole fragment.
    uint32_t fragment, held;
    float loudest; // since the last value of a level meter
};

extern struct client *clients[MAX_CLIENTS];
extern struct stream *streams[MAX_STREAMS];

struct output {
    uint32_t volume[2];
    bool muted;
};
extern struct output sink, microphone, monitor;
float loudness(uint32_t volume);

// server.c
void serve(int listener, int display);
struct writer *packet(struct client *c, uint32_t command, uint32_t tag);
void send_packet(struct client *c, struct writer *w);
void send_data(struct client *c, uint32_t channel, const uint8_t *data, uint32_t size);
void send_error(struct client *c, uint32_t tag, enum error code);
void send_event(uint32_t event, uint32_t index);
void acknowledge(struct client *c, uint32_t tag);
uint32_t next_index(void);
void copy_text(char *to, size_t room, const char *from);

// peer.c
void remember_program(const char *name);
void show_program_name(void);
bool belongs_to_program(int fd);

// command.c
void handle(struct client *c, const uint8_t *data, size_t size);

// info.c. False if the command is not one of these.
bool inform(struct client *c, uint32_t command, uint32_t tag, struct reader *r);
struct output *find_source(uint32_t index, const char *name, uint32_t *found);
bool find_sink(uint32_t index, const char *name);

// stream.c
void create_stream(struct client *c, uint32_t tag, struct reader *r, bool record);
struct stream *find_stream(struct client *c, uint32_t channel, bool record);
struct stream *stream_by_index(uint32_t index, bool record);
void close_stream(struct stream *s);
void set_buffer(struct stream *s, uint32_t most, uint32_t length, uint32_t prebuffer, uint32_t request);
void put_buffer(struct stream *s, struct writer *w);
void receive(struct client *c, uint32_t channel, int64_t offset, uint32_t seek, const uint8_t *data, size_t size);
uint32_t missing(struct stream *s);
void cork(struct stream *s, bool stop);
void flush(struct stream *s);
// Start although the prebuffer is not full, or wait for it again.
void start(struct stream *s, bool now);
void drain(struct stream *s, uint32_t tag);
// Add to the sum of all streams.
void play_into(struct stream *s, float (*sum)[2], unsigned frames);
void record_from(struct stream *s, const float (*frames)[2], unsigned count);

// mixer.c
uint64_t now_usec(void);
bool mixer_active(void);
void mixer_run(void);
uint64_t output_delay(void);
// A stream begins to record from this source. The user may have to allow it.
void recording_wanted(uint32_t source);
#endif
