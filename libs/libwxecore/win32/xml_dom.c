// SPDX-License-Identifier: MIT
// Microsoft.XMLDOM. Immutable preorder snapshots survive document reloads.
// Mutations publish new snapshots to the affected document's live views.
#include "automation.h"
#include "xml_edit.h"
#include "xml_address.h"

extern void *malloc(size_t);
extern void free(void *);
u32 __stdcall GetCurrentThreadId(void);
void __stdcall Sleep(u32);
uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const u32 *, u32, u32, uintptr_t);
int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
int __stdcall WriteFile(uintptr_t, const void *, u32, u32 *, void *);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
u32 __stdcall GetLastError(void);
u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
u32 __stdcall GetFileType(uintptr_t);
int __stdcall CloseHandle(uintptr_t);
int __stdcall CompareStringEx(const u16 *, u32, const u16 *, int, const u16 *, int, const void *, const void *, intptr_t);

enum {
    POINTER = 0x80004003u, INVALID = 0x80070057u, UNSUPPORTED = 0x80004001u,
    NO_INTERFACE = 0x80004002u, OOM = 0x8007000eu, WRONG_THREAD = 0x8001010eu,
    NO_MEMBER = 0x80020003u, BAD_TYPE = 0x80020005u,
    LIST = 10, MAP = 11, ERROR_INFO = 12, FACTORY = 13, SCHEMAS = 14, XSL_TEMPLATE = 15, XSL_PROCESSOR = 16
};

typedef int16_t Bool;
typedef struct Object Object;
typedef struct SchemaEntry {
    struct SchemaEntry *next;
    XmlSlice uri;
    XmlTree *tree;
} SchemaEntry;
struct Object {
    const void *const *vt;
    u32 refs, kind, thread, index;
    XmlTree *tree;
    Object *owner;
    Object *views, *next_view, **prev_view;
    int live_children;
    u32 next_child;
    XmlError *error;
    u32 ready, count, cursor;
    Bool preserve, validate, xsl_pattern;
    union {
        Object *schemas;
        Object *next_node;
        Object *singleton;
        SchemaEntry *entries;
        struct Processor *processor;
    };
    u16 *namespaces;
    u32 items[];
};
static const void *const document_vt[84], *const element_vt[52], *const attribute_vt[46],
                  *const node_vt[43], *const comment_vt[51], *const list_vt[12], *const map_vt[17],
                  *const error_vt[14], *const factory_vt[5], *const schema_vt[19],
                  *const xsl_template_vt[10], *const processor_vt[21];
static void destroy_processor(struct Processor *p);

