// SPDX-License-Identifier: MIT
#include "streams.h"
#include "text.h"
#include "web_ids.h"
__declspec(dllimport) void Sleep(u32);
void *malloc(size_t);
void free(void *);
u8 SystemFunction036(void *, u32);
static const RtId byte_access = {0x905a0fef, 0xbc53, 0x11df, {0x8c, 0x49, 0x00, 0x1e, 0x4f, 0xc6, 0x86, 0xda}};
enum { BUFFER_LIMIT = 256 << 20 };

// ---- Buffer
#define BUFFER(f) ((RtBuffer *)(f)->owner)
static u32 buffer_capacity(RtFace *f, u32 *out) { return out ? (*out = BUFFER(f)->capacity, 0) : RT_POINTER; }
static u32 buffer_length(RtFace *f, u32 *out) { return out ? (*out = BUFFER(f)->length, 0) : RT_POINTER; }
static u32 buffer_resize(RtFace *f, u32 n) {
    if (n > BUFFER(f)->capacity) return RT_INVALID;
    BUFFER(f)->length = n;
    return 0;
}
static u32 buffer_access(RtFace *f, u8 **out) { return out ? (*out = BUFFER(f)->data, 0) : RT_POINTER; }
static void buffer_drop(RtObject *o) { free(((RtBuffer *)o)->data); }
static void *const buffer_methods[] = {RT_BASE, (void *)buffer_capacity, (void *)buffer_length, (void *)buffer_resize};
// IBufferByteAccess derives from IUnknown.
static void *const access_methods[] = {(void *)rt_query, (void *)rt_retain, (void *)rt_release, (void *)buffer_access};
static const RtClass buffer_class = {L"Windows.Storage.Streams.Buffer", sizeof(RtBuffer), 2,
    {{&id_IBuffer, buffer_methods}, {&byte_access, access_methods}}, buffer_drop};
RtBuffer *rt_buffer(const void *data, u32 length, u32 capacity) {
    if (capacity < length) capacity = length;
    RtBuffer *b = (RtBuffer *)rt_new(&buffer_class);
    if (!b) return NULL;
    b->data = malloc(capacity ? capacity : 1);
    if (!b->data) {
        rt_release(&b->base.face[0]);
        return NULL;
    }
    b->capacity = capacity;
    b->length = length;
    if (data) __builtin_memcpy(b->data, data, length);
    return b;
}
static u32 give_buffer(const void *data, u32 length, void **out) {
    if (!out) return RT_POINTER;
    return rt_give((RtObject *)rt_buffer(data, length, length), out);
}
u32 rt_bytes(void *buffer, u8 **data, u32 *length) {
    void *access;
    u32 e = rt_ask(buffer, &byte_access, &access);
    if (e) return e;
    e = ((u32 (*)(void *, u8 **))(*(void *const *const *)access)[3])(access, data);
    if (!e) e = ((u32 (*)(void *, u32 *))(*(void *const *const *)buffer)[7])(buffer, length);
    rt_drop(access);
    return e;
}

