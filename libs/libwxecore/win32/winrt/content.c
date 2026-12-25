// SPDX-License-Identifier: MIT
#include "content.h"
#include "text.h"
#include "web_ids.h"
__declspec(dllimport) void Sleep(u32);
void *malloc(size_t);
void free(void *);
u8 SystemFunction036(void *, u32);
u32 WindowsDeleteString(void *);
#define CONTENT(f) ((RtContent *)(f)->owner)
enum { BODY_LIMIT = 256 << 20 };

static void lock(RtContent *c) {
    while (__atomic_exchange_n(&c->lock, 1, __ATOMIC_ACQUIRE)) Sleep(1);
}
static void unlock(RtContent *c) { __atomic_store_n(&c->lock, 0, __ATOMIC_RELEASE); }
static void content_drop(RtObject *o) {
    RtContent *c = (RtContent *)o;
    if (c->headers) rt_release(&c->headers->base.face[0]);
    rt_drop(c->stream);
    free(c->data);
    for (RtPart *p = c->parts, *next; p; p = next) {
        next = p->next;
        rt_drop(p->content);
        free(p);
    }
}

// ---- The body of form data
typedef struct { u8 *data; u32 length, room, error; } Bytes;
static void add(Bytes *b, const void *data, u32 n) {
    if (b->error || !n) return;
    if (n > BODY_LIMIT - b->length) {
        b->error = RT_MEMORY;
        return;
    }
    if (b->length + n > b->room) {
        u32 room = (b->length + n) * 2;
        u8 *more = malloc(room);
        if (!more) {
            b->error = RT_MEMORY;
            return;
        }
        if (b->length) __builtin_memcpy(more, b->data, b->length);
        free(b->data);
        b->data = more;
        b->room = room;
    }
    __builtin_memcpy(b->data + b->length, data, n);
    b->length += n;
}
static void add_text(Bytes *b, const char *s) {
    u32 n = 0;
    while (s[n]) ++n;
    add(b, s, n);
}
static u32 build_form(RtContent *c, RtAsync *a) {
    Bytes b = {0};
    for (RtPart *p = c->parts; p && !b.error; p = p->next) {
        u8 *data = NULL;
        char *lines = NULL;
        u32 n = 0;
        b.error = rt_content_send(p->content, a, &data, &n, &lines);
        add_text(&b, "--");
        add_text(&b, c->boundary);
        add_text(&b, "\r\n");
        if (lines) add_text(&b, lines);
        add_text(&b, "\r\n");
        add(&b, data, n);
        add_text(&b, "\r\n");
        free(data);
        free(lines);
    }
    add_text(&b, "--");
    add_text(&b, c->boundary);
    add_text(&b, "--\r\n");
    if (b.error) {
        free(b.data);
        return b.error;
    }
    c->data = b.data;
    c->length = b.length;
    return 0;
}
u32 rt_content_load(RtContent *c, RtAsync *a) {
    u32 e = 0;
    lock(c);
    if (!c->ready) {
        if (c->boundary[0]) e = build_form(c, a);
        else if (!c->stream) e = RT_CALL; // The stream was handed out.
        else {
            void *stream = c->stream;
            c->stream = NULL;
            e = rt_drain(stream, a, &c->data, &c->length);
            rt_drop(stream);
        }
        c->ready = !e;
    }
    unlock(c);
    return e;
}

