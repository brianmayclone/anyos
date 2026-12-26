// SPDX-License-Identifier: MIT
// Writer for UTF-8 text. Namespace declarations of an element are collected
// and written when its start tag ends.
typedef struct { Name prefix, local, ns; u32 mark; int content; } Pending;
typedef struct { Name prefix, ns; int written; } Declared;
typedef u32 (*WriteProc)(void *, const Bytes *, u32, const Async *, WebError *);
struct Writer {
    u8 *out;
    u32 size, cap, limit, flushed;
    Pending *stack;
    u32 depth, stack_cap, max_depth;
    Declared *bindings;
    u32 count, binding_cap;
    WebHeap *names;
    int ready, open, attribute, cdata, declaration, fragment, expand, raw;
    XmlBuffer *target;
    WriteProc sink;
    void *sink_state;
    Bytes piece;
    u8 carry[3];
    u32 carried;
};
static u32 put(Writer *w, const void *p, u32 n, WebError *e) {
    if (n > w->limit || w->size > w->limit - n) return fail(e, WS_QUOTA, "The output is too large.");
    if (!grow((void **)&w->out, &w->cap, w->size + n, 1)) return no_memory(e);
    copy(w->out + w->size, p, n);
    w->size += n;
    return 0;
}
static u32 puts8(Writer *w, const char *s, WebError *e) {
    u32 n = 0;
    while (s[n]) ++n;
    return put(w, s, n, e);
}
static u32 put_escaped(Writer *w, const u8 *p, u32 n, int attribute, WebError *e) {
    u32 from = 0;
    for (u32 j = 0; j < n; ++j) {
        const char *s = NULL;
        switch (p[j]) {
        case '&': s = "&amp;"; break;
        case '<': s = "&lt;"; break;
        case '>': s = "&gt;"; break;
        case '\r': s = "&#xD;"; break;
        case '"': s = attribute ? "&quot;" : NULL; break;
        case '\n': s = attribute ? "&#xA;" : NULL; break;
        case '\t': s = attribute ? "&#x9;" : NULL; break;
        default:
            if (p[j] < 32) return FORMAT("A character is not allowed in XML.");
        }
        if (!s) continue;
        TRY(put(w, p + from, j - from, e));
        TRY(puts8(w, s, e));
        from = j + 1;
    }
    return put(w, p + from, n - from, e);
}
static u32 put_name(Writer *w, const Name *prefix, const Name *local, WebError *e) {
    if (prefix->length) {
        TRY(put(w, prefix->bytes, prefix->length, e));
        TRY(put(w, ":", 1, e));
    }
    return put(w, local->bytes, local->length, e);
}
static const char base64_digits[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
static u32 put_group(Writer *w, WebError *e) {
    if (!w->carried) return 0;
    u8 s[4];
    u32 v = w->carry[0] << 16 | (w->carried > 1 ? w->carry[1] << 8 : 0) | (w->carried > 2 ? w->carry[2] : 0);
    for (u32 j = 0; j < 4; ++j) s[j] = j <= w->carried ? base64_digits[v >> (18 - 6 * j) & 63] : '=';
    w->carried = 0;
    return put(w, s, 4, e);
}

static u32 writer_property(Writer *w, const Property *p, WebError *e) {
    if (!p->value || p->size != 4) return p->id == 12 ? 0 : bad_argument(e);  // 12: initial buffer
    u32 v = *(u32 *)p->value;
    switch (p->id) {
    case 0: w->max_depth = v; return 0;
    case 1: w->fragment = v != 0; return 0;
    case 3: w->declaration = v != 0; return 0;
    case 4: return v ? fail(e, WS_UNSUPPORTED, "Indentation is not supported.") : 0;
    case 6: return v < 2 ? 0 : fail(e, WS_UNSUPPORTED, "Only UTF-8 output is supported.");
    case 8: w->limit = v; return 0;
    case 17: w->expand = !v; return 0;
    case 2: case 5: case 11: case 14: case 18: return 0;
    case 13: return v ? fail(e, WS_UNSUPPORTED, "Invalid character references are not supported.") : 0;
    }
    return bad_argument(e);
}
API(WsCreateWriter, 16) WsCreateWriter(const Property *props, u32 count, Writer **out, WebError *e) {
    if (!out || (count && !props)) return bad_argument(e);
    *out = NULL;
    Writer *w = take(sizeof *w);
    if (!w) return no_memory(e);
    w->max_depth = 32;
    w->limit = 64u << 20;
    u32 hr = WsCreateHeap(16u << 20, 0, NULL, 0, &w->names, e);
    for (u32 j = 0; !failed(hr) && j < count; ++j) hr = writer_property(w, props + j, e);
    if (failed(hr)) {
        WsFreeHeap(w->names);
        give(w);
        return hr;
    }
    *out = w;
    return 0;
}
static void clear_output(Writer *w) {
    WsResetHeap(w->names, NULL);
    w->size = w->flushed = w->depth = w->count = w->carried = 0;
    w->ready = w->open = w->attribute = w->cdata = w->raw = 0;
    w->target = NULL;
    w->sink = NULL;
}
void WIN(WsFreeWriter, 4) WsFreeWriter(Writer *w) {
    if (!w) return;
    WsFreeHeap(w->names);
    give(w->out);
    give(w->stack);
    give(w->bindings);
    give(w);
}
API(WsSetOutput, 24) WsSetOutput(Writer *w, const u32 *encoding, const u32 *output, const Property *props, u32 count, WebError *e) {
    if (!w || !output || (count && !props)) return bad_argument(e);
    const struct { u32 type; WriteProc write; void *state; } *stream = (const void *)output;
    if (encoding && (*encoding != 1 || encoding[1] > 1)) return fail(e, WS_UNSUPPORTED, "Only UTF-8 text output is supported.");
    if (*output != 1 && (*output != 2 || !stream->write)) return bad_argument(e);
    clear_output(w);
    w->fragment = w->declaration = 0;
    for (u32 j = 0; j < count; ++j) TRY(writer_property(w, props + j, e));
    if (*output == 2) {
        w->sink = stream->write;
        w->sink_state = stream->state;
    }
    w->ready = 1;
    return w->declaration ? puts8(w, "<?xml version=\"1.0\" encoding=\"utf-8\"?>", e) : 0;
}
API(WsSetOutputToBuffer, 20) WsSetOutputToBuffer(Writer *w, XmlBuffer *b, const Property *props, u32 count, WebError *e) {
    if (!w || !b || (count && !props)) return bad_argument(e);
    clear_output(w);
    w->declaration = 0;
    w->fragment = 1;
    for (u32 j = 0; j < count; ++j) TRY(writer_property(w, props + j, e));
    w->target = b;
    w->ready = 1;
    return put(w, b->data, b->size, e);
}
// A buffer target receives the text whenever no element is open.
static u32 deliver(Writer *w, WebError *e) {
    if (!w->target || w->depth) return 0;
    TRY(alloc(w->target->heap, w->size, &w->target->data, e));
    copy(w->target->data, w->out, w->size);
    w->target->size = w->size;
    return 0;
}

static int in_scope(Writer *w, const Name *prefix, Name *ns) {
    if (is(prefix, "xml")) return *ns = NAME("http://www.w3.org/XML/1998/namespace"), 1;
    for (u32 j = w->count; j--;)
        if (same(prefix, &w->bindings[j].prefix)) return *ns = w->bindings[j].ns, 1;
    *ns = (Name){0};
    return !prefix->length;
}
// The innermost prefix that still means `ns`.
static int prefix_of(Writer *w, const Name *ns, int nonempty, Name *prefix) {
    Name now;
    if (is(ns, "http://www.w3.org/XML/1998/namespace")) return *prefix = NAME("xml"), 1;
    for (u32 j = w->count; j--;) {
        Declared *b = w->bindings + j;
        if (same(ns, &b->ns) && (b->prefix.length || !nonempty) && in_scope(w, &b->prefix, &now) && same(&now, ns))
            return *prefix = b->prefix, 1;
    }
    *prefix = (Name){0};
    return !ns->length && in_scope(w, prefix, &now) && !now.length;
}
static u32 declare(Writer *w, const Name *prefix, const Name *ns, WebError *e) {
    u32 mark = w->stack[w->depth - 1].mark;
    for (u32 j = mark; j < w->count; ++j)
        if (same(prefix, &w->bindings[j].prefix))
            return same(ns, &w->bindings[j].ns) ? 0 : FORMAT("A prefix has two namespaces.");
    if (!grow((void **)&w->bindings, &w->binding_cap, w->count + 1, sizeof(Declared))) return no_memory(e);
    Declared *b = w->bindings + w->count;
    b->written = 0;
    TRY(copy_name(w->names, prefix, &b->prefix, e));
    TRY(copy_name(w->names, ns, &b->ns, e));
    ++w->count;
    return 0;
}
static u32 end_start(Writer *w, WebError *e) {
    TRY(put_group(w, e));
    if (!w->open) return 0;
    if (w->attribute) return fail(e, WS_OPERATION, "An attribute is still being written.");
    for (u32 j = w->stack[w->depth - 1].mark; j < w->count; ++j) {
        Declared *b = w->bindings + j;
        TRY(puts8(w, b->prefix.length ? " xmlns:" : " xmlns", e));
        TRY(put(w, b->prefix.bytes, b->prefix.length, e));
        TRY(put(w, "=\"", 2, e));
        TRY(put_escaped(w, b->ns.bytes, b->ns.length, 1, e));
        TRY(put(w, "\"", 1, e));
    }
    w->open = 0;
    return 0;
}
static u32 begin_content(Writer *w, WebError *e) {
    if (!w->ready) return fail(e, WS_OPERATION, "The writer has no output.");
    if (w->attribute) return 0;
    int open = w->open;
    TRY(end_start(w, e));
    if (open) TRY(put(w, ">", 1, e));
    if (w->depth) w->stack[w->depth - 1].content = 1;
    return 0;
}
API(WsWriteStartElement, 20) WsWriteStartElement(Writer *w, const Name *prefix, const Name *local, const Name *ns, WebError *e) {
    if (!w || !local || !local->length || !ns) return bad_argument(e);
    if (w->attribute || w->cdata) return fail(e, WS_OPERATION, "An element cannot start here.");
    if (w->depth >= w->max_depth) return fail(e, WS_QUOTA, "The document is nested too deeply.");
    TRY(begin_content(w, e));
    if (!grow((void **)&w->stack, &w->stack_cap, w->depth + 1, sizeof(Pending))) return no_memory(e);
    Name use = {0}, now;
    if (prefix) use = *prefix;
    else prefix_of(w, ns, 0, &use);
    Pending *o = w->stack + w->depth;
    *o = (Pending){.mark = w->count};
    TRY(copy_name(w->names, &use, &o->prefix, e));
    TRY(copy_name(w->names, local, &o->local, e));
    TRY(copy_name(w->names, ns, &o->ns, e));
    ++w->depth;
    if (!in_scope(w, &o->prefix, &now) || !same(&now, ns)) {
        if (o->prefix.length && !ns->length) return FORMAT("A prefix has no namespace.");
        TRY(declare(w, &o->prefix, ns, e));
    }
    TRY(put(w, "<", 1, e));
    TRY(put_name(w, &o->prefix, &o->local, e));
    w->open = 1;
    return 0;
}
API(WsWriteEndStartElement, 8) WsWriteEndStartElement(Writer *w, WebError *e) {
    if (!w) return bad_argument(e);
    return w->open ? begin_content(w, e) : fail(e, WS_OPERATION, "No start tag is open.");
}
API(WsWriteEndElement, 8) WsWriteEndElement(Writer *w, WebError *e) {
    if (!w) return bad_argument(e);
    if (!w->depth || w->attribute || w->cdata) return fail(e, WS_OPERATION, "No element can end here.");
    Pending *o = w->stack + w->depth - 1;
    TRY(end_start(w, e));
    if (!o->content && !w->expand) TRY(put(w, "/>", 2, e));
    else {
        TRY(puts8(w, o->content ? "</" : "></", e));
        TRY(put_name(w, &o->prefix, &o->local, e));
        TRY(put(w, ">", 1, e));
    }
    w->count = o->mark;
    --w->depth;
    return deliver(w, e);
}
API(WsWriteXmlnsAttribute, 20) WsWriteXmlnsAttribute(Writer *w, const Name *prefix, const Name *ns, int single, WebError *e) {
    if (!w || !ns) return bad_argument(e);
    if (!w->open || w->attribute) return fail(e, WS_OPERATION, "No start tag is open.");
    Name use = {0};
    if (prefix) use = *prefix;
    return declare(w, &use, ns, e);
}
static u32 attribute_prefix(Writer *w, const Name *ns, Name *out, u8 text[2], WebError *e) {
    if (!ns->length) return *out = (Name){0}, 0;
    if (prefix_of(w, ns, 1, out)) return 0;
    Name now;
    for (text[0] = 'a'; text[0] <= 'z'; ++text[0]) {
        *out = (Name){1, text, 0, 0};
        if (!in_scope(w, out, &now)) return declare(w, out, ns, e);
    }
    return fail(e, WS_QUOTA, "There are too many prefixes.");
}
API(WsWriteStartAttribute, 24) WsWriteStartAttribute(Writer *w, const Name *prefix, const Name *local, const Name *ns, int single, WebError *e) {
    if (!w || !local || !local->length || !ns) return bad_argument(e);
    if (!w->open || w->attribute) return fail(e, WS_OPERATION, "No start tag is open.");
    Name use, now;
    u8 text[2];
    if (prefix && prefix->length) {
        use = *prefix;
        if (!in_scope(w, &use, &now) || !same(&now, ns)) TRY(declare(w, &use, ns, e));
    } else TRY(attribute_prefix(w, ns, &use, text, e));
    TRY(put(w, " ", 1, e));
    TRY(put_name(w, &use, local, e));
    TRY(put(w, "=\"", 2, e));
    w->attribute = 1;
    return 0;
}
API(WsWriteEndAttribute, 8) WsWriteEndAttribute(Writer *w, WebError *e) {
    if (!w) return bad_argument(e);
    if (!w->attribute) return fail(e, WS_OPERATION, "No attribute is being written.");
    TRY(put_group(w, e));
    w->attribute = 0;
    return put(w, "\"", 1, e);
}
static u32 write_utf8(Writer *w, const u8 *p, u32 n, WebError *e) {
    TRY(begin_content(w, e));
    TRY(put_group(w, e));
    if (!w->depth && !w->fragment) return fail(e, WS_OPERATION, "Text needs an element.");
    if (!w->cdata) return put_escaped(w, p, n, w->attribute, e);
    for (u32 j = 0; j + 2 < n; ++j)
        if (p[j] == ']' && p[j + 1] == ']' && p[j + 2] == '>') return FORMAT("']]>' is not allowed in a CDATA section.");
    return put(w, p, n, e);
}
API(WsWriteCharsUtf8, 16) WsWriteCharsUtf8(Writer *w, const u8 *p, u32 n, WebError *e) {
    if (!w || (n && !p)) return bad_argument(e);
    return write_utf8(w, p, n, e);
}
API(WsWriteChars, 16) WsWriteChars(Writer *w, const u16 *p, u32 n, WebError *e) {
    if (!w || (n && !p)) return bad_argument(e);
    u8 text[256];
    u32 used = 0, cp;
    if (!n) return write_utf8(w, text, 0, e);
    for (u32 j = 0; j < n;) {
        int k = decode16(p + j, n - j, &cp);
        if (k < 0) return FORMAT("The text is not valid UTF-16.");
        used += encode8(cp, text + used);
        j += k;
        if (used > sizeof text - 4 || j >= n) {
            TRY(write_utf8(w, text, used, e));
            used = 0;
        }
    }
    return 0;
}
API(WsWriteBytes, 16) WsWriteBytes(Writer *w, const void *bytes, u32 n, WebError *e) {
    if (!w || (n && !bytes)) return bad_argument(e);
    if (w->raw && w->ready) return put(w, bytes, n, e);
    if (w->cdata) return fail(e, WS_OPERATION, "Bytes are not allowed in a CDATA section.");
    if (!w->carried) TRY(begin_content(w, e));
    for (const u8 *p = bytes; n; --n) {
        w->carry[w->carried++] = *p++;
        if (w->carried == 3) TRY(put_group(w, e));
    }
    return 0;
}
API(WsWriteText, 12) WsWriteText(Writer *w, const Utf8Text *t, WebError *e) {
    if (!w || !t) return bad_argument(e);
    if (t->type != 1) return fail(e, WS_UNSUPPORTED, "Only UTF-8 text nodes are supported.");
    return write_utf8(w, t->value.bytes, t->value.length, e);
}
API(WsWriteStartCData, 8) WsWriteStartCData(Writer *w, WebError *e) {
    if (!w) return bad_argument(e);
    if (!w->depth || w->attribute || w->cdata) return fail(e, WS_OPERATION, "A CDATA section cannot start here.");
    TRY(begin_content(w, e));
    TRY(put_group(w, e));
    w->cdata = 1;
    return puts8(w, "<![CDATA[", e);
}
API(WsWriteEndCData, 8) WsWriteEndCData(Writer *w, WebError *e) {
    if (!w) return bad_argument(e);
    if (!w->cdata) return fail(e, WS_OPERATION, "No CDATA section is open.");
    w->cdata = 0;
    return puts8(w, "]]>", e);
}
API(WsWriteNode, 12) WsWriteNode(Writer *w, const Node *n, WebError *e) {
    if (!w || !n) return bad_argument(e);
    switch (n->type) {
    case NODE_ELEMENT:
        TRY(WsWriteStartElement(w, n->element.prefix, n->element.local, n->element.ns, e));
        for (u32 j = 0; j < n->element.count; ++j) {
            const Attribute *a = n->element.attributes[j];
            if (a->is_xmlns) {
                TRY(WsWriteXmlnsAttribute(w, a->prefix, a->ns, 0, e));
                continue;
            }
            TRY(WsWriteStartAttribute(w, a->prefix, a->local, a->ns, 0, e));
            TRY(WsWriteText(w, a->value, e));
            TRY(WsWriteEndAttribute(w, e));
        }
        return 0;
    case NODE_TEXT: return WsWriteText(w, n->text, e);
    case NODE_END: return WsWriteEndElement(w, e);
    case NODE_CDATA: return WsWriteStartCData(w, e);
    case NODE_END_CDATA: return WsWriteEndCData(w, e);
    case NODE_COMMENT:
        TRY(begin_content(w, e));
        TRY(puts8(w, "<!--", e));
        TRY(put(w, n->comment.bytes, n->comment.length, e));
        return puts8(w, "-->", e);
    case NODE_BOF: case NODE_EOF: return 0;
    }
    return bad_argument(e);
}
API(WsFlushWriter, 16) WsFlushWriter(Writer *w, u32 minimum, const Async *async, WebError *e) {
    if (!w) return bad_argument(e);
    if (!w->sink || w->size < minimum || !w->size) return 0;
    Bytes b = {w->size, w->out};
    TRY(w->sink(w->sink_state, &b, 1, NULL, e));
    w->flushed += w->size;
    w->size = 0;
    return 0;
}
API(WsGetWriterProperty, 20) WsGetWriterProperty(Writer *w, u32 id, void *out, u32 size, WebError *e) {
    if (!w || !out) return bad_argument(e);
    if (id == 9 || id == 7) {
        if (size != sizeof(Bytes)) return bad_argument(e);
        if (!w->ready || w->sink) return fail(e, WS_OPERATION, "The writer has no buffer.");
        w->piece = (Bytes){w->size, w->out};
        if (id == 9) *(Bytes *)out = w->piece;
        else *(Buffers *)out = (Buffers){w->size != 0, &w->piece};
        return 0;
    }
    if (size != 4) return bad_argument(e);
    switch (id) {
    case 0: *(u32 *)out = w->max_depth; return 0;
    case 1: *(u32 *)out = w->fragment; return 0;
    case 3: *(u32 *)out = w->declaration; return 0;
    case 4: *(u32 *)out = 0; return 0;
    case 6: *(u32 *)out = 1; return 0;
    case 8: *(u32 *)out = w->limit; return 0;
    case 10: *(u32 *)out = w->attribute; return 0;
    case 15: *(u32 *)out = w->flushed + w->size; return 0;
    case 17: *(u32 *)out = !w->expand; return 0;
    }
    return bad_argument(e);
}

// Copy the current node, an element with all of its content. Prefixes from
// outside the element are declared again where they are used.
static u32 copy_node(Writer *w, Reader *r, WebError *e) {
    const Node *n;
    if (r->type != NODE_ELEMENT) {
        TRY(WsGetReaderNode(r, &n, e));
        TRY(WsWriteNode(w, n, e));
        return next(r, e);
    }
    u32 depth = r->depth;
    for (int first = 1;; first = 0) {
        TRY(WsGetReaderNode(r, &n, e));
        TRY(WsWriteNode(w, n, e));
        // Text may contain qualified names, so keep every outer prefix.
        for (u32 j = first ? r->binding_count : 0; j--;) {
            Name now;
            Binding *b = r->bindings + j;
            if (!in_scope(w, &b->prefix, &now) && resolve(r, &b->prefix, &now)) TRY(declare(w, &b->prefix, &now, e));
        }
        int last = r->type == NODE_END && r->depth == depth;
        TRY(next(r, e));
        if (last) return 0;
    }
}
API(WsCopyNode, 12) WsCopyNode(Writer *w, Reader *r, WebError *e) {
    if (!w || !r) return bad_argument(e);
    TRY(load(r, e));
    return copy_node(w, r, e);
}
// `rest`: all remaining nodes of the content instead of one.
static u32 read_buffer(Reader *r, WebHeap *h, int rest, XmlBuffer **out, WebError *e) {
    u32 depth = 1024;
    const Property deep = {0, &depth, 4};
    Writer *w;
    *out = NULL;
    TRY(WsCreateWriter(&deep, 1, &w, e));
    XmlBuffer *b;
    u32 hr = WsCreateXmlBuffer(h, NULL, 0, &b, e);
    if (!failed(hr)) hr = WsSetOutputToBuffer(w, b, NULL, 0, e);
    if (!failed(hr) && !rest) hr = copy_node(w, r, e);
    while (!failed(hr) && rest && r->type != NODE_END && r->type != NODE_EOF) hr = copy_node(w, r, e);
    if (!failed(hr)) hr = deliver(w, e);
    WsFreeWriter(w);
    if (!failed(hr)) *out = b;
    return hr;
}
API(WsReadXmlBuffer, 16) WsReadXmlBuffer(Reader *r, WebHeap *h, XmlBuffer **out, WebError *e) {
    if (!r || !h || !out) return bad_argument(e);
    TRY(load(r, e));
    return read_buffer(r, h, 0, out, e);
}
API(WsWriteXmlBuffer, 12) WsWriteXmlBuffer(Writer *w, XmlBuffer *b, WebError *e) {
    u32 depth = 1024;
    const Property deep = {0, &depth, 4};
    Reader *r;
    if (!w || !b) return bad_argument(e);
    TRY(WsCreateReader(&deep, 1, &r, e));
    u32 hr = WsSetInputToBuffer(r, b, NULL, 0, e);
    if (!failed(hr)) hr = next(r, e);
    while (!failed(hr) && r->type != NODE_EOF) hr = copy_node(w, r, e);
    WsFreeReader(r);
    return hr;
}
API(WsWriteXmlBufferToBytes, 36) WsWriteXmlBufferToBytes(Writer *w, XmlBuffer *b, const u32 *encoding, const Property *props, u32 count, WebHeap *h,
                            void **out, u32 *size, WebError *e) {
    if (!w || !b || !h || !out || !size) return bad_argument(e);
    const u32 memory = 1;
    TRY(WsSetOutput(w, encoding, &memory, props, count, e));
    TRY(WsWriteXmlBuffer(w, b, e));
    TRY(alloc(h, w->size, out, e));
    copy(*out, w->out, w->size);
    *size = w->size;
    return 0;
}
