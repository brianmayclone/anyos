// SPDX-License-Identifier: MIT
#include "xml_edit.h"

extern void *malloc(size_t);
extern void free(void *);
enum { NO_MEMORY = 0x8007000eu, INVALID = 0x80070057u };

typedef struct {
    u16 *p;
    u32 len;
} Output;

static void put(Output *out, u16 c) {
    if (out->p)
        out->p[out->len] = c;
    ++out->len;
}

static void put_text(Output *out, const char *text) {
    while (*text)
        put(out, (u8)*text++);
}

static void put_slice(Output *out, XmlSlice s) {
    for (u32 i = 0; i < s.len; ++i)
        put(out, s.p[i]);
}

// Blanks other than a space would become spaces in an attribute.
static void put_escaped(Output *out, XmlSlice s, int attribute) {
    for (u32 i = 0; i < s.len; ++i) {
        const u16 c = s.p[i];
        if (c == '&') put_text(out, "&amp;");
        else if (c == '<') put_text(out, "&lt;");
        else if (c == '>') put_text(out, "&gt;");
        else if (c == '"' && attribute) put_text(out, "&quot;");
        else if (c == '\r') put_text(out, "&#13;");
        else if (c == '\n' && attribute) put_text(out, "&#10;");
        else if (c == '\t' && attribute) put_text(out, "&#9;");
        else put(out, c);
    }
}

static int valid_text(XmlSlice s) {
    for (u32 i = 0; i < s.len; ++i) {
        const u16 c = s.p[i];
        if (c >= 0xd800 && c <= 0xdbff) {
            if (++i == s.len || (s.p[i] & 0xfc00) != 0xdc00)
                return 0;
        } else if ((c & 0xfc00) == 0xdc00 || c > 0xfffd || (c < 32 && c != '\t' && c != '\n' && c != '\r'))
            return 0;
    }
    return 1;
}

static int contains(XmlSlice s, const char *text) {
    for (u32 i = 0; i < s.len; ++i) {
        u32 n = 0;
        while (text[n] && i + n < s.len && s.p[i + n] == (u8)text[n])
            ++n;
        if (!text[n])
            return 1;
    }
    return 0;
}

int xml_valid_name(XmlSlice name) {
    if (!name.len || !xml_name_start(name.p[0]))
        return 0;
    for (u32 i = 1; i < name.len; ++i)
        if (!xml_name_char(name.p[i]))
            return 0;
    return 1;
}

u32 xml_find_attribute(const XmlTree *tree, u32 element, XmlSlice name) {
    for (u32 i = 1; i <= tree->nodes[element].attributes; ++i)
        if (xml_equal(tree->nodes[element + i].name, name))
            return element + i;
    return 0;
}

static XmlTree *new_tree(u32 count, u32 units) {
    XmlTree *tree = malloc(sizeof *tree);
    if (!tree)
        return NULL;
    *tree = (XmlTree){.refs = 1, .count = count, .node_capacity = count, .unit_capacity = units,
                      .nodes = malloc(count * sizeof(XmlNode)),
                      .source = malloc((units + 1) * sizeof(u16)),
                      .decoded = malloc((units + 1) * sizeof(u16))};
    if (!tree->nodes || !tree->source || !tree->decoded) {
        xml_release(tree);
        return NULL;
    }
    return tree;
}

static XmlSlice keep(XmlTree *tree, XmlSlice s) {
    Output out = {tree->decoded + tree->decoded_used, 0};
    put_slice(&out, s);
    tree->decoded_used += out.len;
    return (XmlSlice){out.p, out.len};
}

static u32 moved(u32 link, u32 at, int by) { return link >= at ? link + by : link; }

// Replaces [from, to) of the text and the attribute of `element` at `at`:
// one is added with by = 1, removed with by = -1, and changed with by = 0.
static XmlTree *edit(const XmlTree *tree, u32 element, u32 at, int by, u32 from, u32 to,
                     XmlSlice text, XmlSlice name, XmlSlice value, u32 *hr) {
    const XmlSlice original = tree->nodes[0].raw;
    const u32 count = tree->count + by, len = original.len - (to - from) + text.len;
    const u32 behind = by < 0 ? at + 1 : at; // The first old node that moves
    *hr = INVALID;
    if (count > XML_NODE_LIMIT || len > XML_BYTE_LIMIT / 2)
        return NULL;
    XmlTree *out = new_tree(count, len);
    *hr = NO_MEMORY;
    if (!out)
        return NULL;
    Output source = {out->source, 0};
    put_slice(&source, (XmlSlice){original.p, from});
    put_slice(&source, text);
    put_slice(&source, (XmlSlice){original.p + to, original.len - to});
    out->source[source.len] = 0;
    out->root = tree->root ? moved(tree->root, behind, by) : 0;
    for (u32 i = 0; i < tree->count; ++i) {
        const XmlNode *n = tree->nodes + i;
        const int changed = !by && i == at;
        if (by < 0 && i == at)
            continue;
        XmlNode *d = out->nodes + moved(i, behind, by);
        const u32 start = n->raw.p - original.p;
        const int ancestor = i <= element && n->end > element;
        *d = *n;
        d->name = keep(out, n->name);
        d->value = keep(out, changed ? value : n->value);
        d->raw.p = out->source + (start >= to && !changed ? start - (to - from) + text.len : start);
        if (ancestor || changed)
            d->raw.len = n->raw.len - (to - from) + text.len;
        if (ancestor || (by && i >= behind))
            d->end = n->end + by;
        d->parent = moved(n->parent, behind, by);
        d->first = moved(n->first, behind, by);
        d->last = moved(n->last, behind, by);
        d->prev = moved(n->prev, behind, by);
        d->next = moved(n->next, behind, by);
    }
    if (by > 0) {
        // The text starts with a blank.
        out->nodes[at] = (XmlNode){.type = XML_ATTRIBUTE, .parent = element, .end = at + 1,
                                   .raw = {out->source + from + 1, text.len - 1}};
        out->nodes[at].name = keep(out, name);
        out->nodes[at].value = keep(out, value);
    }
    out->nodes[element].attributes += by;
    *hr = 0;
    return out;
}