// ---- Reading
static void clean(RtAsync *a) { rt_release(&((RtContent *)a->args[0])->base.face[0]); rt_drop(a->args[1]); }
static u32 begin(RtFace *f, RtResult kind, RtWork work, void *with, void **out) {
    if (!out) return RT_POINTER;
    *out = NULL;
    RtAsync *a = rt_async(kind, work);
    if (!a) return RT_MEMORY;
    rt_retain(f);
    rt_keep(with);
    a->args[0] = f->owner;
    a->args[1] = with;
    a->clean = clean;
    int block = !CONTENT(f)->ready || with;
    return rt_start(a, block, out);
}
static u32 load_work(RtAsync *a) {
    RtContent *c = a->args[0];
    u32 e = rt_content_load(c, a);
    a->number = c->length;
    return e;
}
static u32 buffer_work(RtAsync *a) {
    RtContent *c = a->args[0];
    u32 e = rt_content_load(c, a);
    if (e) return e;
    return rt_give((RtObject *)rt_buffer(c->data, c->length, c->length), &a->object);
}
static u32 stream_work(RtAsync *a) {
    RtContent *c = a->args[0];
    lock(c);
    if (!c->ready && c->stream) { // Not buffered: the body comes while it is read.
        a->object = c->stream;
        c->stream = NULL;
        unlock(c);
        return 0;
    }
    unlock(c);
    u32 e = rt_content_load(c, a);
    return e ? e : rt_memory_stream(c->data, c->length, &a->object);
}
static int has(const u16 *s, u32 n, const char *want) {
    for (u32 i = 0; i < n; ++i) {
        u32 k = 0;
        while (want[k] && i + k < n && (s[i + k] >= 'A' && s[i + k] <= 'Z' ? s[i + k] | 32 : s[i + k]) == (u8)want[k]) ++k;
        if (!want[k]) return 1;
    }
    return 0;
}
u32 rt_content_text(RtContent *c, void **out) {
    void *type;
    u32 n, e = rt_map_get(c->headers, "Content-Type", &type);
    *out = NULL;
    if (e) return e;
    const u16 *s = text_units(type, &n);
    const u8 *d = c->data;
    u32 at = 0, len = c->length, wide = has(s, n, "charset=utf-16") || has(s, n, "charset=\"utf-16");
    int latin = has(s, n, "charset=iso-8859-1") || has(s, n, "charset=\"iso-8859-1");
    WindowsDeleteString(type);
    int big = wide && len > 1 && d[0] == 0xfe && d[1] == 0xff;
    if (len > 1 && ((d[0] == 0xff && d[1] == 0xfe) || big)) wide = 1, at = 2;
    if (!wide && len > 2 && d[0] == 0xef && d[1] == 0xbb && d[2] == 0xbf) at = 3;
    if (!wide && !latin) return text_from_utf8((const char *)d + at, len - at, out);
    u32 count = wide ? (len - at) / 2 : len - at;
    u16 *units = malloc((size_t)count * 2 + 2);
    if (!units) return RT_MEMORY;
    for (u32 i = 0; i < count; ++i)
        units[i] = !wide ? d[at + i] : (u16)(big ? d[at + 2 * i] << 8 | d[at + 2 * i + 1] : d[at + 2 * i] | d[at + 2 * i + 1] << 8);
    e = text_new(units, count, out);
    free(units);
    return e;
}
static u32 text_work(RtAsync *a) {
    u32 e = rt_content_load(a->args[0], a);
    return e ? e : rt_content_text(a->args[0], &a->object);
}
static u32 write_work(RtAsync *a) {
    RtContent *c = a->args[0];
    void *op;
    u32 done = 0, e = rt_content_load(c, a);
    if (e) return e;
    RtBuffer *b = rt_buffer(c->data, c->length, c->length);
    if (!b) return RT_MEMORY;
    e = ((u32 (*)(void *, void *, void **))(*(void *const *const *)a->args[1])[6])(a->args[1], &b->base.face[0], &op);
    if (!e) {
        e = rt_wait(op, a, &done);
        rt_drop(op);
    }
    rt_release(&b->base.face[0]);
    a->number = done;
    return e;
}
static u32 get_headers(RtFace *f, void **out) {
    if (!out) return RT_POINTER;
    rt_keep(*out = &CONTENT(f)->headers->base.face[0]);
    return 0;
}
static u32 buffer_all(RtFace *f, void **out) { return begin(f, RT_COUNT, load_work, NULL, out); }
static u32 read_buffer(RtFace *f, void **out) { return begin(f, RT_BUFFER, buffer_work, NULL, out); }
static u32 read_stream(RtFace *f, void **out) { return begin(f, RT_STREAM, stream_work, NULL, out); }
static u32 read_text(RtFace *f, void **out) { return begin(f, RT_TEXT, text_work, NULL, out); }
static u32 write_to(RtFace *f, void *stream, void **out) {
    return stream ? begin(f, RT_COUNT, write_work, stream, out) : RT_POINTER;
}
static u32 compute(RtFace *f, uint64_t *length, u8 *known) {
    if (!length || !known) return RT_POINTER;
    *known = CONTENT(f)->ready != 0;
    *length = *known ? CONTENT(f)->length : 0;
    return 0;
}
static u32 content_close(RtFace *f) { return (void)f, 0; } // The last reference releases the body.
static u32 content_string(RtFace *f, void **out) {
    if (!out) return RT_POINTER;
    *out = NULL;
    return CONTENT(f)->ready ? rt_content_text(CONTENT(f), out) : 0;
}

