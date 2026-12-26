// SPDX-License-Identifier: MIT
// Pull reader over a complete UTF-8 document. Names point into the input,
// decoded text lies at the same offset in a second buffer. Both stay valid
// until the next input is set.
typedef struct { Name prefix, local, ns; u32 start, mark; } Open;
typedef struct { Name prefix, ns; u32 depth; } Binding;
typedef struct { Name prefix, local, ns; Utf8Text value; } Held;
typedef u32 (*ReadProc)(void *, void *, u32, u32 *, const Async *, WebError *);
struct Reader {
    const u8 *data;
    u8 *decoded, *owned;
    u32 size, pos, type;
    int ready, root_seen, fragment, raw;
    u32 max_depth, max_attributes, max_namespaces, stream_limit;
    ReadProc source;
    void *source_state;
    u32 charset;
    Open *stack;
    u32 depth, stack_cap;
    Binding *bindings;
    u32 binding_count, binding_cap;
    Held *held;
    Attribute *attributes, **list;
    u32 count, held_cap, attribute_cap, list_cap;
    Utf8Text text;
    Node node;
    u32 text_pos, attribute;  // attribute: index + 1 while one is read
    u8 carry[3];
    u32 carried;
    u8 *scratch;
    u32 scratch_cap;
};
static const char xsi[] = "http://www.w3.org/2001/XMLSchema-instance";
#define FORMAT(text) fail(e, WS_FORMAT, text)
static int blank(u8 c) { return c == ' ' || c == '\t' || c == '\r' || c == '\n'; }
static int blanks(const Name *t) {
    for (u32 j = 0; j < t->length; ++j)
        if (!blank(t->bytes[j])) return 0;
    return 1;
}
static int name_start(u8 c) { return (c | 32) - 'a' < 26u || c == '_' || c >= 0x80; }
static int name_char(u8 c) { return name_start(c) || c - '0' < 10u || c == '-' || c == '.'; }

static u32 reader_property(Reader *r, const Property *p, WebError *e) {
    if (!p->value || p->size != 4) return bad_argument(e);
    u32 v = *(u32 *)p->value;
    switch (p->id) {
    case 0: r->max_depth = v; return 0;
    case 1: r->fragment = v != 0; return 0;
    case 2: r->max_attributes = v; return 0;
    case 3: case 7: case 8: case 10: case 11: case 12: return 0;  // hints and MIME limits
    case 4: r->charset = v; return v < 4 ? 0 : bad_argument(e);
    case 13: return v ? fail(e, WS_UNSUPPORTED, "Invalid character references are not supported.") : 0;
    case 14: r->max_namespaces = v; return 0;
    }
    return bad_argument(e);
}
API(WsCreateReader, 16) WsCreateReader(const Property *props, u32 count, Reader **out, WebError *e) {
    if (!out || (count && !props)) return bad_argument(e);
    *out = NULL;
    Reader *r = take(sizeof *r);
    if (!r) return no_memory(e);
    r->max_depth = 32;
    r->max_attributes = 128;
    r->max_namespaces = 32;
    r->stream_limit = 64u << 20;
    for (u32 j = 0; j < count; ++j) {
        u32 hr = reader_property(r, props + j, e);
        if (failed(hr)) return give(r), hr;
    }
    *out = r;
    return 0;
}
static void clear_input(Reader *r) {
    give(r->decoded);
    give(r->owned);
    r->decoded = r->owned = NULL;
    r->data = NULL;
    r->source = NULL;
    r->size = r->pos = r->depth = r->binding_count = r->count = r->text_pos = r->attribute = r->carried = 0;
    r->ready = r->root_seen = r->raw = 0;
    r->type = 0;
}
void WIN(WsFreeReader, 4) WsFreeReader(Reader *r) {
    if (!r) return;
    clear_input(r);
    give(r->stack);
    give(r->bindings);
    give(r->held);
    give(r->attributes);
    give(r->list);
    give(r->scratch);
    give(r);
}

