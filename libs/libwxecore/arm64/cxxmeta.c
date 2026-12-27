// SPDX-License-Identifier: MIT
// ARM64 C++ exception metadata reader. FH3 uses the PE32+ relative layout
// emitted by clang-cl. FH4 uses the compressed ehdata4_export.h format.
// Read fields bytewise: FH4 RVAs are not necessarily aligned.
#include "cxxmeta.h"

enum { STATES = 4096, TRIES = 1024, HANDLERS = 4096, IPS = 65536 };
typedef struct {
    const Image *img;
    U32 pos, end;
} Reader;

static Reader reader(const CxxMeta *m, U32 rva) {
    return (Reader){&m->image, rva, 0};
}

// Validate each new window against VirtualQuery, falling back to the exact
// field size at protection boundaries. Never speculatively load five bytes
// for a one-byte compressed integer at the end of a mapping.
static const U8 *take(Reader *r, U32 n) {
    const Image *img = r->img;
    U32 at = r->pos;
    if (!at || at >= img->size || n > img->size - at) return 0;
    U64 address = img->base + at;
    if (r->end < at + n) {
        U32 bytes = img->size - at;
        if (bytes > 256) bytes = 256;
        if (!wxe_span(img, address, bytes, 0)) {
            if (!wxe_span(img, address, n, 0)) return 0;
            bytes = n;
        }
        r->end = at + bytes;
    }
    r->pos += n;
    return (const U8 *)address;
}

static int byte(Reader *r, U32 *value) {
    const U8 *p = take(r, 1);
    if (!p) return 0;
    *value = *p;
    return 1;
}

static int word(Reader *r, U32 *value) {
    const U8 *p = take(r, 4);
    if (!p) return 0;
    *value = p[0] | (U32)p[1] << 8 | (U32)p[2] << 16 | (U32)p[3] << 24;
    return 1;
}

static int number(Reader *r, U32 *value) {
    U32 v;
    if (!byte(r, &v)) return 0;
    U32 extra = 0;
    while (extra < 4 && (v & (1u << extra))) ++extra;
    if (extra == 4) return v == 15 && word(r, value);
    for (U32 i = 1; i <= extra; ++i) {
        U32 b;
        if (!byte(r, &b)) return 0;
        v |= b << (8 * i);
    }
    *value = v >> (extra + 1);
    return 1;
}

static int executable(const CxxMeta *m, U32 rva) {
    return rva && !(rva & 3) && rva < m->image.size &&
           wxe_span(&m->image, m->image.base + rva, 4, 1);
}

static int entry(const CxxMeta *m, Reader *r, CxxTry *out) {
    U32 low, high, last, count, array;
    if (m->version == 3) {
        if (!word(r, &low) || !word(r, &high) || !word(r, &last) ||
            !word(r, &count) || !word(r, &array)) return 0;
    } else {
        if (!number(r, &low) || !number(r, &high) || !number(r, &last) ||
            !word(r, &array)) return 0;
        Reader h = reader(m, array);
        if (!number(&h, &count)) return 0;
        array = h.pos;
    }
    if (low > high || high >= last || last >= m->states ||
        !count || count > HANDLERS || !array || array >= m->image.size) return 0;
    *out = (CxxTry){(int)low, (int)high, (int)last, count, array};
    return 1;
}

static int handler(const CxxMeta *m, Reader *r, CxxCatch *out) {
    CxxCatch c = {0};
    U32 dest = 0;
    if (m->version == 3) {
        U32 parent;
        if (!word(r, &c.flags) || !word(r, &c.type) || !word(r, &dest) ||
            !word(r, &c.handler) || !word(r, &parent)) return 0;
        c.parent = (int)parent;
    } else {
        U32 flags;
        if (!byte(r, &flags) || flags >= 0x30) return 0;
        if ((flags & 1) && !number(r, &c.flags)) return 0;
        if ((flags & 2) && (!word(r, &c.type) || !c.type)) return 0;
        if ((flags & 4) && !number(r, &dest)) return 0;
        if (!word(r, &c.handler)) return 0;
        c.count = flags >> 4;
        for (U32 i = 0; i < c.count; ++i) {
            U32 address;
            if (flags & 8) {
                if (!word(r, &address)) return 0;
            } else {
                if (!number(r, &address) || address >= m->image.size - m->begin) return 0;
                address += m->begin;
            }
            if (!executable(m, address)) return 0;
            c.continuation[i] = address;
        }
    }
    c.dest = (int)dest;
    if ((c.flags & ~0x5fu) || !executable(m, c.handler)) return 0;
    if (c.type && (c.type >= m->image.size ||
        !wxe_span(&m->image, m->image.base + c.type, 17, 0))) return 0;
    *out = c;
    return 1;
}

