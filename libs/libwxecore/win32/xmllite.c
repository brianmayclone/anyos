// SPDX-License-Identifier: MIT
// XmlLite streams for PE32 and PE32+. Use the caller's COM stream, without opening files
// or resolving external resources.
#include "dispatcher.h"
#include "xml_parser.h"
void *__cdecl malloc(size_t);
void *__cdecl realloc(void *, size_t);
void __cdecl free(void *);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

enum : u32 {
    POINTER = 0x80004003, BAD_ARG = 0x80070057, NO_INTERFACE = 0x80004002,
    UNSUPPORTED = 0x80004001, NOMEM = 0x8007000e, WRITE_ERROR = 0x8003001d,
    BAD_STATE = 0xc00cef0b, BAD_ENCODING = 0xc00ce06e, BAD_DEPTH = 0xc00cee81
};
#define EXPORT(name, bytes) u32 WIN(name, bytes)
#define TRY(op) do { u32 status_ = (op); if (status_) return status_; } while (0)
typedef struct Stream Stream;
typedef struct {
    u32 (*query)(Stream *, const void *, void **);
    u32 (*add)(Stream *);
    u32 (*release)(Stream *);
    u32 (*read)(Stream *, void *, u32, u32 *);
    u32 (*write)(Stream *, const void *, u32, u32 *);
} StreamOps;
struct Stream { const StreamOps *ops; };
static const u32 unknown[] = {0, 0, 0xc0, 0x46000000};
static const u32 sequential[] = {0x0c733a30, 0x11ce2a1c, 0xaa00e5ad, 0x3d774400};
static const u32 writer_id[] = {0x7279fc88, 0x4095709d, 0xfe693db6, 0x30900d4b};

static int same(const void *p, const u32 *id) {
    for (unsigned j = 0; j < 16; ++j)
        if (((const u8 *)p)[j] != ((const u8 *)id)[j]) return 0;
    return 1;
}
static u32 get_stream(Stream *source, Stream **result) {
    *result = NULL;
    if (!source) return POINTER;
    u32 hr = source->ops->query(source, sequential, (void **)result);
    if (hr == NO_INTERFACE) {
        static const u32 stream_id[] = {12, 0, 0xc0, 0x46000000};
        hr = source->ops->query(source, stream_id, (void **)result);
    }
    return hr;
}
static u32 length(const u16 *s) {
    u32 n = 0;
    while (s && s[n]) ++n;
    return n;
}
static int encoding_name(const u16 *s, const char *name) {
    while (s && *s && *name) {
        u16 c = *s++;
        if (c >= 'a' && c <= 'z') c -= 32;
        if (c != *name++) return 0;
    }
    return s && !*s && !*name;
}
static u32 code_page(const u16 *s) {
    if (!s || encoding_name(s, "UTF-8") || encoding_name(s, "UTF8")) return 65001;
    if (encoding_name(s, "UTF-16") || encoding_name(s, "UTF-16LE")) return 1200;
    return 0;
}
typedef struct {
    void *const *table;
    u32 refs, encoding;
    Stream *stream;
} Output;
static u32 output_add(Output *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }
static u32 output_release(Output *o) {
    u32 refs = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        o->stream->ops->release(o->stream);
        free(o);
    }
    return refs;
}
static u32 output_query(Output *o, const void *iid, void **out) {
    if (!out || !iid) return POINTER;
    *out = NULL;
    if (!same(iid, unknown)) return NO_INTERFACE;
    *out = o;
    output_add(o);
    return 0;
}
static void *const output_methods[] = {output_query, output_add, output_release};