static void put_attribute(Output *out, XmlSlice name, XmlSlice value) {
    put_slice(out, name);
    put_text(out, "=\"");
    put_escaped(out, value, 1);
    put(out, '"');
}

XmlTree *xml_set_attribute(const XmlTree *tree, u32 element, XmlSlice name, XmlSlice value, u32 *at, u32 *hr) {
    const XmlNode *owner = tree->nodes + element;
    const u16 *start = tree->nodes[0].raw.p;
    *hr = INVALID;
    if (owner->type != XML_ELEMENT || !xml_valid_name(name) || !valid_text(value))
        return NULL;
    const u32 old = xml_find_attribute(tree, element, name);
    Output text = {NULL, 0};
    for (int pass = 0; pass < 2; ++pass) {
        text.len = 0;
        if (!old)
            put(&text, ' ');
        put_attribute(&text, name, value);
        if (!pass && !(text.p = malloc(text.len * sizeof(u16)))) {
            *hr = NO_MEMORY;
            return NULL;
        }
    }
    const XmlNode *last = owner + owner->attributes;
    u32 from = owner->raw.p - start + 1 + owner->name.len;
    if (old)
        from = tree->nodes[old].raw.p - start;
    else if (owner->attributes)
        from = last->raw.p - start + last->raw.len;
    *at = old ? old : element + owner->attributes + 1;
    XmlTree *out = edit(tree, element, *at, !old, from, old ? from + tree->nodes[old].raw.len : from,
                        (XmlSlice){text.p, text.len}, name, value, hr);
    free(text.p);
    return out;
}

XmlTree *xml_remove_attribute(const XmlTree *tree, u32 attribute, u32 *hr) {
    const XmlNode *n = tree->nodes + attribute;
    const u16 *start = tree->nodes[0].raw.p;
    *hr = INVALID;
    if (n->type != XML_ATTRIBUTE || !n->parent)
        return NULL;
    u32 from = n->raw.p - start;
    while (from && (start[from - 1] == ' ' || start[from - 1] == '\t' || start[from - 1] == '\n' || start[from - 1] == '\r'))
        --from;
    return edit(tree, n->parent, attribute, -1, from, n->raw.p - start + n->raw.len, (XmlSlice){0},
                (XmlSlice){0}, (XmlSlice){0}, hr);
}

XmlTree *xml_new_node(u32 type, XmlSlice name, XmlSlice value, u32 *hr) {
    const int named = type == XML_ELEMENT || type == XML_ATTRIBUTE;
    *hr = INVALID;
    if ((named && !xml_valid_name(name)) || !valid_text(value) || value.len > XML_BYTE_LIMIT / 12 ||
        (type == XML_COMMENT && (contains(value, "--") || (value.len && value.p[value.len - 1] == '-'))) ||
        (type == XML_CDATA && contains(value, "]]>")))
        return NULL;
    XmlTree *tree = NULL;
    Output text = {NULL, 0};
    for (int pass = 0; pass < 2; ++pass) {
        text.len = 0;
        switch (type) {
        case XML_ELEMENT:
            put(&text, '<');
            put_slice(&text, name);
            put_text(&text, "/>");
            break;
        case XML_ATTRIBUTE: put_attribute(&text, name, value); break;
        case XML_TEXT: put_escaped(&text, value, 0); break;
        case XML_CDATA:
            put_text(&text, "<![CDATA[");
            put_slice(&text, value);
            put_text(&text, "]]>");
            break;
        case XML_COMMENT:
            put_text(&text, "<!--");
            put_slice(&text, value);
            put_text(&text, "-->");
            break;
        default: return NULL;
        }
        if (pass)
            break;
        tree = new_tree(2, text.len);
        if (!tree) {
            *hr = NO_MEMORY;
            return NULL;
        }
        text.p = tree->source;
    }
    tree->source[text.len] = 0;
    tree->root = type == XML_ELEMENT;
    const XmlSlice raw = {tree->source, text.len};
    tree->nodes[0] = (XmlNode){.type = XML_DOCUMENT, .end = 2, .raw = raw};
    tree->nodes[1] = (XmlNode){.type = type, .end = 2, .raw = raw};
    tree->nodes[1].name = keep(tree, named ? name : (XmlSlice){0});
    tree->nodes[1].value = keep(tree, type == XML_ELEMENT ? (XmlSlice){0} : value);
    *hr = 0;
    return tree;
}
