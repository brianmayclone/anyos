// SPDX-License-Identifier: MIT
// MXXMLWriter: writes the events of a reader or a program as text.
#include "sax.h"
int API WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

enum { CONTENT, LEXICAL, DTD, DECL, ERRORS, SIDES, UNITS = 4096 };
typedef struct {
    const void *vt, *sides[SIDES];
    u32 refs, page, depth, used, room, error;
    int16_t bom, indent, standalone, omit, raw;
    int pending, text, newline, cdata, in_dtd;
    void *stream;
    u16 *encoding, *version, *buffer;
} Writer;
static Writer *side(void *p, unsigned which) { return (Writer *)((char *)p - offsetof(Writer, sides) - which * sizeof(void *)); }

static u32 write_out(Writer *w, int all) {
    u32 at = 0;
    if (!w->stream) return w->error;
    while (!w->error && at < w->used && (all || w->used - at >= UNITS)) {
        u32 n = w->used - at < UNITS ? w->used - at : UNITS, bytes, done = 0;
        if (n > 1 && (w->buffer[at + n - 1] & 0xfc00) == 0xd800) --n;
        char out[3 * 512];
        for (u32 end = at + n; at < end && !w->error;) {
            u32 part = end - at < 512 ? end - at : 512;
            if (part > 1 && (w->buffer[at + part - 1] & 0xfc00) == 0xd800) --part;
            const void *data = w->buffer + at;
            bytes = 2 * part;
            if (w->page != 1200) {
                // Characters outside the encoding become references in text
                // only, so they are a question mark here.
                int size = WideCharToMultiByte(w->page, 0, w->buffer + at, (int)part, out, sizeof out, NULL, NULL);
                if (size <= 0) return w->error = FAILED;
                data = out;
                bytes = (u32)size;
            }
            u32 hr = CALL(w->stream, 4, (void *, const void *, u32, u32 *), data, bytes, &done);
            if (hr >> 31 || done != bytes) w->error = hr >> 31 ? hr : WRITE_ERROR;
            at += part;
        }
    }
    for (u32 i = at; i < w->used; ++i) w->buffer[i - at] = w->buffer[i];
    w->used -= at;
    return w->error;
}
static u32 put(Writer *w, const u16 *s, u32 n) {
    if (w->error) return w->error;
    if (n > w->room - w->used) {
        u32 room = w->room ? w->room : 1024;
        while (room - w->used < n) {
            if (room >= 1u << 29) return w->error = NOMEM;
            room *= 2;
        }
        u16 *grown = realloc(w->buffer, 2 * (size_t)room);
        if (!grown) return w->error = NOMEM;
        w->buffer = grown;
        w->room = room;
    }
    for (u32 i = 0; i < n; ++i) w->buffer[w->used + i] = s[i];
    w->used += n;
    return w->used >= 2 * UNITS ? write_out(w, 0) : 0;
}
static u32 puts16(Writer *w, const u16 *s) { return put(w, s, sax_length(s)); }
static u32 escape(Writer *w, const u16 *s, u32 n, int attribute) {
    u32 start = 0;
    for (u32 i = 0; i < n; ++i) {
        const u16 *entity = s[i] == '&' ? L"&amp;" : s[i] == '<' ? L"&lt;" : s[i] == '>' ? L"&gt;" :
                            !attribute ? NULL : s[i] == '"' ? L"&quot;" : s[i] == '\n' ? L"&#xA;" :
                            s[i] == '\r' ? L"&#xD;" : s[i] == '\t' ? L"&#x9;" : NULL;
        if (!entity) continue;
        put(w, s + start, i - start);
        puts16(w, entity);
        start = i + 1;
    }
    return put(w, s + start, n - start);
}
static void quoted(Writer *w, const u16 *s, u32 n) {
    puts16(w, L"\"");
    put(w, s, n);
    puts16(w, L"\"");
}
static void close_start(Writer *w) {
    if (w->pending) puts16(w, L">");
    w->pending = 0;
}
static void new_line(Writer *w) {
    if (!w->indent || w->text) {
        w->text = 0;
        return;
    }
    if (!w->newline) puts16(w, L"\r\n");
    for (u32 i = 0; i < w->depth; ++i) puts16(w, L"\t");
    w->newline = 0;
}
static u32 write_end(Writer *w) { // at the end of a document or flush()
    return write_out(w, 1);
}