// UTF-16 input becomes UTF-8. The encoding follows the byte order mark, the
// first characters or the caller's choice.
static u32 set_data(Reader *r, const u8 *p, u32 n, u32 charset, WebError *e) {
    u32 big = 0;
    if (!charset) {
        charset = 1;
        if (n >= 2 && ((p[0] == 0xff && p[1] == 0xfe) || (p[0] == '<' && !p[1]))) charset = 2;
        else if (n >= 2 && ((p[0] == 0xfe && p[1] == 0xff) || (!p[0] && p[1] == '<'))) charset = 3;
    }
    if (charset > 3) return bad_argument(e);
    if (charset == 1) {
        if (n >= 3 && p[0] == 0xef && p[1] == 0xbb && p[2] == 0xbf) p += 3, n -= 3;
    } else {
        big = charset == 3;
        if (n & 1) return FORMAT("The UTF-16 input has an odd length.");
        u8 *to = take((size_t)n / 2 * 3 + 1), *old = r->owned;
        if (!to) return no_memory(e);
        u32 used = 0;
        for (u32 j = 0; j < n;) {
            u16 w[2];
            for (u32 k = 0; k < 2; ++k)
                w[k] = j + 2 * k + 1 < n ? p[j + 2 * k + big] | p[j + 2 * k + !big] << 8 : 0;
            u32 cp;
            int k = decode16(w, 2, &cp);
            if (k < 0) {
                give(to);
                return FORMAT("The text is not valid UTF-16.");
            }
            if (j || cp != 0xfeff) used += encode8(cp, to + used);
            j += k * 2;
        }
        give(old);
        r->owned = to;
        p = to;
        n = used;
    }
    r->decoded = take(n);
    if (!r->decoded) return no_memory(e);
    r->data = p;
    r->size = n;
    r->type = NODE_BOF;
    r->ready = 1;
    return 0;
}
static u32 load(Reader *r, WebError *e) {
    if (r->ready) return 0;
    if (!r->source) return fail(e, WS_OPERATION, "The reader has no input.");
    u32 cap = 0, n = 0, got;
    do {
        if (n >= r->stream_limit) return fail(e, WS_QUOTA, "The input is too large.");
        if (!grow((void **)&r->owned, &cap, n + 4096, 1)) return no_memory(e);
        got = 0;
        u32 hr = r->source(r->source_state, r->owned + n, cap - n, &got, NULL, e);
        if (failed(hr)) return hr;
        if (got > cap - n) return bad_argument(e);
        n += got;
    } while (got);
    return set_data(r, r->owned, n, r->charset, e);
}
API(WsSetInput, 24) WsSetInput(Reader *r, const u32 *encoding, const u32 *input, const Property *props, u32 count, WebError *e) {
    if (!r || !input || (count && !props)) return bad_argument(e);
    const struct { u32 type; void *data; u32 size; } *buffer = (const void *)input;
    const struct { u32 type; ReadProc read; void *state; } *stream = (const void *)input;
    if (encoding && *encoding != 1) return fail(e, WS_UNSUPPORTED, "Only the text encoding is supported.");
    clear_input(r);
    r->fragment = 0;
    for (u32 j = 0; j < count; ++j) TRY(reader_property(r, props + j, e));
    r->charset = encoding ? encoding[1] : 0;
    if (*input == 1) return buffer->data || !buffer->size ? set_data(r, buffer->data, buffer->size, r->charset, e) : bad_argument(e);
    if (*input != 2 || !stream->read) return bad_argument(e);
    r->source = stream->read;
    r->source_state = stream->state;
    return 0;
}
API(WsSetInputToBuffer, 20) WsSetInputToBuffer(Reader *r, XmlBuffer *b, const Property *props, u32 count, WebError *e) {
    if (!r || !b || (count && !props)) return bad_argument(e);
    clear_input(r);
    for (u32 j = 0; j < count; ++j) TRY(reader_property(r, props + j, e));
    r->fragment = 1;
    return set_data(r, b->data, b->size, 1, e);
}
API(WsFillReader, 16) WsFillReader(Reader *r, u32 size, const Async *async, WebError *e) { return r ? load(r, e) : bad_argument(e); }

