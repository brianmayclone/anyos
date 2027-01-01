// SPDX-License-Identifier: MIT
// Windows of other processes. The kernel answers queries and carries
// messages between programs of the same user (kernel ui/peers.rs). Handles
// of this process never take this path. What travels has the same form for
// programs of 32 and 64 bits, so both can talk to each other.
typedef struct {
    uint64_t parent;
    u32 pid, tid, style, extended;
    int window[4], client[4];
    u32 visible, child;
    uint64_t dpi_context;
    u16 name[256];
} PeerInfo;
_Static_assert(sizeof(PeerInfo) == 584, "peers.rs Info");
typedef struct {
    uint64_t ticket, h, w, l, result;
    u32 msg, wide, flags, size;
} PeerMail;
_Static_assert(sizeof(PeerMail) == 56, "peers.rs Header");
enum { PEER_QUERY, PEER_SEND, PEER_TAKE, PEER_REPLY, PEER_RESULT, PEER_CANCEL, PEER_EMBED, PEER_CONTAINER, PEER_LENT, PEERS = 0x317 };
enum { PEER_POSTED = 1, PEER_NOTIFY = 2, PEER_DATA_LIMIT = 4 << 20 };
// Requests to the thread that owns a window. Programs cannot send these.
#include "owner_requests.h"
typedef struct {
    uint64_t hwnd, after;
    int x, y, w, h;
    u32 flags;
} WindowPos64;
_Static_assert(sizeof(WindowPos64) == 40, "WINDOWPOS ABI");
static uintptr_t control_message(uintptr_t, u32, uintptr_t, uintptr_t, int);
extern void *malloc(size_t);
extern void *calloc(size_t, size_t);
extern void free(void *);
#ifdef _M_X64
DISPATCH_IMPORT uint64_t WxePeers(uint64_t, uintptr_t, uintptr_t, uintptr_t);
int WIN(IsWindow, 4) IsWindow(uintptr_t);
#define own_window(h) IsWindow(h)
static int peer_query(uintptr_t h, PeerInfo *info) { return WxePeers(PEER_QUERY, h, (uintptr_t)info, 0) != 0; }
static int peer_submit(PeerMail *m, const void *data) {
    return (m->ticket = WxePeers(PEER_SEND, (uintptr_t)m, (uintptr_t)data, 0)) != 0;
}
static u32 peer_take(PeerMail *m, void *data, u32 room) {
    return (u32)WxePeers(PEER_TAKE | (uint64_t)room << 32, (uintptr_t)m, (uintptr_t)data, 0);
}
static void peer_answer(PeerMail *m, const void *data) { WxePeers(PEER_REPLY, (uintptr_t)m, (uintptr_t)data, 0); }
static int peer_answered(PeerMail *m, uintptr_t data, u32 room) {
    return WxePeers(PEER_RESULT | (uint64_t)room << 32, m->ticket, (uintptr_t)m, data) != 0;
}
static void peer_cancel(PeerMail *m) { WxePeers(PEER_CANCEL, m->ticket, 0, 0); }
#else
// The ticket travels in the header, and the room for a buffer comes last.
static int peer_query(u32 h, PeerInfo *info) { return wxe_call(PEERS, PEER_QUERY, h, U(info), 0) != 0; }
static int peer_submit(PeerMail *m, const void *data) { return wxe_call(PEERS, PEER_SEND, U(m), U(data), 0) != 0; }
static u32 peer_take(PeerMail *m, void *data, u32 room) { return wxe_call(PEERS, PEER_TAKE, U(m), U(data), room); }
static void peer_answer(PeerMail *m, const void *data) { wxe_call(PEERS, PEER_REPLY, U(m), U(data), 0); }
static int peer_answered(PeerMail *m, u32 data, u32 room) { return wxe_call(PEERS, PEER_RESULT, U(m), data, room) != 0; }
static void peer_cancel(PeerMail *m) { wxe_call(PEERS, PEER_CANCEL, U(m), 0, 0); }
#endif
static int enqueue(u32, uintptr_t, u32, uintptr_t, uintptr_t, u32);
static int dispatch_sent(void);
// Calls from other processes that this thread is running right now.
static u32 peer_calls[THREADS];