int cxx_try(const CxxMeta *m, U32 index, CxxTry *t) {
    if (!m || !t || index >= m->tries || index >= TRIES) return 0;
    Reader r = reader(m, m->try_map);
    CxxTry item;
    for (U32 i = 0; i <= index; ++i)
        if (!entry(m, &r, &item)) return 0;
    *t = item;
    return 1;
}

int cxx_catch(const CxxMeta *m, const CxxTry *t, U32 index, CxxCatch *c) {
    if (!m || !t || !c || index >= t->count || index >= HANDLERS) return 0;
    Reader r = reader(m, t->handlers);
    CxxCatch item;
    for (U32 i = 0; i <= index; ++i)
        if (!handler(m, &r, &item)) return 0;
    *c = item;
    return 1;
}

// A compressed unwind entry points backward in bytes, unlike the signed
// state number in FH3. The missing initial state -1 has a virtual byte
// immediately before the first entry.
static int transition(const CxxMeta *m, Reader *r, U32 state, CxxStep *out, U32 *back) {
    CxxStep s = {0};
    U32 code;
    if (m->version == 3) {
        if (!word(r, &code) || !word(r, &s.action)) return 0;
        s.next = (int)code;
        if (s.next < -1 || s.next >= (int)state) return 0;
        s.kind = s.action ? 3 : 0;
    } else {
        U32 pos = r->pos;
        if (!number(r, &code)) return 0;
        U32 distance = code >> 2;
        if (!distance || distance > pos - m->cleanup + 1) return 0;
        *back = pos - distance;
        s.kind = code & 3;
        if (s.kind && !word(r, &s.action)) return 0;
        if (s.kind == 1 || s.kind == 2) {
            U32 object;
            if (!number(r, &object)) return 0;
            s.object = (int)object;
        }
    }
    *out = s;
    return 1;
}

// Mark valid target bytes in a small bitmap instead of repeatedly scanning
// the whole unwind map during validation. An entry uses at most 5+4+5 bytes.
enum { COMPACT_STATES = 1536 };
static int transitions(const CxxMeta *m) {
    U8 marks[COMPACT_STATES * 14 / 8] = {0};
    Reader r = reader(m, m->cleanup);
    for (U32 i = 0; i < m->states; ++i) {
        U32 pos = r.pos - m->cleanup, back = 0;
        CxxStep s;
        if (!transition(m, &r, i, &s, &back) || (s.kind && !executable(m, s.action))) return 0;
        if (m->version == 4) {
            if (back >= m->cleanup) {
                U32 j = back - m->cleanup;
                if (!(marks[j / 8] & (1u << (j & 7)))) return 0;
            }
            marks[pos / 8] |= (U8)(1u << (pos & 7));
        }
    }
    return 1;
}

int cxx_step(const CxxMeta *m, int state, CxxStep *s) {
    if (!m || !s || state < 0 || (U32)state >= m->states || state >= STATES) return 0;
    Reader r = reader(m, m->cleanup);
    CxxStep item;
    U32 back = 0;
    if (m->version == 3) {
        if (r.pos >= m->image.size || (U32)state * 8 >= m->image.size - r.pos) return 0;
        r.pos += (U32)state * 8;
        if (!transition(m, &r, (U32)state, &item, &back)) return 0;
    } else {
        for (int i = 0; i <= state; ++i)
            if (!transition(m, &r, (U32)i, &item, &back)) return 0;
        item.next = -1;
        if (back >= m->cleanup) {
            Reader cursor = reader(m, m->cleanup);
            int i = 0;
            while (cursor.pos < back && i < state) {
                CxxStep unused;
                U32 distance;
                if (!transition(m, &cursor, (U32)i++, &unused, &distance)) return 0;
            }
            if (cursor.pos != back || i >= state) return 0;
            item.next = i;
        }
    }
    if (item.kind && !executable(m, item.action)) return 0;
    *s = item;
    return 1;
}

static int fixed(CxxMeta *m, Reader *r, U32 *ips, U32 *count) {
    U32 magic, help, types;
    if (!word(r, &magic) || (magic & 0x1fffffffu) != 0x19930522u ||
        !word(r, &m->states) || !word(r, &m->cleanup) || !word(r, &m->tries) ||
        !word(r, &m->try_map) || !word(r, count) || !word(r, ips) ||
        !word(r, &help) || !word(r, &types) || !word(r, &m->flags)) return 0;
    return !types && !(m->flags & ~5u) && m->states <= STATES;
}