// Decode [from, to) with references and normalized line ends.
static u32 decode_text(Reader *r, u32 from, u32 to, int attribute, int raw, Name *out, WebError *e) {
    u8 *d = r->decoded + from;
    u32 n = 0, cp;
    for (u32 j = from; j < to;) {
        u8 c = r->data[j];
        if (c == '&' && !raw) {
            u32 end = j + 1;
            while (end < to && end - j < 12 && r->data[end] != ';') ++end;
            if (end >= to || r->data[end] != ';') return FORMAT("A character reference is not complete.");
            Name ref = {end - j - 1, (u8 *)r->data + j + 1, 0, 0};
            if (is(&ref, "amp")) cp = '&';
            else if (is(&ref, "lt")) cp = '<';
            else if (is(&ref, "gt")) cp = '>';
            else if (is(&ref, "quot")) cp = '"';
            else if (is(&ref, "apos")) cp = '\'';
            else {
                u32 hex = ref.length > 1 && ref.bytes[1] == 'x', k = 1 + hex;
                if (!ref.length || *ref.bytes != '#' || k >= ref.length) return FORMAT("An entity is not known.");
                for (cp = 0; k < ref.length; ++k) {
                    u8 digit = ref.bytes[k];
                    u32 v = digit - '0' < 10u ? digit - '0' : hex && (digit | 32) - 'a' < 6u ? (digit | 32) - 'a' + 10 : 99;
                    if (v > 15 || cp > 0x10ffff) return FORMAT("A character reference is not valid.");
                    cp = cp * (hex ? 16 : 10) + v;
                }
                if (cp > 0x10ffff || (cp < 32 && cp != 9 && cp != 10 && cp != 13) || (cp >= 0xd800 && cp < 0xe000) || (cp & ~1u) == 0xfffe)
                    return FORMAT("A character reference is not valid.");
            }
            j = end + 1;
            n += encode8(cp, d + n);
            continue;
        }
        int k = decode8(r->data + j, to - j, &cp);
        if (k < 0) return FORMAT("The text is not valid UTF-8.");
        if ((cp < 32 && cp != 9 && cp != 10 && cp != 13) || (cp & ~1u) == 0xfffe) return FORMAT("A character is not allowed in XML.");
        if (attribute && c == '<') return FORMAT("An attribute contains '<'.");
        if (c == '\r') {
            if (j + 1 < to && r->data[j + 1] == '\n') ++j;
            c = '\n';
        }
        if (k == 1) d[n++] = attribute && (c == '\n' || c == '\t') ? ' ' : c;
        else {
            copy(d + n, r->data + j, k);
            n += k;
        }
        j += k;
    }
    *out = (Name){n, d, 0, 0};
    return 0;
}
static int at(Reader *r, const char *s) {
    u32 j = r->pos;
    for (; *s; ++s, ++j)
        if (j >= r->size || r->data[j] != (u8)*s) return 0;
    return 1;
}
static u32 find(Reader *r, u32 from, const char *s) {
    u32 keep = r->pos;
    for (r->pos = from; r->pos < r->size && !at(r, s); ++r->pos) {}
    u32 found = r->pos;
    r->pos = keep;
    return found;
}
static void skip_blanks(Reader *r) {
    while (r->pos < r->size && blank(r->data[r->pos])) ++r->pos;
}
static u32 qualified(Reader *r, Name *prefix, Name *local, WebError *e) {
    *prefix = (Name){0};
    for (int part = 0;; ++part) {
        u32 from = r->pos;
        if (from >= r->size || !name_start(r->data[from])) return FORMAT("A name is not valid.");
        while (r->pos < r->size && name_char(r->data[r->pos])) ++r->pos;
        *local = (Name){r->pos - from, (u8 *)r->data + from, 0, 0};
        if (part || r->pos >= r->size || r->data[r->pos] != ':') return 0;
        *prefix = *local;
        ++r->pos;
    }
}
static int resolve(Reader *r, const Name *prefix, Name *ns) {
    *ns = (Name){0};
    if (is(prefix, "xml")) return *ns = NAME("http://www.w3.org/XML/1998/namespace"), 1;
    if (is(prefix, "xmlns")) return *ns = NAME("http://www.w3.org/2000/xmlns/"), 1;
    for (u32 j = r->binding_count; j--;)
        if (same(&r->bindings[j].prefix, prefix)) return *ns = r->bindings[j].ns, 1;
    return !prefix->length;
}
static u32 start_element(Reader *r, WebError *e) {
    if (r->depth >= r->max_depth) return fail(e, WS_QUOTA, "The document is nested too deeply.");
    if (!r->depth && r->root_seen && !r->fragment) return FORMAT("The document has more than one root element.");
    if (!grow((void **)&r->stack, &r->stack_cap, r->depth + 1, sizeof(Open))) return no_memory(e);
    Open *o = r->stack + r->depth;
    *o = (Open){.start = r->pos++, .mark = r->binding_count};
    TRY(qualified(r, &o->prefix, &o->local, e));
    r->count = 0;
    int empty = 0;
    for (;;) {
        u32 before = r->pos;
        skip_blanks(r);
        if (r->pos >= r->size) return FORMAT("An element is not complete.");
        if (r->data[r->pos] == '>') {
            ++r->pos;
            break;
        }
        if (at(r, "/>")) {
            r->pos += 2;
            empty = 1;
            break;
        }
        if (before == r->pos) return FORMAT("An attribute needs a space before it.");
        if (r->count >= r->max_attributes) return fail(e, WS_QUOTA, "An element has too many attributes.");
        if (!grow((void **)&r->held, &r->held_cap, r->count + 1, sizeof(Held))) return no_memory(e);
        Held *a = r->held + r->count++;
        *a = (Held){.value.type = 1};
        TRY(qualified(r, &a->prefix, &a->local, e));
        skip_blanks(r);
        if (r->pos >= r->size || r->data[r->pos] != '=') return FORMAT("An attribute has no value.");
        ++r->pos;
        skip_blanks(r);
        u8 quote = r->pos < r->size ? r->data[r->pos] : 0;
        if (quote != '"' && quote != '\'') return FORMAT("An attribute value has no quotes.");
        u32 from = ++r->pos;
        while (r->pos < r->size && r->data[r->pos] != quote) ++r->pos;
        if (r->pos >= r->size) return FORMAT("An attribute value is not complete.");
        TRY(decode_text(r, from, r->pos++, 1, 0, &a->value.value, e));
        int plain = !a->prefix.length && is(&a->local, "xmlns");
        if (plain || is(&a->prefix, "xmlns")) {
            if (!plain && !a->value.value.length) return FORMAT("A prefix has no namespace.");
            if (r->binding_count - o->mark >= r->max_namespaces) return fail(e, WS_QUOTA, "An element has too many namespaces.");
            if (!grow((void **)&r->bindings, &r->binding_cap, r->binding_count + 1, sizeof(Binding))) return no_memory(e);
            r->bindings[r->binding_count++] = (Binding){plain ? (Name){0} : a->local, a->value.value, r->depth + 1};
        }
    }
    if (!resolve(r, &o->prefix, &o->ns)) return FORMAT("A prefix is not declared.");
    if (!grow((void **)&r->attributes, &r->attribute_cap, r->count, sizeof(Attribute)) ||
        !grow((void **)&r->list, &r->list_cap, r->count, sizeof(Attribute *))) return no_memory(e);
    for (u32 j = 0; j < r->count; ++j) {
        Held *a = r->held + j;
        if (a->prefix.length && !resolve(r, &a->prefix, &a->ns)) return FORMAT("A prefix is not declared.");
        for (u32 k = 0; k < j; ++k)
            if (same(&a->local, &r->held[k].local) && same(&a->ns, &r->held[k].ns) && !a->prefix.length == !r->held[k].prefix.length)
                return FORMAT("An attribute appears twice.");
        int xmlns = is(&a->prefix, "xmlns") || (!a->prefix.length && is(&a->local, "xmlns"));
        r->attributes[j] = (Attribute){0, xmlns, &a->prefix, &a->local, &a->ns, &a->value};
        if (xmlns) {
            // The node reports the declared prefix and its namespace.
            r->attributes[j].prefix = a->prefix.length ? &a->local : &a->prefix;
            r->attributes[j].ns = &a->value.value;
        }
        r->list[j] = r->attributes + j;
    }
    ++r->depth;
    r->root_seen = 1;
    r->type = NODE_ELEMENT;
    r->node.element.empty = empty;
    return 0;
}
static void set_text(Reader *r) {
    r->type = NODE_TEXT;
    r->text.type = 1;
    r->text_pos = r->carried = 0;
}
static u32 next(Reader *r, WebError *e) {
    TRY(load(r, e));
    if (r->attribute) return fail(e, WS_OPERATION, "An attribute is still being read.");
    if (r->type == NODE_EOF) return FORMAT("The input has ended.");
    if (r->type == NODE_ELEMENT && r->node.element.empty) return r->type = NODE_END, 0;
    if (r->type == NODE_END) r->binding_count = r->stack[--r->depth].mark;
    if (r->type == NODE_CDATA) {
        u32 end = find(r, r->pos, "]]>");
        if (end >= r->size) return FORMAT("A CDATA section is not complete.");
        TRY(decode_text(r, r->pos, end, 0, 1, &r->text.value, e));
        r->pos = end;
        return set_text(r), 0;
    }
    if (r->type == NODE_TEXT && at(r, "]]>")) return r->pos += 3, r->type = NODE_END_CDATA, 0;
    if (r->type == NODE_BOF && at(r, "<?xml") && r->pos + 5 < r->size && blank(r->data[r->pos + 5])) {
        u32 end = find(r, r->pos, "?>");
        if (end >= r->size) return FORMAT("The declaration is not complete.");
        r->pos = end + 2;
    }
    for (;;) {
        if (r->pos >= r->size) {
            if (r->depth || (!r->root_seen && !r->fragment)) return FORMAT("The document is not complete.");
            return r->type = NODE_EOF, 0;
        }
        if (r->data[r->pos] != '<') {
            u32 end = r->pos;
            while (end < r->size && r->data[end] != '<') {
                if (r->data[end] == ']' && end + 2 < r->size && r->data[end + 1] == ']' && r->data[end + 2] == '>')
                    return FORMAT("']]>' is not allowed in text.");
                ++end;
            }
            TRY(decode_text(r, r->pos, end, 0, 0, &r->text.value, e));
            r->pos = end;
            if (r->depth || r->fragment) return set_text(r), 0;
            if (!blanks(&r->text.value)) return FORMAT("There is text outside the root element.");
            continue;
        }
        if (at(r, "<!--")) {
            u32 end = find(r, r->pos + 4, "--");
            if (end + 2 >= r->size || r->data[end + 2] != '>') return FORMAT("A comment is not valid.");
            TRY(decode_text(r, r->pos + 4, end, 0, 1, &r->text.value, e));
            r->pos = end + 3;
            return r->type = NODE_COMMENT, 0;
        }
        if (at(r, "<![CDATA[")) {
            if (!r->depth && !r->fragment) return FORMAT("There is text outside the root element.");
            r->pos += 9;
            return r->type = NODE_CDATA, 0;
        }
        if (at(r, "<?")) {
            u32 end = find(r, r->pos + 2, "?>");
            if (end >= r->size) return FORMAT("A processing instruction is not complete.");
            r->pos = end + 2;
            continue;
        }
        if (at(r, "</")) {
            Name prefix, local;
            r->pos += 2;
            TRY(qualified(r, &prefix, &local, e));
            skip_blanks(r);
            Open *o = r->stack + r->depth - 1;
            if (!r->depth || r->pos >= r->size || r->data[r->pos] != '>' || !same(&prefix, &o->prefix) || !same(&local, &o->local))
                return FORMAT("An end tag does not match its element.");
            ++r->pos;
            return r->type = NODE_END, 0;
        }
        if (at(r, "<!")) return FORMAT("Document types are not supported.");
        return start_element(r, e);
    }
}
API(WsReadNode, 8) WsReadNode(Reader *r, WebError *e) { return r ? next(r, e) : bad_argument(e); }
API(WsGetReaderNode, 12) WsGetReaderNode(Reader *r, const Node **out, WebError *e) {
    if (!r || !out) return bad_argument(e);
    TRY(load(r, e));
    int empty = r->node.element.empty;
    r->node.type = r->type;
    if (r->type == NODE_ELEMENT) {
        Open *o = r->stack + r->depth - 1;
        r->node.element.prefix = &o->prefix;
        r->node.element.local = &o->local;
        r->node.element.ns = &o->ns;
        r->node.element.count = r->count;
        r->node.element.attributes = r->list;
        r->node.element.empty = empty;
    } else if (r->type == NODE_TEXT) r->node.text = &r->text;
    else if (r->type == NODE_COMMENT) r->node.comment = r->text.value;
    *out = &r->node;
    return 0;
}
API(WsGetReaderProperty, 20) WsGetReaderProperty(Reader *r, u32 id, void *out, u32 size, WebError *e) {
    if (!r || !out || size != 4) return bad_argument(e);
    u32 row = 1, column = 1;
    for (u32 j = 0; j < r->pos; ++j) {
        if (r->data[j] == '\n') ++row, column = 1;
        else ++column;
    }
    const u32 v[] = {r->max_depth, r->fragment, r->max_attributes, 0, 1, row, column, 0, 0, r->attribute != 0};
    if (id >= COUNT(v)) return id == 14 ? *(u32 *)out = r->max_namespaces, 0 : bad_argument(e);
    *(u32 *)out = v[id];
    return 0;
}

