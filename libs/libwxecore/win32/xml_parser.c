// SPDX-License-Identifier: MIT
// Bounded, non-recursive XML reader. The parser sees only a memory span,
// with no callback for fetching a DTD, external entity or stylesheet.
#include "xml_parser.h"

extern void *malloc(size_t);
extern void *realloc(void *, size_t);
extern void free(void *);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);

enum { STRING, UTF8, UTF16LE, UTF16BE, CONVERTED, NO_MEMORY = 0x8007000e, BAD_XML = 0x80004005 };
typedef struct {
    XmlTree *tree;
    const u16 *p;
    u16 *output;
    u32 capacity, parent, depth, encoding;
    XmlError *error;
} Parser;

void xml_release(XmlTree *tree) {
    if (tree && !__atomic_sub_fetch(&tree->refs, 1, __ATOMIC_ACQ_REL)) {
        free(tree->nodes);
        free(tree->source);
        free(tree->decoded);
        free(tree);
    }
}

static XmlSlice copy_slice(u16 **target, XmlSlice src) {
    XmlSlice result = {*target, src.len};
    for (u32 i = 0; i < src.len; ++i)
        *(*target)++ = src.p[i];
    return result;
}

// Clone one bounded preorder range. Copy the nested raw XML just once
// and keep separate decoded text for values containing character entities.
// The sentinel at zero permits relative queries on a detached subtree.
XmlTree *xml_clone_subtree(const XmlTree *tree, u32 index, int deep) {
    if (!tree || !index || index >= tree->count)
        return NULL;
    const XmlNode *root = tree->nodes + index;
    u32 count = deep ? root->end - index : 1 + root->attributes;
    u32 units = 0;
    for (u32 i = 0; i < count; ++i)
        units += root[i].name.len + root[i].value.len;
    XmlSlice raw = root->raw;
    int empty_element = !deep && root->type == XML_ELEMENT;
    if (empty_element) {
        // Find the actual end of the last attribute, even if a quoted
        // value contains '>'. Preserve the original attribute escaping.
        XmlSlice last = root[root->attributes].raw;
        raw.len = root->attributes ? (u32)((last.p + last.len) - raw.p) : 1 + root->name.len;
    }
    XmlTree *copy = malloc(sizeof *copy);
    if (!copy)
        return NULL;
    *copy = (XmlTree){.refs = 1, .count = count + 1, .root = root->type == XML_ELEMENT,
                      .nodes = malloc((count + 1) * sizeof(XmlNode)),
                      .source = malloc((raw.len + 3) * sizeof(u16)),
                      .decoded = malloc((units + 1) * sizeof(u16))};
    if (!copy->nodes || !copy->source || !copy->decoded) {
        xml_release(copy);
        return NULL;
    }
    u16 *p = copy->source;
    copy_slice(&p, raw);
    if (empty_element) {
        *p++ = '/';
        *p++ = '>';
    }
    *p = 0;
    copy->nodes[0] = (XmlNode){.type = XML_DOCUMENT, .end = copy->count,
                              .raw = {copy->source, p - copy->source}};
    u16 *decoded = copy->decoded;
    for (u32 i = 0; i < count; ++i) {
        XmlNode *n = copy->nodes + i + 1;
        *n = root[i];
        n->name = copy_slice(&decoded, root[i].name);
        n->value = copy_slice(&decoded, root[i].value);
        n->raw.p = copy->source + (root[i].raw.p - raw.p);
        n->end = i ? n->end - index + 1 : copy->count;
        n->parent = i ? n->parent - index + 1 : 0;
        n->prev = i && n->prev ? n->prev - index + 1 : 0;
        n->next = i && n->next ? n->next - index + 1 : 0;
        n->first = deep && n->first ? n->first - index + 1 : 0;
        n->last = deep && n->last ? n->last - index + 1 : 0;
    }
    copy->nodes[1].raw = copy->nodes[0].raw;
    return copy;
}

