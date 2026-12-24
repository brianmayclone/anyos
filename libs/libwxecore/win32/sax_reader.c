// SPDX-License-Identifier: MIT
// SAXXMLReader: reports a document to the handlers of a program.
#include "sax.h"
uintptr_t API CreateFileW(const u16 *, u32, u32, const u32 *, u32, u32, uintptr_t);
int API GetFileSizeEx(uintptr_t, int64_t *);
int API ReadFile(uintptr_t, void *, u32, u32 *, void *);
int API CloseHandle(uintptr_t);
u32 API GetLastError(void);

enum { RESOLVER, ON_CONTENT, ON_DTD, ON_ERROR, ON_LEXICAL, ON_DECL, HANDLERS };
enum { NAMESPACES = 1, PREFIXES = 2, FIXED = 1, FEATURES = 7, NO_DTD = 32 };
typedef struct Binding {
    struct Binding *outer;
    XmlSlice prefix, uri;
    u32 element;
} Binding;
typedef struct {
    const void *vt, *locator;
    u32 refs, features, max_depth, max_size;
    int busy;
    void *handlers[HANDLERS];
    u16 *base, *secure, *declaration;
    XmlTree *tree;
    const u16 *place, *counted, *line_start;
    u32 line;
    Binding *scope;
    XmlError error;
} Reader;
#define FROM_LOCATOR(p) ((Reader *)((char *)(p) - offsetof(Reader, locator)))

static u32 API rd_query(Reader *r, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (!sax_same(iid, &sax_unknown_id) && !sax_same(iid, &sax_reader_id)) return NO_INTERFACE;
    *out = r;
    __atomic_add_fetch(&r->refs, 1, __ATOMIC_RELAXED);
    return 0;
}
static u32 API rd_add(Reader *r) { return __atomic_add_fetch(&r->refs, 1, __ATOMIC_RELAXED); }
static u32 API rd_release(Reader *r) {
    u32 refs = __atomic_sub_fetch(&r->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        for (unsigned i = 0; i < HANDLERS; ++i) sax_drop(r->handlers[i]);
        SysFreeString(r->base);
        SysFreeString(r->secure);
        SysFreeString(r->declaration);
        free(r);
    }
    return refs;
}
static u32 API lo_query(void *p, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid || !(sax_same(iid, &sax_unknown_id) || sax_same(iid, &sax_locator_id))) return iid ? NO_INTERFACE : BAD_ARG;
    *out = p;
    rd_add(FROM_LOCATOR(p));
    return 0;
}
static u32 API lo_add(void *p) { return rd_add(FROM_LOCATOR(p)); }
static u32 API lo_release(void *p) { return rd_release(FROM_LOCATOR(p)); }
static void locate(Reader *r) {
    if (r->place < r->counted) return; // Reports only go forward.
    for (; r->counted < r->place; ++r->counted)
        if (*r->counted == '\n') {
            ++r->line;
            r->line_start = r->counted + 1;
        }
}
static u32 API lo_column(void *p, int *out) {
    Reader *r = FROM_LOCATOR(p);
    if (!out) return POINTER;
    *out = r->tree ? (locate(r), (int)(r->place - r->line_start) + 1) : (int)r->error.column;
    return 0;
}
static u32 API lo_line(void *p, int *out) {
    Reader *r = FROM_LOCATOR(p);
    if (!out) return POINTER;
    *out = r->tree ? (locate(r), (int)r->line) : (int)r->error.line;
    return 0;
}
static u32 API lo_public(void *p, const u16 **out) {
    (void)p;
    if (!out) return POINTER;
    *out = sax_empty;
    return 0;
}
static u32 API lo_system(void *p, const u16 **out) {
    if (!out) return POINTER;
    *out = FROM_LOCATOR(p)->base ? FROM_LOCATOR(p)->base : sax_empty;
    return 0;
}
static const void *const locator_methods[] = {
    lo_query, lo_add, lo_release, lo_column, lo_line, lo_public, lo_system
};

