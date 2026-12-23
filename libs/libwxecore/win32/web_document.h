// SPDX-License-Identifier: MIT
// The document of the WebBrowser control. Programs fill it with write or
// IPersistStreamInit::Load. It shows the title and the plain text of the
// markup; there is no element tree, no style and no script behind it.
#pragma once
int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
static const u32 id_document[4] = {0x626fc520, 0x11cfa41e, 0xa00031a7, 0x372608c9},
                 id_document2[4] = {0x332c4425, 0x11d026cb, 0xc00083b4, 0x1901d94f},
                 id_html_class[4] = {0x25336920, 0x11cf03f9, 0xaa00d08f, 0x136f6800};
enum { DOC_MAIN, DOC_STREAM, DOC_FACES };
enum { MARKUP_LIMIT = 4 << 20 }; // UTF-16 units
typedef struct Document {
    const void *const *table[DOC_FACES];
    int references, open, touched;
    struct Browser *owner; // NULL once the control or its page is gone
    u16 *markup, *text, *title;
    u32 used, room;
} Document;
static void document_shown(Document *);
static const u16 *document_address(const Document *);
#define DOC(self, as) ((Document *)((u8 *)(self) - sizeof(void *) * (as)))

static void document_clear(Document *d) {
    free(d->markup), free(d->text);
    SysFreeString(d->title);
    d->markup = d->text = NULL, d->title = NULL;
    d->used = d->room = 0;
}
static u32 document_release(Document *d) {
    int left = __atomic_sub_fetch(&d->references, 1, __ATOMIC_ACQ_REL);
    if (left) return (u32)left;
    document_clear(d);
    free(d);
    return 0;
}
static u32 document_query(Document *d, const void *id, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!id) return BAD_ARG;
    int as = same(id, id_unknown) || same(id, id_dispatch) || same(id, id_document) || same(id, id_document2) ? DOC_MAIN
             : same(id, id_persist) || same(id, id_stream)                                                  ? DOC_STREAM
                                                                                                            : -1;
    if (as < 0) return NO_INTERFACE;
    __atomic_add_fetch(&d->references, 1, __ATOMIC_RELAXED);
    *out = &d->table[as];
    return 0;
}

