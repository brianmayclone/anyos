// SPDX-License-Identifier: MIT
// The connections of the programs: packets in and out.
#define _GNU_SOURCE
#include "server.h"
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

enum {
    HEADER = 20, // length, channel, two halves of the offset, flags
    LARGEST = 1 << 20, WAITING = 16 << 20,
    TICK_MS = 10,
    ERROR = 0, REPLY = 2, EVENT = 66,
};

struct client *clients[MAX_CLIENTS];
static struct writer pending; // only one packet is made at a time

uint32_t next_index(void) {
    static uint32_t last = 1;
    return ++last;
}

void copy_text(char *to, size_t room, const char *from) {
    size_t n = strnlen(from, room - 1);
    // Do not cut a character of several bytes in two.
    while (from[n] && n && ((uint8_t)from[n] & 0xc0) == 0x80) --n;
    memcpy(to, from, n);
    to[n] = 0;
}

static void put_big(uint8_t *p, uint32_t v) {
    for (int i = 0; i < 4; ++i) p[i] = v >> (24 - 8 * i);
}

static uint32_t big(const uint8_t *p) { return (uint32_t)p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3]; }

static void send_out(struct client *c) {
    while (!c->broken && c->sent < c->out.size) {
        ssize_t n = send(c->fd, c->out.data + c->sent, c->out.size - c->sent, MSG_NOSIGNAL | MSG_DONTWAIT);
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) {
            if (errno != EAGAIN) c->broken = true;
            break;
        }
        c->sent += n;
    }
    if (c->sent == c->out.size) c->sent = c->out.size = 0;
}

static void enqueue(struct client *c, uint32_t channel, const uint8_t *data, uint32_t size) {
    uint8_t header[HEADER] = {0};
    put_big(header, size);
    put_big(header + 4, channel);
    if (c->sent > LARGEST) {
        memmove(c->out.data, c->out.data + c->sent, c->out.size - c->sent);
        c->out.size -= c->sent;
        c->sent = 0;
    }
    put_raw(&c->out, header, HEADER);
    put_raw(&c->out, data, size);
    if (c->out.failed || c->out.size > WAITING) c->broken = true;
}

struct writer *packet(struct client *c, uint32_t command, uint32_t tag) {
    (void)c;
    pending.size = 0;
    pending.failed = false;
    put_u32(&pending, command);
    put_u32(&pending, tag);
    return &pending;
}

void send_packet(struct client *c, struct writer *w) {
    if (w->failed) c->broken = true;
    else enqueue(c, WIRE_NONE, w->data, (uint32_t)w->size);
}

void send_data(struct client *c, uint32_t channel, const uint8_t *data, uint32_t size) {
    enqueue(c, channel, data, size);
}

void acknowledge(struct client *c, uint32_t tag) { send_packet(c, packet(c, REPLY, tag)); }

void send_error(struct client *c, uint32_t tag, enum error code) {
    struct writer *w = packet(c, ERROR, tag);
    put_u32(w, code);
    send_packet(c, w);
}

void send_event(uint32_t event, uint32_t index) {
    for (unsigned i = 0; i < MAX_CLIENTS; ++i) {
        struct client *c = clients[i];
        if (!c || !(c->subscribed & 1u << (event & 0xf))) continue;
        struct writer *w = packet(c, EVENT, WIRE_NONE);
        put_u32(w, event);
        put_u32(w, index);
        send_packet(c, w);
    }
}

static void accept_client(int listener) {
    int fd = accept4(listener, NULL, NULL, SOCK_CLOEXEC | SOCK_NONBLOCK);
    if (fd < 0) return;
    for (unsigned i = 0; i < MAX_CLIENTS; ++i) {
        if (clients[i]) continue;
        clients[i] = calloc(1, sizeof **clients);
        if (!clients[i]) break;
        clients[i]->fd = fd;
        clients[i]->index = next_index();
        return;
    }
    close(fd);
}

static void drop_client(unsigned slot) {
    struct client *c = clients[slot];
    clients[slot] = NULL;
    for (unsigned i = 0; i < MAX_STREAMS; ++i)
        if (streams[i] && streams[i]->client == c) close_stream(streams[i]);
    if (c->known) send_event(ON_CLIENT | REMOVED, c->index);
    close(c->fd);
    free(c->in);
    free(c->out.data);
    free(c);
}

// Complete packets at the start of the input.
static void take_packets(struct client *c) {
    size_t at = 0;
    while (!c->broken && c->in_size - at >= HEADER) {
        const uint8_t *p = c->in + at;
        uint32_t size = big(p), channel = big(p + 4);
        if (size > LARGEST) {
            c->broken = true;
            return;
        }
        if (c->in_size - at < HEADER + size) break;
        int64_t offset = (int64_t)((uint64_t)big(p + 8) << 32 | big(p + 12));
        if (channel == WIRE_NONE) handle(c, p + HEADER, size);
        else if (c->known) receive(c, channel, offset, big(p + 16) & 0xff, p + HEADER, size);
        at += HEADER + size;
    }
    memmove(c->in, c->in + at, c->in_size - at);
    c->in_size -= at;
}

static void read_client(struct client *c) {
    if (c->in_room - c->in_size < 64 << 10) {
        size_t room = c->in_room * 2 + (128 << 10);
        uint8_t *grown = realloc(c->in, room);
        if (!grown) {
            c->broken = true;
            return;
        }
        c->in = grown;
        c->in_room = room;
    }
    ssize_t n = recv(c->fd, c->in + c->in_size, c->in_room - c->in_size, MSG_DONTWAIT);
    if (n == 0 || (n < 0 && errno != EAGAIN && errno != EINTR)) c->broken = true;
    if (n <= 0) return;
    c->in_size += n;
    take_packets(c);
}

// Runs until the display closes, which ends with the program.
void serve(int listener, int display) {
    for (;;) {
        struct pollfd wait[MAX_CLIENTS + 2] = {{listener, POLLIN, 0}, {display, POLLIN, 0}};
        for (unsigned i = 0; i < MAX_CLIENTS; ++i) {
            struct client *c = clients[i];
            wait[i + 2].fd = c ? c->fd : -1;
            wait[i + 2].events = POLLIN | (c && c->out.size ? POLLOUT : 0);
        }
        if (poll(wait, MAX_CLIENTS + 2, mixer_active() ? TICK_MS : -1) < 0 && errno != EINTR) return;
        if (wait[1].revents) {
            // Nothing is asked of the display, so there are no answers.
            char ignored[256];
            if (recv(display, ignored, sizeof ignored, MSG_DONTWAIT) == 0 || wait[1].revents & (POLLERR | POLLNVAL)) return;
        }
        for (unsigned i = 0; i < MAX_CLIENTS; ++i)
            if (wait[i + 2].revents & (POLLIN | POLLHUP | POLLERR)) read_client(clients[i]);
        if (wait[0].revents) accept_client(listener);
        mixer_run();
        for (unsigned i = 0; i < MAX_CLIENTS; ++i) {
            if (clients[i]) send_out(clients[i]);
            if (clients[i] && clients[i]->broken) drop_client(i);
        }
    }
}