static const u16 *const feature_names[FEATURES] = {
    L"http://xml.org/sax/features/namespaces", L"http://xml.org/sax/features/namespace-prefixes",
    L"http://xml.org/sax/features/external-general-entities",
    L"http://xml.org/sax/features/external-parameter-entities", L"exhaustive-errors", L"prohibit-dtd",
    L"schema-validation"
};
static int feature(const u16 *name) {
    for (int i = 0; i < FEATURES; ++i)
        if (sax_is((XmlSlice){name, sax_length(name)}, feature_names[i])) return i;
    return -1;
}
static u32 API rd_get_feature(Reader *r, const u16 *name, int16_t *on) {
    if (!name || !on) return POINTER;
    int i = feature(name);
    if (i < 0) return BAD_ARG;
    *on = r->features >> i & 1 ? -1 : 0;
    return 0;
}
static u32 API rd_put_feature(Reader *r, const u16 *name, int16_t on) {
    if (!name) return POINTER;
    int i = feature(name);
    if (i < 0) return BAD_ARG;
    // Names are always resolved. There sax_is no DTD, entity or schema support.
    if (i != 1 && i != 4 && !!on != (int)(r->features >> i & 1)) return UNSUPPORTED;
    r->features = on ? r->features | 1u << i : r->features & ~(1u << i);
    return 0;
}
static const u16 *const property_names[] = {
    L"http://xml.org/sax/properties/lexical-handler", L"http://xml.org/sax/properties/declaration-handler",
    L"max-element-depth", L"max-xml-size", L"http://xml.org/sax/properties/xmldecl-version",
    L"http://xml.org/sax/properties/xmldecl-encoding", L"http://xml.org/sax/properties/xmldecl-standalone"
};
static int property(const u16 *name) {
    for (int i = 0; i < 7; ++i)
        if (sax_is((XmlSlice){name, sax_length(name)}, property_names[i])) return i;
    return -1;
}
// The value of a pseudo-attribute of the XML declaration
static XmlSlice declared(const u16 *s, const u16 *name) {
    u32 n = sax_length(name);
    for (; s && *s; ++s) {
        u32 i = 0;
        while (i < n && s[i] == name[i]) ++i;
        if (i < n) continue;
        while (s[i] && s[i] != '"' && s[i] != '\'') ++i;
        if (!s[i]) break;
        const u16 *begin = s + i + 1, *end = begin;
        while (*end && *end != s[i]) ++end;
        return (XmlSlice){begin, (u32)(end - begin)};
    }
    return (XmlSlice){0};
}
static u32 API rd_get_property(Reader *r, const u16 *name, Variant *out) {
    if (!name || !out) return POINTER;
    int i = property(name);
    if (i < 0) return BAD_ARG;
    *out = (Variant){0};
    if (i < 2) {
        void *h = r->handlers[ON_LEXICAL + i];
        if (h) ((Unknown *)h)->vt->add(h);
        out->type = VT_UNKNOWN;
        out->object = h;
    } else if (i < 4) {
        out->type = VT_I4;
        out->number = (int32_t)(i == 2 ? r->max_depth : r->max_size);
    } else {
        XmlSlice v = declared(r->declaration, i == 4 ? L"version" : i == 5 ? L"encoding" : L"standalone");
        if (!v.p) return 0;
        out->type = VT_BSTR;
        if (!(out->string = SysAllocStringLen(v.p, v.len))) return NOMEM;
    }
    return 0;
}
static u32 set_handler(Reader *r, unsigned which, void *h) {
    if (h) ((Unknown *)h)->vt->add(h);
    sax_drop(r->handlers[which]);
    r->handlers[which] = h;
    return 0;
}
static u32 API rd_put_property(Reader *r, const u16 *name, Variant v) {
    if (!name) return POINTER;
    if (r->busy) return FAILED;
    int i = property(name);
    const Variant *from = v.type == (VT_BYREF | VT_VARIANT) && v.object ? v.object : &v;
    if (i < 0 || i > 3) return BAD_ARG;
    if (i < 2) {
        void *h = NULL;
        if (from->type == VT_UNKNOWN || from->type == VT_DISPATCH) {
            Unknown *object = from->object;
            if (object) TRY(object->vt->query(object, i ? &sax_decl_id : &sax_lexical_id, &h));
        } else if (from->type != VT_EMPTY && from->type != VT_NULL) return BAD_ARG;
        set_handler(r, ON_LEXICAL + (unsigned)i, h);
        sax_drop(h);
        return 0;
    }
    if ((from->type != VT_I4 && from->type != VT_UI4 && from->type != VT_I2) || from->number < 0) return BAD_ARG;
    *(i == 2 ? &r->max_depth : &r->max_size) = from->type == VT_I2 ? (u16)from->number : (u32)from->number;
    return 0;
}
#define HANDLER(name, which) \
    static u32 API rd_get_##name(Reader *r, void **out) { \
        if (!out) return POINTER; \
        if ((*out = r->handlers[which])) ((Unknown *)*out)->vt->add(*out); \
        return 0; \
    } \
    static u32 API rd_put_##name(Reader *r, void *h) { return set_handler(r, which, h); }