// ---- Input stream
typedef struct { RtObject base; RtSource *source; u32 may_block, busy, guard, closing; } Stream;
#define STREAM(f) ((Stream *)(f)->owner)
static void guard(Stream *s) {
    while (__atomic_exchange_n(&s->guard, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void unguard(Stream *s) { __atomic_store_n(&s->guard, 0, __ATOMIC_RELEASE); }
// Ends the running read. The source goes away when the stream was closed.
static void idle(Stream *s) {
    guard(s);
    RtSource *source = s->closing ? s->source : NULL;
    if (source) s->source = NULL;
    s->busy = 0;
    unguard(s);
    if (source) source->close(source);
}
static void halt(Stream *s) { // with the guard held
    if (s->busy && s->source && s->source->stop) s->source->stop(s->source);
}
static void read_stop(RtAsync *a) {
    Stream *s = a->args[0];
    guard(s);
    halt(s);
    unguard(s);
}
static u32 read_work(RtAsync *a) {
    Stream *s = a->args[0];
    u8 *data;
    u32 length, done = 0, want = a->values[0], partial = a->values[1] & 1;
    u32 e = rt_bytes(a->args[1], &data, &length);
    if (!e && !s->source) e = RT_CLOSED;
    while (!e && done < want && !rt_canceled(a)) {
        u32 n = 0;
        e = s->source->read(s->source, data + done, want - done, &n);
        done += n;
        if (!n || partial) break;
    }
    if (!e) e = ((u32 (*)(void *, u32))(*(void *const *const *)a->args[1])[8])(a->args[1], done);
    if (s->closing) e = RT_CLOSED;
    idle(s);
    if (!e) rt_keep(a->object = a->args[1]);
    return e;
}
static void read_clean(RtAsync *a) {
    if (a->args[0]) rt_release(&((Stream *)a->args[0])->base.face[0]);
    rt_drop(a->args[1]);
}
static u32 stream_read(RtFace *f, void *buffer, u32 count, u32 options, void **out) {
    Stream *s = STREAM(f);
    if (!buffer || !out) return RT_POINTER;
    *out = NULL;
    u32 capacity;
    u32 e = ((u32 (*)(void *, u32 *))(*(void *const *const *)buffer)[6])(buffer, &capacity);
    if (e) return e;
    if (count > capacity) return RT_INVALID;
    guard(s);
    e = !s->source || s->closing ? RT_CLOSED : s->busy ? RT_CALL : 0;
    if (!e) s->busy = 1;
    unguard(s);
    if (e) return e;
    RtAsync *a = rt_async(RT_READ, read_work);
    if (!a) {
        idle(s);
        return RT_MEMORY;
    }
    rt_retain(f);
    rt_keep(buffer);
    a->args[0] = s;
    a->args[1] = buffer;
    a->values[0] = count;
    a->values[1] = options;
    a->clean = read_clean;
    a->stop = read_stop;
    rt_retain(f);
    e = rt_start(a, (int)s->may_block, out);
    if (e) idle(s);
    rt_release(f);
    return e;
}
// A running read is broken off and releases the source itself.
static u32 stream_close(RtFace *f) {
    Stream *s = STREAM(f);
    guard(s);
    s->closing = 1;
    halt(s);
    RtSource *source = s->busy ? NULL : s->source;
    if (source) s->source = NULL;
    unguard(s);
    if (source) source->close(source);
    return 0;
}
static void stream_drop(RtObject *o) {
    Stream *s = (Stream *)o;
    if (s->source) s->source->close(s->source);
}
static void *const stream_methods[] = {RT_BASE, (void *)stream_read};
static void *const stream_closing[] = {RT_BASE, (void *)stream_close};
static const RtClass stream_class = {L"Windows.Storage.Streams.IInputStream", sizeof(Stream), 2,
    {{&id_IInputStream, stream_methods}, {&id_IClosable, stream_closing}}, stream_drop};
u32 rt_stream(RtSource *source, int may_block, void **out) {
    Stream *s = (Stream *)rt_new(&stream_class);
    *out = NULL;
    if (!s) {
        source->close(source);
        return RT_MEMORY;
    }
    s->source = source;
    s->may_block = (u32)may_block;
    return rt_give(&s->base, out);
}
typedef struct { RtSource base; u32 at, length; u8 data[]; } Memory;
static u32 memory_read(RtSource *source, void *out, u32 cap, u32 *n) {
    Memory *m = (Memory *)source;
    *n = m->length - m->at < cap ? m->length - m->at : cap;
    __builtin_memcpy(out, m->data + m->at, *n);
    m->at += *n;
    return 0;
}
static void memory_close(RtSource *source) { free(source); }
u32 rt_memory_stream(const void *data, u32 length, void **out) {
    *out = NULL;
    Memory *m = malloc(sizeof *m + length);
    if (!m) return RT_MEMORY;
    m->base = (RtSource){memory_read, memory_close, NULL};
    m->at = 0;
    m->length = length;
    __builtin_memcpy(m->data, data, length);
    return rt_stream(&m->base, 0, out);
}
// One read of a stream that may belong to the program, waited for here.
static u32 read_some(void *stream, RtBuffer *b, u32 want, RtAsync *a) {
    void *op;
    u32 e = ((u32 (*)(void *, void *, u32, u32, void **))(*(void *const *const *)stream)[6])(
        stream, &b->base.face[0], want, 1, &op);
    if (e) return e;
    void *got = NULL;
    e = rt_wait(op, a, &got);
    if (!e && got != &b->base.face[0]) { // The stream may answer with its own buffer
        u8 *data;
        u32 n;
        e = rt_bytes(got, &data, &n);
        if (!e && n > b->capacity) e = RT_BOUNDS;
        if (!e) {
            __builtin_memcpy(b->data, data, n);
            b->length = n;
        }
    }
    rt_drop(got);
    rt_drop(op);
    return e;
}
u32 rt_drain(void *stream, RtAsync *a, u8 **data, u32 *length) {
    RtBuffer *b = rt_buffer(NULL, 0, 65536);
    u8 *all = NULL;
    u32 used = 0, room = 0, e = b ? 0 : RT_MEMORY;
    while (!e && !(e = read_some(stream, b, 65536, a)) && b->length) {
        if (b->length > BUFFER_LIMIT - used) e = RT_MEMORY;
        if (!e && used + b->length > room) {
            u32 next = (used + b->length) * 2;
            u8 *more = malloc(next);
            if (!more) {
                e = RT_MEMORY;
                break;
            }
            if (used) __builtin_memcpy(more, all, used);
            free(all);
            all = more;
            room = next;
        }
        if (!e) {
            __builtin_memcpy(all + used, b->data, b->length);
            used += b->length;
        }
    }
    if (b) rt_release(&b->base.face[0]);
    if (e) {
        free(all);
        all = NULL;
        used = 0;
    }
    *data = all;
    *length = used;
    return e;
}

// ---- Data reader
typedef struct { RtObject base; void *stream; RtBuffer *data; u32 at, encoding, order, options; } Reader;
#define READER(f) ((Reader *)(f)->owner)
static u32 left(const Reader *r) { return r->data ? r->data->length - r->at : 0; }
static u32 reader_left(RtFace *f, u32 *out) { return out ? (*out = left(READER(f)), 0) : RT_POINTER; }
static u32 get_encoding(RtFace *f, u32 *out) { return out ? (*out = READER(f)->encoding, 0) : RT_POINTER; }
static u32 set_encoding(RtFace *f, u32 v) { return v < 3 ? (READER(f)->encoding = v, 0) : RT_INVALID; }
static u32 get_order(RtFace *f, u32 *out) { return out ? (*out = READER(f)->order, 0) : RT_POINTER; }
static u32 set_order(RtFace *f, u32 v) { return v < 2 ? (READER(f)->order = v, 0) : RT_INVALID; }
static u32 get_options(RtFace *f, u32 *out) { return out ? (*out = READER(f)->options, 0) : RT_POINTER; }
static u32 set_options(RtFace *f, u32 v) { return v < 4 ? (READER(f)->options = v, 0) : RT_INVALID; }
static u32 take(Reader *r, void *out, u32 n) {
    if (n && !out) return RT_POINTER;
    if (n > left(r)) return RT_BOUNDS;
    if (n) __builtin_memcpy(out, r->data->data + r->at, n);
    r->at += n;
    return 0;
}
static u32 take_number(Reader *r, u8 *out, u32 n) {
    u8 raw[8];
    if (!out) return RT_POINTER;
    u32 e = take(r, raw, n);
    for (u32 i = 0; !e && i < n; ++i) out[i] = raw[r->order ? i : n - 1 - i]; // 1 is little endian
    return e;
}
static u32 read_byte(RtFace *f, u8 *out) { return take(READER(f), out, 1); }
static u32 read_bytes(RtFace *f, u32 n, u8 *out) { return take(READER(f), out, n); }
static u32 read_buffer(RtFace *f, u32 n, void **out) {
    Reader *r = READER(f);
    if (!out) return RT_POINTER;
    *out = NULL;
    if (n > left(r)) return RT_BOUNDS;
    u32 e = give_buffer(n ? r->data->data + r->at : NULL, n, out);
    if (!e) r->at += n;
    return e;
}
static u32 read_flag(RtFace *f, u8 *out) {
    u32 e = take(READER(f), out, 1);
    if (!e) *out = !!*out;
    return e;
}
static u32 read_guid(RtFace *f, RtId *out) {
    Reader *r = READER(f);
    if (!out) return RT_POINTER;
    if (left(r) < 16) return RT_BOUNDS;
    take_number(r, (u8 *)&out->a, 4);
    take_number(r, (u8 *)&out->b, 2);
    take_number(r, (u8 *)&out->c, 2);
    return take(r, out->d, 8);
}
static u32 read_2(RtFace *f, u8 *out) { return take_number(READER(f), out, 2); }
static u32 read_4(RtFace *f, u8 *out) { return take_number(READER(f), out, 4); }
static u32 read_8(RtFace *f, u8 *out) { return take_number(READER(f), out, 8); }
static u32 read_text(RtFace *f, u32 n, void **out) { // n code units: bytes in UTF-8
    Reader *r = READER(f);
    if (!out) return RT_POINTER;
    *out = NULL;
    u32 bytes = r->encoding ? n * 2 : n;
    if (n > BUFFER_LIMIT || bytes > left(r)) return RT_BOUNDS;
    const u8 *from = bytes ? r->data->data + r->at : NULL;
    u32 e;
    if (!r->encoding) {
        e = text_from_utf8((const char *)from, bytes, out);
    } else {
        u16 *units = malloc(bytes + 2);
        if (!units) return RT_MEMORY;
        for (u32 i = 0; i < n; ++i) {
            u32 a = from[2 * i], b = from[2 * i + 1];
            units[i] = (u16)(r->encoding == 1 ? a | b << 8 : a << 8 | b);
        }
        e = text_new(units, n, out);
        free(units);
    }
    if (!e) r->at += bytes;
    return e;
}
static u32 load_work(RtAsync *a) {
    Reader *r = a->args[0];
    u32 want = a->values[0], keep = left(r);
    if (!r->stream) return RT_CLOSED;
    RtBuffer *chunk = rt_buffer(NULL, 0, want);
    if (!chunk) return RT_MEMORY;
    u32 got = 0, e = 0;
    RtBuffer *next = rt_buffer(NULL, 0, keep + want);
    if (!next) e = RT_MEMORY;
    if (!e && keep) __builtin_memcpy(next->data, r->data->data + r->at, keep);
    while (!e && got < want && !rt_canceled(a)) {
        chunk->length = 0;
        e = read_some(r->stream, chunk, want - got, a);
        if (e || !chunk->length) break;
        __builtin_memcpy(next->data + keep + got, chunk->data, chunk->length);
        got += chunk->length;
        if (r->options & 1) break;
    }
    rt_release(&chunk->base.face[0]);
    if (e) {
        if (next) rt_release(&next->base.face[0]);
        return e;
    }
    next->length = keep + got;
    if (r->data) rt_release(&r->data->base.face[0]);
    r->data = next;
    r->at = 0;
    a->number = got;
    return 0;
}
static void load_clean(RtAsync *a) { rt_release(&((Reader *)a->args[0])->base.face[0]); }
static u32 reader_load(RtFace *f, u32 count, void **out) {
    if (!out) return RT_POINTER;
    *out = NULL;
    if (count > BUFFER_LIMIT || left(READER(f)) > BUFFER_LIMIT) return RT_INVALID;
    RtAsync *a = rt_async(RT_LOAD, load_work);
    if (!a) return RT_MEMORY;
    rt_retain(f);
    a->args[0] = f->owner;
    a->values[0] = count;
    a->clean = load_clean;
    return rt_start(a, 1, out);
}
static u32 detach_buffer(RtFace *f, void **out) {
    Reader *r = READER(f);
    u32 e = read_buffer(f, left(r), out);
    return e;
}
static u32 detach_stream(RtFace *f, void **out) {
    if (!out) return RT_POINTER;
    *out = READER(f)->stream;
    READER(f)->stream = NULL;
    return 0;
}
static void reader_drop(RtObject *o) {
    Reader *r = (Reader *)o;
    if (r->data) rt_release(&r->data->base.face[0]);
    void *closing;
    if (r->stream && !rt_ask(r->stream, &id_IClosable, &closing)) {
        ((u32 (*)(void *))(*(void *const *const *)closing)[6])(closing);
        rt_drop(closing);
    }
    rt_drop(r->stream);
}
static u32 reader_close(RtFace *f) {
    void *stream = READER(f)->stream, *closing;
    READER(f)->stream = NULL;
    if (stream && !rt_ask(stream, &id_IClosable, &closing)) {
        ((u32 (*)(void *))(*(void *const *const *)closing)[6])(closing);
        rt_drop(closing);
    }
    rt_drop(stream);
    return 0;
}
static void *const reader_methods[] = {RT_BASE,
    (void *)reader_left, (void *)get_encoding, (void *)set_encoding, (void *)get_order, (void *)set_order,
    (void *)get_options, (void *)set_options, (void *)read_byte, (void *)read_bytes, (void *)read_buffer,
    (void *)read_flag, (void *)read_guid, (void *)read_2, (void *)read_4, (void *)read_8,
    (void *)read_2, (void *)read_4, (void *)read_8, (void *)read_4, (void *)read_8,
    (void *)read_text, (void *)read_8, (void *)read_8, (void *)reader_load, (void *)detach_buffer, (void *)detach_stream};
static void *const reader_closing[] = {RT_BASE, (void *)reader_close};
static const u16 reader_name[] = L"Windows.Storage.Streams.DataReader";
static const RtClass reader_class = {reader_name, sizeof(Reader), 2,
    {{&id_IDataReader, reader_methods}, {&id_IClosable, reader_closing}}, reader_drop};
static u32 reader_new(void *stream, RtBuffer *data, void **out) {
    Reader *r = (Reader *)rt_new(&reader_class);
    if (!r) return RT_MEMORY;
    rt_keep(r->stream = stream);
    r->data = data;
    return rt_give(&r->base, out);
}
static u32 create_reader(RtFace *f, void *stream, void **out) {
    (void)f;
    if (!stream || !out) return RT_POINTER;
    *out = NULL;
    return reader_new(stream, NULL, out);
}
static u32 reader_from_buffer(RtFace *f, void *buffer, void **out) {
    (void)f;
    if (!buffer || !out) return RT_POINTER;
    *out = NULL;
    u8 *data;
    u32 n, e = rt_bytes(buffer, &data, &n);
    if (e) return e;
    RtBuffer *copy = rt_buffer(data, n, n);
    if (!copy) return RT_MEMORY;
    e = reader_new(NULL, copy, out);
    if (e) rt_release(&copy->base.face[0]);
    return e;
}

// ---- CryptographicBuffer
static u32 compare(RtFace *f, void *a, void *b, u8 *out) {
    (void)f;
    u8 *x, *y;
    u32 n, m, e;
    if (!out) return RT_POINTER;
    *out = 0;
    if ((e = rt_bytes(a, &x, &n)) || (e = rt_bytes(b, &y, &m))) return e;
    u8 differ = n != m;
    for (u32 i = 0; n == m && i < n; ++i) differ |= x[i] ^ y[i];
    *out = !differ;
    return 0;
}
static u32 random_buffer(RtFace *f, u32 n, void **out) {
    (void)f;
    if (!out) return RT_POINTER;
    *out = NULL;
    if (n > BUFFER_LIMIT) return RT_INVALID;
    RtBuffer *b = rt_buffer(NULL, n, n);
    if (!b) return RT_MEMORY;
    if (n && !SystemFunction036(b->data, n)) {
        rt_release(&b->base.face[0]);
        return 0x80004005u;
    }
    return rt_give(&b->base, out);
}
static u32 random_number(RtFace *f, u32 *out) {
    (void)f;
    return !out ? RT_POINTER : SystemFunction036(out, 4) ? 0 : 0x80004005u;
}
static u32 from_array(RtFace *f, u32 n, const u8 *data, void **out) {
    (void)f;
    if (n && !data) return RT_POINTER;
    return give_buffer(data, n, out);
}
void *CoTaskMemAlloc(size_t);
static u32 to_array(RtFace *f, void *buffer, u32 *n, u8 **out) {
    (void)f;
    u8 *data;
    if (!n || !out) return RT_POINTER;
    *n = 0;
    *out = NULL;
    if (!buffer) return 0;
    u32 count, e = rt_bytes(buffer, &data, &count);
    if (e) return e;
    if (!(*out = CoTaskMemAlloc(count ? count : 1))) return RT_MEMORY;
    __builtin_memcpy(*out, data, count);
    *n = count;
    return 0;
}
static u32 decode(void *text, int hex, void **out) {
    if (!out) return RT_POINTER;
    *out = NULL;
    u32 n, bits = 0, have = 0, used = 0, pad = 0, units = 0;
    const u16 *s = text_units(text, &n);
    u8 *bytes = malloc(n + 1);
    if (!bytes) return RT_MEMORY;
    u32 step = hex ? 4 : 6;
    for (u32 i = 0; i < n; ++i) {
        u32 c = s[i], v = 64;
        if (!hex && c == '=') {
            ++pad;
            ++units;
            continue;
        }
        if (c >= '0' && c <= '9') v = c - '0' + (hex ? 0 : 52);
        else if (hex) v = (c | 32) >= 'a' && (c | 32) <= 'f' ? (c | 32) - 'a' + 10 : 64;
        else if (c >= 'A' && c <= 'Z') v = c - 'A';
        else if (c >= 'a' && c <= 'z') v = c - 'a' + 26;
        else if (c == '+') v = 62;
        else if (c == '/') v = 63;
        if (v == 64 || pad) goto bad;
        ++units;
        bits = bits << step | v;
        have += step;
        if (have >= 8) bytes[used++] = (u8)(bits >> (have -= 8));
    }
    if (hex ? units & 1 : units & 3 || pad > 2) goto bad;
    u32 e = give_buffer(bytes, used, out);
    free(bytes);
    return e;
bad:
    free(bytes);
    return RT_INVALID;
}
static u32 encode(void *buffer, int hex, void **out) {
    u8 *data;
    u32 n;
    if (!out) return RT_POINTER;
    *out = NULL;
    u32 e = rt_bytes(buffer, &data, &n);
    if (e) return e;
    if (n > BUFFER_LIMIT) return RT_INVALID;
    u16 *text = malloc(((size_t)n * 2 + 8) * 2);
    if (!text) return RT_MEMORY;
    u32 used = 0;
    static const char set[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    if (hex) {
        for (u32 i = 0; i < n; ++i) {
            text[used++] = (u8)"0123456789abcdef"[data[i] >> 4];
            text[used++] = (u8)"0123456789abcdef"[data[i] & 15];
        }
    } else {
        for (u32 i = 0; i < n; i += 3) {
            u32 v = (u32)data[i] << 16 | (i + 1 < n ? (u32)data[i + 1] << 8 : 0) | (i + 2 < n ? data[i + 2] : 0);
            text[used++] = (u8)set[v >> 18];
            text[used++] = (u8)set[v >> 12 & 63];
            text[used++] = i + 1 < n ? (u8)set[v >> 6 & 63] : '=';
            text[used++] = i + 2 < n ? (u8)set[v & 63] : '=';
        }
    }
    e = text_new(text, used, out);
    free(text);
    return e;
}
static u32 from_hex(RtFace *f, void *text, void **out) { return (void)f, decode(text, 1, out); }
static u32 to_hex(RtFace *f, void *buffer, void **out) { return (void)f, encode(buffer, 1, out); }
static u32 from_base64(RtFace *f, void *text, void **out) { return (void)f, decode(text, 0, out); }
static u32 to_base64(RtFace *f, void *buffer, void **out) { return (void)f, encode(buffer, 0, out); }
static u32 text_to_binary(RtFace *f, void *text, u32 encoding, void **out) {
    (void)f;
    if (!out) return RT_POINTER;
    *out = NULL;
    u32 n;
    const u16 *s = text_units(text, &n);
    if (encoding > 2) return RT_INVALID;
    if (!encoding) {
        char *bytes;
        u32 e = text_to_utf8(text, &bytes, &n);
        if (!e) e = give_buffer(bytes, n, out);
        free(bytes);
        return e;
    }
    RtBuffer *b = rt_buffer(NULL, n * 2, n * 2);
    if (!b) return RT_MEMORY;
    for (u32 i = 0; i < n; ++i) {
        b->data[2 * i] = (u8)(encoding == 1 ? s[i] : s[i] >> 8);
        b->data[2 * i + 1] = (u8)(encoding == 1 ? s[i] >> 8 : s[i]);
    }
    return rt_give(&b->base, out);
}
static u32 binary_to_text(RtFace *f, u32 encoding, void *buffer, void **out) {
    void *reader;
    if (!out) return RT_POINTER;
    *out = NULL;
    if (encoding > 2) return RT_INVALID;
    u32 e = reader_from_buffer(f, buffer, &reader);
    if (e) return e;
    RtFace *r = reader;
    set_encoding(r, encoding);
    e = read_text(r, encoding ? left(READER(r)) / 2 : left(READER(r)), out);
    rt_drop(reader);
    return e;
}

// ---- Activation
static const u16 crypto_name[] = L"Windows.Security.Cryptography.CryptographicBuffer";
static void *const crypto_methods[] = {RT_BASE, (void *)compare, (void *)random_buffer, (void *)random_number,
    (void *)from_array, (void *)to_array, (void *)from_hex, (void *)to_hex, (void *)from_base64, (void *)to_base64,
    (void *)text_to_binary, (void *)binary_to_text};
static void *const reader_making[] = {RT_BASE, (void *)create_reader};
static void *const reader_statics[] = {RT_BASE, (void *)reader_from_buffer};
static const RtClass crypto_factory = {crypto_name, sizeof(RtObject), 1, {{&id_ICryptographicBufferStatics, crypto_methods}}, NULL};
static const RtClass reader_factory = {reader_name, sizeof(RtObject), 2,
    {{&id_IDataReaderFactory, reader_making}, {&id_IDataReaderStatics, reader_statics}}, NULL};
u32 rt_streams_activation(const u16 *name, u32 length, const RtId *id, void **out) {
    const RtClass *type = text_is(name, length, crypto_name) ? &crypto_factory
                        : text_is(name, length, reader_name) ? &reader_factory : NULL;
    if (!type) return 0x80040154u;
    if (!id) return RT_NOT_IMPLEMENTED;
    RtObject *o = rt_new(type);
    if (!o) return RT_MEMORY;
    u32 e = rt_query(&o->face[0], id, out);
    rt_release(&o->face[0]);
    return e;
}
