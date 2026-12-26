// SPDX-License-Identifier: MIT
// Windows of other processes. The kernel answers queries and carries
// messages between programs of the same user (kernel ui/peers.rs). Handles
// of this process never take this path.
typedef struct {
    uintptr_t parent;
    u32 pid, tid, style, extended;
    int window[4], client[4];
    u32 visible, child;
    uintptr_t dpi_context;
    u16 name[256];
} PeerInfo;
_Static_assert(sizeof(PeerInfo) == 584, "peers.rs Info");
typedef struct {
    uint64_t ticket;
    uintptr_t h, w, l, result;
    u32 msg, wide, flags, size;
} PeerMail;
_Static_assert(sizeof(PeerMail) == 56, "peers.rs Header");
enum { PEER_QUERY, PEER_SEND, PEER_TAKE, PEER_REPLY, PEER_RESULT, PEER_CANCEL, PEER_EMBED, PEER_CONTAINER, PEER_LENT };
enum { PEER_POSTED = 1, PEER_NOTIFY = 2, PEER_DATA_LIMIT = 4 << 20 };
// Requests to the thread that owns a window. Programs cannot send these.
#include "owner_requests.h"
typedef struct {
    uintptr_t hwnd, after;
    int x, y, w, h;
    u32 flags;
} WindowPos64;
_Static_assert(sizeof(WindowPos64) == 40, "WINDOWPOS ABI");
DISPATCH_IMPORT uint64_t WxePeers(uint64_t, uintptr_t, uintptr_t, uintptr_t);
static uintptr_t control_message(uintptr_t, u32, uintptr_t, uintptr_t, int);
extern void *malloc(size_t);
extern void *calloc(size_t, size_t);
extern void free(void *);
int WIN(IsWindow, 4) IsWindow(uintptr_t);
static int enqueue(u32, uintptr_t, u32, uintptr_t, uintptr_t, u32);
static int dispatch_sent(void);
// Calls from other processes that this thread is running right now.
static u32 peer_calls[THREADS];

// Call without the queue lock.
static int peer_info(uintptr_t h, PeerInfo *info) {
    return h > 1 && h < 0x7ffe0000 && WxePeers(PEER_QUERY, h, (uintptr_t)info, 0) != 0;
}
// Class names are resolved in another unit.
int wxe_peer_class(uintptr_t h, u16 *name) {
    PeerInfo info;
    if (!peer_info(h, &info)) return 0;
    __builtin_memcpy(name, info.name, sizeof info.name);
    return 1;
}

static size_t text_bytes(uintptr_t text, int wide) {
    size_t n = 0;
    if (wide) while (((const u16 *)text)[n]) ++n;
    else while (((const char *)text)[n]) ++n;
    return (n + 1) * (wide ? 2 : 1);
}

// Messages whose parameters point into the sender. Only those with a
// defined copy can leave the process.
static int points_into_sender(u32 msg) {
    switch (msg) {
    case 0x01: case 0x1a: case 0x1b: case 0x24: case 0x2b: case 0x2c: case 0x2d:
    case 0x39: case 0x46: case 0x47: case 0x4e: case 0x53: case 0x7c: case 0x7d:
    case 0x81: case 0x83: case 0x214: case 0x216:
        return 1;
    }
    return 0;
}

typedef struct { uintptr_t tag; u32 bytes; const void *data; } CopyData;