static u32 API wr_query(Writer *w, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    static const Id *const ids[SIDES] = {&sax_content_id, &sax_lexical_id, &sax_dtd_id, &sax_decl_id, &sax_error_id};
    if (sax_same(iid, &sax_unknown_id) || sax_same(iid, &sax_dispatch_id) || sax_same(iid, &sax_writer_id)) *out = w;
    for (unsigned i = 0; i < SIDES; ++i)
        if (sax_same(iid, ids[i])) *out = &w->sides[i];
    if (!*out) return NO_INTERFACE;
    __atomic_add_fetch(&w->refs, 1, __ATOMIC_RELAXED);
    return 0;
}
static u32 API wr_add(Writer *w) { return __atomic_add_fetch(&w->refs, 1, __ATOMIC_RELAXED); }
static u32 API wr_release(Writer *w) {
    u32 refs = __atomic_sub_fetch(&w->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        write_end(w);
        sax_drop(w->stream);
        SysFreeString(w->encoding);
        SysFreeString(w->version);
        free(w->buffer);
        free(w);
    }
    return refs;
}
#define SIDE(name, n) \
    static u32 API name##_query(void *p, const void *iid, void **out) { return wr_query(side(p, n), iid, out); } \
    static u32 API name##_add(void *p) { return wr_add(side(p, n)); } \
    static u32 API name##_release(void *p) { return wr_release(side(p, n)); }
SIDE(ct, CONTENT)
SIDE(lx, LEXICAL)
SIDE(dt, DTD)
SIDE(dc, DECL)
SIDE(er, ERRORS)

static void restart(Writer *w) {
    w->used = w->depth = w->error = 0;
    w->pending = w->text = w->cdata = w->in_dtd = 0;
    w->newline = 1; // nothing to separate from
}
static u32 API wr_put_output(Writer *w, Variant v) {
    const Variant *from = v.type == (VT_BYREF | VT_VARIANT) && v.object ? v.object : &v;
    void *stream = NULL;
    if (from->type == VT_UNKNOWN || from->type == VT_DISPATCH) {
        Unknown *object = from->object;
        if (object && object->vt->query(object, &sax_stream_id, &stream) >> 31 &&
            object->vt->query(object, &sax_sequential_id, &stream) >> 31) return UNSUPPORTED; // a document
    } else if (from->type != VT_EMPTY && from->type != VT_NULL && from->type != VT_BSTR) return BAD_ARG;
    write_end(w);
    sax_drop(w->stream);
    w->stream = stream;
    restart(w);
    return 0;
}
static u32 API wr_get_output(Writer *w, Variant *out) {
    if (!out) return POINTER;
    *out = (Variant){0};
    if (w->stream) {
        ((Unknown *)w->stream)->vt->add(w->stream);
        out->type = VT_UNKNOWN;
        out->object = w->stream;
        return 0;
    }
    if (!(out->string = SysAllocStringLen(w->used ? w->buffer : sax_empty, w->used))) return NOMEM;
    out->type = VT_BSTR;
    return 0;
}
static u32 encoding_page(const u16 *s) {
    static const struct { const char *name; u32 page; } known[] = {
        {"utf-8", 65001}, {"utf-16", 1200}, {"unicode", 1200}, {"us-ascii", 20127}, {"iso-8859-1", 28591}, {"windows-1252", 1252}
    };
    for (unsigned i = 0; i < sizeof known / sizeof *known; ++i) {
        const char *n = known[i].name;
        const u16 *p = s;
        while (*n && (*p >= 'A' && *p <= 'Z' ? *p + 32 : *p) == *n) ++p, ++n;
        if (!*n && !*p) return known[i].page;
    }
    return 0;
}
static u32 get_string(const u16 *s, u16 **out) {
    if (!out) return POINTER;
    return (*out = SysAllocString(s)) ? 0 : NOMEM;
}
static u32 API wr_put_encoding(Writer *w, u16 *s) {
    u32 page = s ? encoding_page(s) : 0;
    if (!page) return BAD_ARG;
    write_end(w);
    TRY(sax_set_string(&w->encoding, s));
    w->page = page;
    return 0;
}
static u32 API wr_get_encoding(Writer *w, u16 **out) { return get_string(w->encoding, out); }
static u32 API wr_put_version(Writer *w, u16 *s) { return s ? sax_set_string(&w->version, s) : BAD_ARG; }
static u32 API wr_get_version(Writer *w, u16 **out) { return get_string(w->version, out); }
#define FLAG(name) \
    static u32 API wr_put_##name(Writer *w, int16_t on) { w->name = on ? -1 : 0; return 0; } \
    static u32 API wr_get_##name(Writer *w, int16_t *on) { \
        if (!on) return POINTER; \
        *on = w->name; \
        return 0; \
    }