EXPORT(CreateXmlWriterOutputWithEncodingCodePage, 16) CreateXmlWriterOutputWithEncodingCodePage(Stream *source, void *allocator, u32 cp, Output **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (allocator) return UNSUPPORTED;
    if (cp != 65001 && cp != 1200) return BAD_ENCODING;
    Stream *stream;
    TRY(get_stream(source, &stream));
    Output *o = malloc(sizeof *o);
    if (!o) {
        stream->ops->release(stream);
        return NOMEM;
    }
    *o = (Output){output_methods, 1, cp, stream};
    *out = o;
    return 0;
}
EXPORT(CreateXmlWriterOutputWithEncodingName, 16) CreateXmlWriterOutputWithEncodingName(Stream *source, void *allocator, const u16 *name, Output **out) {
    return CreateXmlWriterOutputWithEncodingCodePage(source, allocator, code_page(name), out);
}

typedef struct {
    void *const *table;
    u32 refs, encoding, depth, used, error;
    int pending, started, root, ended, text;
    uintptr_t properties[6];
    Stream *stream;
    u16 *names[XML_DEPTH_LIMIT];
    u16 buffer[2048];
    u8 bytes[6144];
} Writer;
static u32 flush(Writer *w) {
    if (w->error || !w->used) return w->error;
    const void *bytes = w->buffer;
    u32 size = w->used * 2;
    if (w->encoding == 65001) {
        int n = WideCharToMultiByte(65001, 0, w->buffer, w->used, (char *)w->bytes, sizeof w->bytes, NULL, NULL);
        if (n <= 0) return w->error = BAD_ENCODING;
        bytes = w->bytes;
        size = n;
    }
    u32 done = 0;
    u32 status = w->stream->ops->write(w->stream, bytes, size, &done);
    if (status || done != size) return w->error = status ? status : WRITE_ERROR;
    w->used = 0;
    return 0;
}
static u32 writer_add(Writer *w) { return __atomic_add_fetch(&w->refs, 1, __ATOMIC_RELAXED); }
static u32 writer_release(Writer *w) {
    u32 refs = __atomic_sub_fetch(&w->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        flush(w);
        if (w->stream) w->stream->ops->release(w->stream);
        while (w->depth) free(w->names[--w->depth]);
        free(w);
    }
    return refs;
}
static u32 writer_query(Writer *w, const void *iid, void **out) {
    if (!iid || !out) return POINTER;
    *out = NULL;
    if (!same(iid, unknown) && !same(iid, writer_id)) return NO_INTERFACE;
    *out = w;
    writer_add(w);
    return 0;
}
static u32 set_output(Writer *w, Stream *object) {
    Stream *stream = NULL;
    u32 encoding = 65001;
    if (object && (const void *)object->ops == output_methods) {
        Output *output = (Output *)object;
        stream = output->stream;
        encoding = output->encoding;
        stream->ops->add(stream);
    } else if (object) {
        TRY(get_stream(object, &stream));
    }
    u32 status = flush(w);
    if (w->stream) w->stream->ops->release(w->stream);
    while (w->depth) free(w->names[--w->depth]);
    w->stream = stream;
    w->encoding = encoding;
    w->error = w->used = w->pending = w->ended = w->text = w->started = w->root = 0;
    return status;
}
static u32 writer_get(Writer *w, u32 key, uintptr_t *out) {
    if (!out) return POINTER;
    if (key >= 6) return BAD_ARG;
    *out = w->properties[key];
    return 0;
}
static u32 writer_set(Writer *w, u32 key, uintptr_t value) {
    if (key >= 6 || (key == 4 && value > 2)) return BAD_ARG;
    if (!key && value) return UNSUPPORTED;
    if (w->started) return BAD_STATE;
    w->properties[key] = value;
    return 0;
}