// Blanks, comments and the beginning do not separate a reader from an element.
static u32 to_content(Reader *r, WebError *e) {
    TRY(load(r, e));
    while (r->type == NODE_BOF || r->type == NODE_COMMENT || (r->type == NODE_TEXT && blanks(&r->text.value))) TRY(next(r, e));
    return 0;
}
static int element_is(Reader *r, const Name *local, const Name *ns) {
    if (r->type != NODE_ELEMENT) return 0;
    Open *o = r->stack + r->depth - 1;
    return (!local || same(local, &o->local)) && (!ns || same(ns, &o->ns));
}
API(WsReadToStartElement, 20) WsReadToStartElement(Reader *r, const Name *local, const Name *ns, int *found, WebError *e) {
    if (!r) return bad_argument(e);
    TRY(to_content(r, e));
    int match = element_is(r, local, ns);
    if (found) return *found = match, 0;
    return match ? 0 : FORMAT("The expected element is missing.");
}
API(WsReadStartElement, 8) WsReadStartElement(Reader *r, WebError *e) {
    if (!r) return bad_argument(e);
    return r->type == NODE_ELEMENT ? next(r, e) : fail(e, WS_OPERATION, "The reader is not on an element.");
}
API(WsReadEndElement, 8) WsReadEndElement(Reader *r, WebError *e) {
    if (!r) return bad_argument(e);
    TRY(to_content(r, e));
    return r->type == NODE_END ? next(r, e) : FORMAT("The end of the element was expected.");
}
API(WsSkipNode, 8) WsSkipNode(Reader *r, WebError *e) {
    if (!r) return bad_argument(e);
    TRY(load(r, e));
    if (r->type != NODE_ELEMENT) return next(r, e);
    u32 depth = r->depth;
    do TRY(next(r, e));
    while (r->type != NODE_END || r->depth != depth);
    return next(r, e);
}
API(WsFindAttribute, 24) WsFindAttribute(Reader *r, const Name *local, const Name *ns, int required, u32 *index, WebError *e) {
    if (!r || !local || !ns || !index) return bad_argument(e);
    if (r->type != NODE_ELEMENT) return fail(e, WS_OPERATION, "The reader is not on an element.");
    for (u32 j = 0; j < r->count; ++j)
        if (!r->attributes[j].is_xmlns && same(local, &r->held[j].local) && same(ns, &r->held[j].ns)) return *index = j, 0;
    *index = ~0u;
    return required ? FORMAT("A required attribute is missing.") : WS_FALSE;
}
API(WsReadStartAttribute, 12) WsReadStartAttribute(Reader *r, u32 index, WebError *e) {
    if (!r || r->type != NODE_ELEMENT || r->attribute || index >= r->count) return bad_argument(e);
    r->attribute = index + 1;
    r->text_pos = r->carried = 0;
    return 0;
}
API(WsReadEndAttribute, 8) WsReadEndAttribute(Reader *r, WebError *e) {
    if (!r) return bad_argument(e);
    if (!r->attribute) return fail(e, WS_OPERATION, "No attribute is being read.");
    r->attribute = r->text_pos = r->carried = 0;
    return 0;
}