// ---- Form data
static u32 form_add(RtFace *f, void *content, const char *name, const char *file) {
    RtContent *c = CONTENT(f);
    if (!content) return RT_POINTER;
    if (name) { // Content-Disposition of the part
        Bytes b = {0};
        add_text(&b, "form-data; name=\"");
        add_text(&b, name);
        if (file) {
            add_text(&b, "\"; filename=\"");
            add_text(&b, file);
        }
        add_text(&b, "\"");
        void *headers = NULL;
        if (!b.error) b.error = ((u32 (*)(void *, void **))(*(void *const *const *)content)[6])(content, &headers);
        RtMap *m = rt_map_of(headers, MAP_CONTENT);
        if (!b.error) b.error = m ? rt_map_put(m, "Content-Disposition", (char *)b.data, b.length) : RT_NOT_IMPLEMENTED;
        rt_drop(headers);
        free(b.data);
        if (b.error) return b.error;
    }
    RtPart *part = malloc(sizeof *part);
    if (!part) return RT_MEMORY;
    rt_keep(part->content = content);
    part->next = NULL;
    lock(c);
    RtPart **end = &c->parts;
    while (*end) end = &(*end)->next;
    int late = (int)c->ready;
    if (!late) *end = part;
    unlock(c);
    if (!late) return 0;
    rt_drop(content);
    free(part);
    return RT_CALL;
}
static u32 form_plain(RtFace *f, void *content) { return form_add(f, content, NULL, NULL); }
// A quote or a line break would end the field early.
static u32 field(void *text, char **out) {
    u32 n, e = text_to_utf8(text, out, &n);
    if (!e && !n) e = RT_INVALID;
    for (u32 i = 0; !e && i < n; ++i)
        if ((u8)(*out)[i] < 32 || (*out)[i] == '"' || (*out)[i] == 127) e = RT_INVALID;
    return e;
}
static u32 form_named(RtFace *f, void *content, void *name) {
    char *s = NULL;
    u32 e = field(name, &s);
    if (!e) e = form_add(f, content, s, NULL);
    free(s);
    return e;
}
static u32 form_file(RtFace *f, void *content, void *name, void *file) {
    char *s = NULL, *t = NULL;
    u32 e = field(name, &s);
    if (!e) e = field(file, &t);
    if (!e) e = form_add(f, content, s, t);
    free(s);
    free(t);
    return e;
}

// ---- Classes
#define P (void *)
static void *const content_methods[] = {RT_BASE, P get_headers, P buffer_all, P read_buffer, P read_stream, P read_text, P compute, P write_to};
static void *const closing[] = {RT_BASE, P content_close};
static void *const string[] = {RT_BASE, P content_string};
static void *const form_methods[] = {RT_BASE, P form_plain, P form_named, P form_file};
static const u16 text_name[] = L"Windows.Web.Http.HttpStringContent", buffer_name[] = L"Windows.Web.Http.HttpBufferContent",
    stream_name[] = L"Windows.Web.Http.HttpStreamContent", form_name[] = L"Windows.Web.Http.HttpMultipartFormDataContent";
#define BODY(name) {name, sizeof(RtContent), 3, \
    {{&id_IHttpContent, content_methods}, {&id_IClosable, closing}, {&id_IStringable, string}}, content_drop}
static const RtClass text_class = BODY(text_name), buffer_class = BODY(buffer_name), stream_class = BODY(stream_name);
static const RtClass form_class = {form_name, sizeof(RtContent), 4, {{&id_IHttpContent, content_methods}, {&id_IClosable, closing},
    {&id_IStringable, string}, {&id_IHttpMultipartFormDataContent, form_methods}}, content_drop};