// A growing document usually receives many small subtrees at the same
// position. Reuse an exclusive buffer after checking every failure case.
// Nodes preceding the insertion stay put. Only the parent's ancestors,
// their sibling links, the former last child and the suffix change.
static XmlTree *append_reserved(XmlTree *tree, u32 parent, u32 prefix,
                                const XmlNode *src, u32 first, u32 add, u32 *hr) {
    u32 depth = 0, ends[XML_DEPTH_LIMIT];
    for (u32 j = parent; j; j = tree->nodes[j].parent)
        ends[depth++] = src->end;
    u32 units = tree->decoded_used;
    for (u32 j = 0; j < add; ++j) {
        const XmlNode *n = src + j;
        units += n->name.len + n->value.len;
        if (n->type == XML_ELEMENT) {
            while (depth && first + j >= ends[depth - 1])
                --depth;
            if (depth == XML_DEPTH_LIMIT)
                return NULL;
            ends[depth++] = n->end;
        }
    }
    if (units > tree->unit_capacity)
        return NULL;

    XmlNode *nodes = tree->nodes, *p = nodes + parent;
    u32 at = p->end, chars = src->raw.len;
    for (u32 j = nodes[0].raw.len + 1; j > prefix; --j)
        tree->source[j - 1 + chars] = tree->source[j - 1];
    u16 *raw = tree->source + prefix;
    copy_slice(&raw, src->raw);
    for (u32 j = tree->count; j > at; --j) {
        XmlNode *n = nodes + j - 1 + add;
        *n = nodes[j - 1];
        n->raw.p += chars;
        n->end += add;
        if (n->parent >= at) n->parent += add;
        if (n->first) n->first += add;
        if (n->last) n->last += add;
        if (n->next) n->next += add;
        if (n->prev >= at) n->prev += add;
    }
    for (u32 j = parent;; j = nodes[j].parent) {
        XmlNode *n = nodes + j;
        n->end += add;
        n->raw.len += chars;
        if (n->last >= at) n->last += add;
        if (n->next >= at) n->next += add;
        if (!j)
            break;
    }
    u16 *decoded = tree->decoded + tree->decoded_used;
    for (u32 i = 0; i < add; ++i) {
        XmlNode *n = nodes + at + i;
        *n = src[i];
        n->name = copy_slice(&decoded, n->name);
        n->value = copy_slice(&decoded, n->value);
        n->raw.p = tree->source + prefix + (n->raw.p - src->raw.p);
        n->end = at + (n->end - first);
        n->parent = i ? at + (n->parent - first) : parent;
        n->prev = !i ? p->last : n->prev ? at + (n->prev - first) : 0;
        n->next = i && n->next ? at + (n->next - first) : 0;
        if (n->first) n->first = at + (n->first - first);
        if (n->last) n->last = at + (n->last - first);
    }
    if (p->last)
        nodes[p->last].next = at;
    else
        p->first = at;
    p->last = at;
    tree->count += add;
    tree->decoded_used = units;
    __atomic_add_fetch(&tree->refs, 1, __ATOMIC_RELAXED);
    *hr = 0;
    return tree;
}

static u32 reserve(u32 n, u32 limit) {
    u32 extra = n / 3 + 32;
    return extra < limit - n ? n + extra : limit;
}