#ifdef _M_IX86
// The kernel says together with the input whether a call waits (POLL_MAIL), so
// that a message loop without one asks nothing more. Everybody who waits for
// an answer looks himself.
static u32 peer_marks, peer_mark[THREADS];
static void peer_look(void) {
    u32 tid = me();
    for (unsigned i = 0; i < THREADS; ++i)
        if (threads[i] == tid && !__atomic_exchange_n(&peer_mark[i], 1, __ATOMIC_ACQ_REL))
            __atomic_add_fetch(&peer_marks, 1, __ATOMIC_ACQ_REL);
}
static int peer_ready(void) {
    if (!__atomic_load_n(&peer_marks, __ATOMIC_ACQUIRE)) return 0;
    u32 tid = me();
    for (unsigned i = 0; i < THREADS; ++i)
        if (threads[i] == tid) return peer_mark[i] != 0;
    return 0;
}
static void peer_nothing(void) {
    u32 tid = me();
    for (unsigned i = 0; i < THREADS; ++i)
        if (threads[i] == tid && __atomic_exchange_n(&peer_mark[i], 0, __ATOMIC_ACQ_REL))
            __atomic_sub_fetch(&peer_marks, 1, __ATOMIC_ACQ_REL);
}
#else
static void peer_look(void) {}
static int peer_ready(void) { return 1; }
static void peer_nothing(void) {}
#endif

// Call without the queue lock.
static int peer_info(uintptr_t h, PeerInfo *info) {
    return h > 1 && h < 0x7fff0000 && peer_query(h, info); // above: HWND_MESSAGE and the like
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
    PeerMail mail = {.h = m.h, .w = m.w, .l = (uint64_t)(intptr_t)m.l, .msg = m.msg, .wide = (u32)wide, .flags = flags};
    void *copy = NULL;
    const void *data = NULL;
    size_t bytes = 0;
#ifdef _M_IX86
    WindowPos64 place;
#endif
    if (done) *done = 0;
#ifdef _M_IX86
    if (!ensure_queue()) return 0; // calls that arrive meanwhile
#endif
    if (points_into_sender(m.msg) && m.l) return fail(50);
    if (m.msg == 0x4a) { // WM_COPYDATA: tag, then the bytes
        const CopyData *source = (const CopyData *)m.l;
        if (!source || (source->bytes && !source->data)) return fail(87);
        const uint64_t tag = source->tag;
        if (source->bytes > PEER_DATA_LIMIT - sizeof tag) return fail(8);
        bytes = sizeof tag + source->bytes;
        if (!(copy = malloc(bytes))) return fail(8);
        __builtin_memcpy(copy, &tag, sizeof tag);
        if (source->bytes)
            __builtin_memcpy((char *)copy + sizeof tag, source->data, source->bytes);
        data = copy;
    } else if (m.msg == PLACE_WINDOW) {
        data = (const void *)m.l;
        bytes = sizeof(WindowPos64);
#ifdef _M_IX86
        const u32 *p = data;
        place = (WindowPos64){.hwnd = p[0], .after = (uint64_t)(int64_t)(int)p[1], .flags = p[6]};
        __builtin_memcpy(&place.x, p + 2, 16);
        data = &place;
#endif
    } else if (m.msg == 0x0c && m.l) {
        data = (const void *)m.l;
        bytes = text_bytes(m.l, wide);
        if (bytes > PEER_DATA_LIMIT) return fail(8);
    }
    mail.size = (u32)bytes;
    const int sent = peer_submit(&mail, data);
    if (copy) free(copy);
    if (!sent) return 0;
    if (flags) {
        if (done) *done = 1;
        return 1;
    }
    u32 room = 0;
    if (m.msg == 0x0d && m.l) { // WM_GETTEXT
        room = m.w < PEER_DATA_LIMIT / 2 ? (u32)m.w * (wide ? 2 : 1) : PEER_DATA_LIMIT;
    }
    u32 start = GetTickCount();
    for (;;) {
        u32 seen = news_number();
        if (peer_answered(&mail, m.l, room)) {
            if (done) *done = 1;
            return (uintptr_t)mail.result;
        }
        if (ms != UINT32_MAX && GetTickCount() - start >= ms) {
            peer_cancel(&mail);
            return fail(1460);
        }
        peer_look();
        if (!dispatch_sent()) news_answer(seen, start, ms);
    }
}

// The call from another process that this thread is handling, NULL while a
// message of this process runs inside it.
static PeerMail *peer_current[THREADS];
static int peer_slot(void) {
    u32 tid = me();
    for (unsigned i = 0; i < THREADS; ++i)
        if (threads[i] == tid) return (int)i;
    return -1;
}
// Answers that call before its handler returns, see ReplyMessage. -1 if this
// thread handles none.
static int peer_reply(uintptr_t result) {
    const int slot = peer_slot();
    PeerMail *mail = slot < 0 ? NULL : peer_current[slot];
    if (!mail) return -1;
    // The text of WM_GETTEXT only exists after the handler.
    if ((mail->flags & PEER_NOTIFY) || mail->msg == 0x0d) return 0;
    PeerMail answer = *mail;
    answer.result = (uint64_t)(intptr_t)result;
    answer.size = 0;
    mail->flags |= PEER_NOTIFY; // nobody waits any more
    peer_answer(&answer, NULL);
    return 1;
}