static u32 append(Writer *w, const u16 *s, u32 count) {
    if (!w->stream || w->ended || w->error) return w->error ? w->error : BAD_STATE;
    if (!s && count) return POINTER;
    if (!w->started) {
        w->started = 1;
        if (w->properties[2] && w->encoding == 1200) w->buffer[w->used++] = 0xfeff;
    }
    for (u32 j = 0; j < count; ++j) {
        if (w->used == 2048 || (w->used == 2047 && (s[j] & 0xfc00) == 0xd800))
            TRY(flush(w));
        w->buffer[w->used++] = s[j];
    }
    return 0;
}
static u32 put(Writer *w, const u16 *s) { return append(w, s, length(s)); }
static u32 escape(Writer *w, const u16 *s, u32 n, int attr) {
    if (!s && n) return POINTER;
    u32 start = 0;
    for (u32 i = 0; i < n; ++i) {
        const u16 *entity = s[i] == '&' ? L"&amp;" : s[i] == '<' ? L"&lt;" :
                            s[i] == '>' ? L"&gt;" : s[i] == '"' && attr ? L"&quot;" :
                            s[i] == 13 ? L"&#xD;" : s[i] == 10 && attr ? L"&#xA;" :
                            s[i] == 9 && attr ? L"&#x9;" : NULL;
        if (entity) {
            TRY(append(w, s + start, i - start));
            TRY(put(w, entity));
            start = i + 1;
        } else if ((s[i] < 32 && s[i] != 10 && s[i] != 9) || s[i] >= 0xfffe) return BAD_ARG;
    }
    return n ? append(w, s + start, n - start) : 0;
}
static u32 finish_open(Writer *w) {
    if (w->pending) {
        TRY(put(w, L">"));
        w->pending = 0;
    }
    return 0;
}
static int valid_name(const u16 *s) {
    if (!s || !xml_name_start(*s)) return 0;
    for (u32 j = 1; s[j]; ++j)
        if (!xml_name_char(s[j])) return 0;
    return 1;
}
static u32 indent(Writer *w, u32 depth) {
    if (w->properties[1] && !w->text && w->started) {
        TRY(put(w, L"\r\n"));
        while (depth--) TRY(put(w, L"  "));
    }
    return 0;
}
static u32 start_document(Writer *w, u32 standalone) {
    if (w->started || !w->stream) return BAD_STATE;
    if (standalone > 2) return BAD_ARG;
    if (w->properties[3]) return 0;
    TRY(put(w, L"<?xml version=\"1.0\" encoding=\""));
    TRY(put(w, w->encoding == 1200 ? L"utf-16\"" : L"utf-8\""));
    if (standalone) TRY(put(w, standalone == 1 ? L" standalone=\"yes\"" : L" standalone=\"no\""));
    return put(w, L"?>");
}
static u32 start_element(Writer *w, const u16 *prefix, const u16 *name, const u16 *uri) {
    if (w->depth >= XML_DEPTH_LIMIT) return BAD_DEPTH;
    if (w->root && !w->depth && w->properties[4] == 2) return BAD_STATE;
    if (!valid_name(name) || (prefix && *prefix && !valid_name(prefix))) return BAD_ARG;
    u32 p = length(prefix), n = length(name);
    if (p > 65535 || n > 65535) return BAD_ARG;
    TRY(finish_open(w));
    TRY(indent(w, w->depth));
    u16 *full = malloc((p + n + 2) * 2);
    if (!full) return NOMEM;
    if (p) {
        __builtin_memcpy(full, prefix, p * 2);
        full[p++] = ':';
    }
    __builtin_memcpy(full + p, name, (n + 1) * 2);
    w->names[w->depth++] = full;
    w->pending = w->root = 1;
    w->text = 0;
    TRY(put(w, L"<"));
    TRY(put(w, full));
    if (uri && *uri) {
        TRY(put(w, L" xmlns"));
        if (p) {
            TRY(put(w, L":"));
            TRY(put(w, prefix));
        }
        TRY(put(w, L"=\""));
        TRY(escape(w, uri, length(uri), 1));
        TRY(put(w, L"\""));
    }
    return 0;
}
static u32 attribute(Writer *w, const u16 *prefix, const u16 *name, const u16 *uri, const u16 *value) {
    if (!w->pending) return BAD_STATE;
    if (!valid_name(name) || (prefix && *prefix && !valid_name(prefix))) return BAD_ARG;
    // Explicit attribute namespaces require scoped prefix bindings.
    if (uri && *uri) return UNSUPPORTED;
    TRY(put(w, L" "));
    if (prefix && *prefix) {
        TRY(put(w, prefix));
        TRY(put(w, L":"));
    }
    TRY(put(w, name));
    TRY(put(w, L"=\""));
    TRY(escape(w, value, length(value), 1));
    return put(w, L"\"");
}
static u32 full_end(Writer *w) {
    if (!w->depth) return BAD_STATE;
    if (!w->pending) TRY(indent(w, w->depth - 1));
    TRY(finish_open(w));
    TRY(put(w, L"</"));
    TRY(put(w, w->names[w->depth - 1]));
    TRY(put(w, L">"));
    free(w->names[--w->depth]);
    w->text = 0;
    return 0;
}
static u32 end_element(Writer *w) {
    if (!w->pending) return full_end(w);
    TRY(put(w, w->properties[5] ? L"/>" : L" />"));
    free(w->names[--w->depth]);
    w->pending = 0;
    return 0;
}
static u32 end_document(Writer *w) {
    if (!w->stream || (!w->root && w->properties[4] == 2)) return BAD_STATE;
    while (w->depth) TRY(end_element(w));
    w->ended = 1;
    return 0;
}
static u32 chars(Writer *w, const u16 *s, u32 n) {
    TRY(finish_open(w));
    w->text = 1;
    return escape(w, s, n, 0);
}
static u32 text(Writer *w, const u16 *s) { return chars(w, s, length(s)); }
static u32 raw_chars(Writer *w, const u16 *s, u32 n) {
    TRY(finish_open(w));
    w->text = 1;
    return append(w, s, n);
}
static u32 raw(Writer *w, const u16 *s) { return raw_chars(w, s, length(s)); }
static u32 element(Writer *w, const u16 *prefix, const u16 *name, const u16 *uri, const u16 *value) {
    TRY(start_element(w, prefix, name, uri));
    if (value) TRY(text(w, value));
    return end_element(w);
}
// A method removes its own arguments, so their number counts for PE32.
static u32 unsupported1(Writer *w, uintptr_t a) { (void)w, (void)a; return UNSUPPORTED; }
static u32 unsupported2(Writer *w, uintptr_t a, uintptr_t b) { (void)w, (void)a, (void)b; return UNSUPPORTED; }
static u32 unsupported4(Writer *w, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t d) {
    (void)w, (void)a, (void)b, (void)c, (void)d;
    return UNSUPPORTED;
}
EXPORT(CreateXmlWriter, 12) CreateXmlWriter(const void *iid, Writer **out, void *allocator) {
    static void *const methods[] = {
        writer_query, writer_add, writer_release, set_output, writer_get, writer_set,
        unsupported2, attribute, unsupported1, unsupported1, chars, unsupported1, unsupported4,
        element, end_document, end_element, unsupported1, full_end, unsupported1, unsupported1,
        unsupported2, unsupported2, unsupported2, unsupported2, raw, raw_chars, start_document,
        start_element, text, unsupported2, text, flush
    };
    if (!out || !iid) return POINTER;
    *out = NULL;
    if (!same(iid, writer_id) && !same(iid, unknown)) return NO_INTERFACE;
    if (allocator) return UNSUPPORTED;
    Writer *w = malloc(sizeof *w);
    if (!w) return NOMEM;
    *w = (Writer){.table = methods, .refs = 1, .encoding = 65001, .properties = {0, 0, 1, 0, 2, 0}};
    *out = w;
    return 0;
}

// Present the bounded XML tree as a forward-only IXmlReader. A separate
// attribute cursor keeps Read() positioned on the owning element.
#include "xmllite_reader.h"