// Send to a window of another process. While waiting, this thread accepts
// calls itself, so that two programs can call each other.
static uintptr_t peer_send(WinMessage m, int wide, u32 flags, u32 ms, int *done) {
    PeerMail mail = {.h = m.h, .w = m.w, .l = m.l, .msg = m.msg, .wide = (u32)wide, .flags = flags};
    void *copy = NULL;
    const void *data = NULL;
    size_t bytes = 0;
    if (done) *done = 0;
    if (points_into_sender(m.msg) && m.l) return fail(50);
    if (m.msg == 0x4a) { // WM_COPYDATA: tag, then the bytes
        const CopyData *source = (const CopyData *)m.l;
        if (!source || (source->bytes && !source->data)) return fail(87);
        if (source->bytes > PEER_DATA_LIMIT - sizeof source->tag) return fail(8);
        bytes = sizeof source->tag + source->bytes;
        if (!(copy = malloc(bytes))) return fail(8);
        __builtin_memcpy(copy, &source->tag, sizeof source->tag);
        if (source->bytes)
            __builtin_memcpy((char *)copy + sizeof source->tag, source->data, source->bytes);
        data = copy;
    } else if (m.msg == PLACE_WINDOW) {
        data = (const void *)m.l;
        bytes = sizeof(WindowPos64);
    } else if (m.msg == 0x0c && m.l) {
        data = (const void *)m.l;
        bytes = text_bytes(m.l, wide);
        if (bytes > PEER_DATA_LIMIT) return fail(8);
    }
    mail.size = (u32)bytes;
    uint64_t ticket = WxePeers(PEER_SEND, (uintptr_t)&mail, (uintptr_t)data, 0);
    if (copy) free(copy);
    if (!ticket) return 0;
    if (flags) {
        if (done) *done = 1;
        return 1;
    }
    uint64_t room = 0;
    if (m.msg == 0x0d && m.l) { // WM_GETTEXT
        room = (uint64_t)m.w * (wide ? 2 : 1);
        if (room > PEER_DATA_LIMIT) room = PEER_DATA_LIMIT;
    }
    u32 start = GetTickCount();
    for (;;) {
        u32 seen = news_number();
        if (WxePeers(PEER_RESULT | room << 32, ticket, (uintptr_t)&mail, m.l)) {
            if (done) *done = 1;
            return mail.result;
        }
        if (ms != UINT32_MAX && GetTickCount() - start >= ms) {
            WxePeers(PEER_CANCEL, ticket, 0, 0);
            return fail(1460);
        }
        if (!dispatch_sent()) news_answer(seen, start, ms);
    }
}

static u32 *peer_depth(void) {
    u32 tid = me();
    for (unsigned i = 0; i < THREADS; ++i)
        if (threads[i] == tid) return &peer_calls[i];
    return NULL;
}

// Accept one message from another process.
static int peer_dispatch(void) {
    PeerMail mail;
    void *data = NULL;
    uint64_t status = WxePeers(PEER_TAKE, (uintptr_t)&mail, 0, 0);
    if (status == 2) {
        if (!(data = malloc((size_t)mail.size + 2))) return 0;
        status = WxePeers(PEER_TAKE | (uint64_t)mail.size << 32, (uintptr_t)&mail, (uintptr_t)data, 0);
    }
    if (status != 1) {
        if (data) free(data);
        return 0;
    }
    if (mail.flags & PEER_POSTED && !(mail.flags & PEER_NOTIFY)) {
        enqueue(me(), mail.h, mail.msg, mail.w, mail.l, 0x108);
        return 1;
    }
    CopyData copy;
    void *reply = NULL;
    uintptr_t l = mail.l;
    if (mail.msg == 0x4a && data && mail.size >= sizeof copy.tag) {
        __builtin_memcpy(&copy.tag, data, sizeof copy.tag);
        copy.bytes = mail.size - (u32)sizeof copy.tag;
        copy.data = copy.bytes ? (char *)data + sizeof copy.tag : NULL;
        l = (uintptr_t)&copy;
    } else if (mail.msg == PLACE_WINDOW) {
        l = data && mail.size == sizeof(WindowPos64) ? (uintptr_t)data : 0;
    } else if (mail.msg == 0x0c && data) {
        ((char *)data)[mail.size] = ((char *)data)[mail.size + 1] = 0;
        l = (uintptr_t)data;
    } else if (mail.msg == 0x0d) {
        if (mail.w > PEER_DATA_LIMIT / 2) mail.w = PEER_DATA_LIMIT / 2;
        l = mail.w ? (uintptr_t)(reply = calloc(mail.w + 1, 2)) : 0;
    }
    u32 *depth = peer_depth();
    if (depth) ++*depth;
    mail.result = 0;
    // The other requests to an owner point into the memory of this program.
    int own = mail.msg >= REDRAW_WINDOW && mail.msg <= ENABLE_CONTROL;
    if (IsWindow(mail.h) && !own && (mail.msg != 0x0d || reply))
        mail.result = control_message(mail.h, mail.msg, mail.w, l, (int)mail.wide);
    if (depth) --*depth;
    if (!(mail.flags & PEER_NOTIFY)) {
        mail.size = reply && mail.result < mail.w ? (u32)((mail.result + 1) * (mail.wide ? 2 : 1)) : 0;
        WxePeers(PEER_REPLY, (uintptr_t)&mail, (uintptr_t)reply, 0);
    }
    if (reply) free(reply);
    if (data) free(data);
    return 1;
}