FLAG(bom)
FLAG(indent)
FLAG(standalone)
FLAG(omit)
FLAG(raw)
static u32 API wr_flush(Writer *w) { return write_end(w); }
static const void *const writer_methods[] = {
    wr_query, wr_add, wr_release, sax_type_info_count, sax_type_info, sax_names, sax_invoke,
    wr_put_output, wr_get_output, wr_put_encoding, wr_get_encoding, wr_put_bom, wr_get_bom,
    wr_put_indent, wr_get_indent, wr_put_standalone, wr_get_standalone, wr_put_omit, wr_get_omit,
    wr_put_version, wr_get_version, wr_put_raw, wr_get_raw, wr_flush
};

static u32 API ct_locator(void *p, void *locator) { (void)p, (void)locator; return 0; }
static u32 API ct_begin(void *p) {
    Writer *w = side(p, CONTENT);
    restart(w);
    if (w->stream && w->page == 1200 && w->bom) put(w, L"\xfeff", 1);
    if (w->omit) return w->error;
    puts16(w, L"<?xml version=\"");
    puts16(w, w->version);
    puts16(w, L"\" encoding=\"");
    puts16(w, w->stream ? w->encoding : L"UTF-16");
    puts16(w, w->standalone ? L"\" standalone=\"yes\"?>\r\n" : L"\" standalone=\"no\"?>\r\n");
    return w->error;
}
static u32 API ct_end(void *p) {
    Writer *w = side(p, CONTENT);
    return write_end(w);
}
static u32 API ct_prefix(void *p, const u16 *a, int an, const u16 *u, int un) {
    (void)p, (void)a, (void)an, (void)u, (void)un; // The attributes have it as well.
    return 0;
}
static u32 API ct_prefix_end(void *p, const u16 *a, int an) { (void)p, (void)a, (void)an; return 0; }
static u32 API ct_element(void *p, const u16 *u, int un, const u16 *l, int ln, const u16 *q, int qn, void *attributes) {
    Writer *w = side(p, CONTENT);
    // The text needs the qualified name only. MSXML 6, unlike older ones,
    // takes elements without namespace and local name; Word writes them.
    (void)u, (void)un, (void)l, (void)ln;
    if (!q || qn < 0) return BAD_ARG;
    close_start(w);
    new_line(w);
    puts16(w, L"<");
    put(w, q, (u32)qn);
    int count = 0;
    if (attributes) TRY(CALL(attributes, 3, (void *, int *), &count));
    for (int i = 0; i < count; ++i) {
        const u16 *s;
        int n;
        TRY(CALL(attributes, 6, (void *, int, const u16 **, int *), i, &s, &n));
        puts16(w, L" ");
        put(w, s, (u32)n);
        puts16(w, L"=\"");
        TRY(CALL(attributes, 13, (void *, int, const u16 **, int *), i, &s, &n));
        escape(w, s, (u32)n, 1);
        puts16(w, L"\"");
    }
    w->pending = 1;
    ++w->depth;
    return w->error;
}
static u32 API ct_element_end(void *p, const u16 *u, int un, const u16 *l, int ln, const u16 *q, int qn) {
    Writer *w = side(p, CONTENT);
    (void)u, (void)un, (void)l, (void)ln;
    if (!q || qn < 0) return BAD_ARG;
    if (w->depth) --w->depth;
    if (w->pending) {
        w->pending = 0;
        w->text = 0;
        return puts16(w, L"/>");
    }
    new_line(w);
    puts16(w, L"</");
    put(w, q, (u32)qn);
    return puts16(w, L">");
}
static u32 API ct_characters(void *p, const u16 *s, int n) {
    Writer *w = side(p, CONTENT);
    if (!s || n < 0) return BAD_ARG;
    close_start(w);
    if (!w->cdata) w->text = 1;
    return w->cdata || w->raw ? put(w, s, (u32)n) : escape(w, s, (u32)n, 0);
}
static u32 API ct_space(void *p, const u16 *s, int n) {
    Writer *w = side(p, CONTENT);
    if (!s || n < 0) return BAD_ARG;
    close_start(w);
    return put(w, s, (u32)n);
}
static u32 API ct_instruction(void *p, const u16 *t, int tn, const u16 *s, int n) {
    Writer *w = side(p, CONTENT);
    if (!t || tn < 0 || n < 0) return BAD_ARG;
    close_start(w);
    new_line(w);
    puts16(w, L"<?");
    put(w, t, (u32)tn);
    if (s && n) {
        puts16(w, L" ");
        put(w, s, (u32)n);
    }
    w->newline = 1;
    return puts16(w, L"?>\r\n");
}
static u32 API ct_skipped(void *p, const u16 *s, int n) {
    Writer *w = side(p, CONTENT);
    if (!s || n < 0) return BAD_ARG;
    close_start(w);
    puts16(w, L"&");
    put(w, s, (u32)n);
    return puts16(w, L";");
}
static const void *const writer_content[] = {
    ct_query, ct_add, ct_release, ct_locator, ct_begin, ct_end, ct_prefix, ct_prefix_end, ct_element,
    ct_element_end, ct_characters, ct_space, ct_instruction, ct_skipped
};