// Replace one contiguous preorder range and its raw XML in a new snapshot.
// Do not reparse: adjacent text nodes must retain separate identities, and
// insignificant whitespace and the source encoding declaration must survive.
// Rebuild links in preorder. Parents always precede their children.
XmlTree *xml_splice(XmlTree *tree, u32 parent_index, u32 at, const XmlTree *from,
                    u32 first, int exclusive, u32 *hr) {
    *hr = 0x80070057;
    // A new document has no snapshot until its first root is appended.
    static XmlNode empty = {.type = XML_DOCUMENT, .end = 1, .raw = {L"", 0}};
    static XmlTree blank = {.nodes = &empty, .count = 1};
    if (!tree)
        tree = &blank;
    if (parent_index >= tree->count || at >= tree->count || (!at && !from) ||
        (from && (!first || first >= from->count)))
        return NULL;
    const XmlNode *parent_node = tree->nodes + parent_index;
    const XmlNode *old = at ? tree->nodes + at : NULL, *src = from ? from->nodes + first : NULL;
    u32 drop = old ? old->end - at : 0, add = src ? src->end - first : 0;
    XmlSlice original = tree->nodes[0].raw, incoming = src ? src->raw : (XmlSlice){0};
    u32 prefix, suffix, expand = 0;
    if (old) {
        prefix = old->raw.p - original.p;
        suffix = prefix + old->raw.len;
    } else {
        // Append immediately before the closing tag. Expand <name .../>
        // in place, keeping attribute slices and surrounding markup intact.
        at = parent_node->end;
        prefix = suffix = (parent_node->raw.p - original.p) + parent_node->raw.len;
        if (parent_index) {
            if (prefix < 2)
                return NULL;
            if (original.p[prefix - 2] == '/') {
                prefix -= 2;
                expand = parent_node->name.len + 4; // > and </name>
            } else {
                while (prefix && original.p[--prefix] != '<') {}
                if (original.p[prefix + 1] != '/')
                    return NULL;
                suffix = prefix;
            }
        }
    }
    u32 tail = original.len - suffix, len = prefix + expand + incoming.len + tail;
    u32 count = tree->count - drop + add;
    if (count > XML_NODE_LIMIT || len > XML_BYTE_LIMIT)
        return NULL;
    if (!old && exclusive && parent_index && !expand && from != tree &&
        count <= tree->node_capacity && len <= tree->unit_capacity)
        return append_reserved(tree, parent_index, prefix, src, first, add, hr);
    u32 nodes = old ? count : reserve(count, XML_NODE_LIMIT);
    u32 units = old ? len : reserve(len, XML_BYTE_LIMIT);
    *hr = NO_MEMORY;
    XmlTree *out = malloc(sizeof *out);
    if (!out)
        return NULL;
    *out = (XmlTree){.refs = 1, .count = count,
                     .node_capacity = nodes, .unit_capacity = units,
                     .nodes = malloc(nodes * sizeof(XmlNode)),
                     .source = malloc((units + 1) * sizeof(u16)),
                     .decoded = malloc((units + 1) * sizeof(u16))};
    if (!out->nodes || !out->source || !out->decoded) {
        xml_release(out);
        return NULL;
    }
    u16 *p = out->source, *decoded = out->decoded;
    copy_slice(&p, (XmlSlice){original.p, prefix});
    if (expand)
        *p++ = '>';
    u32 inserted_start = p - out->source;
    copy_slice(&p, incoming);
    if (expand) {
        *p++ = '<';
        *p++ = '/';
        copy_slice(&p, parent_node->name);
        *p++ = '>';
    }
    copy_slice(&p, (XmlSlice){original.p + suffix, tail});
    *p = 0;

    u32 ends[XML_DEPTH_LIMIT], depth = 0;
    for (u32 i = 0; i < count; ++i) {
        int inserted = i >= at && i < at + add;
        const XmlNode *n = inserted ? src + (i - at) :
                           tree->nodes + (i < at ? i : i - add + drop);
        XmlNode *d = out->nodes + i;
        *d = *n;
        if (n->name.len + n->value.len > len - (u32)(decoded - out->decoded))
            goto invalid;
        d->name = copy_slice(&decoded, n->name);
        d->value = copy_slice(&decoded, n->value);
        d->prev = d->next = d->first = d->last = 0;
        if (inserted) {
            d->raw.p = out->source + inserted_start + (n->raw.p - incoming.p);
            d->parent = i == at ? parent_index : at + (n->parent - first);
            d->end = at + (n->end - first);
        } else {
            u32 offset = n->raw.p - original.p;
            // The final sibling may also end at the insertion point.
            // Only the parent and its ancestors grow in that case.
            int ancestor = i <= parent_index && n->end > parent_index;
            if (i >= at)
                offset = offset + len - original.len;
            else if (ancestor)
                d->raw.len = n->raw.len + len - original.len;
            d->raw.p = out->source + offset;
            if (n->parent >= at + drop)
                d->parent = n->parent - drop + add;
            if (ancestor || i >= at)
                d->end = n->end - drop + add;
        }
        if (!i || d->type == XML_ATTRIBUTE)
            continue;
        if (d->type == XML_ELEMENT) {
            while (depth && i >= ends[depth - 1])
                --depth;
            if (depth == XML_DEPTH_LIMIT)
                goto invalid;
            ends[depth++] = d->end;
            if (!d->parent) {
                if (out->root)
                    goto invalid;
                out->root = i;
            }
        }
        XmlNode *parent = out->nodes + d->parent;
        d->prev = parent->last;
        if (d->prev)
            out->nodes[d->prev].next = i;
        else
            parent->first = i;
        parent->last = i;
    }
    out->decoded_used = decoded - out->decoded;
    *hr = 0;
    return out;
invalid:
    *hr = 0x80070057;
    xml_release(out);
    return NULL;
}