HANDLER(resolver, RESOLVER)
HANDLER(content, ON_CONTENT)
HANDLER(dtd, ON_DTD)
HANDLER(error, ON_ERROR)
static u32 API rd_get_base(Reader *r, const u16 **out) {
    if (!out) return POINTER;
    *out = r->base ? r->base : sax_empty;
    return 0;
}
static u32 API rd_put_base(Reader *r, const u16 *s) { return sax_set_string(&r->base, s); }
static u32 API rd_get_secure(Reader *r, const u16 **out) {
    if (!out) return POINTER;
    *out = r->secure ? r->secure : sax_empty;
    return 0;
}
static u32 API rd_put_secure(Reader *r, const u16 *s) { return sax_set_string(&r->secure, s); }

static void split(XmlSlice name, XmlSlice *prefix, XmlSlice *local) {
    u32 i = 0;
    while (i < name.len && name.p[i] != ':') ++i;
    int has = i < name.len;
    *prefix = (XmlSlice){name.p, has ? i : 0};
    *local = has ? (XmlSlice){name.p + i + 1, name.len - i - 1} : name;
}
static int resolve(const Reader *r, XmlSlice prefix, XmlSlice *uri) {
    *uri = (XmlSlice){sax_empty, 0};
    if (sax_is(prefix, L"xml")) {
        *uri = (XmlSlice){L"http://www.w3.org/XML/1998/namespace", 36};
        return 1;
    }
    for (const Binding *b = r->scope; b; b = b->outer)
        if (xml_equal(b->prefix, prefix)) {
            *uri = b->uri;
            return b->uri.len || !prefix.len;
        }
    return !prefix.len;
}
#define TEXT(s) (s).p ? (s).p : sax_empty, (int)(s).len
static u32 bad_document(Reader *r, u32 code, const u16 *reason) {
    void *h = r->handlers[ON_ERROR];
    if (h) CALL(h, 4, (void *, void *, const u16 *, u32), &r->locator, reason, code);
    return code;
}
static u32 leave_scope(Reader *r, u32 element) {
    void *h = r->handlers[ON_CONTENT];
    u32 hr = 0;
    while (r->scope && r->scope->element == element) {
        Binding *b = r->scope;
        r->scope = b->outer;
        if (h && !(hr >> 31)) hr = CALL(h, 7, (void *, const u16 *, int), TEXT(b->prefix));
        free(b);
    }
    return hr;
}
static u32 begin_element(Reader *r, u32 index) {
    const XmlNode *n = r->tree->nodes + index;
    void *h = r->handlers[ON_CONTENT];
    for (u32 i = 1; i <= n->attributes; ++i) {
        XmlSlice prefix, local;
        split(n[i].name, &prefix, &local);
        int plain = sax_is(n[i].name, L"xmlns");
        if (!plain && !sax_is(prefix, L"xmlns")) continue;
        if (!plain && !n[i].value.len) return bad_document(r, 0xc00ce01d, L"A prefix needs a namespace");
        Binding *b = malloc(sizeof *b);
        if (!b) return NOMEM;
        *b = (Binding){r->scope, plain ? (XmlSlice){sax_empty, 0} : local, n[i].value, index};
        r->scope = b;
        if (h) TRY(CALL(h, 6, (void *, const u16 *, int, const u16 *, int), TEXT(b->prefix), TEXT(b->uri)));
    }
    Attributes *list = sax_attributes_new(0);
    if (!list) return NOMEM;
    u32 hr = 0;
    for (u32 i = 1; i <= n->attributes && !hr; ++i) {
        XmlSlice prefix;
        Attribute a = {.qname = n[i].name, .value = n[i].value, .type = {L"CDATA", 5}};
        split(a.qname, &prefix, &a.local);
        if (sax_is(a.qname, L"xmlns") || sax_is(prefix, L"xmlns")) {
            if (!(r->features & PREFIXES)) continue;
            a.uri = (XmlSlice){L"http://www.w3.org/2000/xmlns/", 29};
            a.local = (XmlSlice){sax_empty, 0};
        } else if (prefix.len && !resolve(r, prefix, &a.uri)) hr = bad_document(r, 0xc00ce01d, L"Undeclared namespace prefix");
        if (!hr && !sax_attributes_grow(list)) hr = NOMEM;
        if (!hr) list->list[list->count++] = a;
    }
    XmlSlice prefix, local, uri;
    split(n->name, &prefix, &local);
    if (!hr && !resolve(r, prefix, &uri)) hr = bad_document(r, 0xc00ce01d, L"Undeclared namespace prefix");
    if (!hr && h)
        hr = CALL(h, 8, (void *, const u16 *, int, const u16 *, int, const u16 *, int, void *),
                  TEXT(uri), TEXT(local), TEXT(n->name), list);
    sax_attributes_release(list);
    return hr;
}
static u32 end_element(Reader *r, u32 index) {
    const XmlNode *n = r->tree->nodes + index;
    void *h = r->handlers[ON_CONTENT];
    XmlSlice prefix, local, uri;
    split(n->name, &prefix, &local);
    resolve(r, prefix, &uri);
    r->place = n->raw.p + n->raw.len;
    if (h) TRY(CALL(h, 9, (void *, const u16 *, int, const u16 *, int, const u16 *, int),
                    TEXT(uri), TEXT(local), TEXT(n->name)));
    return leave_scope(r, index);
}
static u32 report(Reader *r) {
    const XmlNode *nodes = r->tree->nodes;
    void *h = r->handlers[ON_CONTENT], *lexical = r->handlers[ON_LEXICAL];
    r->place = r->counted = r->line_start = r->tree->source;
    r->line = 1;
    if (h) {
        TRY(CALL(h, 3, (void *, void *), &r->locator));
        TRY(CALL(h, 4, (void *)));
    }
    u32 depth = 0;
    for (u32 i = nodes[0].first; i;) {
        const XmlNode *n = nodes + i;
        r->place = n->type == XML_ELEMENT && n->first ? nodes[n->first].raw.p : n->raw.p + n->raw.len;
        if (n->type == XML_ELEMENT) {
            if (r->max_depth && ++depth > r->max_depth) return bad_document(r, 0xc00ce587, L"XML nesting limit exceeded");
            TRY(begin_element(r, i));
            if (n->first) {
                i = n->first;
                continue;
            }
            TRY(end_element(r, i));
            if (r->max_depth) --depth;
        } else if (n->type == XML_TEXT) {
            if (h && n->value.len) TRY(CALL(h, 10, (void *, const u16 *, int), TEXT(n->value)));
        } else if (n->type == XML_CDATA) {
            if (lexical) TRY(CALL(lexical, 7, (void *)));
            if (h && n->value.len) TRY(CALL(h, 10, (void *, const u16 *, int), TEXT(n->value)));
            if (lexical) TRY(CALL(lexical, 8, (void *)));
        } else if (n->type == XML_COMMENT) {
            if (lexical) TRY(CALL(lexical, 9, (void *, const u16 *, int), TEXT(n->value)));
        } else if (n->type == XML_PI && !sax_is(n->name, L"xml")) {
            if (h) TRY(CALL(h, 12, (void *, const u16 *, int, const u16 *, int), TEXT(n->name), TEXT(n->value)));
        }
        while (!nodes[i].next && nodes[i].parent) {
            i = nodes[i].parent;
            TRY(end_element(r, i));
            if (r->max_depth) --depth;
        }
        i = nodes[i].next;
    }
    return h ? CALL(h, 5, (void *)) : 0;
}
static u32 finish(Reader *r, XmlTree *tree) {
    void *h = r->handlers[ON_CONTENT];
    u32 hr;
    if (tree) {
        const XmlNode *first = tree->nodes + tree->nodes[0].first;
        SysFreeString(r->declaration);
        r->declaration = first->type == XML_PI && sax_is(first->name, L"xml")
                             ? SysAllocStringLen(first->value.p, first->value.len) : NULL;
        r->tree = tree;
        hr = report(r);
        while (r->scope) {
            Binding *b = r->scope;
            r->scope = b->outer;
            free(b);
        }
        r->tree = NULL;
        xml_release(tree);
    } else {
        hr = r->error.code >> 31 ? r->error.code : FAILED;
        if (h) CALL(h, 3, (void *, void *), &r->locator);
        bad_document(r, hr, r->error.reason ? r->error.reason : L"Invalid XML document");
    }
    r->busy = 0;
    return hr >> 31 ? hr : 0;
}
static u32 parse_bytes(Reader *r, const u8 *data, u32 n) {
    if (r->max_size && n / 1024 >= r->max_size) {
        r->error = (XmlError){.code = 0xc00ce586, .reason = L"XML size limit exceeded"};
        return finish(r, NULL);
    }
    return finish(r, xml_parse_file(data, n, 1, &r->error));
}
static u32 parse_stream(Reader *r, void *stream) {
    u8 *data = NULL;
    u32 used = 0, room = 0, hr;
    for (;;) {
        if (used == room) {
            u32 next = room ? 2 * room : 65536;
            u8 *grown = next <= 2 * XML_BYTE_LIMIT ? realloc(data, next) : NULL;
            if (!grown) {
                hr = NOMEM;
                break;
            }
            data = grown;
            room = next;
        }
        u32 got = 0;
        hr = CALL(stream, 3, (void *, void *, u32, u32 *), data + used, room - used, &got);
        if (hr >> 31 || !got) break;
        used += got;
    }
    if (hr >> 31) r->busy = 0;
    else hr = parse_bytes(r, data, used);
    free(data);
    return hr;
}
static u32 begin(Reader *r) {
    int idle = 0;
    return __atomic_compare_exchange_n(&r->busy, &idle, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED) ? 0 : FAILED;
}
static u32 API rd_parse(Reader *r, Variant v) {
    const Variant *from = v.type == (VT_BYREF | VT_VARIANT) && v.object ? v.object : &v;
    void *stream = NULL;
    TRY(begin(r));
    if (from->type == VT_BSTR || from->type == (VT_BYREF | VT_BSTR)) {
        const u16 *s = from->type == VT_BSTR ? from->string : *(u16 **)from->object;
        return finish(r, xml_parse(s ? s : sax_empty, SysStringLen(s), 1, &r->error));
    }
    if (from->type == (VT_ARRAY | VT_UI1) && from->object) {
        const SafeArray *a = from->object;
        if (a->dims == 1) return parse_bytes(r, a->data, a->bounds[0].count);
    } else if ((from->type == VT_UNKNOWN || from->type == VT_DISPATCH) && from->object) {
        Unknown *object = from->object;
        if (!(object->vt->query(object, &sax_sequential_id, &stream) >> 31) ||
            !(object->vt->query(object, &sax_stream_id, &stream) >> 31)) {
            u32 hr = parse_stream(r, stream);
            sax_drop(stream);
            return hr;
        }
    }
    r->busy = 0;
    return BAD_ARG;
}
static u32 API rd_parse_url(Reader *r, const u16 *url) {
    static const u16 scheme[] = L"file:///";
    u16 path[520];
    u32 n = 0, i = 0;
    int64_t size = 0;
    if (!url) return BAD_ARG;
    while (scheme[i] && (url[i] | (i < 4 ? 32 : 0)) == scheme[i]) ++i;
    if (scheme[i]) {
        // Only files. An address with another scheme sax_is not fetched.
        for (i = 0; url[i]; ++i)
            if (i > 1 && url[i] == ':' && url[i + 1] == '/' && url[i + 2] == '/') return UNSUPPORTED;
        i = 0;
    }
    int address = i != 0;
    for (; url[i]; ++i) {
        u16 c = url[i];
        if (address && c == '%') {
            u32 value = 0;
            for (unsigned k = 0; k < 2; ++k) {
                u16 d = url[++i];
                u32 digit = d >= '0' && d <= '9' ? d - '0' : (u32)((d | 32) - 'a') < 6 ? (d | 32) - 'a' + 10u : 16;
                if (digit > 15) return BAD_ARG;
                value = 16 * value + digit;
            }
            if (value > 127) return UNSUPPORTED;
            c = (u16)value;
        }
        if (n == 519) return 0x800700ceu;
        path[n++] = address && c == '/' ? '\\' : c;
    }
    path[n] = 0;
    TRY(begin(r));
    uintptr_t file = CreateFileW(path, 0x80000000u, 7, NULL, 3, 0, 0);
    u32 hr = 0, used = 0;
    u8 *data = NULL;
    if (file == UINTPTR_MAX) hr = 0x80070000u | GetLastError();
    else {
        if (!GetFileSizeEx(file, &size)) hr = 0x80070000u | GetLastError();
        else if (size > 2 * XML_BYTE_LIMIT || !(data = malloc((size_t)size + 1))) hr = NOMEM;
        while (!hr && used < size) {
            u32 got = 0;
            if (!ReadFile(file, data + used, (u32)size - used, &got, NULL)) hr = 0x80070000u | GetLastError();
            else if (!got) break;
            used += got;
        }
        CloseHandle(file);
    }
    if (hr) r->busy = 0;
    else hr = parse_bytes(r, data, used);
    free(data);
    return hr;
}
static const void *const reader_methods[] = {
    rd_query, rd_add, rd_release, rd_get_feature, rd_put_feature, rd_get_property, rd_put_property,
    rd_get_resolver, rd_put_resolver, rd_get_content, rd_put_content, rd_get_dtd, rd_put_dtd,
    rd_get_error, rd_put_error, rd_get_base, rd_put_base, rd_get_secure, rd_put_secure, rd_parse, rd_parse_url
};

void *sax_reader_new(void) {
    Reader *r = malloc(sizeof *r);
    if (r) *r = (Reader){.vt = reader_methods, .locator = locator_methods, .refs = 1,
                         .features = NAMESPACES | PREFIXES | NO_DTD, .max_depth = 256};
    return r;
}