static int compact(CxxMeta *m, Reader *r, U32 *ips, U32 *count) {
    U32 h, bbt;
    if (!byte(r, &h) || (h & 128)) return 0;
    m->is_catch = h & 1;
    m->flags = ((h >> 5) & 1) | ((h >> 4) & 4);
    if ((h & 4) && !number(r, &bbt)) return 0;
    if (h & 8) {
        U32 at;
        if (!word(r, &at)) return 0;
        Reader u = reader(m, at);
        if (!number(&u, &m->states) || m->states > COMPACT_STATES) return 0;
        m->cleanup = u.pos;
    }
    if (h & 16) {
        U32 at;
        if (!word(r, &at)) return 0;
        Reader t = reader(m, at);
        if (!number(&t, &m->tries)) return 0;
        m->try_map = t.pos;
    }
    if (!word(r, ips)) return 0;
    if (m->is_catch) {
        U32 parent;
        if (!number(r, &parent)) return 0;
        m->parent = (int)parent;
    }
    if (h & 2) {
        // Separated contributions each have their own delta origin.
        Reader pieces = reader(m, *ips);
        U32 n, selected = 0;
        if (!number(&pieces, &n) || n > IPS) return 0;
        for (U32 i = 0; i < n; ++i) {
            U32 start, map;
            if (!word(&pieces, &start) || !word(&pieces, &map) ||
                !start || (start & 3) || start >= m->image.size || !map || map >= m->image.size) return 0;
            if (start == m->begin) {
                if (selected) return 0;
                selected = map;
            }
        }
        if (!selected) return 0;
        *ips = selected;
    }
    if (!*ips) return !m->tries && !m->states;
    Reader ip = reader(m, *ips);
    if (!number(&ip, count)) return 0;
    *ips = ip.pos;
    return 1;
}

static int ip_state(CxxMeta *m, U32 ips, U32 count, U32 pc) {
    if (count > IPS || (!count && (m->tries || m->states))) return 0;
    Reader r = reader(m, ips);
    U32 last = m->version == 3 ? 0 : m->begin;
    for (U32 i = 0; i < count; ++i) {
        U32 ip, state;
        if (m->version == 3) {
            if (!word(&r, &ip) || !word(&r, &state) || ip < last) return 0;
        } else {
            if (!number(&r, &ip) || !number(&r, &state) || ip > m->image.size - last) return 0;
            ip += last;
            --state;
        }
        if (!ip || (ip & 3) || ip > m->image.size || (state != ~0u && state >= m->states)) return 0;
        if (ip <= pc) m->state = (int)state;
        last = ip;
    }
    return 1;
}

int cxx_open(CxxMeta *out, const Image *img, U32 version, const U8 *handler_data, U32 begin, U32 pc) {
    if (!out || !img || !img->base || img->base + img->size < img->base ||
        (version != 3 && version != 4) || (U64)handler_data - img->base >= img->size ||
        pc < begin || !begin || (begin & 3) || (pc & 3) || pc >= img->size) return 0;
    CxxMeta m = {.image = *img, .version = version, .begin = begin, .state = -1, .floor = -1};
    Reader data = reader(&m, (U32)((U64)handler_data - img->base));
    if (!word(&data, &m.info)) return 0;
    Reader r = reader(&m, m.info);
    U32 ips = 0, count = 0;
    if (version == 3 ? !fixed(&m, &r, &ips, &count) : !compact(&m, &r, &ips, &count)) return 0;
    if (m.tries > TRIES || !ip_state(&m, ips, count, pc) || !transitions(&m)) return 0;
    Reader tries = reader(&m, m.try_map);
    U32 budget = HANDLERS;
    for (U32 i = 0; i < m.tries; ++i) {
        CxxTry t;
        if (!entry(&m, &tries, &t) || t.count > budget) return 0;
        budget -= t.count;
        Reader handlers = reader(&m, t.handlers);
        for (U32 j = 0; j < t.count; ++j) {
            CxxCatch c;
            if (!handler(&m, &handlers, &c)) return 0;
            if (c.handler == begin) {
                m.is_catch = 1;
                m.floor = t.high + 1;
                if (version == 3) m.parent = c.parent;
            }
        }
    }
    *out = m;
    return 1;
}