// ---- markup to text ----
static int document_append(Document *d, const u16 *text, u32 count) {
    if (count > MARKUP_LIMIT - d->used) return 0;
    if (d->used + count + 1 > d->room) {
        u32 room = (d->used + count + 1) * 2;
        u16 *more = malloc((size_t)room * 2);
        if (!more) return 0;
        if (d->markup) __builtin_memcpy(more, d->markup, (size_t)d->used * 2);
        free(d->markup);
        d->markup = more, d->room = room;
    }
    if (count) __builtin_memcpy(d->markup + d->used, text, (size_t)count * 2);
    d->markup[d->used += count] = 0;
    return 1;
}
// The element name behind '<' or '</', compared without case.
static int is_element(const u16 *s, const char *name) {
    const u16 *end = after(s, name);
    return end && !((fold(*end) >= 'a' && fold(*end) <= 'z') || (*end >= '0' && *end <= '9'));
}
static const u16 *read_entity(const u16 *s, u32 *code) { // s stands on '&'
    static const struct { const char *name; u16 code; } known[] = {{"amp;", '&'}, {"lt;", '<'}, {"gt;", '>'}, {"quot;", '"'},
                                                                  {"apos;", '\''}, {"nbsp;", 0xa0}, {"copy;", 0xa9},
                                                                  {"reg;", 0xae}, {"times;", 0xd7}, {"middot;", 0xb7},
                                                                  {"ndash;", 0x2013}, {"mdash;", 0x2014}, {"bull;", 0x2022},
                                                                  {"hellip;", 0x2026}, {"rsquo;", 0x2019}, {"euro;", 0x20ac}};
    for (u32 i = 0; i < sizeof known / sizeof *known; ++i) {
        const u16 *end = after(s + 1, known[i].name);
        if (end) return *code = known[i].code, end;
    }
    *code = '&';
    if (s[1] != '#') return s + 1;
    const u16 *at = s + 2;
    int hex = fold(*at) == 'x';
    at += hex;
    u32 value = 0, digits = 0;
    for (; digits < 8; ++at, ++digits) {
        u16 c = fold(*at);
        u32 digit = c >= '0' && c <= '9' ? c - '0' : hex && c >= 'a' && c <= 'f' ? c - 'a' + 10u : 99;
        if (digit == 99) break;
        value = value * (hex ? 16 : 10) + digit;
    }
    if (!digits || !value || value > 0x10ffff || (value >= 0xd800 && value < 0xe000)) return s + 1;
    *code = value;
    return *at == ';' ? at + 1 : at;
}
static void document_parse(Document *d) {
    static const char *const hidden[] = {"script", "style", "title", "noscript"};
    static const char *const breaks[] = {"br", "p", "div", "li", "tr", "h1", "h2", "h3", "h4", "h5", "h6", "table", "ul", "ol"};
    free(d->text);
    SysFreeString(d->title);
    d->title = NULL;
    if (!(d->text = malloc(((size_t)d->used * 2 + 1) * 2))) return;
    u32 n = 0, gap = 0; // gap: 1 for a pending space, 2 for a pending line break
    for (const u16 *s = d->markup; s && *s;) {
        u32 code = *s;
        if (*s == '<' && s[1] == '!' && s[2] == '-' && s[3] == '-') {
            for (s += 4; *s && !(*s == '-' && s[1] == '-' && s[2] == '>');) ++s;
            s += *s ? 3 : 0;
            continue;
        }
        if (*s == '<' && (s[1] == '/' || s[1] == '!' || s[1] == '?' || (fold(s[1]) >= 'a' && fold(s[1]) <= 'z'))) {
            const u16 *name = s + 1 + (s[1] == '/');
            for (u32 i = 0; i < sizeof breaks / sizeof *breaks; ++i)
                if (is_element(name, breaks[i])) gap = 2;
            const char *skip = NULL;
            for (u32 i = 0; s[1] != '/' && i < sizeof hidden / sizeof *hidden; ++i)
                if (is_element(name, hidden[i])) skip = hidden[i];
            for (u16 quote = 0; *s && (quote || *s != '>'); ++s)
                quote = quote ? (*s == quote ? 0 : quote) : *s == '"' || *s == '\'' ? *s : 0;
            if (*s) ++s;
            if (!skip) continue;
            const u16 *from = s;
            while (*s && !(*s == '<' && s[1] == '/' && is_element(s + 2, skip))) ++s;
            if (skip == hidden[2] && !d->title) d->title = SysAllocStringLen(from, (u32)(s - from));
            continue;
        }
        if (*s == '&') s = read_entity(s, &code);
        else ++s;
        if (code == ' ' || (code >= 9 && code <= 13)) {
            if (!gap) gap = 1;
            continue;
        }
        if (n && gap) d->text[n++] = gap == 2 ? '\n' : ' ';
        gap = 0;
        if (code > 0xffff) {
            d->text[n++] = (u16)(0xd7c0 + (code >> 10));
            code = 0xdc00 | (code & 0x3ff);
        }
        d->text[n++] = (u16)code;
    }
    d->text[n] = 0;
}
static void document_finish(Document *d) {
    d->open = 0;
    document_parse(d);
    document_shown(d);
}