static RtContent *make(const RtClass *type) {
    RtContent *c = (RtContent *)rt_new(type);
    if (c && !(c->headers = rt_map(MAP_CONTENT))) {
        rt_release(&c->base.face[0]);
        return NULL;
    }
    return c;
}
static RtContent *with_bytes(const RtClass *type, const void *data, u32 length) {
    RtContent *c = make(type);
    if (!c) return NULL;
    c->data = malloc(length ? length : 1);
    if (!c->data) {
        rt_release(&c->base.face[0]);
        return NULL;
    }
    if (length) __builtin_memcpy(c->data, data, length);
    c->length = length;
    c->ready = 1;
    return c;
}
RtContent *rt_content(const void *data, u32 length) { return with_bytes(&buffer_class, data, length); }
RtContent *rt_content_from_stream(void *stream) {
    RtContent *c = make(&stream_class);
    if (c) rt_keep(c->stream = stream);
    return c;
}
static u32 other_body(void *content, RtAsync *a, u8 **data, u32 *length) {
    void *op, *stream = NULL;
    u32 e = ((u32 (*)(void *, void **))(*(void *const *const *)content)[9])(content, &op);
    if (e) return e;
    e = rt_wait(op, a, &stream);
    rt_drop(op);
    if (!e) e = rt_drain(stream, a, data, length);
    rt_drop(stream);
    return e;
}
u32 rt_content_send(void *content, RtAsync *a, u8 **data, u32 *length, char **lines) {
    RtFace *f = content;
    *data = NULL;
    *length = 0;
    u32 e;
    if (f->methods == content_methods) {
        RtContent *c = CONTENT(f);
        e = rt_content_load(c, a);
        if (e) return e;
        if (!(*data = malloc(c->length + 1))) return RT_MEMORY;
        if (c->length) __builtin_memcpy(*data, c->data, c->length);
        *length = c->length;
    } else if ((e = other_body(content, a, data, length))) return e;
    if (!lines) return 0;
    void *headers;
    u32 n;
    e = ((u32 (*)(void *, void **))(*(void *const *const *)content)[6])(content, &headers);
    if (!e) {
        RtMap *m = rt_map_of(headers, MAP_CONTENT);
        e = m ? rt_map_wire(m, lines, &n) : RT_NOT_IMPLEMENTED;
        rt_drop(headers);
    }
    if (e) {
        free(*data);
        *data = NULL;
        *length = 0;
    }
    return e;
}