static void public_system(Writer *w, const u16 *pub, int pn, const u16 *sys, int sn) {
    if (pub && pn > 0) {
        puts16(w, L" PUBLIC ");
        quoted(w, pub, (u32)pn);
    }
    if (sys && sn > 0) {
        puts16(w, pub && pn > 0 ? L" " : L" SYSTEM ");
        quoted(w, sys, (u32)sn);
    }
}
static u32 API lx_dtd(void *p, const u16 *s, int n, const u16 *pub, int pn, const u16 *sys, int sn) {
    Writer *w = side(p, LEXICAL);
    if (!s || n < 0) return BAD_ARG;
    puts16(w, L"<!DOCTYPE ");
    put(w, s, (u32)n);
    public_system(w, pub, pn, sys, sn);
    w->in_dtd = 1;
    return puts16(w, L" [\r\n");
}
static u32 API lx_dtd_end(void *p) {
    Writer *w = side(p, LEXICAL);
    w->in_dtd = 0;
    w->newline = 1;
    return puts16(w, L"]>\r\n");
}
static u32 API lx_entity(void *p, const u16 *s, int n) { (void)p, (void)s, (void)n; return 0; }
static u32 API lx_cdata(void *p) {
    Writer *w = side(p, LEXICAL);
    close_start(w);
    new_line(w);
    w->cdata = 1;
    return puts16(w, L"<![CDATA[");
}
static u32 API lx_cdata_end(void *p) {
    Writer *w = side(p, LEXICAL);
    w->cdata = 0;
    return puts16(w, L"]]>");
}
static u32 API lx_comment(void *p, const u16 *s, int n) {
    Writer *w = side(p, LEXICAL);
    if (!s || n < 0) return BAD_ARG;
    close_start(w);
    new_line(w);
    puts16(w, L"<!--");
    put(w, s, (u32)n);
    return puts16(w, L"-->");
}
static const void *const writer_lexical[] = {
    lx_query, lx_add, lx_release, lx_dtd, lx_dtd_end, lx_entity, lx_entity, lx_cdata, lx_cdata_end, lx_comment
};
static u32 declare(Writer *w, const u16 *kind, const u16 *s, int n) {
    puts16(w, kind);
    return put(w, s, (u32)n);
}
static u32 API dt_notation(void *p, const u16 *s, int n, const u16 *pub, int pn, const u16 *sys, int sn) {
    Writer *w = side(p, DTD);
    if (!s || n < 0) return BAD_ARG;
    declare(w, L"<!NOTATION ", s, n);
    public_system(w, pub, pn, sys, sn);
    return puts16(w, L">\r\n");
}
static u32 API dt_unparsed(void *p, const u16 *s, int n, const u16 *pub, int pn, const u16 *sys, int sn, const u16 *t, int tn) {
    Writer *w = side(p, DTD);
    if (!s || n < 0) return BAD_ARG;
    declare(w, L"<!ENTITY ", s, n);
    public_system(w, pub, pn, sys, sn);
    if (t && tn > 0) declare(w, L" NDATA ", t, tn);
    return puts16(w, L">\r\n");
}
static const void *const writer_dtd[] = {dt_query, dt_add, dt_release, dt_notation, dt_unparsed};
static u32 API dc_element(void *p, const u16 *s, int n, const u16 *m, int mn) {
    Writer *w = side(p, DECL);
    if (!s || !m || n < 0 || mn < 0) return BAD_ARG;
    declare(w, L"<!ELEMENT ", s, n);
    declare(w, L" ", m, mn);
    return puts16(w, L">\r\n");
}
static u32 API dc_attribute(void *p, const u16 *e, int en, const u16 *a, int an, const u16 *t, int tn,
                            const u16 *d, int dn, const u16 *v, int vn) {
    Writer *w = side(p, DECL);
    if (!e || !a || en < 0 || an < 0) return BAD_ARG;
    declare(w, L"<!ATTLIST ", e, en);
    declare(w, L" ", a, an);
    if (t && tn > 0) declare(w, L" ", t, tn);
    if (d && dn > 0) declare(w, L" ", d, dn);
    if (v && vn > 0) {
        puts16(w, L" ");
        quoted(w, v, (u32)vn);
    }
    return puts16(w, L">\r\n");
}
static u32 API dc_internal(void *p, const u16 *s, int n, const u16 *v, int vn) {
    Writer *w = side(p, DECL);
    if (!s || !v || n < 0 || vn < 0) return BAD_ARG;
    declare(w, L"<!ENTITY ", s, n);
    puts16(w, L" ");
    quoted(w, v, (u32)vn);
    return puts16(w, L">\r\n");
}
static u32 API dc_external(void *p, const u16 *s, int n, const u16 *pub, int pn, const u16 *sys, int sn) {
    Writer *w = side(p, DECL);
    if (!s || n < 0) return BAD_ARG;
    declare(w, L"<!ENTITY ", s, n);
    public_system(w, pub, pn, sys, sn);
    return puts16(w, L">\r\n");
}
static const void *const writer_decl[] = {
    dc_query, dc_add, dc_release, dc_element, dc_attribute, dc_internal, dc_external
};
static u32 API er_report(void *p, void *locator, const u16 *text, u32 code) {
    (void)p, (void)locator, (void)text, (void)code;
    return UNSUPPORTED;
}
static const void *const writer_errors[] = {er_query, er_add, er_release, er_report, er_report, er_report};

u32 sax_writer_new(void **out) {
    Writer *w = malloc(sizeof *w);
    if (!w) return NOMEM;
    *w = (Writer){.vt = writer_methods, .refs = 1, .page = 1200, .bom = -1, .newline = 1,
                  .sides = {writer_content, writer_lexical, writer_dtd, writer_decl, writer_errors},
                  .encoding = SysAllocString(L"UTF-16"), .version = SysAllocString(L"1.0")};
    if (!w->encoding || !w->version) {
        wr_release(w);
        return NOMEM;
    }
    *out = w;
    return 0;
}
