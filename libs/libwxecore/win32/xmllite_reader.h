// SPDX-License-Identifier: MIT
static const u32 reader_id[] = {0x7279fc81, 0x4095709d, 0xfe693db6, 0x30900d4b};
typedef struct {
    void *const *table;
    u32 refs, encoding, hint;
    Stream *stream;
    u16 *base;
} Input;
typedef struct {
    void *const *table;
    u32 refs, pos, attribute, type, chunk, error;
    uintptr_t props[8];
    Input *input;
    XmlTree *tree;
    u16 *strings[5];
    struct ReaderText *texts; // Everything handed out since the last Read.
    struct ReaderText *namespaces[32]; // One text for each namespace of the document.
    XmlError diagnostic;
} Reader;

static u32 input_add(Input *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }
static u32 input_release(Input *o) {
    u32 refs = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        o->stream->ops->release(o->stream);
        free(o->base);
        free(o);
    }
    return refs;
}
static u32 input_query(Input *o, const void *iid, void **out) {
    if (!iid || !out) return POINTER;
    *out = NULL;
    if (!same(iid, unknown)) return NO_INTERFACE;
    *out = o;
    input_add(o);
    return 0;
}
static void *const input_methods[] = {input_query, input_add, input_release};

EXPORT(CreateXmlReaderInputWithEncodingCodePage, 24) CreateXmlReaderInputWithEncodingCodePage(Stream *source, void *allocator, u32 cp,
                                               int hint, const u16 *base, Input **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (allocator) return UNSUPPORTED;
    if (cp != 65001 && cp != 1200) return BAD_ENCODING;
    u32 n = length(base);
    if (n > 65535) return BAD_ARG;
    Stream *stream;
    TRY(get_stream(source, &stream));
    Input *o = malloc(sizeof *o);
    if (!o) {
        stream->ops->release(stream);
        return NOMEM;
    }
    *o = (Input){input_methods, 1, cp, !!hint, stream, NULL};
    if (n) {
        o->base = malloc((n + 1) * 2);
        if (!o->base) {
            input_release(o);
            return NOMEM;
        }
        __builtin_memcpy(o->base, base, (n + 1) * 2);
    }
    *out = o;
    return 0;
}
EXPORT(CreateXmlReaderInputWithEncodingName, 24) CreateXmlReaderInputWithEncodingName(Stream *source, void *allocator, const u16 *name,
                                           int hint, const u16 *base, Input **out) {
    return CreateXmlReaderInputWithEncodingCodePage(source, allocator, code_page(name), hint, base, out);
}

