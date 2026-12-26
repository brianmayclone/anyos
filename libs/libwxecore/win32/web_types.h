// SPDX-License-Identifier: MIT
// Reading and writing C structures by description.
static u32 scalar_size(u32 type) {
    static const u8 sizes[] = {
        [T_BOOL] = 4, [T_INT8] = 1, [T_INT16] = 2, [T_INT32] = 4, [T_INT64] = 8, [T_UINT8] = 1, [T_UINT16] = 2,
        [T_UINT32] = 4, [T_UINT64] = 8, [T_FLOAT] = 4, [T_DOUBLE] = 8, [T_DATETIME] = sizeof(DateTime),
        [T_GUID] = 16, [T_UNIQUE_ID] = sizeof(UniqueId), [T_STRING] = sizeof(Wide), [T_WSZ] = sizeof(void *),
        [T_BYTES] = sizeof(Bytes), [T_XML_STRING] = sizeof(Name), [T_QNAME] = sizeof(QName),
        [T_XML_BUFFER] = sizeof(void *), [T_DESCRIPTION] = sizeof(void *), [T_ENDPOINT] = sizeof(Endpoint),
        [T_ENUM] = 4, [T_DURATION] = sizeof(Duration), [T_ANY_ATTRIBUTES] = sizeof(AnyAttributes), [T_FAULT] = sizeof(Fault)
    };
    return type < COUNT(sizes) ? sizes[type] : 0;
}
static u32 type_size(u32 type, const void *d) {
    if (type == T_STRUCT || type == T_UNION || type == T_CUSTOM) return d ? *(const u32 *)d : 0;
    return scalar_size(type);
}
// These are pointers already; the pointer options do not add another one.
static int is_pointer(u32 type) { return type == T_WSZ || type == T_XML_BUFFER || type == T_DESCRIPTION; }
static Name trimmed(Name t) {
    while (t.length && blank(*t.bytes)) ++t.bytes, --t.length;
    while (t.length && blank(t.bytes[t.length - 1])) --t.length;
    return t;
}
#define VALUE(text) fail(e, WS_FORMAT, text)
static int digits(Name *t, u32 min, u32 max, u64 *out) {
    u32 n = 0;
    for (*out = 0; n < t->length && n < max && t->bytes[n] - '0' < 10u; ++n) *out = *out * 10 + t->bytes[n] - '0';
    t->bytes += n;
    t->length -= n;
    return n >= min ? (int)n : 0;
}
static int skip(Name *t, u8 c) {
    if (!t->length || *t->bytes != c) return 0;
    ++t->bytes;
    --t->length;
    return 1;
}
static u32 parse_integer(Name t, u32 type, const void *d, void *out, WebError *e) {
    int is_signed = type <= T_INT64;
    int negative = skip(&t, '-');
    if (!negative) skip(&t, '+');
    if (!t.length) return VALUE("A number is not valid.");
    u64 v = 0;
    for (; t.length; --t.length, ++t.bytes) {
        u32 digit = *t.bytes - '0';
        if (digit > 9) return VALUE("A number is not valid.");
        if (v > (~0ull - digit) / 10) return VALUE("A number is out of range.");
        v = v * 10 + digit;
    }
    u32 size = scalar_size(type), bits = size * 8;
    u64 top = is_signed ? (1ull << (bits - 1)) - !negative : negative ? 0 : ~0ull >> (64 - bits);
    if (v > top) return VALUE("A number is out of range.");
    if (negative) v = 0 - v;
#define LIMITED(T) { T x = (T)v; const T *r = d; if (r && (x < r[0] || x > r[1])) return VALUE("A number is out of range."); *(T *)out = x; return 0; }
    switch (type) {
    case T_INT8: LIMITED(signed char)
    case T_INT16: LIMITED(int16_t)
    case T_INT32: LIMITED(int32_t)
    case T_INT64: LIMITED(i64)
    case T_UINT8: LIMITED(u8)
    case T_UINT16: LIMITED(u16)
    case T_UINT32: LIMITED(u32)
    default: LIMITED(u64)
    }
}
static u32 parse_double(Name t, double *out, WebError *e) {
    union { u64 bits; double value; } special = {0x7ff0000000000000ull};
    char text[320], *end;
    if (is(&t, "INF")) return *out = special.value, 0;
    if (is(&t, "-INF")) return *out = -special.value, 0;
    if (is(&t, "NaN")) return special.bits = 0xfff8000000000000ull, *out = special.value, 0;
    if (!t.length || t.length >= sizeof text) return VALUE("A number is not valid.");
    for (u32 j = 0; j < t.length; ++j) {
        u8 c = t.bytes[j];
        if (c - '0' > 9u && c != '.' && c != '-' && c != '+' && (c | 32) != 'e') return VALUE("A number is not valid.");
        text[j] = c;
    }
    text[t.length] = 0;
    *out = wxe_strtod_c(text, &end);
    return *end ? VALUE("A number is not valid.") : 0;
}
static u32 days_before(u32 y, u32 m, u32 d) {  // since 0001-01-01
    static const u16 before[] = {0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334};
    u32 p = y - 1, leap = m > 2 && !(y % 4) && (y % 100 || !(y % 400));
    return p * 365 + p / 4 - p / 100 + p / 400 + before[m - 1] + leap + d - 1;
}
static int fraction(Name *t, u32 *ticks) {
    *ticks = 0;
    if (!skip(t, '.')) return 1;
    u32 n = 0;
    for (; t->length && *t->bytes - '0' < 10u; ++n, ++t->bytes, --t->length)
        if (n < 7) *ticks = *ticks * 10 + *t->bytes - '0';
    for (u32 j = n; j < 7; ++j) *ticks *= 10;
    return n != 0;
}
static u32 parse_date(Name t, DateTime *out, WebError *e) {
    static const u8 length[] = {31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
    u64 y, mo, d, h, mi, s, oh = 0, om = 0;
    u32 ticks;
    if (!digits(&t, 4, 4, &y) || !skip(&t, '-') || !digits(&t, 2, 2, &mo) || !skip(&t, '-') || !digits(&t, 2, 2, &d) ||
        !skip(&t, 'T') || !digits(&t, 2, 2, &h) || !skip(&t, ':') || !digits(&t, 2, 2, &mi) || !skip(&t, ':') ||
        !digits(&t, 2, 2, &s) || !fraction(&t, &ticks)) return VALUE("A date is not valid.");
    if (!y || mo - 1 > 11 || d - 1 >= length[mo - 1] || (mo == 2 && d == 29 && (y % 4 || (!(y % 100) && y % 400))) ||
        h > 24 || (h == 24 && (mi || s || ticks)) || mi > 59 || s > 59) return VALUE("A date is not valid.");
    i64 v = ((i64)days_before(y, mo, d) * 86400 + h * 3600 + mi * 60 + s) * 10000000 + ticks;
    out->format = 2;
    if (skip(&t, 'Z')) out->format = 0;
    else if (t.length) {
        int minus = skip(&t, '-');
        if ((!minus && !skip(&t, '+')) || !digits(&t, 2, 2, &oh) || !skip(&t, ':') || !digits(&t, 2, 2, &om) ||
            oh > 14 || om > 59 || (oh == 14 && om)) return VALUE("A date is not valid.");
        i64 shift = (i64)(oh * 60 + om) * 600000000;
        v += minus ? shift : -shift;
        out->format = 1;
    }
    if (t.length || v < 0 || v > 3155378975999999999ll) return VALUE("A date is not valid.");
    out->ticks = v;
    return 0;
}
static u32 parse_duration(Name t, Duration *out, WebError *e) {
    *out = (Duration){.negative = skip(&t, '-')};
    u32 *const parts[] = {&out->years, &out->months, &out->days, &out->hours, &out->minutes, &out->seconds};
    static const char marks[] = "YMDHMS";
    u32 at = 0, any = 0;
    if (!skip(&t, 'P')) return VALUE("A duration is not valid.");
    while (t.length) {
        u64 v;
        u32 ticks = 0;
        if (at <= 3 && skip(&t, 'T')) {
            at = 3;
            if (!t.length) break;
        }
        if (!digits(&t, 1, 9, &v)) return VALUE("A duration is not valid.");
        int dot = t.length && *t.bytes == '.';
        if (!fraction(&t, &ticks) || !t.length) return VALUE("A duration is not valid.");
        u32 end = at < 3 ? 3 : 6;
        while (at < end && marks[at] != *t.bytes) ++at;
        if (at == end || (dot && at != 5)) return VALUE("A duration is not valid.");
        *parts[at++] = v;
        out->milliseconds = ticks / 10000;
        out->ticks = ticks % 10000;
        ++t.bytes;
        --t.length;
        any = 1;
    }
    return any ? 0 : VALUE("A duration is not valid.");
}
static int parse_guid(Name t, Guid *out) {
    u8 raw[16];
    u32 n = 0;
    if (t.length != 36) return 0;
    for (u32 j = 0; j < 36; ++j) {
        u8 c = t.bytes[j];
        if (j == 8 || j == 13 || j == 18 || j == 23) {
            if (c != '-') return 0;
            continue;
        }
        u32 v = c - '0' < 10u ? c - '0' : (c | 32) - 'a' < 6u ? (c | 32) - 'a' + 10 : 16;
        if (v > 15) return 0;
        raw[n / 2] = n & 1 ? raw[n / 2] | v : v << 4;
        ++n;
    }
    out->a = (u32)raw[0] << 24 | raw[1] << 16 | raw[2] << 8 | raw[3];
    out->b = raw[4] << 8 | raw[5];
    out->c = raw[6] << 8 | raw[7];
    copy(out->d, raw + 8, 8);
    return 1;
}
static u32 in_range(const Range *r, u32 n, WebError *e) {
    return r && (n < r->min || n > r->max) ? VALUE("A text has a length that is not allowed.") : 0;
}
static u32 parse_scalar(Reader *r, u32 type, const void *d, Name raw, WebHeap *h, void *out, WebError *e) {
    Name t = trimmed(raw);
    Wide w;
    switch (type) {
    case T_BOOL:
        if (is(&t, "true") || is(&t, "1")) *(int *)out = 1;
        else if (is(&t, "false") || is(&t, "0")) *(int *)out = 0;
        else return VALUE("A truth value is not valid.");
        return 0;
    case T_INT8: case T_INT16: case T_INT32: case T_INT64: case T_UINT8: case T_UINT16: case T_UINT32: case T_UINT64:
        return parse_integer(t, type, d, out, e);
    case T_FLOAT: case T_DOUBLE: {
        double v;
        TRY(parse_double(t, &v, e));
        if (type == T_DOUBLE) *(double *)out = v;
        else *(float *)out = (float)v;
        return 0;
    }
    case T_DATETIME: return parse_date(t, out, e);
    case T_DURATION: return parse_duration(t, out, e);
    case T_GUID: return parse_guid(t, out) ? 0 : VALUE("A GUID is not valid.");
    case T_UNIQUE_ID: {
        UniqueId *id = out;
        *id = (UniqueId){0};
        Name rest = {t.length - 9, t.bytes + 9, 0, 0};
        if (t.length > 9 && bytes_equal(t.bytes, (const u8 *)"urn:uuid:", 9) && parse_guid(rest, &id->guid)) return 0;
        return widen(h, t.bytes, t.length, &id->uri, e);
    }
    case T_STRING:
        TRY(widen(h, raw.bytes, raw.length, &w, e));
        *(Wide *)out = w;
        return in_range(d, w.length, e);
    case T_WSZ:
        TRY(widen(h, raw.bytes, raw.length, &w, e));
        *(u16 **)out = w.chars;
        return in_range(d, w.length, e);
    case T_XML_STRING:
        TRY(copy_name(h, &raw, out, e));
        return in_range(d, raw.length, e);
    case T_ENUM: {
        const Enum *list = d;
        for (u32 j = 0; list && j < list->count; ++j)
            if (same(&t, list->values[j].name)) return *(int *)out = list->values[j].value, 0;
        return VALUE("An enumeration value is not known.");
    }
    case T_QNAME: {
        QName *q = out;
        Name prefix = {0}, ns;
        for (u32 j = 0; j < t.length; ++j)
            if (t.bytes[j] == ':') {
                prefix = (Name){j, t.bytes, 0, 0};
                t = (Name){t.length - j - 1, t.bytes + j + 1, 0, 0};
                break;
            }
        if (!t.length || !resolve(r, &prefix, &ns)) return VALUE("A qualified name is not valid.");
        TRY(copy_name(h, &t, &q->local, e));
        return copy_name(h, &ns, &q->ns, e);
    }
    case T_BYTES: {
        Bytes *b = out;
        u32 bits = 0, have = 0, pad = 0;
        *b = (Bytes){0};
        TRY(alloc(h, t.length / 4 * 3 + 3, &b->bytes, e));
        for (u32 j = 0; j < t.length; ++j) {
            u8 c = t.bytes[j];
            if (blank(c)) continue;
            int v = digit64(c);
            if (c == '=' && (have & 3) >= 2) v = 0, ++pad;
            else if (v < 0 || pad) return VALUE("The Base64 text is not valid.");
            bits = bits << 6 | v;
            if (!(++have & 3)) {
                for (u32 k = 0; k < 3 - pad; ++k) b->bytes[b->length++] = bits >> (16 - 8 * k);
                if (pad) pad = 4;
            }
        }
        if (have & 3) return VALUE("The Base64 text is not complete.");
        return in_range(d, b->length, e);
    }
    }
    return fail(e, WS_UNSUPPORTED, "The type is not supported.");
}

static void clear(void *p, u32 n) {
    for (volatile u8 *b = p; n--;) *b++ = 0;
}
// All text up to the end of the content. One piece stays in place.
static u32 content_text(Reader *r, Name *out, WebError *e) {
    u32 n, used = 0;
    const u8 *p;
    if (r->attribute) return *out = r->held[r->attribute - 1].value.value, 0;
    *out = (Name){0};
    TRY(load(r, e));
    if (r->type == NODE_BOF) TRY(next(r, e));
    for (;;) {
        TRY(next_text(r, &p, &n, e));
        if (!n) break;
        r->text_pos += n;
        if (!used) *out = (Name){n, (u8 *)p, 0, 0};
        else {
            if (used == out->length && out->bytes != r->scratch) {
                if (!grow((void **)&r->scratch, &r->scratch_cap, used, 1)) return no_memory(e);
                copy(r->scratch, out->bytes, used);
            }
            if (!grow((void **)&r->scratch, &r->scratch_cap, used + n, 1)) return no_memory(e);
            copy(r->scratch + used, p, n);
            *out = (Name){used + n, r->scratch, 0, 0};
        }
        used += n;
    }
    return r->type == NODE_ELEMENT ? VALUE("Text was expected, not an element.") : 0;
}
static u32 read_type(Reader *, u32, u32, const void *, u32, WebHeap *, void *, u32, WebError *);
static const Name *item_ns(const Field *f) { return f->item_local ? f->item_ns : f->ns; }
static const Name *item_local(const Field *f) { return f->item_local ? f->item_local : f->local; }

static u32 field_option(u32 options) {
    if (!(options & F_POINTER)) return options & F_NILLABLE ? READ_NILLABLE_VALUE : READ_VALUE;
    return options & F_NILLABLE ? READ_NILLABLE_POINTER : options & F_OPTIONAL ? READ_OPTIONAL : READ_POINTER;
}
static u32 field_size(const Field *f, u32 options) {
    return options & F_POINTER || is_pointer(f->type) ? sizeof(void *) : type_size(f->type, f->description);
}
static u32 missing(const Field *f, void *out, WebError *e) {
    if (!(f->options & F_OPTIONAL)) return VALUE("A required element or attribute is missing.");
    if (f->initial && f->initial->value && !(f->options & F_POINTER) && f->initial->size == field_size(f, f->options))
        copy(out, f->initial->value, f->initial->size);
    return 0;
}
static u32 read_choice(Reader *r, const Union *u, WebHeap *h, void *base, int *found, WebError *e) {
    *found = 0;
    TRY(to_content(r, e));
    for (u32 j = 0; j < u->count; ++j) {
        const Field *f = &u->fields[j]->field;
        int any = f->mapping == F_ANY;
        if (any ? r->type != NODE_ELEMENT : !element_is(r, f->local, f->ns)) continue;
        *(int *)((u8 *)base + u->enum_offset) = u->fields[j]->value;
        *found = 1;
        return read_type(r, any ? MAP_ANY_ELEMENT : MAP_ELEMENT, f->type, f->description, field_option(f->options), h,
                         (u8 *)base + f->offset, field_size(f, f->options), e);
    }
    *(int *)((u8 *)base + u->enum_offset) = u->none;
    return 0;
}
static u32 read_items(Reader *r, const Field *f, WebHeap *h, u8 *base, WebError *e) {
    int wrapped = f->mapping == F_REPEATING && f->local && f->item_local;
    if (wrapped) {
        TRY(to_content(r, e));
        if (!element_is(r, f->local, f->ns)) return missing(f, base + f->offset, e);
        TRY(next(r, e));
    }
    u32 options = f->mapping == F_REPEATING_CHOICE ? 0 : f->options;
    if (options & F_NILLABLE_ITEM) options |= F_NILLABLE;
    else options &= ~F_NILLABLE;
    u32 size = field_size(f, options), count = 0, cap = 0, hr;
    if (!size) return bad_argument(e);
    void *items = NULL;
    for (;; ++count) {
        if (failed(hr = to_content(r, e)) || r->type != NODE_ELEMENT) break;
        if (f->mapping == F_REPEATING && !element_is(r, item_local(f), item_ns(f))) break;
        if (!grow(&items, &cap, count + 1, size)) {
            hr = no_memory(e);
            break;
        }
        void *to = (u8 *)items + (size_t)count * size;
        clear(to, size);
        if (f->mapping == F_REPEATING_CHOICE) {
            int found;
            hr = read_choice(r, f->description, h, to, &found, e);
            if (failed(hr) || !found) break;
        } else
            hr = read_type(r, f->mapping == F_REPEATING_ANY ? MAP_ANY_ELEMENT : MAP_ELEMENT, f->type, f->description,
                           field_option(options), h, to, size, e);
        if (failed(hr)) break;
    }
    if (!failed(hr) && f->range && (count < f->range->min || count > f->range->max)) hr = VALUE("The number of elements is not allowed.");
    if (!failed(hr) && count) {
        void *out;
        hr = alloc(h, (size_t)count * size, &out, e);
        if (!failed(hr)) {
            copy(out, items, (size_t)count * size);
            *(void **)(base + f->offset) = out;
        }
    }
    give(items);
    TRY(hr);
    *(u32 *)(base + f->count_offset) = count;
    return wrapped ? WsReadEndElement(r, e) : 0;
}
static u32 any_attributes(Reader *r, const Struct *s, WebHeap *h, AnyAttributes *out, WebError *e);
static int handled(const Struct *s, const Held *a) {
    for (; s; s = s->parent)
        for (u32 j = 0; j < s->count; ++j) {
            const Field *f = s->fields[j];
            if (f->mapping == F_ATTRIBUTE && same(f->local, &a->local) && same(f->ns, &a->ns)) return 1;
            if (f->mapping == F_XML_ATTRIBUTE && same(f->local, &a->local) && is(&a->prefix, "xml")) return 1;
        }
    return 0;
}
static u32 read_attributes(Reader *r, const Struct *whole, const Struct *s, WebHeap *h, u8 *base, WebError *e) {
    if (s->parent) TRY(read_attributes(r, whole, s->parent, h, base, e));
    for (u32 j = 0; j < s->count; ++j) {
        const Field *f = s->fields[j];
        if (f->mapping == F_TYPE) *(const Struct **)(base + f->offset) = whole;
        else if (f->mapping == F_ANY_ATTRIBUTES) TRY(any_attributes(r, whole, h, (void *)(base + f->offset), e));
        if (f->mapping != F_ATTRIBUTE && f->mapping != F_XML_ATTRIBUTE) continue;
        u32 k = 0;
        for (; k < r->count; ++k) {
            const Held *a = r->held + k;
            if (!r->attributes[k].is_xmlns && same(f->local, &a->local) &&
                (f->mapping == F_ATTRIBUTE ? same(f->ns, &a->ns) : is(&a->prefix, "xml"))) break;
        }
        if (k == r->count) {
            TRY(missing(f, base + f->offset, e));
            continue;
        }
        TRY(WsReadStartAttribute(r, k, e));
        TRY(read_type(r, MAP_ATTRIBUTE, f->type, f->description, field_option(f->options), h, base + f->offset, field_size(f, f->options), e));
        TRY(WsReadEndAttribute(r, e));
    }
    return 0;
}
static u32 any_attributes(Reader *r, const Struct *s, WebHeap *h, AnyAttributes *out, WebError *e) {
    if (!r->count) return 0;
    TRY(alloc(h, r->count * sizeof(AnyAttribute), &out->attributes, e));
    for (u32 j = 0; j < r->count; ++j) {
        const Held *a = r->held + j;
        if (r->attributes[j].is_xmlns || handled(s, a) || is(&a->ns, xsi)) continue;
        AnyAttribute *to = out->attributes + out->count++;
        TRY(copy_name(h, &a->local, &to->local, e));
        TRY(copy_name(h, &a->ns, &to->ns, e));
        TRY(alloc(h, sizeof(Utf8Text), &to->value, e));
        to->value->type = 1;
        TRY(copy_name(h, &a->value.value, &to->value->value, e));
    }
    return 0;
}
static int keeps_attributes(const Struct *s) {
    for (; s; s = s->parent) {
        if (s->options & STRUCT_IGNORE_ATTRIBUTES) return 1;
        for (u32 j = 0; j < s->count; ++j)
            if (s->fields[j]->mapping == F_ANY_ATTRIBUTES) return 1;
    }
    return 0;
}
static u32 read_fields(Reader *r, const Struct *s, WebHeap *h, u8 *base, WebError *e) {
    if (s->parent) TRY(read_fields(r, s->parent, h, base, e));
    for (u32 j = 0; j < s->count; ++j) {
        const Field *f = s->fields[j];
        void *to = base + f->offset;
        int found;
        switch (f->mapping) {
        case F_ELEMENT: case F_ANY:
            TRY(to_content(r, e));
            if (f->mapping == F_ANY ? r->type == NODE_ELEMENT : element_is(r, f->local, f->ns))
                TRY(read_type(r, f->mapping == F_ANY ? MAP_ANY_ELEMENT : MAP_ELEMENT, f->type, f->description,
                              field_option(f->options), h, to, field_size(f, f->options), e));
            else TRY(missing(f, to, e));
            break;
        case F_REPEATING: case F_REPEATING_CHOICE: case F_REPEATING_ANY: TRY(read_items(r, f, h, base, e)); break;
        case F_TEXT:
            TRY(read_type(r, MAP_CONTENT, f->type, f->description, field_option(f->options), h, to, field_size(f, f->options), e));
            break;
        case F_CHOICE:
            TRY(read_choice(r, f->description, h, to, &found, e));
            if (!found && !(f->options & F_OPTIONAL)) return VALUE("A required element is missing.");
            break;
        case F_ANY_CONTENT: TRY(read_buffer(r, h, 1, to, e)); break;
        case F_TYPE: case F_ATTRIBUTE: case F_NONE: case F_XML_ATTRIBUTE: case F_ANY_ATTRIBUTES: break;
        default: return bad_argument(e);
        }
    }
    return 0;
}
static int has_text(const Struct *s) {
    for (; s; s = s->parent)
        for (u32 j = 0; j < s->count; ++j)
            if (s->fields[j]->mapping == F_TEXT || s->fields[j]->mapping == F_ANY_CONTENT) return 1;
    return 0;
}
static u32 read_struct(Reader *r, u32 mapping, const Struct *s, WebHeap *h, u8 *base, WebError *e) {
    if (mapping == MAP_ELEMENT) {
        TRY(read_attributes(r, s, s, h, base, e));
        if (!keeps_attributes(s))
            for (u32 j = 0; j < r->count; ++j)
                if (!r->attributes[j].is_xmlns && !is(&r->held[j].ns, xsi) && !handled(s, r->held + j))
                    return VALUE("An attribute is not expected.");
        TRY(next(r, e));
    }
    TRY(read_fields(r, s, h, base, e));
    if (s->options & STRUCT_IGNORE_TRAILING)
        while (r->type != NODE_END && r->type != NODE_EOF) TRY(WsSkipNode(r, e));
    if (!has_text(s) || r->type == NODE_COMMENT) TRY(to_content(r, e));
    if (r->type != NODE_END && r->type != NODE_EOF) return VALUE("Content is not expected.");
    return mapping == MAP_ELEMENT ? WsReadEndElement(r, e) : 0;
}
// xsi:type selects a derived structure.
static u32 select_type(Reader *r, const Struct **s, WebHeap *h, WebError *e) {
    if (!(*s)->subtype_count) return 0;
    for (u32 j = 0; j < r->count; ++j) {
        if (!is(&r->held[j].ns, xsi) || !is(&r->held[j].local, "type")) continue;
        QName q;
        TRY(parse_scalar(r, T_QNAME, NULL, r->held[j].value.value, h, &q, e));
        if (same(&q.local, (*s)->type_local) && same(&q.ns, (*s)->type_ns)) return 0;
        for (u32 k = 0; k < (*s)->subtype_count; ++k) {
            const Struct *t = (*s)->subtypes[k];
            if (same(&q.local, t->type_local) && same(&q.ns, t->type_ns)) {
                *s = t;
                return select_type(r, s, h, e);
            }
            // A deeper level of derivation.
            const Struct *deep = t;
            TRY(select_type(r, &deep, h, e));
            if (deep != t) return *s = deep, 0;
        }
    }
    return 0;
}
static int nil(Reader *r) {
    for (u32 j = 0; r->type == NODE_ELEMENT && j < r->count; ++j)
        if (is(&r->held[j].ns, xsi) && is(&r->held[j].local, "nil")) {
            Name t = trimmed(r->held[j].value.value);
            return is(&t, "true") || is(&t, "1");
        }
    return 0;
}
static u32 read_endpoint(Reader *r, WebHeap *h, Endpoint *out, WebError *e) {
    static const Name address = {7, (u8 *)"Address", 0, 0};
    int seen = 0;
    TRY(next(r, e));
    for (;;) {
        TRY(to_content(r, e));
        if (r->type != NODE_ELEMENT) break;
        if (!seen && element_is(r, &address, NULL)) {
            TRY(read_type(r, MAP_ELEMENT, T_STRING, NULL, READ_VALUE, h, &out->url, sizeof out->url, e));
            seen = 1;
        } else TRY(WsSkipNode(r, e));
    }
    return seen ? WsReadEndElement(r, e) : VALUE("An endpoint has no address.");
}
static u32 read_fault(Reader *, WebHeap *, void *, WebError *);
static u32 read_type(Reader *r, u32 mapping, u32 type, const void *d, u32 option, WebHeap *h, void *out, u32 size, WebError *e) {
    if (option - 1 > 4 || (mapping - 1 > 3)) return bad_argument(e);
    int pointer = option >= READ_POINTER && option <= READ_NILLABLE_POINTER;
    int element = mapping == MAP_ELEMENT || mapping == MAP_ANY_ELEMENT;
    if (type == T_VOID && !size) {
        if (!element) return 0;
        TRY(WsReadToStartElement(r, NULL, NULL, NULL, e));
        TRY(next(r, e));
        return WsReadEndElement(r, e);
    }
    u32 need = type_size(type, d);
    if (!need || !out || size != (pointer ? sizeof(void *) : need)) return bad_argument(e);
    clear(out, size);
    if (element) {
        int found;
        TRY(WsReadToStartElement(r, NULL, NULL, &found, e));
        if (!found) return option == READ_OPTIONAL ? 0 : VALUE("The expected element is missing.");
        if (nil(r)) {
            if (option != READ_NILLABLE_POINTER && option != READ_NILLABLE_VALUE) return VALUE("An element must not be nil.");
            return WsSkipNode(r, e);
        }
    } else if (mapping == MAP_CONTENT) {
        TRY(load(r, e));
        if (r->type == NODE_BOF) TRY(next(r, e));
    }
    const Struct *s = d;
    if (type == T_STRUCT && pointer && mapping == MAP_ELEMENT) {
        TRY(select_type(r, &s, h, e));
        need = s->size;
    }
    void *to = out;
    if (pointer && !is_pointer(type)) {
        TRY(alloc(h, need, &to, e));
        clear(to, need);
    }
    if (type == T_STRUCT) TRY(read_struct(r, mapping, s, h, to, e));
    else if (type == T_CUSTOM) {
        const Custom *c = d;
        if (!c->read) return bad_argument(e);
        TRY(c->read(r, mapping, c->data, h, to, need, e));
    } else if (type == T_XML_BUFFER) TRY(read_buffer(r, h, mapping == MAP_CONTENT, to, e));
    else if (type == T_ENDPOINT && element) TRY(read_endpoint(r, h, to, e));
    else if (type == T_FAULT && element) TRY(read_fault(r, h, to, e));
    else {
        Name text;
        if (element) TRY(next(r, e));
        TRY(content_text(r, &text, e));
        TRY(parse_scalar(r, type, d, text, h, to, e));
        if (element) TRY(WsReadEndElement(r, e));
    }
    if (to != out) *(void **)out = to;
    return 0;
}
API(WsReadType, 36) WsReadType(Reader *r, u32 mapping, u32 type, const void *d, u32 option, WebHeap *h, void *out, u32 size, WebError *e) {
    if (!r) return bad_argument(e);
    return read_type(r, mapping, type, d, option, h, out, size, e);
}
API(WsReadElement, 28) WsReadElement(Reader *r, const Element *d, u32 option, WebHeap *h, void *out, u32 size, WebError *e) {
    if (!r || !d) return bad_argument(e);
    int found;
    TRY(WsReadToStartElement(r, d->local, d->ns, &found, e));
    if (!found) {
        if (option != READ_OPTIONAL || size != sizeof(void *) || !out) return VALUE("The expected element is missing.");
        return *(void **)out = NULL, 0;
    }
    return read_type(r, MAP_ELEMENT, d->type, d->description, option, h, out, size, e);
}

static u32 write_type(Writer *, u32, u32, const void *, u32, const void *, u32, WebError *);
static u32 write_nil(Writer *w, WebError *e) {
    Name ns = NAME(xsi), local = NAME("nil"), xsi_prefix = NAME("xsi"), found;
    if (!prefix_of(w, &ns, 1, &found)) found = xsi_prefix;
    TRY(WsWriteStartAttribute(w, &found, &local, &ns, 0, e));
    TRY(write_utf8(w, (const u8 *)"true", 4, e));
    return WsWriteEndAttribute(w, e);
}
static u32 format_date(const DateTime *in, char *out, int *length_out, WebError *e) {
    if (in->ticks > 3155378975999999999ull || in->format > 2) return VALUE("A date is not valid.");
    static const u8 length[] = {31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
    u32 days = in->ticks / 864000000000ull, second = in->ticks / 10000000 % 86400, ticks = in->ticks % 10000000;
    u32 y = days / 366 + 1, m = 1;
    while (days >= days_before(y + 1, 1, 1)) ++y;
    days -= days_before(y, 1, 1);
    for (;; ++m) {
        u32 n = length[m - 1] + (m == 2 && !(y % 4) && (y % 100 || !(y % 400)));
        if (days < n) break;
        days -= n;
    }
    int n = _snprintf(out, 40, "%04u-%02u-%02uT%02u:%02u:%02u", y, m, days + 1, second / 3600, second / 60 % 60, second % 60);
    if (ticks) {
        n += _snprintf(out + n, 40 - n, ".%07u", ticks);
        while (out[n - 1] == '0') --n;
    }
    // Local times hold UTC ticks, so UTC names the same instant.
    if (in->format != 2) out[n++] = 'Z';
    *length_out = n;
    return 0;
}
static u32 write_scalar(Writer *w, u32 type, const void *d, const void *p, WebError *e) {
    char text[128];
    int n = 0;
    switch (type) {
    case T_BOOL: n = _snprintf(text, sizeof text, "%s", *(int *)p ? "true" : "false"); break;
    case T_INT8: n = _snprintf(text, sizeof text, "%d", *(signed char *)p); break;
    case T_INT16: n = _snprintf(text, sizeof text, "%d", *(int16_t *)p); break;
    case T_INT32: n = _snprintf(text, sizeof text, "%d", *(int *)p); break;
    case T_INT64: n = _snprintf(text, sizeof text, "%lld", *(i64 *)p); break;
    case T_UINT8: n = _snprintf(text, sizeof text, "%u", *(u8 *)p); break;
    case T_UINT16: n = _snprintf(text, sizeof text, "%u", *(u16 *)p); break;
    case T_UINT32: n = _snprintf(text, sizeof text, "%u", *(u32 *)p); break;
    case T_UINT64: n = _snprintf(text, sizeof text, "%llu", *(u64 *)p); break;
    case T_FLOAT: case T_DOUBLE: {
        double v = type == T_FLOAT ? *(float *)p : *(double *)p;
        u64 bits;
        copy(&bits, &v, 8);
        if ((bits >> 52 & 2047) == 2047) n = _snprintf(text, sizeof text, "%s", bits << 12 ? "NaN" : bits >> 63 ? "-INF" : "INF");
        else {
            // The shortest text that reads back as the same number.
            for (int precision = type == T_FLOAT ? 6 : 15; precision < 18; ++precision) {
                n = _snprintf(text, sizeof text, "%.*g", precision, v);
                for (char *c = text; *c; ++c) if (*c == ',') *c = '.'; // not the point of the locale
                double again = wxe_strtod_c(text, NULL);
                if (type == T_FLOAT ? (float)again == (float)v : again == v) break;
            }
        }
        break;
    }
    case T_DATETIME:
        TRY(format_date(p, text, &n, e));
        break;
    case T_DURATION: {
        const Duration *v = p;
        u32 ticks = v->milliseconds * 10000 + v->ticks;
        n = _snprintf(text, sizeof text, "%sP%uY%uM%uDT%uH%uM%u", v->negative ? "-" : "", v->years, v->months, v->days,
                      v->hours, v->minutes, v->seconds);
        if (ticks) n += _snprintf(text + n, sizeof text - n, ".%07u", ticks);
        text[n++] = 'S';
        break;
    }
    case T_UNIQUE_ID:
        if (((const UniqueId *)p)->uri.length) return WsWriteChars(w, ((const UniqueId *)p)->uri.chars, ((const UniqueId *)p)->uri.length, e);
        // fall through
    case T_GUID: {
        const Guid *g = type == T_GUID ? p : &((const UniqueId *)p)->guid;
        n = _snprintf(text, sizeof text, "%s%08x-%04x-%04x-%02x%02x-%02x%02x%02x%02x%02x%02x", type == T_GUID ? "" : "urn:uuid:",
                      g->a, g->b, g->c, g->d[0], g->d[1], g->d[2], g->d[3], g->d[4], g->d[5], g->d[6], g->d[7]);
        break;
    }
    case T_STRING: return WsWriteChars(w, ((const Wide *)p)->chars, ((const Wide *)p)->length, e);
    case T_WSZ: {
        const u16 *s = *(const u16 *const *)p;
        u32 length = 0;
        while (s && s[length]) ++length;
        return WsWriteChars(w, s, length, e);
    }
    case T_XML_STRING: return WsWriteCharsUtf8(w, ((const Name *)p)->bytes, ((const Name *)p)->length, e);
    case T_BYTES: return WsWriteBytes(w, ((const Bytes *)p)->bytes, ((const Bytes *)p)->length, e);
    case T_ENUM: {
        const Enum *list = d;
        for (u32 j = 0; list && j < list->count; ++j)
            if (list->values[j].value == *(const int *)p) return write_utf8(w, list->values[j].name->bytes, list->values[j].name->length, e);
        return VALUE("An enumeration value is not known.");
    }
    case T_QNAME: {
        const QName *q = p;
        Name prefix;
        u8 letter[2];
        if (!w->open || w->attribute) {
            if (!prefix_of(w, &q->ns, 0, &prefix)) return VALUE("A qualified name has no prefix.");
        } else TRY(attribute_prefix(w, &q->ns, &prefix, letter, e));
        if (prefix.length) {
            TRY(write_utf8(w, prefix.bytes, prefix.length, e));
            TRY(write_utf8(w, (const u8 *)":", 1, e));
        }
        return write_utf8(w, q->local.bytes, q->local.length, e);
    }
    default: return fail(e, WS_UNSUPPORTED, "The type is not supported.");
    }
    return write_utf8(w, (u8 *)text, n, e);
}
static int zero(const void *p, u32 n) {
    for (const u8 *b = p; n; --n)
        if (*b++) return 0;
    return 1;
}
static u32 write_option(u32 options) {
    if (options & F_POINTER) return options & F_NILLABLE ? WRITE_NILLABLE_POINTER : WRITE_POINTER;
    return options & F_NILLABLE ? WRITE_NILLABLE_VALUE : WRITE_VALUE;
}
static int omitted(const Field *f, const void *p) {
    if (!(f->options & F_OPTIONAL)) return 0;
    u32 size = field_size(f, f->options);
    if (f->initial && f->initial->value && f->initial->size == size && !(f->options & F_POINTER))
        return bytes_equal(p, f->initial->value, size);
    return zero(p, size);
}
static u32 write_element(Writer *w, const Name *local, const Name *ns, const Field *f, u32 options, const void *p, WebError *e) {
    TRY(WsWriteStartElement(w, NULL, local, ns ? ns : &(Name){0}, e));
    TRY(write_type(w, MAP_ELEMENT, f->type, f->description, write_option(options), p, field_size(f, options), e));
    return WsWriteEndElement(w, e);
}
static u32 write_choice(Writer *w, const Union *u, const void *base, WebError *e) {
    int value = *(const int *)((const u8 *)base + u->enum_offset);
    if (value == u->none) return 0;
    for (u32 j = 0; j < u->count; ++j) {
        const Field *f = &u->fields[j]->field;
        const void *p = (const u8 *)base + f->offset;
        if (u->fields[j]->value != value) continue;
        return f->mapping == F_ANY ? WsWriteXmlBuffer(w, *(XmlBuffer *const *)p, e) : write_element(w, f->local, f->ns, f, f->options, p, e);
    }
    return VALUE("A choice is not known.");
}
static u32 write_items(Writer *w, const Field *f, const u8 *base, WebError *e) {
    const u8 *items = *(const u8 *const *)(base + f->offset);
    u32 count = *(const u32 *)(base + f->count_offset), options = f->options & ~F_NILLABLE;
    if (f->options & F_NILLABLE_ITEM) options |= F_NILLABLE;
    int wrapped = f->mapping == F_REPEATING && f->local && f->item_local;
    u32 size = field_size(f, f->mapping == F_REPEATING_CHOICE ? 0 : options);
    if (f->range && (count < f->range->min || count > f->range->max)) return VALUE("The number of elements is not allowed.");
    if (wrapped) {
        if (!count && f->options & F_OPTIONAL) return 0;
        TRY(WsWriteStartElement(w, NULL, f->local, f->ns, e));
    }
    if (count && !items) return bad_argument(e);
    for (u32 j = 0; j < count; ++j, items += size) {
        if (f->mapping == F_REPEATING_CHOICE) TRY(write_choice(w, f->description, items, e));
        else if (f->mapping == F_REPEATING_ANY) TRY(WsWriteXmlBuffer(w, *(XmlBuffer *const *)items, e));
        else TRY(write_element(w, item_local(f), item_ns(f), f, options, items, e));
    }
    return wrapped ? WsWriteEndElement(w, e) : 0;
}
static u32 write_fields(Writer *w, const Struct *s, const u8 *base, int attributes, WebError *e) {
    if (s->parent) TRY(write_fields(w, s->parent, base, attributes, e));
    for (u32 j = 0; j < s->count; ++j) {
        const Field *f = s->fields[j];
        const void *p = base + f->offset;
        int attribute = f->mapping == F_ATTRIBUTE || f->mapping == F_XML_ATTRIBUTE || f->mapping == F_ANY_ATTRIBUTES;
        if (attribute != attributes) continue;
        switch (f->mapping) {
        case F_ATTRIBUTE: case F_XML_ATTRIBUTE: {
            Name prefix = NAME("xml"), ns = NAME("http://www.w3.org/XML/1998/namespace");
            int special = f->mapping == F_XML_ATTRIBUTE;
            if (omitted(f, p)) break;
            TRY(WsWriteStartAttribute(w, special ? &prefix : NULL, f->local, special ? &ns : f->ns, 0, e));
            TRY(write_type(w, MAP_ATTRIBUTE, f->type, f->description, write_option(f->options), p, field_size(f, f->options), e));
            TRY(WsWriteEndAttribute(w, e));
            break;
        }
        case F_ANY_ATTRIBUTES: {
            const AnyAttributes *list = p;
            for (u32 k = 0; k < list->count; ++k) {
                TRY(WsWriteStartAttribute(w, NULL, &list->attributes[k].local, &list->attributes[k].ns, 0, e));
                TRY(WsWriteText(w, list->attributes[k].value, e));
                TRY(WsWriteEndAttribute(w, e));
            }
            break;
        }
        case F_ELEMENT:
            if (!omitted(f, p)) TRY(write_element(w, f->local, f->ns, f, f->options, p, e));
            break;
        case F_TEXT:
            TRY(write_type(w, MAP_CONTENT, f->type, f->description, write_option(f->options), p, field_size(f, f->options), e));
            break;
        case F_REPEATING: case F_REPEATING_CHOICE: case F_REPEATING_ANY: TRY(write_items(w, f, base, e)); break;
        case F_CHOICE: TRY(write_choice(w, f->description, p, e)); break;
        case F_ANY: case F_ANY_CONTENT:
            if (*(void *const *)p) TRY(WsWriteXmlBuffer(w, *(XmlBuffer *const *)p, e));
            else if (!(f->options & F_OPTIONAL) && f->mapping == F_ANY) return VALUE("A required element is missing.");
            break;
        case F_TYPE: case F_NONE: break;
        default: return bad_argument(e);
        }
    }
    return 0;
}
static u32 write_struct_type(Writer *w, const Struct *s, WebError *e) {
    Name ns = NAME(xsi), local = NAME("type"), prefix = NAME("xsi"), found;
    QName q = {*s->type_local, *s->type_ns};
    u8 letter[2];
    if (!prefix_of(w, &ns, 1, &found)) found = prefix;
    Name used;
    TRY(attribute_prefix(w, &q.ns, &used, letter, e));
    TRY(WsWriteStartAttribute(w, &found, &local, &ns, 0, e));
    TRY(write_scalar(w, T_QNAME, NULL, &q, e));
    return WsWriteEndAttribute(w, e);
}
// The structure says in its type field which derived type it is.
static const Struct *actual_type(const Struct *s, const u8 *p) {
    for (const Struct *t = s; t; t = t->parent)
        for (u32 j = 0; j < t->count; ++j)
            if (t->fields[j]->mapping == F_TYPE) {
                const Struct *stored = *(const Struct *const *)(p + t->fields[j]->offset);
                return stored ? stored : s;
            }
    return s;
}
static u32 write_type(Writer *w, u32 mapping, u32 type, const void *d, u32 option, const void *p, u32 size, WebError *e) {
    if (option - 1 > 3 || mapping - 1 > 3) return bad_argument(e);
    if (type == T_VOID && !size) return 0;
    int pointer = option == WRITE_POINTER || option == WRITE_NILLABLE_POINTER;
    int nillable = option >= WRITE_NILLABLE_VALUE;
    u32 need = type_size(type, d);
    if (!need || !p || size != (pointer ? sizeof(void *) : need)) return bad_argument(e);
    if (nillable && zero(p, size) && (pointer || is_pointer(type) || type == T_STRING || type == T_BYTES || type == T_XML_STRING))
        return mapping == MAP_ELEMENT ? write_nil(w, e) : 0;
    if (pointer && !is_pointer(type)) p = *(const void *const *)p;
    if (!p || (is_pointer(type) && !*(void *const *)p)) return bad_argument(e);
    if (type == T_STRUCT) {
        const Struct *s = d;
        if (mapping == MAP_ELEMENT) {
            const Struct *real = pointer ? actual_type(s, p) : s;
            if (real != s) TRY(write_struct_type(w, real, e));
            s = real;
            TRY(write_fields(w, s, p, 1, e));
        }
        return write_fields(w, s, p, 0, e);
    }
    if (type == T_CUSTOM) {
        const Custom *c = d;
        return c->write ? c->write(w, mapping, c->data, p, need, e) : bad_argument(e);
    }
    if (type == T_XML_BUFFER) return WsWriteXmlBuffer(w, *(XmlBuffer *const *)p, e);
    if (type == T_ENDPOINT) {
        const Name local = NAME("Address"), ns = NAME("http://www.w3.org/2005/08/addressing");
        TRY(WsWriteStartElement(w, NULL, &local, &ns, e));
        TRY(WsWriteChars(w, ((const Endpoint *)p)->url.chars, ((const Endpoint *)p)->url.length, e));
        return WsWriteEndElement(w, e);
    }
    return write_scalar(w, type, d, p, e);
}
API(WsWriteType, 32) WsWriteType(Writer *w, u32 mapping, u32 type, const void *d, u32 option, const void *p, u32 size, WebError *e) {
    if (!w) return bad_argument(e);
    return write_type(w, mapping, type, d, option, p, size, e);
}
API(WsWriteElement, 24) WsWriteElement(Writer *w, const Element *d, u32 option, const void *p, u32 size, WebError *e) {
    if (!w || !d) return bad_argument(e);
    TRY(WsWriteStartElement(w, NULL, d->local, d->ns, e));
    TRY(write_type(w, MAP_ELEMENT, d->type, d->description, option, p, size, e));
    return WsWriteEndElement(w, e);
}