// ---- IHTMLDocument2 ----
#define D Document *d = DOC(s, DOC_MAIN)
static u32 doc_query(void *s, const void *id, void **out) { return document_query(DOC(s, DOC_MAIN), id, out); }
static u32 doc_add(void *s) { return (u32)__atomic_add_fetch(&DOC(s, DOC_MAIN)->references, 1, __ATOMIC_RELAXED); }
static u32 doc_release(void *s) { return document_release(DOC(s, DOC_MAIN)); }
static u32 doc_refuse(void) { return NOT_IMPL; }
static u32 doc_accept(void) { return 0; }
static u32 doc_count(void *s, u32 *n) { return (void)s, n ? (*n = 0, 0) : (u32)POINTER; }
static u32 doc_names(void *s, const void *id, const u16 *const *names, u32 count, u32 locale, int *out) {
    (void)s, (void)id, (void)names, (void)locale;
    if (!out) return POINTER;
    for (u32 i = 0; i < count; ++i) out[i] = -1;
    return NO_NAME;
}
static u32 doc_invoke(void) { return NO_MEMBER; }
static u32 doc_nothing(void *s, void **out) { return (void)s, out ? (*out = NULL, 0) : (u32)POINTER; }
static u32 doc_text(u16 **out, const u16 *text) {
    if (!out) return POINTER;
    return (*out = SysAllocStringLen(text ? text : L"", length(text))) ? 0 : (u32)NOMEM;
}
static u32 doc_get_title(void *s, u16 **out) { D; return doc_text(out, d->title); }
static u32 doc_put_title(void *s, const u16 *text) { D; return put(&d->title, text) ? 0 : (u32)NOMEM; }
static u32 doc_ready(void *s, u16 **out) { D; return doc_text(out, d->open ? L"loading" : L"complete"); }
static u32 doc_url(void *s, u16 **out) { D; return doc_text(out, document_address(d)); }
static u32 doc_charset(void *s, u16 **out) { return (void)s, doc_text(out, L"unicode"); }
static u32 doc_empty(void *s, u16 **out) { return (void)s, doc_text(out, L""); }
static u32 doc_put_line(void *s, SafeArray *values, int line) {
    D;
    int32_t low, high;
    if (!values || SafeArrayGetDim(values) != 1 || SafeArrayGetLBound(values, 1, &low) || SafeArrayGetUBound(values, 1, &high))
        return BAD_ARG;
    // Writing to a finished page starts a new one.
    if (!d->open) document_clear(d), d->open = 1;
    d->touched = 1;
    for (int32_t i = low; i <= high; ++i) {
        Variant v = {0}, text = {0};
        u32 hr = SafeArrayGetElement(values, &i, &v);
        if (!hr) hr = VariantChangeType(&text, &v, 0, VT_BSTR);
        if (!hr && !document_append(d, text.string ? text.string : L"", length(text.string))) hr = NOMEM;
        VariantClear(&text), VariantClear(&v);
        if (hr) return hr;
    }
    return !line || document_append(d, L"\n", 1) ? 0 : (u32)NOMEM;
}
static u32 doc_write(void *s, SafeArray *values) { return doc_put_line(s, values, 0); }
static u32 doc_write_line(void *s, SafeArray *values) { return doc_put_line(s, values, 1); }
static u32 doc_open(void *s, const u16 *type, Variant name, Variant features, Variant replace, void **out) {
    D;
    (void)type, (void)name, (void)features, (void)replace;
    document_clear(d);
    d->open = d->touched = 1;
    if (out) retain(*out = s);
    return 0;
}
static u32 doc_close(void *s) {
    D;
    if (d->open) document_finish(d);
    return 0;
}
static u32 doc_string(void *s, u16 **out) { return (void)s, doc_text(out, L"[object HTMLDocument]"); }