// A zero thread ID identifies a free-threaded DOM and its views.
// Cross-document operations transfer entire view lists. Serialize those
// objects together so a source and destination cannot be locked in opposite
// orders. Reentrant calls reuse the outer guard. Ordinary DOMs retain their
// existing apartment checks and do not contend on this gate.
static u32 shared_owner;
static int lock_dom(const Object *o) {
    if (o->thread || o->kind == FACTORY)
        return 0;
    u32 tid = GetCurrentThreadId();
    for (;;) {
        u32 expected = 0;
        if (__atomic_compare_exchange_n(&shared_owner, &expected, tid, 0,
                                         __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
            return 1;
        if (expected == tid)
            return 0;
        Sleep(0);
    }
}
static void unlock_dom(int *locked) {
    if (*locked)
        __atomic_store_n(&shared_owner, 0, __ATOMIC_RELEASE);
}
#define DOM_LOCK(o) int dom_guard __attribute__((cleanup(unlock_dom))) = lock_dom(o)
#define DOM_ACCESS(o) DOM_LOCK(o); if ((o)->thread && (o)->thread != GetCurrentThreadId()) return WRONG_THREAD

static u32 __stdcall add_ref(Object *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }
// Only the document owns the bucket heads. Chains are weak and share no
// state between clones, even when their immutable XML trees are shared.
// Index collisions (including views of an older snapshot after reload)
// are resolved using both tree and index.
enum { NODE_BUCKETS = 256 };
static Object **node_bucket(Object *doc, u32 index) {
    return (Object **)(doc + 1) + index % NODE_BUCKETS;
}
static void link_node(Object *o) {
    if (o->kind >= XML_DOCUMENT)
        return;
    Object **head = node_bucket(o->owner, o->index);
    o->next_node = *head;
    *head = o;
}
static void unlink_node(Object *o) {
    if (o->kind >= XML_DOCUMENT)
        return;
    Object **link = node_bucket(o->owner, o->index);
    while (*link && *link != o)
        link = &(*link)->next_node;
    if (*link)
        *link = o->next_node;
}

// The owner is strongly held by its same-apartment node wrappers. The
// reverse links are weak so the document never retains a deleted node.
static void attach_view(Object *o, Object *doc) {
    o->owner = doc;
    add_ref(doc);
    o->next_view = doc->views;
    o->prev_view = &doc->views;
    if (doc->views)
        doc->views->prev_view = &o->next_view;
    doc->views = o;
    link_node(o);
}
static void detach_view(Object *o) {
    unlink_node(o);
    *o->prev_view = o->next_view;
    if (o->next_view)
        o->next_view->prev_view = o->prev_view;
}

static u32 __stdcall release(Object *o) {
    DOM_LOCK(o);
    u32 refs = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs && o->kind != FACTORY) {
        if (o->kind == SCHEMAS) {
            while (o->entries) {
                SchemaEntry *entry = o->entries;
                o->entries = entry->next;
                xml_release(entry->tree);
                free(entry);
            }
        } else if (o->kind == XSL_PROCESSOR)
            destroy_processor(o->processor);
        else if (o->kind == LIST && o->singleton)
            release(o->singleton);
        else if (o->kind == XML_DOCUMENT && o->schemas)
            release(o->schemas);
        SysFreeString(o->namespaces);
        xml_release(o->tree);
        if (o->owner) {
            detach_view(o);
            release(o->owner);
        }
        free(o);
    }
    return refs;
}
static int guid(const u8 *a, const u8 *b) {
    for (u32 i = 0; i < 16; ++i)
        if (a[i] != b[i])
            return 0;
    return 1;
}
static u32 __stdcall query(Object *o, const u8 *iid, void **out) {
    static const u8 unknown[16] = {[8] = 0xc0, [15] = 0x46};
    static const u8 factory[16] = {1, [8] = 0xc0, [15] = 0x46};
    static const u8 dispatch[16] = {0, 4, 2, [8] = 0xc0, [15] = 0x46};
    static const u8 parse_error[16] = {0x26,0xa4,0xfa,0x3e,0x2f,0x27,0xd2,0x11,
                                       0x83,0x6f,0,0,0xf8,0x7a,0x77,0x82};
    u8 msxml[16] = {0,0xbf,0x33,0x29,0x36,0x7b,0xd2,0x11,0xb2,0x0e,0,0xc0,0x4f,0x98,0x3e,0x60};
    if (!out)
        return POINTER;
    *out = NULL;
    if (!iid)
        return INVALID;
    int ok = guid(iid, unknown);
    if (o->kind == FACTORY)
        ok |= guid(iid, factory);
    else {
        ok |= guid(iid, dispatch);
        if (o->kind == ERROR_INFO)
            ok |= guid(iid, parse_error);
        else if (o->kind == SCHEMAS) {
            static const u8 collection[16] = {0xc8,0x84,0x39,0x37,0x45,0xb8,0x9b,0x44,
                                              0x91,0xe7,0x45,0xac,0x83,0x03,0x6a,0xde};
            static const u8 collection2[16] = {0xb0,0x08,0xea,0x50,0x1b,0xdd,0x64,0x46,
                                               0x9a,0x50,0xc2,0xf4,0x0f,0x4b,0xd7,0x9a};
            ok |= guid(iid, collection) || guid(iid, collection2);
        } else {
            msxml[0] = 0x80;
            if (o->kind <= XML_DOCUMENT)
                ok |= guid(iid, msxml);
            switch (o->kind) {
            case XML_DOCUMENT:
                msxml[0] = 0x96; // IXMLDOMDocument3
                ok |= guid(iid, msxml);
                msxml[0] = 0x95; // IXMLDOMDocument2
                ok |= guid(iid, msxml);
                msxml[0] = 0x81;
                break;
            case XSL_TEMPLATE: msxml[0] = 0x93; break;
            case XSL_PROCESSOR: msxml[0] = 0x92; break;
            case LIST: msxml[0] = 0x82; break;
            case MAP: msxml[0] = 0x83; break;
            case XML_COMMENT:
                msxml[0] = 0x84; // IXMLDOMCharacterData
                ok |= guid(iid, msxml);
                msxml[0] = 0x88; // IXMLDOMComment
                break;
            case XML_ATTRIBUTE: msxml[0] = 0x85; break;
            case XML_ELEMENT: msxml[0] = 0x86; break;
            }
            ok |= guid(iid, msxml);
        }
    }
    if (!ok)
        return NO_INTERFACE;
    *out = o;
    add_ref(o);
    return 0;
}

static Object *make(Object *source, u32 kind, u32 index, u32 capacity) {
    // Only documents and retained parse-error objects own diagnostics.
    // Avoid allocating an error line for every XML node and collection.
    int diagnostics = kind == XML_DOCUMENT || kind == ERROR_INFO;
    size_t slots = kind == XML_DOCUMENT ? NODE_BUCKETS : 0;
    Object *o = malloc(sizeof(*o) + (diagnostics ? sizeof(XmlError) + slots * sizeof(Object *)
                                                   : capacity * sizeof(u32)));
    if (!o)
        return NULL;
    *o = (Object){.refs = 1, .kind = kind, .index = index, .thread = GetCurrentThreadId()};
    if (diagnostics) {
        Object **buckets = (Object **)(o + 1);
        for (size_t i = 0; i < slots; ++i)
            buckets[i] = NULL;
        o->error = (XmlError *)(buckets + slots);
        *o->error = (XmlError){0};
    }
    switch (kind) {
    case XSL_TEMPLATE: o->vt = xsl_template_vt; o->thread = 0; break;
    case XSL_PROCESSOR: o->vt = processor_vt; break;
    case SCHEMAS: o->vt = schema_vt; o->thread = 0; o->validate = -1; break;
    case XML_DOCUMENT: o->vt = document_vt; break;
    case XML_ELEMENT: o->vt = element_vt; break;
    case XML_ATTRIBUTE: o->vt = attribute_vt; break;
    case XML_COMMENT: o->vt = comment_vt; break;
    case LIST: o->vt = list_vt; break;
    case MAP: o->vt = map_vt; break;
    case ERROR_INFO: o->vt = error_vt; break;
    default: o->vt = node_vt; break;
    }
    if (source) {
        o->thread = source->thread;
        attach_view(o, source->owner ? source->owner : source);
        o->tree = source->tree;
        if (o->tree)
            __atomic_add_fetch(&o->tree->refs, 1, __ATOMIC_RELAXED);
    }
    return o;
}
static Object xsl_factory = {.vt = factory_vt, .kind = FACTORY, .refs = 1};
u32 wxe_xsl_factory(const u8 *iid, void **out) {
    return query(&xsl_factory, iid, out);
}
static Object schema_factory = {.vt = factory_vt, .kind = FACTORY, .refs = 1};
u32 wxe_xml_schema_factory(const u8 *iid, void **out) {
    return query(&schema_factory, iid, out);
}
static Object legacy_factory = {.vt = factory_vt, .kind = FACTORY, .refs = 1};
static Object shared_factory = {.vt = factory_vt, .kind = FACTORY, .refs = 1};

static u32 __stdcall create(Object *factory, void *outer, const u8 *iid, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    if (outer)
        return 0x80040110; // CLASS_E_NOAGGREGATION
    u32 kind = factory == &schema_factory ? SCHEMAS :
               factory == &xsl_factory ? XSL_TEMPLATE : XML_DOCUMENT;
    Object *o = make(NULL, kind, 0, 0);
    if (!o)
        return OOM;
    o->xsl_pattern = factory == &legacy_factory;
    if (factory == &shared_factory)
        o->thread = 0;
    // Some early-bound clients request the coclass GUID at activation.
    // Keep QueryInterface restricted to the actual interface IDs.
    static const u8 cache60[16] = {7,0x6a,0xd9,0x88,0x92,0xf1,0xd4,0x11,
                                   0xa6,0x5f,0,0x40,0x96,0x32,0x51,0xe5};
    if (o->kind == SCHEMAS && iid && guid(iid, cache60)) {
        *out = o;
        return 0;
    }
    u32 hr = query(o, iid, out);
    release(o);
    return hr;
}
static u32 __stdcall lock_server(Object *factory, int lock) {
    // The WXE core is resident. Keep a separate count of explicit pins.
    if (lock) {
        __atomic_add_fetch(&factory->count, 1, __ATOMIC_RELAXED);
        return 0;
    }
    u32 count = __atomic_load_n(&factory->count, __ATOMIC_RELAXED);
    while (count && !__atomic_compare_exchange_n(&factory->count, &count, count - 1, 0,
                                                  __ATOMIC_RELAXED, __ATOMIC_RELAXED)) {}
    return count ? 0 : INVALID;
}
u32 wxe_xml_factory(const u8 *iid, void **out, int threaded, int legacy) {
    static Object factory = {.vt = factory_vt, .kind = FACTORY, .refs = 1};
    if (legacy)
        return query(&legacy_factory, iid, out);
    return query(threaded ? &shared_factory : &factory, iid, out);
}

static int sep(u16 c) { return c == '\\' || c == '/'; }
static int local_path(const u16 *s) {
    u32 n = SysStringLen(s);
    if (!n || n >= XML_ERROR_PATH_LIMIT || (SysStringByteLen(s) & 1) || (sep(s[0]) && sep(s[1])))
        return 0;
    for (u32 i = 0; i < n; ++i) {
        if (s[i] < 32)
            return 0;
        if (s[i] == ':' && !(i == 1 && (s[0] | 32) >= 'a' && (s[0] | 32) <= 'z' &&
                             sep(s[2]) && !sep(s[3])))
            return 0;
    }
    return 1;
}
static XmlTree *read_local(Object *o, const u16 *path) {
    if (!local_path(path)) {
        *o->error = (XmlError){.code = 0x80070005, .reason = L"Expected a local file path"};
        return NULL;
    }
    *o->error = (XmlError){.code = 0x80004005, .reason = L"Cannot read local XML file"};
    uintptr_t file = CreateFileW(path, 0x80000000, 1, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX)
        return NULL;
    XmlTree *tree = NULL;
    int64_t size;
    u8 *bytes = NULL;
    if (GetFileType(file) != 1 || !GetFileSizeEx(file, &size) || size <= 0 || size > XML_BYTE_LIMIT)
        goto done;
    bytes = malloc((u32)size);
    if (!bytes) {
        o->error->code = OOM;
        goto done;
    }
    for (u32 pos = 0; pos < (u32)size;) {
        u32 got, remaining = (u32)size - pos;
        if (!ReadFile(file, bytes + pos, remaining, &got, NULL) || !got || got > remaining)
            goto done;
        pos += got;
    }
    tree = xml_parse_file(bytes, (u32)size, o->preserve, o->error);
done:
    CloseHandle(file);
    free(bytes);
    return tree;
}
static u32 io_error(void) {
    u32 e = GetLastError();
    return e ? 0x80070000 | (e & 0xffff) : 0x80004005;
}

static u32 write_all(uintptr_t file, const u8 *bytes, u32 count) {
    while (count) {
        u32 done;
        if (!WriteFile(file, bytes, count, &done, NULL))
            return io_error();
        if (!done || done > count)
            return 0x8007001d; // ERROR_WRITE_FAULT
        bytes += done;
        count -= done;
    }
    return 0;
}

static u32 __stdcall save(Object *o, Variant dest) {
    DOM_ACCESS(o);
    if (dest.type != VT_BSTR)
        return dest.type == VT_UNKNOWN || dest.type == VT_DISPATCH ? UNSUPPORTED : INVALID;
    u16 room[XML_ADDRESS_LIMIT];
    const u16 *path = xml_path(dest.string, room);
    if (!local_path(path))
        return 0x80070005;
    if (!o->tree || !o->tree->root)
        return 0x80004005;

    // Stream the existing serialization. Avoid allocating a second copy of
    // an entire multi-megabyte document in the application's address space.
    enum { CHUNK = 32768 };
    enum XmlOutput encoding = xml_output_encoding(o->tree);
    XmlSlice xml = o->tree->nodes[0].raw;
    u8 *buf = malloc(3 * CHUNK);
    if (!buf)
        return OOM;
    uintptr_t file = CreateFileW(path, 0x40000000, 0, NULL, 2, 0, 0);
    u32 hr = 0;
    if (file == UINTPTR_MAX) {
        hr = io_error();
        goto done;
    }
    if (GetFileType(file) != 1)
        hr = 0x80070005;
    if (!hr && encoding != XML_OUT_UTF8) {
        u16 bom = encoding == XML_OUT_UTF16BE ? 0xfffe : 0xfeff;
        hr = write_all(file, (const u8 *)&bom, sizeof(bom));
    }
    while (!hr && xml.len) {
        u32 n = xml.len > CHUNK ? CHUNK : xml.len;
        if (encoding == XML_OUT_UTF8) {
            if (n < xml.len && (xml.p[n - 1] & 0xfc00) == 0xd800)
                --n;
            int bytes = WideCharToMultiByte(65001, 0, xml.p, n, (char *)buf, 3 * CHUNK, NULL, NULL);
            hr = bytes > 0 ? write_all(file, buf, bytes) : io_error();
        } else if (encoding == XML_OUT_UTF16BE) {
            for (u32 j = 0; j < n; ++j) {
                buf[2 * j] = xml.p[j] >> 8;
                buf[2 * j + 1] = xml.p[j];
            }
            hr = write_all(file, buf, 2 * n);
        } else {
            hr = write_all(file, (const u8 *)xml.p, 2 * n);
        }
        xml.p += n;
        xml.len -= n;
    }
    if (!CloseHandle(file) && !hr)
        hr = io_error();
done:
    free(buf);
    return hr;
}

static u32 xs_validate(Object *, XmlTree *);
// A source is a string of XML, the path of a file or bytes in memory.
enum { FROM_TEXT, FROM_FILE, FROM_BYTES };
static u32 reload(Object *o, const void *s, u32 size, int kind, Bool *ok) {
    if (!ok)
        return POINTER;
    *ok = 0;
    DOM_ACCESS(o);
    xml_release(o->tree);
    o->tree = NULL;
    *o->error = (XmlError){0};
    o->ready = 4;
    u16 room[XML_ADDRESS_LIMIT];
    if (kind == FROM_FILE) {
        s = xml_path(s, room);
        o->tree = read_local(o, s);
    }
    else if (kind == FROM_BYTES)
        o->tree = xml_parse_file(s, size, o->preserve, o->error);
    else if (SysStringByteLen(s) & 1)
        *o->error = (XmlError){.code = INVALID, .reason = L"Odd XML string byte length"};
    else
        o->tree = xml_parse(s, SysStringLen(s), o->preserve, o->error);
    if (!o->tree) {
        if (kind == FROM_FILE && local_path(s)) {
            u32 n = GetFullPathNameW(s, XML_ERROR_PATH_LIMIT, o->error->path, NULL);
            if (!n || n >= XML_ERROR_PATH_LIMIT)
                o->error->path[0] = 0;
        }
        return o->error->code == (u32)OOM ? (u32)OOM : 1;
    }
    if (o->validate && o->schemas) {
        u32 hr = xs_validate(o->schemas, o->tree);
        if (hr) {
            *o->error = (XmlError){.code = hr == 1 ? 0xc00ce014 : hr,
                                   .reason = L"XML schema validation failed"};
            xml_release(o->tree);
            o->tree = NULL;
            return hr;
        }
    }
    *ok = -1;
    return 0;
}
static u32 __stdcall load_xml(Object *o, const u16 *s, Bool *ok) { return reload(o, s, 0, FROM_TEXT, ok); }

// IStream and ISequentialStream begin alike.
typedef struct ByteStream {
    const struct {
        u32(__stdcall *query)(struct ByteStream *, const void *, void **);
        u32(__stdcall *retain)(struct ByteStream *);
        u32(__stdcall *release)(struct ByteStream *);
        u32(__stdcall *read)(struct ByteStream *, void *, u32, u32 *);
    } *vt;
} ByteStream;
static u32 load_stream(Object *o, ByteStream *source, Bool *ok) {
    static const u32 sequential[] = {0x0c733a30, 0x11ce2a1c, 0xaa00e5ad, 0x3d774400};
    static const u32 stream[] = {0x0000000c, 0, 0xc0, 0x46000000};
    ByteStream *in = NULL;
    if (!source || ((source->vt->query(source, sequential, (void **)&in) || !in) &&
                    (source->vt->query(source, stream, (void **)&in) || !in)))
        return INVALID;
    u8 *bytes = NULL;
    u32 size = 0, room = 0, hr = 0;
    for (;;) {
        if (size == room) {
            room = room ? room * 2 : 65536;
            u8 *more = size < XML_BYTE_LIMIT ? malloc(room) : NULL;
            if (!more) {
                hr = OOM;
                break;
            }
            for (u32 i = 0; i < size; ++i) more[i] = bytes[i];
            free(bytes);
            bytes = more;
        }
        u32 got = 0;
        hr = in->vt->read(in, bytes + size, room - size, &got);
        if (hr >> 31 || !got || got > room - size) break;
        size += got;
    }
    in->vt->release(in);
    if (!(hr >> 31)) hr = size <= XML_BYTE_LIMIT ? reload(o, bytes, size, FROM_BYTES, ok) : (u32)INVALID;
    free(bytes);
    return hr;
}
static u32 __stdcall load(Object *o, Variant source, Bool *ok) {
    if (!ok)
        return POINTER;
    *ok = 0;
    enum { BY_REFERENCE = 0x4000, VARIANT = 12, BYTES = VT_ARRAY | 17 };
    if (source.type == (BY_REFERENCE | VARIANT) && source.object) source = *(const Variant *)source.object;
    if (source.type == VT_BSTR) return reload(o, source.string, 0, FROM_FILE, ok);
    if (source.type == VT_UNKNOWN || source.type == VT_DISPATCH) return load_stream(o, source.object, ok);
    const SafeArray *a = source.type == BYTES ? source.object : NULL;
    if (!a || a->dims != 1 || a->width != 1 || !a->data || a->bounds[0].count > XML_BYTE_LIMIT) return INVALID;
    return reload(o, a->data, a->bounds[0].count, FROM_BYTES, ok);
}

static u32 return_text(u16 **out, const u16 *s) {
    if (!out)
        return POINTER;
    *out = SysAllocString(s ? s : L"");
    return *out ? 0 : OOM;
}
static u32 return_slice(u16 **out, XmlSlice s) {
    if (!out)
        return POINTER;
    *out = SysAllocStringLen(s.p, s.len);
    return *out ? 0 : OOM;
}
static u32 __stdcall parse_error(Object *o, Object **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    DOM_ACCESS(o);
    Object *snapshot = make(NULL, ERROR_INFO, 0, 0);
    if (!snapshot)
        return OOM;
    snapshot->thread = o->thread;
    *snapshot->error = *o->error;
    *out = snapshot;
    return 0;
}
static u32 __stdcall source_text(Object *o, u16 **out) {
    return return_text(out, o->error->source);
}
static int url_literal(u8 c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') ||
           c == ':' || c == '/' || c == '-' || c == '_' || c == '.' || c == '~';
}
static u32 __stdcall error_url(Object *o, u16 **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    const u16 *path = o->error->path;
    if (!path[0] || path[1] != ':' || !sep(path[2]))
        return return_text(out, L"");
    // Resolve against the working directory at load time. Escape path
    // components only when requested, without retaining a file handle.
    static const u16 prefix[] = L"file:///";
    static const u16 hex[] = L"0123456789ABCDEF";
    u8 bytes[3 * XML_ERROR_PATH_LIMIT];
    int count = WideCharToMultiByte(65001, 0, path, -1, (char *)bytes, sizeof(bytes), NULL, NULL);
    if (count < 2)
        return io_error();
    u32 units = 8;
    for (int i = 0; i < count - 1; ++i) {
        if (bytes[i] == '\\')
            bytes[i] = '/';
        units += url_literal(bytes[i]) ? 1 : 3;
    }
    u16 *p = *out = SysAllocStringLen(NULL, units);
    if (!p)
        return OOM;
    for (u32 j = 0; j < 8; ++j)
        *p++ = prefix[j];
    for (int i = 0; i < count - 1; ++i) {
        u8 c = bytes[i];
        if (url_literal(c))
            *p++ = c;
        else {
            *p++ = '%';
            *p++ = hex[c >> 4];
            *p++ = hex[c & 15];
        }
    }
    return 0;
}
static u32 __stdcall reason(Object *o, u16 **out) { return return_text(out, o->error->reason); }
#define GETTER(name, type, field)                              \
    static u32 __stdcall name(Object *o, type *out) {           \
        if (!out)                                               \
            return POINTER;                                     \
        DOM_ACCESS(o);                                           \
        *out = (field);                                         \
        return 0;                                               \
    }
GETTER(error_code, u32, o->error->code)
GETTER(line, u32, o->error->line)
GETTER(column, u32, o->error->column)
GETTER(file_pos, u32, o->error->offset)
GETTER(ready_state, u32, o->ready)
GETTER(disabled, Bool, 0)
GETTER(get_validate, Bool, o->validate)
GETTER(preserve, Bool, o->preserve)
GETTER(node_type, u32, o->kind)
GETTER(has_children, Bool, o->tree && o->tree->nodes[o->index].first ? -1 : 0)
GETTER(length, u32, o->count)
GETTER(type_info_count, u32, 0)
#undef GETTER
static u32 __stdcall put_disabled(Object *o, Bool value) {
    (void)o;
    return value ? UNSUPPORTED : 0;
}
static u32 __stdcall put_preserve(Object *o, Bool value) {
    DOM_ACCESS(o);
    o->preserve = value ? -1 : 0;
    return 0;
}

static u32 node(Object *o, u32 i, Object **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    if (!i)
        return 1;
    Object *doc = o->owner ? o->owner : o;
    for (Object *view = *node_bucket(doc, i); view; view = view->next_node) {
        if (view->tree == o->tree && view->index == i) {
            add_ref(view);
            *out = view;
            return 0;
        }
    }
    *out = make(o, o->tree->nodes[i].type, i, 0);
    return *out ? 0 : OOM;
}
static u32 __stdcall owner(Object *o, Object **out) {
    DOM_ACCESS(o);
    if (!out)
        return POINTER;
    *out = o->owner;
    if (!*out)
        return 1;
    add_ref(*out);
    return 0;
}
static u32 __stdcall parent(Object *o, Object **out) {
    DOM_ACCESS(o);
    if (!o->owner || o->kind == XML_ATTRIBUTE)
        return node(o, 0, out);
    u32 index = o->tree->nodes[o->index].parent;
    return !index && o->owner->tree == o->tree ? owner(o, out) : node(o, index, out);
}

// A detached node has an owner for subsequent operations but no parent.
// Importing copies the source, including its attributes, without unlinking it.
static u32 detached_copy(Object *doc, Object *source, Bool deep, Object **out) {
    Object *copy = make(NULL, source->kind, 1, 0);
    if (!copy)
        return OOM;
    copy->tree = xml_clone_subtree(source->tree, source->index, deep);
    if (!copy->tree) {
        release(copy);
        return OOM;
    }
    copy->thread = doc->thread;
    attach_view(copy, doc);
    *out = copy;
    return 0;
}

static u32 __stdcall import_node(Object *doc, Object *source, Bool deep, Object **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    if (!source || (source->vt != element_vt && source->vt != node_vt &&
                    source->vt != comment_vt && source->vt != attribute_vt))
        return INVALID;
    DOM_ACCESS(doc);
    if (source->thread != doc->thread)
        return WRONG_THREAD;
    return detached_copy(doc, source, deep, out);
}

static u32 __stdcall clone_node(Object *o, Bool deep, Object **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    DOM_ACCESS(o);
    if (o->kind != XML_DOCUMENT)
        return detached_copy(o->owner, o, deep, out);
    Object *copy = make(NULL, XML_DOCUMENT, 0, 0);
    if (!copy)
        return OOM;
    // The shared tree becomes private on either document's next edit.
    copy->thread = o->thread;
    copy->preserve = o->preserve;
    copy->xsl_pattern = o->xsl_pattern;
    if (o->namespaces && !(copy->namespaces = SysAllocString(o->namespaces))) {
        release(copy);
        return OOM;
    }
    if (deep && o->tree) {
        copy->ready = o->ready;
        copy->tree = o->tree;
        __atomic_add_fetch(&copy->tree->refs, 1, __ATOMIC_RELAXED);
    }
    *out = copy;
    return 0;
}

static Object *document(Object *o) { return o->owner ? o->owner : o; }

static int child_type(Object *o) {
    return o && (o->vt == element_vt || o->vt == node_vt || o->vt == comment_vt);
}

static void bind_node(Object *o, XmlTree *tree, u32 index) {
    __atomic_add_fetch(&tree->refs, 1, __ATOMIC_RELAXED);
    xml_release(o->tree);
    unlink_node(o);
    o->tree = tree;
    o->index = index;
    link_node(o);
    if (o->kind == MAP) {
        o->count = tree->nodes[index].attributes;
    } else if (o->live_children) {
        // Live lists may grow. Traverse sibling links instead of storing
        // indices in a fixed-size array reserved before an edit.
        o->count = o->next_child = 0;
        for (u32 j = tree->nodes[index].first; j; j = tree->nodes[j].next) {
            if (o->count == o->cursor)
                o->next_child = j;
            ++o->count;
        }
        if (o->cursor > o->count)
            o->cursor = o->count;
    }
}

// Commit after all allocations succeeded. Document clones may share the
// original snapshot, but their view lists and subsequent edits are separate.
// XPath results keep their query snapshot. childNodes and attributes are live.
static void splice_views(Object *doc, XmlTree *before, u32 at, XmlTree *after,
                         XmlTree *removed, u32 added) {
    u32 end = removed ? before->nodes[at].end : at;
    for (Object *v = doc->views; v; v = v->next_view) {
        if (v->tree != before || (!before && !v->live_children) ||
            (v->kind == LIST && !v->live_children))
            continue;
        u32 i = v->index;
        if (i >= at && i < end)
            bind_node(v, removed, 1 + i - at);
        else
            bind_node(v, after, i < at ? i : i - (end - at) + added);
    }
    if (doc->tree == before)
        bind_node(doc, after, 0);
}

static void graft_views(Object *src, XmlTree *part, Object *dest, XmlTree *tree, u32 at) {
    add_ref(src);
    Object *next;
    for (Object *v = src->views; v; v = next) {
        next = v->next_view;
        if (v->tree != part || (v->kind == LIST && !v->live_children))
            continue;
        if (dest != src) {
            detach_view(v);
            attach_view(v, dest);
            release(src);
        }
        bind_node(v, tree, at + v->index - 1);
    }
    release(src);
}

// Only views rebound by splice_views may observe an in-place change.
// Deep document clones and XPath snapshots retain the original tree.
static int exclusive_snapshot(Object *doc, XmlTree *tree) {
    if (!tree)
        return 0;
    u32 refs = doc->tree == tree;
    for (Object *v = doc->views; v; v = v->next_view)
        if (v->tree == tree && (v->kind != LIST || v->live_children))
            ++refs;
    return refs == __atomic_load_n(&tree->refs, __ATOMIC_RELAXED);
}

static u32 edit_child(Object *o, Object *fresh, Object *old, Object **out) {
    DOM_ACCESS(o);
    if (out)
        *out = NULL;
    if ((o->kind != XML_ELEMENT && o->kind != XML_DOCUMENT) ||
        (!fresh && !old) || (old && !child_type(old)) || (fresh && !child_type(fresh)))
        return INVALID;
    if ((old && o->thread != old->thread) ||
        (fresh && o->thread != fresh->thread))
        return WRONG_THREAD;
    // Inspect mutable node locations only after the threading model check.
    if ((old && (!old->tree || !old->index)) || (fresh && (!fresh->tree || !fresh->index)))
        return INVALID;
    Object *dest = document(o), *src = fresh ? document(fresh) : NULL;
    XmlTree *base = o->tree, *input = fresh ? fresh->tree : NULL;
    u32 at = old ? old->index : 0, first = fresh ? fresh->index : 0, target = o->index;
    if (old && (old->owner != dest || old->tree != base || base->nodes[at].parent != target))
        return INVALID;
    if (fresh && !o->index && fresh->kind != XML_ELEMENT &&
        fresh->kind != XML_PI && fresh->kind != XML_COMMENT)
        return INVALID;
    int same = input == base && src == dest;
    if (same && first <= o->index && o->index < input->nodes[first].end)
        return INVALID;
    if (same && (first == at || (!old && base->nodes[target].last == first)))
        goto success;

    XmlTree *source_after = NULL, *moving = NULL, *removed = NULL, *result = NULL;
    u32 hr = 0;
    // A clone has a sentinel parent but no document child chain. All other
    // nodes must first be unlinked, even when moving between two documents.
    if (input && (input->nodes[first].parent || input->nodes[0].first)) {
        source_after = xml_splice(input, input->nodes[first].parent, first, NULL, 0, 0, &hr);
        if (!source_after)
            goto done;
        moving = xml_clone_subtree(input, first, 1);
        if (!moving) {
            hr = OOM;
            goto done;
        }
        if (same) {
            if (first < target)
                target -= input->nodes[first].end - first;
            if (first < at)
                at -= input->nodes[first].end - first;
            base = source_after;
        }
    }
    u32 insertion = base ? base->nodes[target].end : 1;
    int exclusive = !old && !same && exclusive_snapshot(dest, base);
    result = xml_splice(base, target, at, input, first, exclusive, &hr);
    if (!result)
        goto done;
    if (old) {
        removed = xml_clone_subtree(base, at, 1);
        if (!removed) {
            hr = OOM;
            goto done;
        }
    } else {
        at = insertion;
    }
    u32 added = input ? input->nodes[first].end - first : 0;
    if (source_after)
        splice_views(src, input, first, source_after, moving, 0);
    splice_views(dest, base, at, result, removed, added);
    if (fresh)
        graft_views(src, moving ? moving : input, dest, result, at);
done:
    xml_release(source_after);
    xml_release(moving);
    xml_release(removed);
    xml_release(result);
    if (hr)
        return hr;
success:
    if (out) {
        *out = old ? old : fresh;
        add_ref(*out);
    }
    return 0;
}

static u32 __stdcall append_child(Object *o, Object *fresh, Object **out) {
    return edit_child(o, fresh, NULL, out);
}

static u32 __stdcall replace_child(Object *o, Object *fresh, Object *old, Object **out) {
    if (!old) {
        if (out)
            *out = NULL;
        return INVALID;
    }
    return edit_child(o, fresh, old, out);
}

static u32 __stdcall remove_child(Object *o, Object *old, Object **out) {
    return replace_child(o, NULL, old, out);
}

#define RELATED(name, field)                                                       \
    static u32 __stdcall name(Object *o, Object **out) {                             \
        DOM_ACCESS(o);                                                               \
        return node(o, o->tree ? o->tree->field : 0, out);                           \
    }
RELATED(document_element, root)
RELATED(first_child, nodes[o->index].first)
RELATED(last_child, nodes[o->index].last)
RELATED(next_sibling, nodes[o->index].next)
RELATED(previous_sibling, nodes[o->index].prev)
#undef RELATED

static u32 __stdcall node_name(Object *o, u16 **out) {
    DOM_ACCESS(o);
    switch (o->kind) {
    case XML_DOCUMENT: return return_text(out, L"#document");
    case XML_TEXT: return return_text(out, L"#text");
    case XML_COMMENT: return return_text(out, L"#comment");
    case XML_CDATA: return return_text(out, L"#cdata-section");
    default: return return_slice(out, o->tree->nodes[o->index].name);
    }
}
static u32 __stdcall raw_xml(Object *o, u16 **out) {
    DOM_ACCESS(o);
    return o->tree ? return_slice(out, o->tree->nodes[o->index].raw) : return_text(out, L"");
}
static u32 __stdcall text(Object *o, u16 **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    DOM_ACCESS(o);
    if (!o->tree)
        return return_text(out, L"");
    const XmlNode *nodes = o->tree->nodes, *n = nodes + o->index;
    if (o->kind != XML_ELEMENT && o->kind != XML_DOCUMENT)
        return return_slice(out, n->value);
    // Descendant text in document order. Attribute values and comments
    // are not part of an element's character data.
    u32 size = 0;
    for (u32 i = o->index + 1; i < n->end; ++i)
        if (nodes[i].type == XML_TEXT || nodes[i].type == XML_CDATA)
            size += nodes[i].value.len;
    u16 *p = SysAllocStringLen(NULL, size);
    if (!p)
        return OOM;
    *out = p;
    for (u32 i = o->index + 1; i < n->end; ++i)
        if (nodes[i].type == XML_TEXT || nodes[i].type == XML_CDATA)
            for (u32 j = 0; j < nodes[i].value.len; ++j)
                *p++ = nodes[i].value.p[j];
    return 0;
}
// Character data offsets are UTF-16 code units within the comment body.
// Access the current tree so retained views also work after a subtree move.
static u32 __stdcall character_length(Object *o, u32 *out) {
    if (!out)
        return POINTER;
    DOM_ACCESS(o);
    *out = o->tree->nodes[o->index].value.len;
    return 0;
}
static u32 __stdcall substring_data(Object *o, int offset, int count, u16 **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    DOM_ACCESS(o);
    XmlSlice value = o->tree->nodes[o->index].value;
    if (offset < 0 || count < 0 || (u32)offset > value.len)
        return INVALID;
    value.p += offset;
    value.len -= offset;
    if (value.len > (u32)count)
        value.len = count;
    return return_slice(out, value);
}
static u32 as_variant(const XmlNode *n, Variant *out) {
    if (!out)
        return POINTER;
    VariantInit(out);
    if (!n || n->type == XML_ELEMENT || n->type == XML_DOCUMENT) {
        out->type = VT_NULL;
        return 1;
    }
    u32 hr = return_slice(&out->string, n->value);
    if (!hr)
        out->type = VT_BSTR;
    return hr;
}
static u32 __stdcall node_value(Object *o, Variant *out) {
    DOM_ACCESS(o);
    return as_variant(o->tree ? o->tree->nodes + o->index : NULL, out);
}

// Early-bound clients also pass plain NUL-terminated UTF-16 names here.
// XML names cannot contain NUL. Compare against the parsed name without
// reading a BSTR length prefix from memory preceding the caller's string.
static u32 named_attribute(const XmlNode *nodes, u32 element, const u16 *key) {
    if (!key || !*key)
        return 0;
    for (u32 i = 1; i <= nodes[element].attributes; ++i) {
        XmlSlice name = nodes[element + i].name;
        u32 n = 0;
        while (n < name.len && name.p[n] == key[n])
            ++n;
        if (n == name.len && !key[n])
            return element + i;
    }
    return 0;
}
static u32 __stdcall get_attribute(Object *o, const u16 *key, Variant *out) {
    DOM_ACCESS(o);
    const XmlNode *nodes = o->tree->nodes;
    u32 i = named_attribute(nodes, o->index, key);
    return as_variant(i ? nodes + i : NULL, out);
}
static u32 __stdcall attribute_node(Object *o, const u16 *key, Object **out) {
    DOM_ACCESS(o);
    u32 i = named_attribute(o->tree->nodes, o->index, key);
    return node(o, i, out);
}

static u32 __stdcall item(Object *o, u32 i, Object **out) {
    DOM_ACCESS(o);
    if (o->kind == LIST && o->singleton) {
        if (!out)
            return POINTER;
        *out = i ? NULL : o->singleton;
        if (i)
            return 1;
        add_ref(*out);
        return 0;
    }
    if (o->live_children && i < o->count) {
        u32 j = o->tree->nodes[o->index].first;
        while (i--)
            j = o->tree->nodes[j].next;
        return node(o, j, out);
    }
    if (o->kind == MAP)
        return node(o, i < o->count ? o->index + 1 + i : 0, out);
    return node(o, i < o->count ? o->items[i] : 0, out);
}
static u32 __stdcall next(Object *o, Object **out) {
    DOM_ACCESS(o);
    u32 hr = o->live_children ? node(o, o->next_child, out) : item(o, o->cursor, out);
    if (!hr) {
        ++o->cursor;
        if (o->live_children)
            o->next_child = o->tree->nodes[o->next_child].next;
    }
    return hr;
}
static u32 __stdcall reset(Object *o) {
    DOM_ACCESS(o);
    o->cursor = 0;
    if (o->live_children && o->tree)
        o->next_child = o->tree->nodes[o->index].first;
    return 0;
}
static u32 __stdcall children(Object *o, Object **out) {
    if (!out)
        return POINTER;
    DOM_ACCESS(o);
    const XmlNode *nodes = o->tree ? o->tree->nodes : NULL;
    u32 first = nodes ? nodes[o->index].first : 0;
    Object *list = *out = make(o, LIST, o->index, 0);
    if (!list)
        return OOM;
    list->live_children = 1;
    list->next_child = first;
    for (u32 i = first; i; i = nodes[i].next)
        ++list->count;
    return 0;
}
static u32 __stdcall attributes(Object *o, Object **out) {
    DOM_ACCESS(o);
    if (!out)
        return POINTER;
    *out = NULL;
    if (o->kind != XML_ELEMENT)
        return 1;
    Object *map = *out = make(o, MAP, o->index, 0);
    if (!map)
        return OOM;
    map->count = o->tree->nodes[o->index].attributes;
    return 0;
}

// Values and attributes. An edit makes a new tree, which all live views of the
// document then show. Their positions change from `at` on.
static void publish_edit(Object *doc, XmlTree *before, XmlTree *after, u32 at, int by) {
    __atomic_add_fetch(&before->refs, 1, __ATOMIC_RELAXED);
    XmlTree *gone = NULL;
    for (Object *v = doc->views; v; v = v->next_view) {
        if (v->tree != before || (v->kind == LIST && !v->live_children))
            continue;
        if (by < 0 && v->index == at) {
            // A removed attribute lives on without an element.
            if (!gone)
                gone = xml_clone_subtree(before, at, 1);
            if (gone)
                bind_node(v, gone, 1);
            continue;
        }
        bind_node(v, after, v->index >= at ? v->index + by : v->index);
    }
    if (doc->tree == before)
        bind_node(doc, after, 0);
    xml_release(gone);
    xml_release(before);
    xml_release(after);
}

static XmlSlice name_slice(const u16 *s) {
    XmlSlice name = {s, 0};
    while (s && s[name.len])
        ++name.len;
    return name;
}

static u32 write_attribute(Object *o, u32 element, XmlSlice name, XmlSlice value, u32 *at) {
    u32 hr = 0;
    const int added = !xml_find_attribute(o->tree, element, name);
    XmlTree *tree = xml_set_attribute(o->tree, element, name, value, at, &hr);
    if (tree)
        publish_edit(document(o), o->tree, tree, added ? *at : UINT32_MAX, 1);
    return hr;
}

static u32 write_value(Object *o, XmlSlice value) {
    if (!o->tree || (o->kind != XML_ATTRIBUTE && o->kind != XML_TEXT && o->kind != XML_CDATA && o->kind != XML_COMMENT))
        return INVALID;
    const XmlNode *n = o->tree->nodes + o->index;
    u32 hr = 0, at;
    if (o->kind == XML_ATTRIBUTE && n->parent)
        return write_attribute(o, n->parent, n->name, value, &at);
    XmlTree *fresh = xml_new_node(o->kind, n->name, value, &hr), *tree = fresh;
    if (!fresh)
        return hr;
    if (n->parent || o->tree->nodes[0].first) {
        tree = xml_splice(o->tree, n->parent, o->index, fresh, 1, 0, &hr);
        xml_release(fresh);
        if (!tree)
            return hr;
    }
    publish_edit(document(o), o->tree, tree, UINT32_MAX, 0);
    return 0;
}

// Any value that has a text form. The result belongs to the caller.
static u32 value_text(const Variant *v, u16 **out) {
    Variant text;
    VariantInit(&text);
    const u32 hr = v->type == VT_NULL || v->type == VT_EMPTY ? BAD_TYPE : VariantChangeType(&text, v, 0, VT_BSTR);
    *out = hr ? NULL : text.string;
    return hr;
}

static u32 __stdcall put_node_value(Object *o, Variant v) {
    DOM_ACCESS(o);
    u16 *text;
    u32 hr = value_text(&v, &text);
    if (!hr)
        hr = write_value(o, (XmlSlice){text, SysStringLen(text)});
    SysFreeString(text);
    return hr;
}

static u32 detached(Object *doc, u32 type, XmlSlice name, XmlSlice value, Object **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    u32 hr = 0;
    XmlTree *tree = xml_new_node(type, name, value, &hr);
    if (!tree)
        return hr;
    Object *o = make(NULL, type, 1, 0);
    if (!o) {
        xml_release(tree);
        return OOM;
    }
    o->tree = tree;
    o->thread = doc->thread;
    attach_view(o, doc);
    *out = o;
    return 0;
}
static u32 __stdcall create_element(Object *o, const u16 *name, Object **out) {
    DOM_ACCESS(o);
    return detached(o, XML_ELEMENT, name_slice(name), (XmlSlice){0}, out);
}
static u32 __stdcall create_attribute(Object *o, const u16 *name, Object **out) {
    DOM_ACCESS(o);
    return detached(o, XML_ATTRIBUTE, name_slice(name), (XmlSlice){0}, out);
}
static u32 __stdcall create_text(Object *o, const u16 *text, Object **out) {
    DOM_ACCESS(o);
    return detached(o, XML_TEXT, (XmlSlice){0}, name_slice(text), out);
}
static u32 __stdcall create_comment(Object *o, const u16 *text, Object **out) {
    DOM_ACCESS(o);
    return detached(o, XML_COMMENT, (XmlSlice){0}, name_slice(text), out);
}
static u32 __stdcall create_cdata(Object *o, const u16 *text, Object **out) {
    DOM_ACCESS(o);
    return detached(o, XML_CDATA, (XmlSlice){0}, name_slice(text), out);
}

// The text of an element replaces everything it contains.
static u32 __stdcall put_text(Object *o, const u16 *s) {
    DOM_ACCESS(o);
    if (o->kind != XML_ELEMENT)
        return write_value(o, name_slice(s));
    Object *fresh = NULL, *child;
    u32 hr = s && *s ? detached(document(o), XML_TEXT, (XmlSlice){0}, name_slice(s), &fresh) : 0;
    while (!hr && o->tree->nodes[o->index].first) {
        hr = node(o, o->tree->nodes[o->index].first, &child);
        if (!hr) {
            hr = edit_child(o, NULL, child, NULL);
            release(child);
        }
    }
    if (fresh) {
        if (!hr)
            hr = edit_child(o, fresh, NULL, NULL);
        release(fresh);
    }
    return hr;
}

static u32 __stdcall set_attribute(Object *o, const u16 *name, Variant v) {
    DOM_ACCESS(o);
    u16 *text;
    u32 at, hr = value_text(&v, &text);
    if (!hr)
        hr = write_attribute(o, o->index, name_slice(name), (XmlSlice){text, SysStringLen(text)}, &at);
    SysFreeString(text);
    return hr;
}

// Of an element or of its map. The new node takes the place of an attribute
// with the same name.
static u32 __stdcall set_attribute_node(Object *o, Object *fresh, Object **out) {
    DOM_ACCESS(o);
    if (out)
        *out = NULL;
    if (!fresh || fresh->vt != attribute_vt)
        return INVALID;
    if (fresh->thread != o->thread)
        return WRONG_THREAD;
    const XmlNode *n = fresh->tree->nodes + fresh->index;
    if (n->parent && (fresh->tree != o->tree || n->parent != o->index))
        return INVALID; // It belongs to another element.
    if (!n->parent) {
        u32 at, hr = write_attribute(o, o->index, n->name, n->value, &at);
        if (hr)
            return hr;
        Object *doc = document(o), *previous = fresh->owner;
        if (previous != doc) {
            detach_view(fresh);
            attach_view(fresh, doc);
            release(previous);
        }
        bind_node(fresh, o->tree, at);
    }
    if (out) {
        *out = fresh;
        add_ref(fresh);
    }
    return 0;
}

static u32 __stdcall remove_named(Object *o, const u16 *name, Object **out) {
    DOM_ACCESS(o);
    if (out)
        *out = NULL;
    const u32 at = xml_find_attribute(o->tree, o->index, name_slice(name));
    u32 hr = at ? 0 : 1;
    if (at && out)
        hr = node(o, at, out);
    if (hr)
        return hr;
    XmlTree *tree = xml_remove_attribute(o->tree, at, &hr);
    if (tree)
        publish_edit(document(o), o->tree, tree, at, -1);
    else if (out) {
        release(*out);
        *out = NULL;
    }
    return hr;
}
static u32 __stdcall remove_attribute(Object *o, const u16 *name) { return remove_named(o, name, NULL); }

// A small, explicit XPath subset for local configuration data. Match
// backwards along each candidate's parent chain so one preorder traversal
// suffices, even with repeated names.
// Parse the expression once per query, not for each candidate node.
// The pool bounds both the size of the tree and evaluator recursion.
enum { PRED_ATOM, PRED_OR, PRED_AND, PRED_NOT, PRED_LOCAL_NAME, PRED_COMPARE, MAX_PREDS = 64 };
// An attribute or a literal, optionally narrowed by substring().
typedef struct {
    XmlSlice name, uri, literal;
    u32 start, count; // One-based characters, zero start for the whole value
} PathString;
typedef struct Predicate {
    u32 op;
    int unequal, order;
    u32 flags;
    PathString a, b;
    XmlSlice attr, attr_uri, value, from, to;
    struct Predicate *left, *right;
} Predicate;
typedef struct {
    u32 kind;
    XmlSlice name, uri;
    Predicate *test;
    int literal;
} Step;
// One path of a union: its steps, where it starts and whether it began with //.
typedef struct {
    u32 first, count, root;
    int deep;
} Branch;
// Every branch consumes at least one step. WiX themes query more than
// sixteen control types in one union of single-step paths.
enum { QUERY_STEPS = 32 };
typedef struct {
    Step steps[QUERY_STEPS];
    Branch branches[QUERY_STEPS];
    Predicate *pool;
    const u16 *bindings;
    u32 used;
    int oom;
} Query;
static XmlSlice path_name(const u16 **cursor) {
    const u16 *s = *cursor;
    if (xml_name_start(*s))
        while (xml_name_char(**cursor))
            ++*cursor;
    return (XmlSlice){s, *cursor - s};
}
static void path_spaces(const u16 **s) {
    while (**s == ' ' || **s == '\r' || **s == '\n' || **s == '\t')
        ++*s;
}
static int path_token(const u16 **s, u16 token) {
    path_spaces(s);
    if (**s != token)
        return 0;
    ++*s;
    path_spaces(s);
    return 1;
}
static int path_literal(const u16 **cursor, XmlSlice *value) {
    const u16 *s = *cursor;
    u16 quote = *s;
    if (quote != '\'' && quote != '"')
        return 0;
    value->p = ++s;
    while (*s && *s != quote)
        ++s;
    if (!*s)
        return 0;
    value->len = s - value->p;
    *cursor = s + 1;
    return 1;
}
// XPath prefixes belong to the query document. Source elements can use a
// different prefix or a default namespace, including nested redeclarations.
static int split_name(XmlSlice *local, XmlSlice *prefix) {
    *prefix = (XmlSlice){0};
    u32 split = 0;
    for (u32 i = 0; i < local->len; ++i) {
        if (local->p[i] != ':')
            continue;
        if (!i || split || i + 1 == local->len || !xml_name_start(local->p[i + 1]))
            return 0;
        split = i;
    }
    if (split) {
        *prefix = (XmlSlice){local->p, split};
        local->p += split + 1;
        local->len -= split + 1;
    }
    return 1;
}
static int declarations(const u16 *text, XmlSlice wanted, XmlSlice *uri) {
    if (!text)
        return !wanted.len;
    const u16 *s = text;
    path_spaces(&s);
    while (*s) {
        XmlSlice name = path_name(&s), prefix, value;
        if (!split_name(&name, &prefix))
            return 0;
        if (!prefix.len) {
            if (!xml_equal(name, (XmlSlice){L"xmlns", 5}))
                return 0;
            name.len = 0;
        } else if (!xml_equal(prefix, (XmlSlice){L"xmlns", 5}))
            return 0;
        if (!path_token(&s, '=') || !path_literal(&s, &value) || (name.len && !value.len))
            return 0;
        if (wanted.len && xml_equal(name, wanted))
            *uri = value;
        const u16 *end = s;
        path_spaces(&s);
        if (*s && s == end)
            return 0;
    }
    return s == text + SysStringLen(text) && (!wanted.len || uri->len);
}
static int expand_name(XmlSlice *name, XmlSlice *uri, const u16 *bindings) {
    XmlSlice prefix;
    if (!split_name(name, &prefix))
        return 0;
    if (xml_equal(prefix, (XmlSlice){L"xml",3})) {
        *uri = (XmlSlice){L"http://www.w3.org/XML/1998/namespace",36};
        return 1;
    }
    return !prefix.len || declarations(bindings, prefix, uri);
}
static int namespace_matches(const XmlNode *nodes, u32 i, XmlSlice prefix, XmlSlice uri) {
    if (xml_equal(prefix, (XmlSlice){L"xml",3}))
        return xml_equal(uri, (XmlSlice){L"http://www.w3.org/XML/1998/namespace",36});
    if (nodes[i].type == XML_ATTRIBUTE) {
        if (!prefix.len)
            return !uri.len;
        i = nodes[i].parent;
    }
    for (; i; i = nodes[i].parent) {
        for (u32 k = 1; k <= nodes[i].attributes; ++k) {
            XmlSlice key = nodes[i+k].name;
            if (key.len < 5 || !xml_equal((XmlSlice){key.p,5}, (XmlSlice){L"xmlns",5}))
                continue;
            if ((!prefix.len && key.len == 5) ||
                (prefix.len && key.len > 6 && key.p[5] == ':' &&
                 xml_equal((XmlSlice){key.p+6,key.len-6}, prefix)))
                return xml_equal(nodes[i+k].value, uri);
        }
    }
    return !prefix.len && !uri.len;
}
static int expanded_equal(const XmlNode *nodes, u32 i, XmlSlice name, XmlSlice uri) {
    XmlSlice local = nodes[i].name, prefix;
    if (!split_name(&local, &prefix) || !xml_equal(local, name))
        return 0;
    return namespace_matches(nodes, i, prefix, uri);
}
static u32 path_char(XmlSlice *s) {
    u32 ch = *s->p++;
    --s->len;
    if (ch >= 0xd800 && ch <= 0xdbff && s->len && (*s->p & 0xfc00) == 0xdc00) {
        ch = 0x10000 + ((ch - 0xd800) << 10) + (*s->p++ - 0xdc00);
        --s->len;
    }
    return ch;
}
// XPath translate() uses the first occurrence of each source character.
// A shorter replacement string deletes characters with no counterpart.
static int translated_equal(XmlSlice input, const Predicate *step) {
    XmlSlice expected = step->value;
    while (input.len) {
        u32 ch = path_char(&input);
        XmlSlice from = step->from, to = step->to;
        while (from.len) {
            u32 src = path_char(&from), dst = to.len ? path_char(&to) : 0;
            if (src == ch) {
                ch = dst;
                break;
            }
        }
        if (ch && (!expected.len || path_char(&expected) != ch))
            return 0;
    }
    return !expected.len;
}
static Predicate *new_predicate(Query *q, u32 op) {
    if (q->used == MAX_PREDS)
        return NULL;
    if (!q->pool) {
        q->pool = malloc(MAX_PREDS * sizeof(Predicate));
        if (!q->pool) {
            q->oom = 1;
            return NULL;
        }
    }
    Predicate *p = &q->pool[q->used++];
    *p = (Predicate){.op = op};
    return p;
}

static int path_number(const u16 **cursor, int *out) {
    const u16 *s = *cursor;
    int negative = *s == '-', n = 0;
    s += negative;
    if (*s < '0' || *s > '9')
        return 0;
    while (*s >= '0' && *s <= '9') {
        if (n > 99999)
            return 0;
        n = 10 * n + (*s++ - '0');
    }
    *out = negative ? -n : n;
    *cursor = s;
    return 1;
}
static int path_string(Query *q, const u16 **cursor, PathString *out, int nested) {
    path_spaces(cursor);
    if (path_literal(cursor, &out->literal))
        return 1;
    if (**cursor == '@') {
        ++*cursor;
        out->name = path_name(cursor);
        return out->name.len && expand_name(&out->name, &out->uri, q->bindings);
    }
    XmlSlice fn = path_name(cursor);
    int start, count = INT32_MAX;
    if (nested || !xml_equal(fn, (XmlSlice){L"substring", 9}) || !path_token(cursor, '(') ||
        !path_string(q, cursor, out, 1) || !path_token(cursor, ',') || !path_number(cursor, &start) ||
        (path_token(cursor, ',') && !path_number(cursor, &count)) || !path_token(cursor, ')'))
        return 0;
    // Positions before the first character still use up the length.
    if (start < 1) {
        if (count != INT32_MAX)
            count += start - 1;
        start = 1;
    }
    out->start = start;
    out->count = count < 0 ? 0 : count;
    return 1;
}
// ms:string-compare(a, b [, language [, options]]) = -1, 0 or 1. The
// languages are those of CompareStringEx, option i ignores case.
static Predicate *path_compare(Query *q, const u16 **cursor) {
    Predicate *p = new_predicate(q, PRED_COMPARE);
    if (!p || !path_token(cursor, '(') || !path_string(q, cursor, &p->a, 0) ||
        !path_token(cursor, ',') || !path_string(q, cursor, &p->b, 0))
        return NULL;
    XmlSlice language = {0}, options = {0};
    if (path_token(cursor, ',') &&
        (!path_literal(cursor, &language) || (path_token(cursor, ',') && !path_literal(cursor, &options))))
        return NULL;
    if ((language.len && !xml_equal(language, (XmlSlice){L"en-US", 5})) || !path_token(cursor, ')'))
        return NULL;
    for (u32 i = 0; i < options.len; ++i) {
        if (options.p[i] != 'i')
            return NULL;
        p->flags = 1; // NORM_IGNORECASE
    }
    if (**cursor == '!' && (*cursor)[1] == '=') {
        p->unequal = 1;
        ++*cursor;
    }
    return path_token(cursor, '=') && path_number(cursor, &p->order) ? p : NULL;
}

static int compares(XmlSlice fn, const u16 *bindings) {
    XmlSlice uri = {0};
    return fn.len && expand_name(&fn, &uri, bindings) && xml_equal(fn, (XmlSlice){L"string-compare", 14}) &&
           xml_equal(uri, (XmlSlice){L"urn:schemas-microsoft-com:xslt", 30});
}

// Attribute existence, string equality and translate() comparisons,
// with XPath precedence (and binds more tightly than or).
static Predicate *path_predicate(Query *q, const u16 **cursor, u32 min_op, u32 depth) {
    if (depth > 16)
        return NULL;
    const u16 *s = *cursor;
    path_spaces(&s);
    XmlSlice fn = path_name(&s);
    int negate = xml_equal(fn, (XmlSlice){L"not", 3});
    Predicate *p;
    if (negate || (!fn.len && *s == '(')) {
        if (!path_token(&s, '('))
            return NULL;
        p = path_predicate(q, &s, PRED_OR, depth + 1);
        if (!p || !path_token(&s, ')'))
            return NULL;
        if (negate) {
            Predicate *test = new_predicate(q, PRED_NOT);
            if (!test)
                return NULL;
            test->left = p;
            p = test;
        }
    } else if (xml_equal(fn, (XmlSlice){L"local-name", 10})) {
        p = new_predicate(q, PRED_LOCAL_NAME);
        if (!p || !path_token(&s, '(') || !path_token(&s, ')'))
            return NULL;
        if (*s == '!' && s[1] == '=') {
            p->unequal = 1;
            ++s;
        }
        if (!path_token(&s, '=') || !path_literal(&s, &p->value))
            return NULL;
    } else if (compares(fn, q->bindings)) {
        p = path_compare(q, &s);
        if (!p)
            return NULL;
    } else {
        if (fn.len && (!xml_equal(fn, (XmlSlice){L"translate", 9}) || !path_token(&s, '(')))
            return NULL;
        if (!path_token(&s, '@') || !(p = new_predicate(q, PRED_ATOM)))
            return NULL;
        p->attr = path_name(&s);
        if (!p->attr.len || !expand_name(&p->attr, &p->attr_uri, q->bindings))
            return NULL;
        if (fn.len && (!path_token(&s, ',') || !path_literal(&s, &p->from) ||
                       !path_token(&s, ',') || !path_literal(&s, &p->to) ||
                       !path_token(&s, ')')))
            return NULL;
        path_spaces(&s);
        if (*s == '!' && s[1] == '=') {
            p->unequal = 1;
            ++s;
        }
        if (path_token(&s, '=')) {
            if (!path_literal(&s, &p->value))
                return NULL;
        } else if (fn.len)
            return NULL;
    }
    for (;;) {
        path_spaces(&s);
        const u16 *after = s;
        XmlSlice word = path_name(&after);
        u32 op = xml_equal(word, (XmlSlice){L"or", 2}) ? PRED_OR :
                 xml_equal(word, (XmlSlice){L"and", 3}) ? PRED_AND : 0;
        if (op < min_op)
            break;
        Predicate *test = new_predicate(q, op);
        if (!test || !(test->right = path_predicate(q, &after, op + 1, depth + 1)))
            return NULL;
        test->left = p;
        p = test;
        s = after;
    }
    *cursor = s;
    return p;
}

static XmlSlice string_value(const XmlNode *nodes, u32 i, const PathString *s) {
    XmlSlice value = s->literal;
    for (u32 k = 1; s->name.len && k <= nodes[i].attributes; ++k)
        if (expanded_equal(nodes, i + k, s->name, s->uri)) {
            value = nodes[i + k].value;
            break;
        }
    if (!s->start)
        return value;
    for (u32 k = 1; k < s->start && value.len; ++k)
        path_char(&value);
    XmlSlice rest = value;
    for (u32 k = 0; k < s->count && rest.len; ++k)
        path_char(&rest);
    value.len -= rest.len;
    return value;
}
static int predicate_matches(const XmlNode *nodes, u32 i, const Predicate *p) {
    if (p->op == PRED_COMPARE) {
        XmlSlice a = string_value(nodes, i, &p->a), b = string_value(nodes, i, &p->b);
        int order = CompareStringEx(NULL, p->flags, a.p ? a.p : L"", a.len, b.p ? b.p : L"", b.len,
                                    NULL, NULL, 0) - 2;
        return (order == p->order) != p->unequal;
    }
    if (p->op == PRED_LOCAL_NAME) {
        XmlSlice local = nodes[i].name, prefix;
        return split_name(&local, &prefix) && (xml_equal(local, p->value) != p->unequal);
    }
    if (p->op == PRED_NOT)
        return !predicate_matches(nodes, i, p->left);
    if (p->op == PRED_AND)
        return predicate_matches(nodes, i, p->left) && predicate_matches(nodes, i, p->right);
    if (p->op == PRED_OR)
        return predicate_matches(nodes, i, p->left) || predicate_matches(nodes, i, p->right);
    for (u32 k = 1; k <= nodes[i].attributes; ++k) {
        if (!expanded_equal(nodes, i+k, p->attr, p->attr_uri))
            continue;
        XmlSlice value = nodes[i+k].value;
        int equal = p->from.p ? translated_equal(value, p) : !p->value.p || xml_equal(p->value, value);
        return (equal != 0) != p->unequal;
    }
    // A missing attribute is an empty node-set (neither equal nor
    // unequal), but translate() first converts it to the empty string.
    return p->from.p && (translated_equal((XmlSlice){0}, p) != p->unequal);
}

static int path_step(const u16 **cursor, Step *step, Query *q) {
    const u16 *s = *cursor;
    step->kind = XML_ELEMENT;
    if (*s == '@') {
        step->kind = XML_ATTRIBUTE;
        ++s;
    }
    if (*s == '*')
        ++s;
    else {
        step->name = path_name(&s);
        if (!step->name.len)
            return 0;
        if (step->kind == XML_ELEMENT && *s == '(' && s[1] == ')' &&
            xml_equal(step->name, (XmlSlice){L"text",4})) {
            step->kind = XML_TEXT;
            step->name.len = 0;
            s += 2;
        }
    }
    if (step->kind == XML_ELEMENT && *s == '[') {
        ++s;
        step->test = path_predicate(q, &s, PRED_OR, 0);
        if (!step->test || *s++ != ']')
            return 0;
    }
    *cursor = s;
    return 1;
}
static int matches(const XmlNode *nodes, u32 i, u32 root, int deep, const Step *steps, u32 count) {
    while (count) {
        const Step *s = &steps[--count];
        const XmlNode *n = nodes + i;
        if (i <= root || (n->type != s->kind && !(s->kind == XML_TEXT && n->type == XML_CDATA)) ||
            (s->name.len && !(s->literal ? xml_equal(s->name, n->name)
                                         : expanded_equal(nodes, i, s->name, s->uri))))
            return 0;
        if (s->test && !predicate_matches(nodes, i, s->test))
            return 0;
        i = n->parent;
    }
    return deep || i == root;
}
// The document occupies index zero, which ordinary node lists also use
// as their end marker. Retain the actual context for a singleton selection
// instead of synthesizing a wrapper or losing its COM identity.
static u32 context_selection(Object *o, int absolute, int single, Object **out) {
    Object *selected = absolute ? document(o) : o;
    if (absolute && selected->tree != o->tree) {
        // A retained node still belongs to the old snapshot after reload.
        selected = make(NULL, XML_DOCUMENT, 0, 0);
        if (!selected)
            return OOM;
        selected->thread = o->thread;
        selected->xsl_pattern = document(o)->xsl_pattern;
        selected->ready = 4;
        bind_node(selected, o->tree, 0);
    } else
        add_ref(selected);
    if (single) {
        *out = selected;
        return 0;
    }
    Object *list = make(NULL, LIST, 0, 0);
    if (!list) {
        release(selected);
        return OOM;
    }
    list->thread = o->thread;
    list->singleton = selected;
    list->count = 1;
    *out = list;
    return 0;
}

// Read one location path. It ends at a union operator or with the text.
static u32 query_branch(Object *o, const u16 **cursor, Branch *b, u32 *used, int tag_name, Query *q) {
    const u16 *s = *cursor;
    *b = (Branch){*used, 0, o->index, tag_name};
    if (!tag_name && s[0] == '.' && s[1] == '/')
        ++s;
    if (!tag_name && *s == '/') {
        if (s == *cursor)
            b->root = 0;
        if (*++s == '/') {
            b->deep = 1;
            ++s;
        }
    }
    for (;;) {
        if (*used == QUERY_STEPS)
            return INVALID;
        Step *step = &q->steps[(*used)++];
        ++b->count;
        *step = (Step){0};
        if (!path_step(&s, step, q))
            return q->oom ? OOM : INVALID;
        // MSXML 3 defaults to XSLPattern. Its unprefixed names match
        // literal node names even underneath a default XML namespace.
        step->literal = tag_name || document(o)->xsl_pattern;
        if (!step->literal && !expand_name(&step->name, &step->uri, q->bindings))
            return INVALID;
        if (tag_name && (step->kind != XML_ELEMENT || step->test))
            return INVALID;
        const u16 *after = s;
        path_spaces(&after);
        if (!*s || (!tag_name && (!*after || *after == '|'))) {
            *cursor = *s ? after : s;
            return 0;
        }
        if (tag_name || *s++ != '/' || step->kind != XML_ELEMENT)
            return INVALID;
    }
}
static u32 query_steps(Object *o, const u16 *path, Object **out, int single, int tag_name, Query *q) {
    DOM_ACCESS(o);
    u32 units = SysStringLen(path);
    if (!units || units > 4096 || (SysStringByteLen(path) & 1))
        return INVALID;
    if (!tag_name && units == 1 && (*path == '/' || *path == '.'))
        return context_selection(o, *path == '/', single, out);
    q->bindings = (o->owner ? o->owner : o)->namespaces;
    const u16 *s = path;
    if (!tag_name)
        path_spaces(&s); // Spaces may surround any token.
    u32 branches = 0, used = 0, root = o->index;
    do {
        if (branches == sizeof(q->branches) / sizeof(*q->branches))
            return INVALID;
        Branch *b = &q->branches[branches++];
        u32 hr = query_branch(o, &s, b, &used, tag_name, q);
        if (hr)
            return hr;
        if (b->root < root)
            root = b->root;
    } while (path_token(&s, '|'));
    if (s != path + units)
        return INVALID;
    const XmlNode *nodes = o->tree ? o->tree->nodes : NULL;
    u32 end = nodes ? nodes[root].end : 0;
    Object *list = NULL;
    if (!single && !(list = make(o, LIST, root, end - root)))
        return OOM;
    // A single walk returns the union in document order, each node once.
    for (u32 i = root + 1; i < end; ++i) {
        int found = 0;
        for (u32 k = 0; k < branches && !found; ++k) {
            const Branch *b = &q->branches[k];
            found = i < nodes[b->root].end && matches(nodes, i, b->root, b->deep, q->steps + b->first, b->count);
        }
        if (!found)
            continue;
        if (single)
            return node(o, i, out);
        list->items[list->count++] = i;
    }
    *out = list;
    return single ? 1 : 0;
}
static u32 select_path(Object *o, const u16 *path, Object **out, int single, int tag_name) {
    if (!out)
        return POINTER;
    *out = NULL;
    Query *q = malloc(sizeof(Query));
    if (!q)
        return OOM;
    q->pool = NULL;
    q->used = q->oom = 0;
    u32 result = query_steps(o, path, out, single, tag_name, q);
    free(q->pool);
    free(q);
    return result;
}
static u32 __stdcall select_one(Object *o, const u16 *path, Object **out) {
    return select_path(o, path, out, 1, 0);
}
static u32 __stdcall select_many(Object *o, const u16 *path, Object **out) {
    return select_path(o, path, out, 0, 0);
}
static u32 __stdcall tags(Object *o, const u16 *path, Object **out) {
    return select_path(o, path, out, 0, 1);
}

#include "xml_schema.h"

// A text node shares the explicit Microsoft datatype of its parent.
// An attribute does not inherit the type of the element it belongs to.
static const XmlNode *datatype_annotation(Object *o) {
    if (!o->tree || (o->kind != XML_ELEMENT && o->kind != XML_TEXT))
        return NULL;
    const XmlNode *nodes = o->tree->nodes;
    u32 i = o->kind == XML_ELEMENT ? o->index : nodes[o->index].parent;
    for (u32 a = 1; a <= nodes[i].attributes; ++a)
        if (expanded_equal(nodes, i + a, XS_LITERAL("dt"),
                           XS_LITERAL("urn:schemas-microsoft-com:datatypes")))
            return nodes + i + a;
    return NULL;
}

static u32 __stdcall data_type(Object *o, Variant *out) {
    if (!out)
        return INVALID;
    DOM_ACCESS(o);
    // MSXML returns S_FALSE and VT_NULL for untyped and XSD nodes.
    return as_variant(datatype_annotation(o), out);
}

// MSXML 6 exposes untyped and XSD values as independent BSTRs. For
// elements this is their text content, whereas nodeValue stays VT_NULL.
// Do not treat an explicit Microsoft dt:dt annotation as a string.
static u32 __stdcall typed_value(Object *o, Variant *out) {
    if (!out)
        return POINTER;
    DOM_ACCESS(o);
    if (datatype_annotation(o)) {
        VariantInit(out);
        return UNSUPPORTED;
    }
    if (o->kind == XML_ELEMENT) {
        VariantInit(out);
        u32 hr = text(o, &out->string);
        if (!hr)
            out->type = VT_BSTR;
        return hr;
    }
    return as_variant(o->tree ? o->tree->nodes + o->index : NULL, out);
}

static u32 __stdcall validate_node(Object *doc, Object *source, Object **error) {
    if (!error)
        return POINTER;
    *error = NULL;
    DOM_ACCESS(doc);
    if (!source)
        return INVALID;
    if (source == doc || (source->vt == element_vt && source->owner == doc &&
                          source->tree == doc->tree && source->index == doc->tree->root))
        return validate_document(doc, error);
    return UNSUPPORTED;
}

// The dual interfaces expose only the implemented operations to scripting
// clients. Slot numbers below refer to the public MSXML vtables.
enum { METHOD = 1, GET = 2, PUT = 4, PUTREF = 8, CACHE = 1 << SCHEMAS, NODES = (1 << (XML_DOCUMENT + 1)) - 1,
       DOC = 1 << XML_DOCUMENT, ELEM = 1 << XML_ELEMENT, ATTR = 1 << XML_ATTRIBUTE,
       ITEMS = (1 << LIST) | (1 << MAP), ERR = 1 << ERROR_INFO, DYNAMIC = 0xff };
typedef struct {
    const char *name;
    int id;
    u16 mask;
    u8 flags, slot, in, out;
} Member;
static const Member members[] = {
    {"nodename", 2, NODES, GET, 7, 0, VT_BSTR},
    {"nodevalue", 3, NODES, GET, 8, 0, DYNAMIC},
    {"nodetype", 4, NODES, GET, 10, 0, VT_I4},
    {"parentnode", 6, NODES, GET, 11, 0, VT_DISPATCH},
    {"childnodes", 7, NODES, GET, 12, 0, VT_DISPATCH},
    {"firstchild", 8, NODES, GET, 13, 0, VT_DISPATCH},
    {"lastchild", 9, NODES, GET, 14, 0, VT_DISPATCH},
    {"previoussibling", 10, NODES, GET, 15, 0, VT_DISPATCH},
    {"nextsibling", 11, NODES, GET, 16, 0, VT_DISPATCH},
    {"attributes", 12, NODES, GET, 17, 0, VT_DISPATCH},
    {"replacechild", 14, NODES, METHOD, 19, VT_DISPATCH, VT_DISPATCH},
    {"removechild", 15, NODES, METHOD, 20, VT_DISPATCH, VT_DISPATCH},
    {"appendchild", 16, NODES, METHOD, 21, VT_DISPATCH, VT_DISPATCH},
    {"haschildnodes", 17, NODES, METHOD, 22, 0, VT_BOOL},
    {"ownerdocument", 18, NODES, GET, 23, 0, VT_DISPATCH},
    {"clonenode", 19, NODES, METHOD, 24, VT_BOOL, VT_DISPATCH},
    {"nodetypestring", 21, NODES, GET, 25, 0, VT_BSTR},
    {"text", 24, NODES, GET, 26, 0, VT_BSTR},
    {"nodetypedvalue", 25, NODES, GET, 30, 0, DYNAMIC},
    {"datatype", 26, NODES, GET, 32, 0, DYNAMIC},
    {"xml", 27, NODES, GET, 34, 0, VT_BSTR},
    {"selectnodes", 29, NODES, METHOD, 36, VT_BSTR, VT_DISPATCH},
    {"selectsinglenode", 30, NODES, METHOD, 37, VT_BSTR, VT_DISPATCH},
    {"parsed", 31, NODES, GET, 38, 0, VT_BOOL},
    {"namespaceuri", 32, NODES, GET, 39, 0, VT_BSTR},
    {"prefix", 33, NODES, GET, 40, 0, VT_BSTR},
    {"basename", 34, NODES, GET, 41, 0, VT_BSTR},
    {"documentelement", 40, DOC, GET, 45, 0, VT_DISPATCH},
    {"createelement", 41, DOC, METHOD, 47, VT_BSTR, VT_DISPATCH},
    {"createtextnode", 43, DOC, METHOD, 49, VT_BSTR, VT_DISPATCH},
    {"createcomment", 44, DOC, METHOD, 50, VT_BSTR, VT_DISPATCH},
    {"createcdatasection", 45, DOC, METHOD, 51, VT_BSTR, VT_DISPATCH},
    {"createattribute", 47, DOC, METHOD, 53, VT_BSTR, VT_DISPATCH},
    {"getelementsbytagname", 50, DOC, METHOD, 55, VT_BSTR, VT_DISPATCH},
    {"load", 58, DOC, METHOD, 58, VT_BSTR, VT_BOOL},
    {"readystate", -525, DOC, GET, 59, 0, VT_I4},
    {"parseerror", 59, DOC, GET, 60, 0, VT_DISPATCH},
    {"async", 61, DOC, GET | PUT, 62, 0, VT_BOOL},
    {"loadxml", 63, DOC, METHOD, 65, VT_BSTR, VT_BOOL},
    {"save", 64, DOC, METHOD, 66, VT_BSTR, VT_EMPTY},
    {"validateonparse", 65, DOC, GET | PUT, 67, 0, VT_BOOL},
    {"resolveexternals", 66, DOC, GET | PUT, 69, 0, VT_BOOL},
    {"preservewhitespace", 67, DOC, GET | PUT, 71, 0, VT_BOOL},
    {"schemas", 201, DOC, GET | PUTREF, 77, 0, DYNAMIC},
    {"validate", 202, DOC, METHOD, 79, 0, VT_DISPATCH},
    {"add", 3, CACHE, METHOD, 7, DYNAMIC, VT_EMPTY},
    {"get", 4, CACHE, METHOD, 8, VT_BSTR, VT_DISPATCH},
    {"remove", 5, CACHE, METHOD, 9, VT_BSTR, VT_EMPTY},
    {"length", 6, CACHE, GET, 10, 0, VT_I4},
    {"namespaceuri", 7, CACHE, GET, 11, VT_I4, VT_BSTR},
    {"addcollection", 8, CACHE, METHOD, 12, VT_DISPATCH, VT_EMPTY},
    {"item", 0, ITEMS, GET, 0, VT_I4, VT_DISPATCH},
    {"length", 74, ITEMS, GET, 0, 0, VT_I4},
    {"nextnode", 76, 1 << LIST, METHOD, 9, 0, VT_DISPATCH},
    {"reset", 77, 1 << LIST, METHOD, 10, 0, VT_EMPTY},
    {"getnameditem", 83, 1 << MAP, METHOD, 7, VT_BSTR, VT_DISPATCH},
    {"nextnode", 89, 1 << MAP, METHOD, 14, 0, VT_DISPATCH},
    {"reset", 90, 1 << MAP, METHOD, 15, 0, VT_EMPTY},
    {"tagname", 97, ELEM, GET, 43, 0, VT_BSTR},
    {"getattribute", 99, ELEM, METHOD, 44, VT_BSTR, DYNAMIC},
    {"getattributenode", 102, ELEM, METHOD, 47, VT_BSTR, VT_DISPATCH},
    {"getelementsbytagname", 105, ELEM, METHOD, 50, VT_BSTR, VT_DISPATCH},
    {"name", 118, ATTR, GET, 43, 0, VT_BSTR},
    {"value", 120, ATTR, GET, 44, 0, DYNAMIC},
    {"errorcode", 0, ERR, GET, 7, 0, VT_I4},
    {"url", 179, ERR, GET, 8, 0, VT_BSTR},
    {"reason", 180, ERR, GET, 9, 0, VT_BSTR},
    {"srctext", 181, ERR, GET, 10, 0, VT_BSTR},
    {"line", 182, ERR, GET, 11, 0, VT_I4},
    {"linepos", 183, ERR, GET, 12, 0, VT_I4},
    {"filepos", 184, ERR, GET, 13, 0, VT_I4},
};

static int same_name(const u16 *s, const char *name) {
    for (; *name; ++name, ++s)
        if ((*s >= 'A' && *s <= 'Z' ? *s + 32 : *s) != *name)
            return 0;
    return !*s;
}
// Expose the parser's actual fixed policies. Reject settings which would
// require a DTD reader, remote resolution, or a different query language.
static int property_name(const u16 *s, const char *name) {
    if (!s || (SysStringByteLen(s) & 1))
        return 0;
    u32 n = 0;
    while (name[n])
        ++n;
    return n == SysStringLen(s) && same_name(s, name);
}
static u32 __stdcall set_property(Object *o, const u16 *name, Variant v) {
    DOM_ACCESS(o);
    if (property_name(name, "prohibitdtd")) {
        if (v.type != VT_BOOL)
            return BAD_TYPE;
        return v.boolean ? 0 : (u32)UNSUPPORTED;
    }
    if (property_name(name, "selectionnamespaces")) {
        if (v.type != VT_BSTR)
            return BAD_TYPE;
        if (SysStringLen(v.string) > 16384 || (SysStringByteLen(v.string) & 1) ||
            !declarations(v.string, (XmlSlice){0}, NULL))
            return INVALID;
        u16 *copy = SysAllocString(v.string ? v.string : L"");
        if (!copy)
            return OOM;
        SysFreeString(o->namespaces);
        o->namespaces = copy;
        return 0;
    }
    if (property_name(name, "selectionlanguage")) {
        if (v.type != VT_BSTR)
            return BAD_TYPE;
        if (property_name(v.string, "xpath")) {
            // Switching a legacy document to XPath is irreversible.
            o->xsl_pattern = 0;
            return 0;
        }
        return o->xsl_pattern && property_name(v.string, "xslpattern") ? 0 : (u32)UNSUPPORTED;
    }
    return INVALID;
}
static u32 __stdcall get_property(Object *o, const u16 *name, Variant *v) {
    if (!v)
        return POINTER;
    *v = (Variant){0};
    DOM_ACCESS(o);
    if (property_name(name, "prohibitdtd")) {
        v->type = VT_BOOL;
        v->boolean = -1;
    } else if (property_name(name, "selectionnamespaces")) {
        v->string = SysAllocString(o->namespaces ? o->namespaces : L"");
        if (!v->string)
            return OOM;
        v->type = VT_BSTR;
    } else if (property_name(name, "selectionlanguage")) {
        v->string = SysAllocString(o->xsl_pattern ? L"XSLPattern" : L"XPath");
        if (!v->string)
            return OOM;
        v->type = VT_BSTR;
    } else {
        return INVALID;
    }
    return 0;
}
static u32 __stdcall ids(Object *o, const u8 *iid, const u16 **names, u32 count, u32 lcid, int *out) {
    (void)lcid;
    if (!iid || !names || !out || !count || !names[0])
        return INVALID;
    if (!guid(iid, (u8[16]){0}))
        return 0x80020001; // DISP_E_UNKNOWNINTERFACE
    for (u32 i = 0; i < count; ++i)
        out[i] = -1;
    for (u32 i = 0; i < sizeof(members) / sizeof(*members); ++i) {
        const Member *m = members + i;
        if ((m->mask & (1 << o->kind)) && same_name(names[0], m->name)) {
            out[0] = m->id;
            break;
        }
    }
    return count == 1 && out[0] != -1 ? 0 : 0x80020006; // DISP_E_UNKNOWNNAME
}
typedef struct {
    Variant *args;
    int *named;
    u32 count, named_count;
} Params;

static u32 invoke_member(Object *o, const Member *m, int put, Variant *arg, Variant *v) {
    const void *f = o->vt[m->slot];
    if (m->mask == DOC && m->slot == 77)
        return put ? put_schemas(o, *arg) : get_schemas(o, v);
    if (m->mask == CACHE && m->slot == 7)
        return arg[1].type == VT_BSTR ? schema_add(o, arg[1].string, arg[0]) : (u32)BAD_TYPE;
    if (put) {
        if (arg->type != VT_BOOL)
            return BAD_TYPE;
        if (m->slot == 67)
            return put_validate(o, arg->boolean);
        return m->slot == 71 ? put_preserve(o, arg->boolean) : put_disabled(o, arg->boolean);
    }
    if (m->in && m->in != arg->type)
        return BAD_TYPE;
    if (m->out != DYNAMIC)
        v->type = m->out;
    if (m->mask == CACHE) {
        if (m->slot == 9)
            return schema_remove(o, arg->string);
        if (m->slot == 11)
            return schema_namespace(o, arg->number, &v->string);
        if (m->slot == 12)
            return schema_merge(o, arg->object);
    }
    switch (m->out) {
    case VT_EMPTY: return m->slot == 66 ? save(o, *arg) : reset(o);
    case VT_I4: {
        u32 value = 0;
        u32 hr = m->mask == ITEMS ? length(o, &value) : ((u32(__stdcall *)(Object *, u32 *))f)(o, &value);
        v->number = value;
        return hr;
    }
    case VT_BOOL:
        if (m->in)
            return m->slot == 58 ? load(o, *arg, &v->boolean) : load_xml(o, arg->string, &v->boolean);
        return ((u32(__stdcall *)(Object *, Bool *))f)(o, &v->boolean);
    case VT_BSTR: return ((u32(__stdcall *)(Object *, u16 **))f)(o, &v->string);
    case VT_DISPATCH: {
        Object *result = NULL;
        u32 hr;
        if (m->in == VT_DISPATCH) {
            if (m->slot == 19 && arg[1].type != VT_DISPATCH && arg[1].type != VT_NULL)
                return BAD_TYPE;
            Object *fresh = m->slot == 19 && arg[1].type == VT_DISPATCH ? arg[1].object : NULL;
            hr = m->slot == 21 ? append_child(o, arg[0].object, &result) :
                                 replace_child(o, fresh, arg[0].object, &result);
        } else if (m->in == VT_I4)
            hr = item(o, arg->number, &result);
        else if (m->in == VT_BOOL)
            hr = clone_node(o, arg->boolean, &result);
        else if (m->in == VT_BSTR)
            hr = ((u32(__stdcall *)(Object *, const u16 *, Object **))f)(o, arg->string, &result);
        else
            hr = ((u32(__stdcall *)(Object *, Object **))f)(o, &result);
        v->object = result;
        return hr;
    }
    default:
        if (m->in)
            return get_attribute(o, arg->string, v);
        if (m->slot == 32)
            return data_type(o, v);
        return m->slot == 30 ? typed_value(o, v) : node_value(o, v);
    }
}

static u32 __stdcall invoke(Object *o, int id, const u8 *iid, u32 lcid, u16 flags, Params *params,
                             Variant *result, void *exception, u32 *arg_error) {
    (void)lcid;
    (void)exception;
    if (!iid || !params || (params->count && !params->args))
        return INVALID;
    if (!guid(iid, (u8[16]){0}))
        return 0x80020001;
    int put = flags == PUT || flags == PUTREF;
    VariantInit(result);
    for (u32 i = 0; i < sizeof(members) / sizeof(*members); ++i) {
        const Member *m = members + i;
        if (m->id != id || !(m->mask & (1 << o->kind)) || !(m->flags & flags))
            continue;
        int pair = m->slot == 19 || (m->mask == CACHE && m->slot == 7);
        if (params->count != (pair ? 2u : (u32)(put || m->in)))
            return 0x8002000e; // DISP_E_BADPARAMCOUNT
        if (params->named_count != (u32)put || (put && (!params->named || *params->named != -3)))
            return 0x80020004; // DISP_E_PARAMNOTFOUND
        Variant v = {0};
        u32 hr = invoke_member(o, m, put, params->args, &v);
        if (hr == (u32)BAD_TYPE && arg_error)
            *arg_error = pair && (m->slot == 19 ? params->args[0].type == VT_DISPATCH :
                                                   params->args[1].type != VT_BSTR);
        if (result && !(hr >> 31))
            *result = v;
        else
            VariantClear(&v);
        return hr;
    }
    return NO_MEMBER;
}

// Unsupported slots must pop exactly the PE32 stdcall argument footprint.
// A by-value VARIANT occupies four words. The 'this' pointer is separate.
static u32 __stdcall no0(Object *o) { (void)o; return UNSUPPORTED; }
static u32 __stdcall no1(Object *o, u32 a) { (void)a; return no0(o); }
static u32 __stdcall no2(Object *o, u32 a, u32 b) { (void)b; return no1(o, a); }
static u32 __stdcall no3(Object *o, u32 a, u32 b, u32 c) { (void)c; return no2(o, a, b); }
static u32 __stdcall no4(Object *o, Variant v) { (void)v; return no0(o); }
static u32 __stdcall no5(Object *o, u32 a, Variant v) { (void)v; return no1(o, a); }
static u32 __stdcall no6(Object *o, u32 a, Variant v, u32 b) { (void)v; return no2(o, a, b); }
static u32 __stdcall no7(Object *o, Variant v, u32 a, u32 b, u32 c) { (void)v; return no3(o, a, b, c); }

#define UNKNOWN query, add_ref, release
#define DISPATCH UNKNOWN, type_info_count, no3, ids, invoke
#define NODE DISPATCH, \
    /*  7 */ node_name, node_value, put_node_value, node_type, parent, children, first_child, last_child, \
    /* 15 */ previous_sibling, next_sibling, attributes, no6, replace_child, remove_child, append_child, has_children, owner, \
    /* 24 */ clone_node, node_type_string, text, put_text, no1, no1, typed_value, no4, data_type, no1, raw_xml, no2, \
    /* 36 */ select_many, select_one, node_parsed, node_namespace, node_prefix, node_base_name, no5

#include "xml_transform.h"

static u32 __stdcall node_type_string(Object *o, u16 **out) {
    DOM_ACCESS(o);
    switch (o->kind) {
    case XML_DOCUMENT: return return_text(out, L"document");
    case XML_ELEMENT: return return_text(out, L"element");
    case XML_ATTRIBUTE: return return_text(out, L"attribute");
    case XML_TEXT: return return_text(out, L"text");
    case XML_CDATA: return return_text(out, L"cdatasection");
    case XML_COMMENT: return return_text(out, L"comment");
    default: return return_text(out, L"processinginstruction");
    }
}
static u32 __stdcall node_parsed(Object *o, Bool *out) {
    if (!out)
        return POINTER;
    DOM_ACCESS(o);
    *out = -1; // Loading is synchronous, a visible node is complete.
    return 0;
}
// Nodes without the requested name part return S_FALSE and no string.
static u32 name_part(XmlSlice part, u16 **out) {
    *out = NULL;
    return part.len ? return_slice(out, part) : 1;
}
// Elements, attributes and processing instructions have names.
static int name_parts(Object *o, XmlSlice *local, XmlSlice *prefix) {
    *local = *prefix = (XmlSlice){0};
    if (!o->tree || (o->kind != XML_ELEMENT && o->kind != XML_ATTRIBUTE && o->kind != XML_PI))
        return 0;
    *local = o->tree->nodes[o->index].name;
    if (o->kind != XML_PI)
        split_name(local, prefix);
    return 1;
}
static u32 __stdcall node_namespace(Object *o, u16 **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    DOM_ACCESS(o);
    XmlSlice local, prefix, uri = {0};
    if (name_parts(o, &local, &prefix) && o->kind != XML_PI) {
        if (o->kind == XML_ATTRIBUTE && xs_xmlns(o->tree->nodes[o->index].name))
            uri = XS_LITERAL("http://www.w3.org/2000/xmlns/");
        else
            uri = node_uri(o->tree->nodes, o->index);
    }
    return name_part(uri, out);
}
static u32 __stdcall node_prefix(Object *o, u16 **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    DOM_ACCESS(o);
    XmlSlice local, prefix;
    name_parts(o, &local, &prefix);
    return name_part(prefix, out);
}
static u32 __stdcall node_base_name(Object *o, u16 **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    DOM_ACCESS(o);
    XmlSlice local, prefix;
    name_parts(o, &local, &prefix);
    return name_part(local, out);
}
static const void *const xsl_template_vt[] = {
    DISPATCH, set_stylesheet, get_stylesheet, create_processor
};
static const void *const processor_vt[] = {
    DISPATCH, set_input, get_input, get_template, no2, no1, no1, set_output, get_output,
    transform, processor_reset, ready_state, add_parameter, no2, get_stylesheet
};
static const void *const schema_vt[] = {
    DISPATCH, schema_add, schema_get, schema_remove, length, schema_namespace,
    schema_merge, no1, schema_check, put_validate, get_validate, no2, no2
};
static const void *const factory_vt[] = {UNKNOWN, create, lock_server};
static const void *const node_vt[] = {NODE};
// Edits of a part of a comment remain unsupported.
static const void *const comment_vt[] = {
    NODE, text, put_text, character_length, substring_data, no1, no2, no2, no3
};
static const void *const element_vt[] = {
    NODE, node_name, get_attribute, set_attribute, remove_attribute, attribute_node, set_attribute_node, no2, tags, no0
};
static const void *const attribute_vt[] = {NODE, node_name, node_value, put_node_value};
static const void *const document_vt[] = {
    NODE,
    /* 43 */ no1, no1, document_element, no1, create_element, no1, create_text, create_comment, create_cdata, no3, create_attribute, no2,
    /* 55 */ tags, no7, no2, load, ready_state, parse_error, no1, disabled, put_disabled,
    /* 64 */ no0, load_xml, save, get_validate, put_validate, disabled, put_disabled,
    /* 71 */ preserve, put_preserve, no4, no4, no4,
    /* 76 */ no1, get_schemas, put_schemas, validate_document, set_property, get_property,
    /* 82 */ validate_node, import_node
};
static const void *const list_vt[] = {DISPATCH, item, length, next, reset, no1};
static const void *const map_vt[] = {
    DISPATCH, attribute_node, set_attribute_node, remove_named, item, length, no3, no3, next, reset, no1
};
static const void *const error_vt[] = {DISPATCH, error_code, error_url, reason, source_text, line, column, file_pos};