// ---- Factories
static u32 text_full(RtFace *f, void *text, u32 encoding, void *type, void **out) {
    (void)f;
    if (!out) return RT_POINTER;
    *out = NULL;
    if (encoding > 2) return RT_INVALID;
    u32 n, k;
    const u16 *s = text_units(text, &n);
    char *plain = NULL, *media = NULL;
    u8 *data = NULL;
    u32 e = 0;
    if (!encoding) {
        e = text_to_utf8(text, &plain, &n);
        data = (u8 *)plain;
    } else {
        if (n > BODY_LIMIT / 2 || !(data = malloc((size_t)n * 2 + 1))) return RT_MEMORY;
        for (u32 i = 0; i < n; ++i) {
            data[2 * i] = (u8)(encoding == 1 ? s[i] : s[i] >> 8);
            data[2 * i + 1] = (u8)(encoding == 1 ? s[i] >> 8 : s[i]);
        }
        n *= 2;
    }
    if (!e) e = text_to_utf8(type, &media, &k);
    RtContent *c = e ? NULL : with_bytes(&text_class, data, n);
    if (!e && !c) e = RT_MEMORY;
    static const char *const sets[] = {"; charset=UTF-8", "; charset=utf-16", "; charset=utf-16BE"};
    Bytes b = {0};
    if (!e) {
        add_text(&b, k ? media : "text/plain");
        add_text(&b, sets[encoding]);
        e = b.error ? b.error : rt_map_put(c->headers, "Content-Type", (char *)b.data, b.length);
    }
    free(b.data);
    free(media);
    free(data);
    if (e && c) rt_release(&c->base.face[0]);
    return e ? e : rt_give(&c->base, out);
}
static u32 text_plain(RtFace *f, void *text, void **out) { return text_full(f, text, 0, NULL, out); }
static u32 text_coded(RtFace *f, void *text, u32 encoding, void **out) { return text_full(f, text, encoding, NULL, out); }
static u32 buffer_part(RtFace *f, void *buffer, u32 at, u32 count, void **out) {
    (void)f;
    if (!buffer || !out) return RT_POINTER;
    *out = NULL;
    u8 *data;
    u32 n, e = rt_bytes(buffer, &data, &n);
    if (e) return e;
    if (at > n || count > n - at) return RT_BOUNDS;
    return rt_give((RtObject *)rt_content(data + at, count), out);
}
static u32 buffer_whole(RtFace *f, void *buffer, void **out) {
    u32 n;
    if (!buffer || !out) return RT_POINTER;
    u32 e = ((u32 (*)(void *, u32 *))(*(void *const *const *)buffer)[7])(buffer, &n);
    return e ? e : buffer_part(f, buffer, 0, n, out);
}
static u32 stream_whole(RtFace *f, void *stream, void **out) {
    (void)f;
    if (!stream || !out) return RT_POINTER;
    return rt_give((RtObject *)rt_content_from_stream(stream), out);
}
static u32 form_make(const char *boundary, u32 n, void **out) {
    *out = NULL;
    RtContent *c = make(&form_class);
    if (!c) return RT_MEMORY;
    __builtin_memcpy(c->boundary, boundary, n);
    c->boundary[n] = 0;
    Bytes b = {0};
    add_text(&b, "multipart/form-data; boundary=\"");
    add_text(&b, c->boundary);
    add_text(&b, "\"");
    u32 e = b.error ? b.error : rt_map_put(c->headers, "Content-Type", (char *)b.data, b.length);
    free(b.data);
    if (e) rt_release(&c->base.face[0]);
    return e ? e : rt_give(&c->base, out);
}
static u32 form_new(RtFace *f, void **out) {
    (void)f;
    u8 random[16];
    char text[32];
    if (!out) return RT_POINTER;
    *out = NULL;
    if (!SystemFunction036(random, sizeof random)) return 0x80004005u;
    for (u32 i = 0; i < 32; ++i) text[i] = "0123456789abcdef"[random[i / 2] >> (i & 1 ? 0 : 4) & 15];
    return form_make(text, 32, out);
}
static u32 form_with(RtFace *f, void *boundary, void **out) {
    (void)f;
    char *s;
    if (!out) return RT_POINTER;
    *out = NULL;
    u32 n, e = text_to_utf8(boundary, &s, &n);
    if (!e && (!n || n > 70 || s[n - 1] == ' ')) e = RT_INVALID;
    for (u32 i = 0; !e && i < n; ++i) { // The characters of RFC 2046
        u32 c = (u8)s[i];
        int good = (c >= '0' && c <= '9') || ((c | 32) >= 'a' && (c | 32) <= 'z');
        for (const char *p = "'()+_,-./:=? "; !good && *p; ++p) good = c == (u8)*p;
        if (!good) e = RT_INVALID;
    }
    if (!e) e = form_make(s, n, out);
    free(s);
    return e;
}
static const RtId factory_id = {0x35, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
static void *const text_making[] = {RT_BASE, P text_plain, P text_coded, P text_full};
static void *const buffer_making[] = {RT_BASE, P buffer_whole, P buffer_part};
static void *const stream_making[] = {RT_BASE, P stream_whole};
static void *const form_making[] = {RT_BASE, P form_with};
static void *const form_active[] = {RT_BASE, P form_new};
static const RtClass factories[] = {
    {text_name, sizeof(RtObject), 1, {{&id_IHttpStringContentFactory, text_making}}, NULL},
    {buffer_name, sizeof(RtObject), 1, {{&id_IHttpBufferContentFactory, buffer_making}}, NULL},
    {stream_name, sizeof(RtObject), 1, {{&id_IHttpStreamContentFactory, stream_making}}, NULL},
    {form_name, sizeof(RtObject), 2, {{&factory_id, form_active}, {&id_IHttpMultipartFormDataContentFactory, form_making}}, NULL},
};
u32 rt_content_activation(const u16 *name, u32 length, const RtId *id, void **out) {
    for (u32 i = 0; i < 4; ++i) {
        if (!text_is(name, length, factories[i].name)) continue;
        if (!id) return i == 3 ? form_new(NULL, out) : RT_NOT_IMPLEMENTED;
        RtObject *o = rt_new(&factories[i]);
        if (!o) return RT_MEMORY;
        u32 e = rt_query(&o->face[0], id, out);
        rt_release(&o->face[0]);
        return e;
    }
    return 0x80040154u;
}