// ---- IPersistStreamInit ----
#define L_ Document *d = DOC(s, DOC_STREAM)
static u32 load_query(void *s, const void *id, void **out) { return document_query(DOC(s, DOC_STREAM), id, out); }
static u32 load_add(void *s) { return doc_add(&DOC(s, DOC_STREAM)->table[DOC_MAIN]); }
static u32 load_release(void *s) { return document_release(DOC(s, DOC_STREAM)); }
static u32 load_class(void *s, void *out) {
    (void)s;
    if (!out) return POINTER;
    __builtin_memcpy(out, id_html_class, 16);
    return 0;
}
static u32 load_clean(void) { return 1; }
static u32 load_new(void *s) {
    L_;
    document_clear(d);
    d->touched = 1;
    document_finish(d);
    return 0;
}
static u32 load_stream(void *s, void *stream) {
    L_;
    if (!stream) return POINTER;
    u8 *bytes = NULL;
    u32 used = 0, room = 0, hr = 0;
    for (;;) {
        if (room - used < 4096) {
            u8 *more = room < 2 * MARKUP_LIMIT ? malloc(room = room ? room * 2 : 16384) : NULL;
            if (!more) {
                hr = NOMEM;
                break;
            }
            if (used) __builtin_memcpy(more, bytes, used);
            free(bytes);
            bytes = more;
        }
        u32 got = 0;
        hr = METHOD(stream, 3, void *, u32, u32 *)(stream, bytes + used, room - used, &got);
        if ((int)hr < 0 || !got) break;
        used += got;
    }
    if ((int)hr >= 0) {
        document_clear(d);
        d->touched = 1;
        hr = 0;
        if (used >= 2 && bytes[0] == 0xff && bytes[1] == 0xfe) {
            if (!document_append(d, (const u16 *)(bytes + 2), (used - 2) / 2)) hr = NOMEM;
        } else if (used) {
            u32 mark = used >= 3 && bytes[0] == 0xef && bytes[1] == 0xbb && bytes[2] == 0xbf ? 3 : 0;
            const char *from = (const char *)bytes + mark;
            u32 page = 65001, flags = 8; // UTF-8, or else the system's code page
            int count = MultiByteToWideChar(page, flags, from, (int)(used - mark), NULL, 0);
            if (!count) page = flags = 0, count = MultiByteToWideChar(page, flags, from, (int)(used - mark), NULL, 0);
            u16 *wide = count > 0 ? malloc((size_t)count * 2) : NULL;
            if (wide) MultiByteToWideChar(page, flags, from, (int)(used - mark), wide, count);
            if (count > 0 && (!wide || !document_append(d, wide, (u32)count))) hr = NOMEM;
            free(wide);
        }
        if (!hr) document_finish(d);
    }
    free(bytes);
    return hr;
}
static u32 load_size(void *s, uint64_t *out) { return (void)s, out ? (*out = 0, 0) : (u32)POINTER; }

#define NO5 doc_refuse, doc_refuse, doc_refuse, doc_refuse, doc_refuse
#define NO10 NO5, NO5
static const void *const document_table[] = {
    doc_query, doc_add, doc_release, doc_count, doc_refuse, doc_names, doc_invoke,
    // Collections of elements, body and active element: nothing to give.
    doc_nothing, doc_nothing, doc_nothing, doc_nothing, doc_nothing, doc_nothing, doc_nothing, doc_nothing, doc_nothing,
    doc_put_title, doc_get_title, doc_nothing, doc_accept, doc_refuse, doc_nothing, doc_ready, doc_nothing, doc_nothing,
    doc_nothing,
    /* 26, colours */ NO10, /* 36 */ doc_empty, doc_nothing, doc_empty, doc_refuse, doc_url, doc_refuse, doc_empty,
    /* 43, cookie */ doc_accept, doc_empty, doc_accept, doc_refuse, doc_accept, doc_charset, doc_accept, doc_charset,
    /* 51 */ doc_empty, doc_empty, doc_empty, doc_empty, doc_empty, doc_empty, doc_empty, doc_empty,
    /* 59 */ doc_write, doc_write_line, doc_open, doc_close, doc_accept,
    /* 64, commands */ NO5, doc_refuse, doc_refuse, doc_refuse, doc_refuse,
    /* 73, event handlers */ NO10, NO10, NO10, doc_refuse, doc_refuse, doc_refuse, doc_refuse,
    /* 107 */ doc_refuse, doc_nothing, doc_nothing, doc_refuse, doc_refuse, doc_refuse, doc_refuse, doc_string, doc_refuse};
_Static_assert(sizeof document_table == 116 * sizeof(void *), "IHTMLDocument2");
static const void *const load_table[] = {load_query, load_add, load_release, load_class, load_clean, load_stream, doc_refuse,
                                         load_size, load_new};
static Document *document_create(struct Browser *owner) {
    Document *d = malloc(sizeof *d);
    if (!d) return NULL;
    *d = (Document){.table = {document_table, load_table}, .references = 1, .owner = owner};
    return d;
}