// The next piece of text, across CDATA sections and comments. It is empty at
// the end of the content.
static u32 next_text(Reader *r, const u8 **p, u32 *n, WebError *e) {
    *n = 0;
    TRY(load(r, e));
    for (;;) {
        Name *t = r->attribute ? &r->held[r->attribute - 1].value.value : &r->text.value;
        if (r->attribute || r->type == NODE_TEXT) {
            *p = t->bytes + r->text_pos;
            *n = t->length - r->text_pos;
            if (*n || r->attribute) return 0;
        } else if (r->type != NODE_CDATA && r->type != NODE_END_CDATA && r->type != NODE_COMMENT) return 0;
        u32 carried = r->carried;
        TRY(next(r, e));
        r->carried = carried;
    }
}
API(WsReadChars, 20) WsReadChars(Reader *r, u16 *out, u32 cap, u32 *done, WebError *e) {
    if (!r || !done || (cap && !out)) return bad_argument(e);
    *done = 0;
    const u8 *p;
    u32 n, cp;
    while (*done < cap) {
        TRY(next_text(r, &p, &n, e));
        if (!n) break;
        int k = decode8(p, n, &cp);
        if (k < 0) return FORMAT("The text is not valid UTF-8.");
        if (cp > 0xffff && cap - *done < 2) return *done ? 0 : bad_argument(e);
        *done += encode16(cp, out + *done);
        r->text_pos += k;
    }
    return 0;
}
API(WsReadCharsUtf8, 20) WsReadCharsUtf8(Reader *r, u8 *out, u32 cap, u32 *done, WebError *e) {
    if (!r || !done || (cap && !out)) return bad_argument(e);
    *done = 0;
    const u8 *p;
    u32 n, cp;
    while (*done < cap) {
        TRY(next_text(r, &p, &n, e));
        if (!n) break;
        int k = decode8(p, n, &cp);
        if (k < 0) return FORMAT("The text is not valid UTF-8.");
        if ((u32)k > cap - *done) return *done ? 0 : bad_argument(e);
        copy(out + *done, p, k);
        *done += k;
        r->text_pos += k;
    }
    return 0;
}
static int digit64(u8 c) {
    return c - 'A' < 26u ? c - 'A' : c - 'a' < 26u ? c - 'a' + 26 : c - '0' < 10u ? c - '0' + 52 : c == '+' ? 62 : c == '/' ? 63 : -1;
}
// Base64 in groups of four. Bytes that do not fit wait in `carry`.
API(WsReadBytes, 20) WsReadBytes(Reader *r, void *buffer, u32 cap, u32 *done, WebError *e) {
    if (!r || !done || (cap && !buffer)) return bad_argument(e);
    u8 *out = buffer;
    *done = 0;
    if (r->raw) {
        TRY(load(r, e));
        *done = cap < r->size - r->pos ? cap : r->size - r->pos;
        copy(out, r->data + r->pos, *done);
        r->pos += *done;
        return 0;
    }
    while (*done < cap) {
        if (r->carried) {
            out[(*done)++] = r->carry[0];
            r->carry[0] = r->carry[1];
            r->carry[1] = r->carry[2];
            --r->carried;
            continue;
        }
        u32 group = 0, have = 0, pad = 0, n;
        while (have < 4) {
            const u8 *p;
            TRY(next_text(r, &p, &n, e));
            if (!n) break;
            u8 c = *p;
            ++r->text_pos;
            if (blank(c)) continue;
            int v = digit64(c);
            if (c == '=' && have >= 2) v = 0, ++pad;
            else if (v < 0 || pad) return FORMAT("The Base64 text is not valid.");
            group = group << 6 | v;
            ++have;
        }
        if (!have) break;
        if (have < 4) return FORMAT("The Base64 text is not complete.");
        r->carried = 3 - pad;
        for (u32 j = 0; j < 3; ++j) r->carry[j] = group >> (16 - 8 * j);
    }
    return 0;
}