int xml_equal(XmlSlice a, XmlSlice b) {
    if (a.len != b.len)
        return 0;
    for (u32 i = 0; i < a.len; ++i)
        if (a.p[i] != b.p[i])
            return 0;
    return 1;
}

// XML 1.0 NameStartChar and NameChar in the BMP.
int xml_name_start(u16 c) {
    return c == ':' || c == '_' || (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') ||
           (c >= 0xc0 && c <= 0xd6) || (c >= 0xd8 && c <= 0xf6) || (c >= 0xf8 && c <= 0x2ff) ||
           (c >= 0x370 && c <= 0x37d) || (c >= 0x37f && c <= 0x1fff) ||
           c == 0x200c || c == 0x200d || (c >= 0x2070 && c <= 0x218f) ||
           (c >= 0x2c00 && c <= 0x2fef) || (c >= 0x3001 && c <= 0xd7ff) ||
           (c >= 0xf900 && c <= 0xfdcf) || (c >= 0xfdf0 && c <= 0xfffd);
}
int xml_name_char(u16 c) {
    return xml_name_start(c) || c == '-' || c == '.' || (c >= '0' && c <= '9') ||
           c == 0xb7 || (c >= 0x300 && c <= 0x36f) || c == 0x203f || c == 0x2040;
}
static int space(u16 c) { return c == ' ' || c == '\t' || c == '\n' || c == '\r'; }
static int legal(u32 c) {
    return c == 9 || c == 10 || c == 13 || (c >= 32 && c <= 0xd7ff) ||
           (c >= 0xe000 && c <= 0xfffd) || (c >= 0x10000 && c <= 0x10ffff);
}

static int fail(Parser *s, const u16 *reason) {
    if (s->error->code)
        return 0;
    const u16 *start = s->tree->source;
    *s->error = (XmlError){.code = BAD_XML, .line = 1, .column = 1,
                           .offset = s->p - start, .reason = reason};
    for (const u16 *p = start; p < s->p; ++p) {
        if (*p == '\n') {
            start = p + 1;
            s->error->line++;
            s->error->column = 1;
        } else
            s->error->column++;
    }
    // Snapshot the failing line before the parser frees its source. For
    // large single-line documents, keep a window around the reported column.
    if (s->p - start >= XML_ERROR_LINE_LIMIT) {
        start = s->p - XML_ERROR_LINE_LIMIT / 2;
        if ((*start & 0xfc00) == 0xdc00)
            ++start;
    }
    u32 n = 0;
    while (n < XML_ERROR_LINE_LIMIT && start[n] && start[n] != '\n') {
        s->error->source[n] = start[n];
        ++n;
    }
    if (n && (start[n - 1] & 0xfc00) == 0xd800)
        s->error->source[n - 1] = 0;
    return 0;
}
static int skip_space(Parser *s) {
    const u16 *begin = s->p;
    while (space(*s->p))
        ++s->p;
    return s->p != begin;
}
static int take(Parser *s, const char *literal) {
    const u16 *p = s->p;
    while (*literal)
        if (*p++ != *literal++)
            return 0;
    s->p = p;
    return 1;
}
static XmlSlice name(Parser *s) {
    const u16 *begin = s->p;
    if (xml_name_start(*begin))
        while (xml_name_char(*s->p))
            ++s->p;
    return (XmlSlice){begin, s->p - begin};
}

static u32 add(Parser *s, u32 type, XmlSlice label, XmlSlice value, const u16 *start) {
    XmlTree *tree = s->tree;
    if (tree->count == XML_NODE_LIMIT)
        return fail(s, L"XML node limit exceeded");
    if (tree->count == s->capacity) {
        s->capacity = s->capacity ? s->capacity * 2 : 32;
        XmlNode *nodes = realloc(tree->nodes, sizeof(*nodes) * s->capacity);
        if (!nodes) {
            s->error->code = NO_MEMORY;
            return 0;
        }
        tree->nodes = nodes;
    }
    u32 i = tree->count++;
    XmlNode *n = tree->nodes + i;
    *n = (XmlNode){.type = type, .parent = s->parent, .end = i + 1,
                   .name = label, .value = value, .raw = {start, s->p - start}};
    if (type != XML_DOCUMENT) {
        XmlNode *parent = tree->nodes + s->parent;
        if (type == XML_ATTRIBUTE)
            parent->attributes++;
        else {
            n->prev = parent->last;
            if (n->prev)
                tree->nodes[n->prev].next = i;
            else
                parent->first = i;
            parent->last = i;
        }
    }
    return i;
}

static int entity(Parser *s) {
    u32 c = 0;
    if (take(s, "amp;")) c = '&';
    else if (take(s, "lt;")) c = '<';
    else if (take(s, "gt;")) c = '>';
    else if (take(s, "quot;")) c = '"';
    else if (take(s, "apos;")) c = '\'';
    else if (take(s, "#")) {
        u32 base = take(s, "x") ? 16 : 10;
        while (*s->p != ';') {
            u16 ch = *s->p;
            u32 v = ch >= '0' && ch <= '9' ? ch - '0' :
                    ch >= 'a' && ch <= 'f' ? ch - 'a' + 10 :
                    ch >= 'A' && ch <= 'F' ? ch - 'A' + 10 : 16;
            if (v >= base || (c = base * c + v) > 0x10ffff)
                return fail(s, L"Invalid character reference");
            ++s->p;
        }
        ++s->p;
        if (!legal(c))
            return fail(s, L"Illegal XML character");
    } else
        return fail(s, L"Undefined XML entity");
    if (c >= 0x10000) {
        c -= 0x10000;
        *s->output++ = 0xd800 + (c >> 10);
        c = 0xdc00 + (c & 1023);
    }
    *s->output++ = c;
    return 1;
}

static int read_value(Parser *s, u16 stop, XmlSlice *value) {
    const u16 *begin = s->output;
    while (*s->p && *s->p != stop) {
        u16 c = *s->p++;
        if (c == '<' || (stop == '<' && c == ']' && s->p[0] == ']' && s->p[1] == '>'))
            return fail(s, L"Invalid XML character data");
        if (c == '&') {
            if (!entity(s))
                return 0;
        } else
            *s->output++ = stop != '<' && space(c) ? ' ' : c;
    }
    *value = (XmlSlice){begin, s->output - begin};
    return 1;
}

static int attribute(Parser *s) {
    XmlNode *element = s->tree->nodes + s->parent;
    if (element->attributes >= 128)
        return fail(s, L"Too many attributes");
    XmlSlice label = name(s), value;
    for (u32 i = 1; i <= element->attributes; ++i)
        if (xml_equal(label, element[i].name))
            return fail(s, L"Duplicate XML attribute");
    skip_space(s);
    if (!label.len || !take(s, "="))
        return fail(s, L"Expected an XML attribute");
    skip_space(s);
    u16 quote = *s->p;
    if (quote != '"' && quote != '\'')
        return fail(s, L"Expected a quoted attribute value");
    ++s->p;
    if (!read_value(s, quote, &value) || !*s->p)
        return fail(s, L"Unterminated XML attribute");
    ++s->p;
    return add(s, XML_ATTRIBUTE, label, value, label.p) != 0;
}

static int begin_element(Parser *s, const u16 *start) {
    XmlSlice tag = name(s);
    if (!tag.len || (!s->parent && s->tree->root))
        return fail(s, L"Expected one document element");
    if (++s->depth > XML_DEPTH_LIMIT)
        return fail(s, L"XML nesting limit exceeded");
    u32 index = add(s, XML_ELEMENT, tag, (XmlSlice){0}, start);
    if (!index)
        return 0;
    if (!s->parent)
        s->tree->root = index;
    s->parent = index;
    for (;;) {
        int separated = skip_space(s);
        if (take(s, ">"))
            return 1;
        if (take(s, "/>")) {
            XmlNode *node = s->tree->nodes + index;
            node->end = s->tree->count;
            node->raw.len = s->p - start;
            s->parent = node->parent;
            --s->depth;
            return 1;
        }
        if (!separated || !attribute(s))
            return fail(s, L"Expected a space before an attribute");
    }
}

static int declaration_value(Parser *s, const char *key, const char *val, int fold) {
    Parser match = *s;
    if (!take(&match, key))
        return 0;
    skip_space(&match);
    if (!take(&match, "="))
        return 0;
    skip_space(&match);
    u16 quote = *match.p;
    if (quote != '\'' && quote != '"')
        return 0;
    ++match.p;
    while (*val) {
        u16 c = *match.p++;
        if (fold && c >= 'A' && c <= 'Z')
            c += 32;
        if (c != *val++)
            return 0;
    }
    if (*match.p != quote)
        return 0;
    s->p = match.p + 1;
    return 1;
}

// The caller has converted the text from the encoding that is named here.
static int any_encoding(Parser *s) {
    Parser match = *s;
    if (!take(&match, "encoding")) return 0;
    skip_space(&match);
    if (!take(&match, "=")) return 0;
    skip_space(&match);
    u16 quote = *match.p;
    if (quote != '\'' && quote != '"') return 0;
    while (*++match.p != quote)
        if (*match.p <= ' ' || *match.p > '~' || *match.p == '<' || *match.p == '?') return 0;
    s->p = match.p + 1;
    return 1;
}

static int declaration(Parser *s) {
    if (!declaration_value(s, "version", "1.0", 0))
        return 0;
    if (skip_space(s)) {
        if (*s->p == 'e') {
            if (!(s->encoding == CONVERTED && any_encoding(s)) &&
                !((s->encoding == STRING || s->encoding == UTF8) &&
                  declaration_value(s, "encoding", "utf-8", 1)) &&
                !(s->encoding != UTF8 && declaration_value(s, "encoding", "utf-16", 1)) &&
                // Windows "unicode" denotes little-endian UTF-16. Never
                // use the alias to override a conflicting byte encoding.
                !((s->encoding == STRING || s->encoding == UTF16LE) &&
                  declaration_value(s, "encoding", "unicode", 1)) &&
                !(s->encoding == UTF16LE && declaration_value(s, "encoding", "utf-16le", 1)) &&
                !(s->encoding == UTF16BE && declaration_value(s, "encoding", "utf-16be", 1)))
                return 0;
            if (!skip_space(s))
                return take(s, "?>");
        }
        if (declaration_value(s, "standalone", "yes", 0) || declaration_value(s, "standalone", "no", 0))
            skip_space(s);
    }
    return take(s, "?>");
}

// Read the current declaration, even if a DOM edit removed the original
// processing instruction. MSXML writes UTF-8 by default.
enum XmlOutput xml_output_encoding(const XmlTree *tree) {
    Parser s = {.p = tree->source};
    if (!take(&s, "<?xml") || !skip_space(&s) ||
        !declaration_value(&s, "version", "1.0", 0) || !skip_space(&s))
        return XML_OUT_UTF8;
    if (declaration_value(&s, "encoding", "utf-16be", 1))
        return XML_OUT_UTF16BE;
    if (declaration_value(&s, "encoding", "utf-16", 1) ||
        declaration_value(&s, "encoding", "utf-16le", 1) ||
        declaration_value(&s, "encoding", "unicode", 1))
        return XML_OUT_UTF16LE;
    return XML_OUT_UTF8;
}

static int special(Parser *s, u32 type, const u16 *start) {
    XmlSlice label = {0};
    const char *end = type == XML_PI ? "?>" : type == XML_CDATA ? "]]>" : "--";
    if (type == XML_PI) {
        label = name(s);
        if (!label.len || (!skip_space(s) && *s->p != '?'))
            return fail(s, L"Invalid processing instruction");
    }
    const u16 *data = s->p;
    if (label.len == 3 && (label.p[0] | 32) == 'x' && (label.p[1] | 32) == 'm' &&
        (label.p[2] | 32) == 'l') {
        if (start != s->tree->source || !xml_equal(label, (XmlSlice){L"xml",3}) || !declaration(s))
            return fail(s, L"Invalid XML declaration or encoding");
    } else {
        while (!take(s, end)) {
            if (!*s->p)
                return fail(s, L"Unterminated XML section");
            ++s->p;
        }
        if (type == XML_COMMENT && !take(s, ">"))
            return fail(s, L"Invalid XML comment");
    }
    return add(s, type, label, (XmlSlice){data, s->p - data - (type == XML_PI ? 2 : 3)}, start) != 0;
}

static int parse(Parser *s, int preserve) {
    add(s, XML_DOCUMENT, (XmlSlice){0}, (XmlSlice){0}, s->p);
    if (s->error->code)
        return 0;
    while (*s->p) {
        const u16 *start = s->p;
        if (!take(s, "<")) {
            if ((!preserve || !s->parent) && skip_space(s) && (!*s->p || *s->p == '<'))
                continue;
            if (!s->parent)
                return fail(s, L"Character data outside the document element");
            s->p = start;
            XmlSlice value;
            if (!read_value(s, '<', &value) || !add(s, XML_TEXT, (XmlSlice){0}, value, start))
                return 0;
        } else if (take(s, "/")) {
            XmlNode *n = s->tree->nodes + s->parent;
            if (!s->parent || !xml_equal(n->name, name(s)))
                return fail(s, L"Mismatched XML end tag");
            skip_space(s);
            if (!take(s, ">"))
                return fail(s, L"Invalid XML end tag");
            n->raw.len = s->p - n->raw.p;
            n->end = s->tree->count;
            s->parent = n->parent;
            --s->depth;
        } else if (take(s, "?")) {
            if (!special(s, XML_PI, start))
                return 0;
        } else if (take(s, "!")) {
            if (take(s, "--")) {
                if (!special(s, XML_COMMENT, start))
                    return 0;
            } else if (s->parent && take(s, "[CDATA[")) {
                if (!special(s, XML_CDATA, start))
                    return 0;
            } else
                return fail(s, L"DTD and markup declarations are disabled");
        } else if (!begin_element(s, start))
            return 0;
    }
    if (s->parent || !s->tree->root)
        return fail(s, L"Incomplete XML document");
    s->tree->nodes[0].end = s->tree->count;
    s->tree->nodes[0].raw.len = s->p - s->tree->source;
    return 1;
}

// Take ownership of a buffer with space for one trailing zero. Validate all
// UTF-16 first so a zero in a counted BSTR cannot hide a second document.
static XmlTree *read_tree(u16 *source, u32 length, int encoding, int preserve, XmlError *error) {
    XmlTree *tree = malloc(sizeof(*tree));
    if (!tree) {
        free(source);
        error->code = NO_MEMORY;
        return NULL;
    }
    *tree = (XmlTree){.refs = 1, .source = source, .decoded = malloc((length + 1) * 2)};
    *error = (XmlError){0};
    Parser s = {.tree = tree, .p = source, .output = tree->decoded, .encoding = encoding, .error = error};
    if (!tree->decoded) {
        error->code = NO_MEMORY;
        xml_release(tree);
        return NULL;
    }
    u32 n = 0;
    for (u32 i = length && source[0] == 0xfeff; i < length; ++i) {
        u16 c = source[i];
        if (c == '\r') {
            if (i + 1 < length && source[i + 1] == '\n')
                ++i;
            c = '\n';
        }
        if (c >= 0xd800 && c <= 0xdbff && i + 1 < length &&
            source[i + 1] >= 0xdc00 && source[i + 1] <= 0xdfff) {
            source[n++] = c;
            c = source[++i];
        } else if (!legal(c)) {
            // Conversion may have stopped before the terminating NUL.
            source[n] = 0;
            s.p = source + n;
            fail(&s, L"Illegal XML character");
            xml_release(tree);
            return NULL;
        }
        source[n++] = c;
    }
    source[n] = 0;
    if (!parse(&s, preserve)) {
        xml_release(tree);
        return NULL;
    }
    return tree;
}

static XmlTree *parse_text(const u16 *s, u32 units, int encoding, int preserve, XmlError *error) {
    if (!s || units > XML_BYTE_LIMIT / 2) {
        *error = (XmlError){.code = BAD_XML, .reason = L"Missing or oversized XML string"};
        return NULL;
    }
    u16 *copy = malloc(2 * (units + 1));
    if (!copy) {
        error->code = NO_MEMORY;
        return NULL;
    }
    for (u32 i = 0; i < units; ++i)
        copy[i] = s[i];
    return read_tree(copy, units, encoding, preserve, error);
}

XmlTree *xml_parse(const u16 *s, u32 units, int preserve, XmlError *error) {
    return parse_text(s, units, STRING, preserve, error);
}

XmlTree *xml_parse_converted(const u16 *s, u32 units, int preserve, XmlError *error) {
    return parse_text(s, units, CONVERTED, preserve, error);
}

XmlTree *xml_parse_file(const u8 *bytes, u32 n, int preserve, XmlError *error) {
    *error = (XmlError){.code = BAD_XML, .reason = L"Invalid XML file encoding or length"};
    if (!bytes || !n || n > XML_BYTE_LIMIT)
        return NULL;
    int encoding = UTF8;
    if (n >= 2 && bytes[0] == 0xff && bytes[1] == 0xfe)
        encoding = UTF16LE;
    if (n >= 2 && bytes[0] == 0xfe && bytes[1] == 0xff)
        encoding = UTF16BE;
    if (encoding != UTF8 && (n & 1))
        return NULL;
    u32 length = encoding == UTF8 ? n : n / 2;
    u16 *source = malloc(2 * (length + 1));
    if (!source) {
        error->code = NO_MEMORY;
        return NULL;
    }
    if (encoding == UTF8) {
        // WXE bounds individual conversions. Keep each complete UTF-8
        // sequence in one call, including four-byte supplementary characters.
        length = 0;
        for (u32 start = 0; start < n;) {
            u32 end = n - start > 262144 ? start + 262144 : n;
            while (end < n && end > start && (bytes[end] & 0xc0) == 0x80)
                --end;
            int units = end == start ? 0 :
                MultiByteToWideChar(65001, 8, (const char *)bytes + start,
                                    end - start, source + length, end - start);
            if (units <= 0) {
                free(source);
                return NULL;
            }
            length += units;
            start = end;
        }
    } else {
        u32 little = encoding == UTF16LE;
        for (u32 i = 0; i < length; ++i)
            source[i] = bytes[2 * i + !little] | bytes[2 * i + little] << 8;
    }
    return read_tree(source, length, encoding, preserve, error);
}