typedef struct ReaderText {
    struct ReaderText *next;
    u32 len;
    u16 text[];
} ReaderText;
static ReaderText *new_text(XmlSlice v, ReaderText **list) {
    ReaderText *t = malloc(sizeof *t + (v.len + 1) * 2);
    if (!t) return NULL;
    __builtin_memcpy(t->text, v.p, v.len * 2);
    t->text[v.len] = 0;
    t->len = v.len;
    t->next = *list;
    return *list = t;
}
static void free_texts(ReaderText **list) {
    while (*list) {
        ReaderText *next = (*list)->next;
        free(*list);
        *list = next;
    }
}
// Programs recognize a namespace by the address of its text. The declaration
// and all elements in the namespace therefore share one text.
static ReaderText *namespace_text(Reader *r, XmlSlice v) {
    u32 hash = v.len;
    for (u32 j = 0; j < v.len; ++j) hash = hash * 31 + v.p[j];
    ReaderText **list = r->namespaces + hash % 32;
    for (ReaderText *t = *list; t; t = t->next)
        if (xml_equal((XmlSlice){t->text, t->len}, v)) return t;
    return new_text(v, list);
}
static void forget_strings(Reader *r) {
    for (unsigned j = 0; j < 5; ++j) r->strings[j] = NULL;
    r->chunk = 0;
}
static void clear_strings(Reader *r) {
    forget_strings(r);
    free_texts(&r->texts);
}
static u32 set_input(Reader *r, Stream *object) {
    Input *input = NULL;
    if (object && (const void *)object->ops == input_methods) {
        input = (Input *)object;
        input_add(input);
    } else if (object) {
        TRY(CreateXmlReaderInputWithEncodingCodePage(object, NULL, 65001, 1, NULL, &input));
    }
    clear_strings(r);
    for (u32 j = 0; j < 32; ++j) free_texts(r->namespaces + j);
    xml_release(r->tree);
    if (r->input) input_release(r->input);
    r->input = input;
    r->tree = NULL;
    r->pos = r->attribute = r->type = r->error = 0;
    r->props[5] = input ? 0 : 4;
    return 0;
}
static u32 reader_add(Reader *r) { return __atomic_add_fetch(&r->refs, 1, __ATOMIC_RELAXED); }
static u32 reader_release(Reader *r) {
    u32 refs = __atomic_sub_fetch(&r->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        set_input(r, NULL);
        if (r->props[0]) ((Stream *)r->props[0])->ops->release((Stream *)r->props[0]);
        free(r);
    }
    return refs;
}
static u32 reader_query(Reader *r, const void *iid, void **out) {
    if (!out || !iid) return POINTER;
    *out = NULL;
    if (!same(iid, unknown) && !same(iid, reader_id)) return NO_INTERFACE;
    *out = r;
    reader_add(r);
    return 0;
}
static u32 reader_get(Reader *r, u32 key, uintptr_t *out) {
    if (!out) return POINTER;
    if (key >= 8) return BAD_ARG;
    *out = r->props[key];
    if (!key && *out) ((Stream *)*out)->ops->add((Stream *)*out);
    return 0;
}
static u32 reader_set(Reader *r, u32 key, uintptr_t value) {
    if (key >= 8 || key == 5) return BAD_ARG;
    if (key == 1 && value != 0 && value != 2) return UNSUPPORTED;
    if (key == 7 && value != r->props[key]) return UNSUPPORTED;
    if (key < 5 && key > 1 && value) return UNSUPPORTED;
    if (!key) {
        // IMultiLanguage2 converts encodings other than UTF-8 and UTF-16.
        Stream *old = (Stream *)r->props[0], *next = (Stream *)value;
        if (next) next->ops->add(next);
        if (old) old->ops->release(old);
    }
    r->props[key] = value;
    return 0;
}
// The name in an XML declaration that one byte per character can hold.
static u32 declared_name(const u8 *s, u32 n, u16 *out, u32 room) {
    static const char start[] = "<?xml", key[] = "encoding";
    u32 j = 0, k = 0, size = 0;
    while (j < 5) if (j >= n || s[j] != (u8)start[j]) return 0; else ++j;
    for (; j < n && s[j] != '>'; ++j) {
        for (k = 0; key[k] && j + k < n && s[j + k] == (u8)key[k]; ++k) {}
        if (!key[k]) break;
    }
    if (j >= n || key[k]) return 0;
    for (j += k; j < n && (s[j] <= ' ' || s[j] == '='); ++j) {}
    if (j >= n || (s[j] != '"' && s[j] != '\'')) return 0;
    for (u8 quote = s[j++]; j < n && s[j] != quote; ++j) {
        if (size + 1 >= room) return 0;
        out[size++] = s[j];
    }
    out[size] = 0;
    return size;
}
// Returns 1 if the input needs no conversion.
static u32 convert_input(Reader *r, const u8 *s, u32 n) {
    typedef u32 (*GetCharset)(void *, const u16 *, void *);
    typedef u32 (*Widen)(void *, u32 *, u32, const u8 *, u32 *, u16 *, u32 *);
    struct { u32 page, internet; u16 name[50]; } set;
    struct { void *const *table; } *language = (void *)r->props[0];
    u16 name[50];
    u32 mode = 0, used = n, units = 0;
    if (!language || !declared_name(s, n, name, 50) || code_page(name)) return 1;
    if (((GetCharset)language->table[7])(language, name, &set)) return BAD_ENCODING;
    Widen widen = (Widen)language->table[10];
    if (widen(language, &mode, set.internet, s, &used, NULL, &units)) return BAD_ENCODING;
    u16 *text = malloc(((size_t)units + 1) * 2);
    if (!text) return NOMEM;
    used = n;
    u32 hr = widen(language, &mode, set.internet, s, &used, text, &units);
    if (!hr) {
        r->tree = xml_parse_converted(text, units, 1, &r->diagnostic);
        hr = r->tree ? 0 : r->diagnostic.code;
    } else hr = BAD_ENCODING;
    free(text);
    return hr;
}
static u32 load_tree(Reader *r) {
    Stream *stream = r->input->stream;
    u32 cap = 4096, n = 0, status = 0;
    u8 *bytes = malloc(cap + 2);
    if (!bytes) return NOMEM;
    for (;;) {
        if (n == cap) {
            if (cap > XML_BYTE_LIMIT) { status = BAD_ARG; break; }
            cap = cap == XML_BYTE_LIMIT ? cap + 1 : cap * 2;
            u8 *p = realloc(bytes, cap + 2);
            if (!p) { status = NOMEM; break; }
            bytes = p;
        }
        u32 got = 0;
        status = stream->ops->read(stream, bytes + 2 + n, cap - n, &got);
        if (status > 1) break;
        if (got > cap - n) { status = BAD_ARG; break; }
        n += got;
        if (status == 1 || !got) {
            int bom = n >= 2 && ((bytes[2] == 255 && bytes[3] == 254) ||
                                 (bytes[2] == 254 && bytes[3] == 255));
            int prepend = !bom && r->input->encoding == 1200;
            if (bom && !r->input->hint && r->input->encoding == 65001) {
                status = BAD_ENCODING;
                break;
            }
            if (!bom && !prepend && (status = convert_input(r, bytes + 2, n)) != 1) break;
            bytes[0] = 255;
            bytes[1] = 254;
            r->tree = xml_parse_file(bytes + (prepend ? 0 : 2), n + (prepend ? 2 : 0), 1, &r->diagnostic);
            status = r->tree ? 0 : r->diagnostic.code;
            break;
        }
    }
    free(bytes);
    return status;
}
static XmlNode *current(Reader *r) {
    return r->tree && r->pos ? r->tree->nodes + r->pos + r->attribute : NULL;
}
static u32 node_type(Reader *r, u32 *out) {
    if (!out) return POINTER;
    *out = r->attribute ? XML_ATTRIBUTE : r->type;
    return 0;
}
static int is_empty(Reader *r) {
    XmlNode *node = current(r);
    return node && !r->attribute && r->type == XML_ELEMENT &&
           node->raw.len >= 2 && node->raw.p[node->raw.len - 2] == '/';
}
static u32 depth(Reader *r, u32 *out) {
    if (!out) return POINTER;
    XmlNode *n = current(r);
    *out = 0;
    while (n && n->parent) {
        ++*out;
        n = r->tree->nodes + n->parent;
    }
    return 0;
}
static u32 read_node(Reader *r, u32 *type) {
    if (type) *type = 0;
    if (!r->input) return BAD_STATE;
    if (r->error) return r->error;
    if (r->props[5] == 3) return 1;
    clear_strings(r);
    r->attribute = 0;
    if (!r->tree && (r->error = load_tree(r))) {
        r->props[5] = 2;
        return r->error;
    }
    XmlNode *n = r->tree->nodes + r->pos;
    int closing = 0;
    if (!r->pos || (r->type == XML_ELEMENT && !is_empty(r))) {
        if (n->first) r->pos = n->first;
        else closing = 1;
    } else if (n->next) r->pos = n->next;
    else {
        r->pos = n->parent;
        closing = 1;
    }
    if (!r->pos) {
        r->type = 0;
        r->props[5] = 3;
        return 1;
    }
    n = current(r);
    r->props[5] = 1;
    r->type = closing ? 15 : n->type;
    if (r->type == XML_PI && xml_equal(n->name, (XmlSlice){L"xml", 3})) r->type = 17;
    if (r->type == XML_TEXT) {
        u32 j = 0;
        while (j < n->value.len && n->value.p[j] <= 32) ++j;
        if (j == n->value.len) r->type = 13;
    }
    u32 level;
    depth(r, &level);
    if (r->type == XML_ELEMENT && r->props[6] && level >= r->props[6]) {
        r->props[5] = 2;
        return r->error = BAD_DEPTH;
    }
    if (type) *type = r->type;
    return 0;
}
static u32 attribute_count(Reader *r, u32 *out) {
    if (!out) return POINTER;
    *out = r->type == XML_ELEMENT ? r->tree->nodes[r->pos].attributes : 0;
    return 0;
}
static u32 move_attribute(Reader *r, u32 index) {
    u32 count;
    attribute_count(r, &count);
    if (index > count || (!index && !r->attribute)) return 1;
    // Programs compare the values of several attributes of one element.
    // Their strings stay valid until the next Read.
    forget_strings(r);
    r->attribute = index;
    return 0;
}
static u32 first_attribute(Reader *r) { return move_attribute(r, 1); }
static u32 next_attribute(Reader *r) { return move_attribute(r, r->attribute + 1); }
static u32 move_element(Reader *r) { return move_attribute(r, 0); }
static XmlSlice prefix_of(XmlSlice name) {
    for (u32 j = 0; j < name.len; ++j)
        if (name.p[j] == ':') return (XmlSlice){name.p, j};
    return (XmlSlice){0};
}
static XmlSlice local_of(XmlSlice name) {
    XmlSlice prefix = prefix_of(name);
    if (!prefix.len) return name;
    return (XmlSlice){name.p + prefix.len + 1, name.len - prefix.len - 1};
}
static int is_declaration(XmlNode *n) {
    XmlSlice xmlns = {L"xmlns", 5};
    return n->type == XML_ATTRIBUTE && (xml_equal(n->name, xmlns) || xml_equal(prefix_of(n->name), xmlns));
}
static XmlSlice namespace_of(Reader *r, XmlNode *n) {
    if (!n || (n->type != XML_ATTRIBUTE && n->type != XML_ELEMENT)) return (XmlSlice){0};
    XmlSlice prefix = prefix_of(n->name), xmlns = {L"xmlns", 5};
    if (xml_equal(prefix, (XmlSlice){L"xml", 3})) return (XmlSlice){L"http://www.w3.org/XML/1998/namespace", 36};
    if (n->type == XML_ATTRIBUTE) {
        if (is_declaration(n))
            return (XmlSlice){L"http://www.w3.org/2000/xmlns/", 29};
        if (!prefix.len) return (XmlSlice){0};
        n = r->tree->nodes + n->parent;
    }
    for (;;) {
        for (u32 i = 1; i <= n->attributes; ++i) {
            XmlSlice key = n[i].name;
            if (!prefix.len ? xml_equal(key, xmlns) :
                xml_equal(prefix_of(key), xmlns) && xml_equal(local_of(key), prefix))
                return n[i].value;
        }
        if (!n->parent) return (XmlSlice){0};
        n = r->tree->nodes + n->parent;
    }
}
static u32 by_name(Reader *r, const u16 *name, const u16 *uri) {
    if (!name) return POINTER;
    u32 count;
    attribute_count(r, &count);
    for (u32 i = 1; i <= count; ++i) {
        XmlNode *n = r->tree->nodes + r->pos + i;
        if (xml_equal(local_of(n->name), (XmlSlice){name, length(name)}) &&
            xml_equal(namespace_of(r, n), (XmlSlice){uri, length(uri)}))
            return move_attribute(r, i);
    }
    return 1;
}
static u32 part(Reader *r, u32 field, const u16 **out, u32 *len) {
    if (!out) return POINTER;
    XmlNode *n = current(r);
    XmlSlice v = {0};
    if (n) switch (field) {
        case 0: v = n->name; break;
        case 1: v = namespace_of(r, n); break;
        case 2: v = local_of(n->name); break;
        case 3: v = prefix_of(n->name); break;
        case 4: v = n->value; break;
    }
    if (v.len && !r->strings[field]) {
        int shared = field == 1 || (field == 4 && is_declaration(n));
        ReaderText *t = shared ? namespace_text(r, v) : new_text(v, &r->texts);
        if (!t) return NOMEM;
        r->strings[field] = t->text;
    }
    *out = v.len ? r->strings[field] : L"";
    if (len) *len = v.len;
    return 0;
}
#define FIELD(name, index) static u32 name(Reader *r, const u16 **s, u32 *n) { return part(r, index, s, n); }
FIELD(qualified_name, 0)
FIELD(namespace_uri, 1)
FIELD(local_name, 2)
FIELD(prefix_name, 3)
FIELD(node_value, 4)
#undef FIELD
static u32 value_chunk(Reader *r, u16 *output, u32 count, u32 *done) {
    if (!output || !done) return POINTER;
    XmlNode *n = current(r);
    *done = 0;
    if (!n || r->chunk >= n->value.len) return 1;
    u32 size = n->value.len - r->chunk;
    if (size > count) size = count;
    __builtin_memcpy(output, n->value.p + r->chunk, size * 2);
    r->chunk += size;
    *done = size;
    return 0;
}
static u32 base_uri(Reader *r, const u16 **out, u32 *n) {
    if (!out) return POINTER;
    *out = r->input && r->input->base ? r->input->base : L"";
    if (n) *n = length(*out);
    return 0;
}
static int is_default(Reader *r) { (void)r; return 0; } // DTD processing is disabled.
static int eof(Reader *r) { return r->props[5] == 3; }
static u32 position(Reader *r, u32 *out, int column) {
    if (!out) return POINTER;
    if (r->error) {
        *out = column ? r->diagnostic.column : r->diagnostic.line;
        return 0;
    }
    XmlNode *n = current(r);
    *out = 0;
    if (!n) return 0;
    const u16 *end = n->raw.p;
    if (r->type == 15) {
        end += n->raw.len;
        while (end > n->raw.p && *end != '<') --end;
    }
    u32 line = 1, col = 1;
    for (const u16 *p = r->tree->source; p < end; ++p) {
        if (*p == 10) { ++line; col = 1; }
        else ++col;
    }
    *out = column ? col : line;
    return 0;
}
static u32 line_number(Reader *r, u32 *out) { return position(r, out, 0); }
static u32 line_position(Reader *r, u32 *out) { return position(r, out, 1); }
EXPORT(CreateXmlReader, 12) CreateXmlReader(const void *iid, Reader **out, void *allocator) {
    static void *const methods[] = {
        reader_query, reader_add, reader_release, set_input, reader_get, reader_set,
        read_node, node_type, first_attribute, next_attribute, by_name, move_element,
        qualified_name, namespace_uri, local_name, prefix_name, node_value, value_chunk,
        base_uri, is_default, is_empty, line_number, line_position, attribute_count, depth, eof
    };
    if (!iid || !out) return POINTER;
    *out = NULL;
    if (!same(iid, reader_id) && !same(iid, unknown)) return NO_INTERFACE;
    if (allocator) return UNSUPPORTED;
    Reader *r = malloc(sizeof *r);
    if (!r) return NOMEM;
    *r = (Reader){.table = methods, .refs = 1, .props = {0, 2, 0, 0, 0, 4, XML_DEPTH_LIMIT, 10000000}};
    *out = r;
    return 0;
}