// Text for a Unicode window from a program that sent it with SendMessageA, and
// the way back. Both return a new buffer, or NULL without memory.
int __stdcall IsWindowUnicode(uintptr_t);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
static void *peer_widen(const char *text) {
    const int n = MultiByteToWideChar(0, 0, text, -1, NULL, 0);
    u16 *wide = n > 0 ? malloc((size_t)n * 2) : NULL;
    if (wide) MultiByteToWideChar(0, 0, text, -1, wide, n);
    return wide;
}
// ROOM counts the bytes the sender has, with the end of the text.
static void *peer_narrow(const u16 *text, int units, int room, uint64_t *bytes) {
    char *out = room > 0 ? calloc((size_t)room, 1) : NULL;
    *bytes = 0;
    if (!out) return NULL;
    while (units && WideCharToMultiByte(0, 0, text, units, NULL, 0, NULL, NULL) >= room) --units;
    if (units) *bytes = (uint64_t)WideCharToMultiByte(0, 0, text, units, out, room - 1, NULL, NULL);
    return out;
}

// Accept one message from another process.
static int peer_dispatch(void) {
    PeerMail mail;
    void *data = NULL;
    if (!peer_ready()) return 0;
    u32 status = peer_take(&mail, NULL, 0);
    if (status == 2) {
        if (!(data = malloc((size_t)mail.size + 2))) return 0;
        status = peer_take(&mail, data, mail.size);
    }
    if (status != 1) {
        peer_nothing();
        if (data) free(data);
        return 0;
    }
    if (mail.flags & PEER_POSTED && !(mail.flags & PEER_NOTIFY)) {
        enqueue(me(), (uintptr_t)mail.h, mail.msg, (uintptr_t)mail.w, (uintptr_t)mail.l, 0x108);
        return 1;
    }
    CopyData copy;
    void *reply = NULL;
    uintptr_t l = (uintptr_t)mail.l;
    const int convert = !mail.wide && (mail.msg == 0x0c || mail.msg == 0x0d) && IsWindowUnicode((uintptr_t)mail.h);
#ifdef _M_IX86
    u32 place[7];
#endif
    if (mail.msg == 0x4a && data && mail.size >= sizeof(uint64_t)) {
        __builtin_memcpy(&copy.tag, data, sizeof copy.tag); // the lower half in 32 bits
        copy.bytes = mail.size - (u32)sizeof(uint64_t);
        copy.data = copy.bytes ? (char *)data + sizeof(uint64_t) : NULL;
        l = (uintptr_t)&copy;
    } else if (mail.msg == PLACE_WINDOW) {
        l = data && mail.size == sizeof(WindowPos64) ? (uintptr_t)data : 0;
#ifdef _M_IX86
        if (l) {
            const WindowPos64 *p = data;
            place[0] = (u32)p->hwnd, place[1] = (u32)p->after;
            __builtin_memcpy(place + 2, &p->x, 20);
            l = U(place);
        }
#endif
    } else if (mail.msg == 0x0c && data) {
        ((char *)data)[mail.size] = ((char *)data)[mail.size + 1] = 0;
        if (convert) {
            void *wide = peer_widen(data);
            free(data);
            data = wide;
        }
        l = (uintptr_t)data;
    } else if (mail.msg == 0x0d) {
        if (mail.w > PEER_DATA_LIMIT / 2) mail.w = PEER_DATA_LIMIT / 2;
        l = mail.w ? (uintptr_t)(reply = calloc((size_t)mail.w + 1, 2)) : 0;
    }
    const int slot = peer_slot();
    PeerMail *outer = slot < 0 ? NULL : peer_current[slot];
    if (slot >= 0) ++peer_calls[slot], peer_current[slot] = &mail;
    mail.result = 0;
    // The other requests to an owner point into the memory of this program.
    int own = mail.msg >= REDRAW_WINDOW && mail.msg <= ENABLE_CONTROL;
    if (own_window((uintptr_t)mail.h) && !own && (mail.msg != 0x0d || reply))
        mail.result = (uint64_t)(intptr_t)control_message((uintptr_t)mail.h, mail.msg, (uintptr_t)mail.w, l, convert || mail.wide);
    if (slot >= 0) --peer_calls[slot], peer_current[slot] = outer;
    if (convert && reply) {
        const int units = mail.result < mail.w ? (int)mail.result : 0;
        void *text = peer_narrow(reply, units, (int)mail.w, &mail.result);
        free(reply);
        reply = text;
    }
    if (!(mail.flags & PEER_NOTIFY)) {
        mail.size = reply && mail.result < mail.w ? (u32)((mail.result + 1) * (mail.wide ? 2 : 1)) : 0;
        peer_answer(&mail, reply);
    }
    if (reply) free(reply);
    if (data) free(data);
    return 1;
}
