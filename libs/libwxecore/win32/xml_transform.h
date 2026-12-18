// SPDX-License-Identifier: MIT
// A bounded in-process XSLT interpreter over immutable DOM snapshots.
// No URI resolver, extension objects, scripts, or external functions.
#pragma once

extern void *realloc(void *, size_t);
#define XSL_URI XS_LITERAL("http://www.w3.org/1999/XSL/Transform")
#define INSTRUCTION(n, i, name) expanded_equal(n, i, XS_LITERAL(name), XSL_URI)
#define IS(s, name) xml_equal(s, XS_LITERAL(name))

enum { XSL_PARAMS = 32, XSL_BINDINGS = 512, XSL_OUTPUT = XML_BYTE_LIMIT / 2 };
typedef struct Processor {
    Object *owner, *input, *output;
    u16 *result;
    u32 count;
    struct { u16 *name, *value; } params[XSL_PARAMS];
} Processor;

typedef struct {
    u16 *p;
    u32 len, capacity;
    int open, text;
    XmlSlice default_uri;
} Output;

typedef struct Temporary {
    struct Temporary *prev;
    u16 data[];
} Temporary;

typedef struct {
    const XmlNode *style, *xml;
    u32 sheet, root, current, depth, budget, search_budget, error, count, allocated;
    Output out;
    Temporary *temp;
    struct {
        XmlSlice name, value;
        // A single empty computed element has an empty string value. Its
        // namespace axis is the only supported node-set projection.
        XmlSlice element, uri;
    } vars[XSL_BINDINGS];
} Transform;

static XmlSlice xsl_error(Transform *t, u32 hr) {
    if (!t->error)
        t->error = hr;
    return (XmlSlice){0};
}

static u16 *temporary(Transform *t, u32 units) {
    if (units > XSL_OUTPUT - t->allocated) {
        xsl_error(t, OOM);
        return NULL;
    }
    Temporary *p = malloc(sizeof(*p) + sizeof(u16) * units);
    if (!p) {
        xsl_error(t, OOM);
        return NULL;
    }
    t->allocated += units;
    p->prev = t->temp;
    t->temp = p;
    return p->data;
}

static void unwind(Transform *t, Temporary *mark, u32 count, u32 allocated) {
    while (t->temp != mark) {
        Temporary *p = t->temp;
        t->temp = p->prev;
        free(p);
    }
    t->allocated = allocated;
    t->count = count;
}

static void emit(Transform *t, XmlSlice s) {
    Output *o = &t->out;
    if (t->error || !s.len)
        return;
    if (s.len > XSL_OUTPUT - o->len) {
        xsl_error(t, OOM);
        return;
    }
    if (o->len + s.len > o->capacity) {
        u32 size = (o->len + s.len) * 2 + 64;
        if (size > XSL_OUTPUT)
            size = XSL_OUTPUT;
        u16 *p = realloc(o->p, sizeof(u16) * size);
        if (!p) {
            xsl_error(t, OOM);
            return;
        }
        o->p = p;
        o->capacity = size;
    }
    for (u32 j = 0; j < s.len; ++j)
        o->p[o->len++] = s.p[j];
}

static void close_tag(Transform *t) {
    if (t->out.open) {
        emit(t, XS_LITERAL(">"));
        t->out.open = 0;
    }
}

static void characters(Transform *t, XmlSlice value, int attribute) {
    if (t->out.text) {
        emit(t, value);
        return;
    }
    if (!attribute)
        close_tag(t);
    u32 start = 0;
    for (u32 i = 0; i < value.len; ++i) {
        XmlSlice escape;
        switch (value.p[i]) {
        case '&': escape = XS_LITERAL("&amp;"); break;
        case '<': escape = XS_LITERAL("&lt;"); break;
        case '>': escape = XS_LITERAL("&gt;"); break;
        case '"': escape = XS_LITERAL("&quot;"); break;
        case 13: escape = XS_LITERAL("&#13;"); break;
        case 10: if (!attribute) continue; escape = XS_LITERAL("&#10;"); break;
        case 9: if (!attribute) continue; escape = XS_LITERAL("&#9;"); break;
        default: continue;
        }
        emit(t, (XmlSlice){value.p + start, i - start});
        emit(t, escape);
        start = i + 1;
    }
    if (value.len > start)
        emit(t, (XmlSlice){value.p + start, value.len - start});
}

static void attribute(Transform *t, XmlSlice key, XmlSlice value) {
    if (!t->out.open) {
        xsl_error(t, INVALID);
        return;
    }
    emit(t, XS_LITERAL(" "));
    emit(t, key);
    emit(t, XS_LITERAL("=\""));
    characters(t, value, 1);
    emit(t, XS_LITERAL("\""));
}

static XmlSlice trim(XmlSlice s) {
    while (s.len && xs_blank(*s.p)) {
        ++s.p;
        --s.len;
    }
    while (s.len && xs_blank(s.p[s.len - 1]))
        --s.len;
    return s;
}

static int consume(XmlSlice *s, XmlSlice token) {
    if (s->len < token.len || !xml_equal((XmlSlice){s->p, token.len}, token))
        return 0;
    s->p += token.len;
    s->len -= token.len;
    return 1;
}

// Split only at the requested level. String literals may contain brackets.
static u32 separator(XmlSlice s, u16 ch) {
    u32 level = 0;
    u16 quote = 0;
    for (u32 i = 0; i < s.len; ++i) {
        u16 c = s.p[i];
        if (quote) {
            if (c == quote)
                quote = 0;
        } else if (c == '\'' || c == '"')
            quote = c;
        else if (!level && c == ch)
            return i;
        else if (c == '(' || c == '[')
            ++level;
        else if (level && (c == ')' || c == ']'))
            --level;
    }
    return s.len;
}

static XmlSlice namespace_value(const XmlNode *n, u32 i, XmlSlice prefix) {
    for (; i; i = n[i].parent)
        for (u32 a = 1; a <= n[i].attributes; ++a) {
            XmlSlice key = n[i+a].name;
            if ((!prefix.len && IS(key, "xmlns")) ||
                (prefix.len && consume(&key, XS_LITERAL("xmlns:")) && xml_equal(key, prefix)))
                return n[i+a].value;
        }
    return (XmlSlice){0};
}

static XmlSlice node_uri(const XmlNode *n, u32 i) {
    XmlSlice name = n[i].name, prefix;
    if (!i || !split_name(&name, &prefix))
        return (XmlSlice){0};
    if (n[i].type == XML_ATTRIBUTE && !prefix.len)
        return (XmlSlice){0};
    if (IS(prefix, "xml"))
        return XS_LITERAL("http://www.w3.org/XML/1998/namespace");
    return namespace_value(n, i, prefix);
}

static void bind_variable(Transform *t, XmlSlice name, XmlSlice value) {
    if (!name.len || t->count >= XSL_BINDINGS) {
        xsl_error(t, INVALID);
        return;
    }
    t->vars[t->count].name = name;
    t->vars[t->count].element = t->vars[t->count].uri = (XmlSlice){0};
    t->vars[t->count++].value = value;
}

static XmlSlice variable(Transform *t, XmlSlice name) {
    for (u32 i = t->count; i; --i)
        if (xml_equal(t->vars[i-1].name, name))
            return t->vars[i-1].value;
    return xsl_error(t, INVALID);
}

static XmlSlice evaluate(Transform *t, XmlSlice expr, u32 depth);
static int predicate(Transform *t, XmlSlice expr, u32 depth);

static int step(Transform *t) {
    if (!t->budget || t->error)
        return 0;
    --t->budget;
    return 1;
}

static u32 find_string(Transform *t, XmlSlice hay, XmlSlice needle) {
    if (!needle.len)
        return 0;
    for (u32 i = 0; i + needle.len <= hay.len; ++i) {
        // A first-character mismatch costs one comparison, not a full
        // pattern scan. Repeated long partial matches are still bounded.
        u32 j = 0;
        while (j < needle.len) {
            if (!t->search_budget) {
                xsl_error(t, UNSUPPORTED);
                return UINT32_MAX;
            }
            --t->search_budget;
            if (hay.p[i+j] != needle.p[j])
                break;
            ++j;
        }
        if (j == needle.len)
            return i;
    }
    return UINT32_MAX;
}

static int function_args(XmlSlice *s, XmlSlice name) {
    if (s->len <= name.len || s->p[s->len - 1] != ')' || !consume(s, name))
        return 0;
    --s->len;
    return 1;
}

static int predicate(Transform *t, XmlSlice expr, u32 depth) {
    if (t->error || depth > 32) {
        xsl_error(t, UNSUPPORTED);
        return 0;
    }
    expr = trim(expr);
    if (function_args(&expr, XS_LITERAL("not(")))
        return !predicate(t, expr, depth + 1);
    if (function_args(&expr, XS_LITERAL("contains("))) {
        u32 pos = separator(expr, ',');
        if (pos < expr.len) {
            XmlSlice a = evaluate(t, (XmlSlice){expr.p, pos}, depth + 1);
            XmlSlice b = evaluate(t, (XmlSlice){expr.p + pos + 1, expr.len - pos - 1}, depth + 1);
            return find_string(t, a, b) != UINT32_MAX;
        }
    }
    u32 pos = separator(expr, '=');
    if (pos < expr.len) {
        XmlSlice left = trim((XmlSlice){expr.p, pos});
        XmlSlice right = trim((XmlSlice){expr.p + pos + 1, expr.len - pos - 1});
        u32 end = separator(right, ' ');
        XmlSlice rest = trim((XmlSlice){right.p + end, right.len - end});
        right.len = end;
        int result;
        if (function_args(&left, XS_LITERAL("string-length(")) && IS(right, "0"))
            result = !evaluate(t, left, depth + 1).len;
        else {
            XmlSlice a = evaluate(t, left, depth + 1);
            XmlSlice b = evaluate(t, right, depth + 1);
            result = xml_equal(a, b);
        }
        if (!rest.len)
            return result;
        if (consume(&rest, XS_LITERAL("and ")))
            return result && predicate(t, rest, depth + 1);
    }
    xsl_error(t, UNSUPPORTED);
    return 0;
}

static XmlSlice evaluate(Transform *t, XmlSlice expr, u32 depth) {
    if (depth > 32 || !step(t))
        return xsl_error(t, UNSUPPORTED);
    expr = trim(expr);
    const XmlNode *n = t->xml;
    u32 i = t->current;
    if (expr.len >= 2 && (*expr.p == '\'' || *expr.p == '"') && expr.p[expr.len-1] == *expr.p)
        return (XmlSlice){expr.p + 1, expr.len - 2};
    if (consume(&expr, XS_LITERAL("$")))
        return variable(t, expr);
    if (IS(expr, "local-name()")) {
        XmlSlice local = n[i].name, prefix;
        if (!split_name(&local, &prefix))
            return xsl_error(t, INVALID);
        return local;
    }
    if (IS(expr, "namespace-uri()"))
        return node_uri(n, i);
    if (IS(expr, "namespace-uri(parent::node())"))
        return node_uri(n, n[i].parent);
    if (IS(expr, ".")) {
        if (n[i].type != XML_ELEMENT && n[i].type != XML_DOCUMENT)
            return n[i].value;
        u32 len = 0;
        for (u32 k = i+1; k < n[i].end; ++k)
            if (n[k].type == XML_TEXT || n[k].type == XML_CDATA)
                len += n[k].value.len;
        u16 *p = temporary(t, len);
        if (!p)
            return (XmlSlice){0};
        len = 0;
        for (u32 k = i+1; k < n[i].end; ++k)
            if (n[k].type == XML_TEXT || n[k].type == XML_CDATA)
                for (u32 j = 0; j < n[k].value.len; ++j)
                    p[len++] = n[k].value.p[j];
        return (XmlSlice){p, len};
    }
    if (consume(&expr, XS_LITERAL("/*/@*[")) && expr.len && expr.p[expr.len-1] == ']') {
        --expr.len;
        for (u32 a = 1; a <= n[t->root].attributes; ++a) {
            t->current = t->root + a;
            int match = !xs_xmlns(n[t->current].name) && predicate(t, expr, depth + 1);
            t->current = i;
            if (match)
                return n[t->root + a].value;
        }
        return (XmlSlice){0};
    }
    if (consume(&expr, XS_LITERAL("/*/namespace::*[name() = ")) && expr.len && expr.p[expr.len-1] == ']') {
        --expr.len;
        return namespace_value(n, t->root, evaluate(t, expr, depth + 1));
    }
    if (function_args(&expr, XS_LITERAL("normalize-space("))) {
        XmlSlice s = trim(evaluate(t, expr, depth + 1));
        u16 *p = temporary(t, s.len);
        if (!p)
            return (XmlSlice){0};
        u32 len = 0;
        for (u32 a = 0; a < s.len; ++a) {
            if (!xs_blank(s.p[a]))
                p[len++] = s.p[a];
            else if (len && p[len-1] != ' ')
                p[len++] = ' ';
        }
        return (XmlSlice){p, len};
    }
    int before = function_args(&expr, XS_LITERAL("substring-before("));
    if (before || function_args(&expr, XS_LITERAL("substring-after("))) {
        u32 pos = separator(expr, ',');
        if (pos == expr.len)
            return xsl_error(t, INVALID);
        XmlSlice a = evaluate(t, (XmlSlice){expr.p, pos}, depth+1);
        XmlSlice b = evaluate(t, (XmlSlice){expr.p+pos+1, expr.len-pos-1}, depth+1);
        u32 found = find_string(t, a, b);
        if (found == UINT32_MAX || !a.len)
            return (XmlSlice){0};
        return before ? (XmlSlice){a.p, found} :
                        (XmlSlice){a.p + found + b.len, a.len - found - b.len};
    }
    if (function_args(&expr, XS_LITERAL("concat("))) {
        XmlSlice parts[8];
        u32 count = 0, len = 0;
        while (expr.len) {
            if (count == 8)
                return xsl_error(t, UNSUPPORTED);
            u32 pos = separator(expr, ',');
            XmlSlice part = evaluate(t, (XmlSlice){expr.p, pos}, depth + 1);
            if (part.len > XSL_OUTPUT - len)
                return xsl_error(t, OOM);
            parts[count++] = part;
            len += part.len;
            if (pos == expr.len)
                break;
            expr = (XmlSlice){expr.p + pos + 1, expr.len - pos - 1};
        }
        u16 *p = temporary(t, len);
        if (!p)
            return (XmlSlice){0};
        u32 at = 0;
        for (u32 a = 0; a < count; ++a)
            for (u32 b = 0; b < parts[a].len; ++b)
                p[at++] = parts[a].p[b];
        return (XmlSlice){p, len};
    }
    return xsl_error(t, UNSUPPORTED);
}

static void execute(Transform *t, u32 parent);
static void apply_template(Transform *t, u32 node);

static XmlSlice capture(Transform *t, u32 instruction) {
    Output outer = t->out;
    t->out = (Output){.text = 1};
    execute(t, instruction);
    u32 len = t->out.len;
    u16 *p = temporary(t, len);
    if (p)
        for (u32 j = 0; j < len; ++j)
            p[j] = t->out.p[j];
    free(t->out.p);
    t->out = outer;
    return (XmlSlice){p, p ? len : 0};
}

static XmlSlice field(Transform *t, XmlSlice value) {
    if (value.len >= 2 && value.p[0] == '{' && value.p[value.len-1] == '}')
        return evaluate(t, (XmlSlice){value.p + 1, value.len - 2}, 0);
    return value;
}

static int local_key(XmlSlice name) {
    if (!name.len || !xml_name_start(name.p[0]) || IS(name, "xmlns"))
        return 0;
    for (u32 j = 0; j < name.len; ++j)
        if (!xml_name_char(name.p[j]) || name.p[j] == ':')
            return 0;
    return 1;
}

// Construct the result in a separate buffer. Parse it before publishing to
// a DOM so failed expressions never leave a partially updated document.
static void construct(Transform *t, u32 instruction, int copy, int attr) {
    const XmlNode *n = t->style, *x = t->xml;
    u32 i = t->current;
    if (copy && x[i].type != XML_ELEMENT && x[i].type != XML_ATTRIBUTE) {
        if (x[i].type == XML_DOCUMENT)
            execute(t, instruction);
        else if (x[i].type == XML_TEXT || x[i].type == XML_CDATA)
            characters(t, x[i].value, 0);
        else {
            close_tag(t);
            emit(t, x[i].raw);
        }
        return;
    }
    if (t->out.text) {
        xsl_error(t, UNSUPPORTED);
        return;
    }
    XmlSlice name = copy ? x[i].name : field(t, xs_attr(n, instruction, L"name"));
    XmlSlice uri = copy ? node_uri(x, i) : field(t, xs_attr(n, instruction, L"namespace"));
    if ((!copy && !local_key(name)) || t->error) {
        xsl_error(t, INVALID);
        return;
    }
    if (attr || (copy && x[i].type == XML_ATTRIBUTE)) {
        XmlSlice value = copy ? x[i].value : capture(t, instruction);
        if (!copy && uri.len) {
            // Reserve a fresh prefix per computed attribute.
            u16 key[] = L"xmlns:n000000";
            u32 serial = t->out.len;
            for (int j = 12; j >= 7; --j, serial >>= 4)
                key[j] = L"0123456789abcdef"[serial & 15];
            attribute(t, (XmlSlice){key, 13}, uri);
            emit(t, XS_LITERAL(" "));
            emit(t, (XmlSlice){key+6, 7});
            emit(t, XS_LITERAL(":"));
            emit(t, name);
            emit(t, XS_LITERAL("=\""));
            characters(t, value, 1);
            emit(t, XS_LITERAL("\""));
        } else
            attribute(t, name, value);
        return;
    }
    close_tag(t);
    emit(t, XS_LITERAL("<"));
    emit(t, name);
    t->out.open = 1;
    XmlSlice previous = t->out.default_uri;
    if (copy) {
        for (u32 a = 1; a <= x[i].attributes; ++a) {
            if (xs_xmlns(x[i+a].name))
                attribute(t, x[i+a].name, x[i+a].value);
            if (IS(x[i+a].name, "xmlns"))
                t->out.default_uri = x[i+a].value;
        }
        // A computed parent may have changed the inherited default
        // namespace. Preserve the expanded name of a copied child.
        XmlSlice local = name, prefix;
        if (split_name(&local, &prefix) && !prefix.len &&
            !xml_equal(t->out.default_uri, uri)) {
            attribute(t, XS_LITERAL("xmlns"), uri);
            t->out.default_uri = uri;
        }
    } else if (!xml_equal(previous, uri)) {
        attribute(t, XS_LITERAL("xmlns"), uri);
        t->out.default_uri = uri;
    }
    execute(t, instruction);
    t->out.default_uri = previous;
    if (t->out.open) {
        emit(t, XS_LITERAL("/>"));
        t->out.open = 0;
    } else {
        emit(t, XS_LITERAL("</"));
        emit(t, name);
        emit(t, XS_LITERAL(">"));
    }
}

static void children_of(Transform *t, u32 node, int attrs, int elements_only) {
    const XmlNode *x = t->xml;
    if (attrs)
        for (u32 j = 1; !t->error && j <= x[node].attributes; ++j)
            if (!xs_xmlns(x[node+j].name))
                apply_template(t, node+j);
    for (u32 j = x[node].first; !t->error && j; j = x[j].next)
        if ((!elements_only || x[j].type == XML_ELEMENT) &&
            !(x[j].type == XML_PI && IS(x[j].name, "xml")))
            apply_template(t, j);
}

static int pattern_name(Transform *t, u32 instruction, u32 node, XmlSlice name) {
    XmlSlice prefix, uri = {0};
    if (!split_name(&name, &prefix) || !local_key(name) ||
        (prefix.len && !local_key(prefix))) {
        xsl_error(t, UNSUPPORTED);
        return 0;
    }
    if (prefix.len) {
        uri = namespace_value(t->style, instruction, prefix);
        if (!uri.len) {
            xsl_error(t, INVALID);
            return 0;
        }
    }
    return expanded_equal(t->xml, node, name, uri);
}

// Absolute /QName/@QName patterns, optionally with an attribute predicate.
static int root_attribute(Transform *t, u32 instruction, u32 node, XmlSlice path) {
    u32 pos = separator(path, '/');
    XmlSlice parent = {path.p, pos};
    path = (XmlSlice){path.p + pos, path.len - pos};
    if (!consume(&path, XS_LITERAL("/@"))) {
        xsl_error(t, UNSUPPORTED);
        return 0;
    }
    if (t->xml[node].type != XML_ATTRIBUTE || t->xml[node].parent != t->root)
        return 0;
    pos = separator(path, '[');
    if (!pattern_name(t, instruction, t->root, parent) ||
        !pattern_name(t, instruction, node, (XmlSlice){path.p, pos}))
        return 0;
    if (pos == path.len)
        return 1;
    if (path.p[path.len-1] != ']') {
        xsl_error(t, INVALID);
        return 0;
    }
    return predicate(t, (XmlSlice){path.p + pos + 1, path.len - pos - 2}, 0);
}

static void apply_template(Transform *t, u32 node) {
    const XmlNode *n = t->style, *x = t->xml;
    u32 best = 0, priority = 0, previous = t->current;
    if (t->depth >= XML_DEPTH_LIMIT || !step(t)) {
        xsl_error(t, UNSUPPORTED);
        return;
    }
    ++t->depth;
    t->current = node;
    for (u32 j = n[t->sheet].first; j; j = n[j].next) {
        if (!step(t)) {
            xsl_error(t, UNSUPPORTED);
            break;
        }
        if (!INSTRUCTION(n, j, "template"))
            continue;
        XmlSlice match = xs_attr(n, j, L"match");
        u32 rank = 0;
        if (!match.len)
            continue;
        if (IS(match, "/"))
            rank = !node ? 3 : 0;
        else if (IS(match, "/*"))
            rank = node == t->root ? 3 : 0;
        else if (IS(match, "/*/@*"))
            rank = x[node].type == XML_ATTRIBUTE && x[node].parent == t->root ? 3 : 0;
        else if (consume(&match, XS_LITERAL("/")))
            rank = root_attribute(t, j, node, match) ? 3 : 0;
        else if (IS(match, "@*"))
            rank = x[node].type == XML_ATTRIBUTE;
        else if (IS(match, "*"))
            rank = x[node].type == XML_ELEMENT;
        else if (IS(match, "node()") || IS(match, "@*|node()") || IS(match, "node()|@*") ||
                 IS(match, "@* | node()") || IS(match, "node() | @*"))
            rank = node && (!IS(match, "node()") || x[node].type != XML_ATTRIBUTE);
        else if (local_key(match))
            rank = x[node].type == XML_ELEMENT && expanded_equal(x, node, match, (XmlSlice){0}) ? 2 : 0;
        else {
            xsl_error(t, UNSUPPORTED);
            break;
        }
        if (rank && rank >= priority) {
            best = j;
            priority = rank;
        }
    }
    if (best)
        execute(t, best);
    else if (!node || x[node].type == XML_ELEMENT)
        children_of(t, node, 0, 0);
    else if (x[node].type == XML_TEXT || x[node].type == XML_ATTRIBUTE || x[node].type == XML_CDATA)
        characters(t, x[node].value, 0);
    t->current = previous;
    --t->depth;
}

static u32 content_node(const XmlNode *n, u32 j) {
    while (j && (n[j].type == XML_COMMENT || n[j].type == XML_PI ||
                 (n[j].type == XML_TEXT && !trim(n[j].value).len)))
        j = n[j].next;
    return j;
}

static void assign(Transform *t, u32 i) {
    XmlSlice name = xs_attr(t->style, i, L"name");
    if (INSTRUCTION(t->style, i, "param")) {
        for (u32 j = t->count; j; --j)
            if (xml_equal(t->vars[j-1].name, name))
                return;
    }
    XmlSlice select = xs_attr(t->style, i, L"select");
    const XmlNode *n = t->style;
    u32 j = content_node(n, n[i].first);
    if (!select.p && j && INSTRUCTION(n, j, "element") &&
        !content_node(n, n[j].next) && !content_node(n, n[j].first)) {
        XmlSlice element = field(t, xs_attr(n, j, L"name"));
        XmlSlice uri = field(t, xs_attr(n, j, L"namespace"));
        XmlSlice local = element, prefix;
        if (!split_name(&local, &prefix) || !local_key(local) ||
            (prefix.len && !local_key(prefix))) {
            xsl_error(t, INVALID);
            return;
        }
        if (!uri.p)
            uri = namespace_value(n, j, prefix);
        if (prefix.len && (!uri.len || IS(prefix, "xml"))) {
            xsl_error(t, UNSUPPORTED);
            return;
        }
        bind_variable(t, name, (XmlSlice){0});
        if (!t->error) {
            t->vars[t->count-1].element = element;
            t->vars[t->count-1].uri = uri;
        }
        return;
    }
    XmlSlice value = select.p ? evaluate(t, select, 0) : capture(t, i);
    bind_variable(t, name, value);
}

// Resolve by namespace, never by the spelling of an extension prefix.
// No script, COM extension or user-defined function is called.
static void copy_namespaces(Transform *t, u32 instruction, XmlSlice select) {
    select = trim(select);
    if (!select.len)
        goto unsupported;
    u32 pos = separator(select, ':');
    XmlSlice prefix = {select.p, pos};
    select = (XmlSlice){select.p + pos, select.len - pos};
    if (!local_key(prefix) || !consume(&select, XS_LITERAL(":node-set($")))
        goto unsupported;
    XmlSlice extension = namespace_value(t->style, instruction, prefix);
    if (!IS(extension, "urn:schemas-microsoft-com:xslt") &&
        !IS(extension, "http://exslt.org/common"))
        goto unsupported;
    pos = separator(select, ')');
    XmlSlice name = {select.p, pos};
    XmlSlice suffix = {select.p + pos, select.len - pos};
    if (!local_key(name) || !IS(suffix, ")//namespace::*"))
        goto unsupported;
    for (u32 j = t->count; j; --j) {
        if (!xml_equal(t->vars[j-1].name, name))
            continue;
        XmlSlice local = t->vars[j-1].element, uri = t->vars[j-1].uri;
        if (!local.len || !split_name(&local, &prefix) || !t->out.open)
            goto unsupported;
        if (!prefix.len) {
            if (uri.len && !xml_equal(t->out.default_uri, uri))
                goto unsupported;
            return;
        }
        emit(t, XS_LITERAL(" xmlns:"));
        emit(t, prefix);
        emit(t, XS_LITERAL("=\""));
        characters(t, uri, 1);
        emit(t, XS_LITERAL("\""));
        return;
    }
    xsl_error(t, INVALID);
    return;
unsupported:
    xsl_error(t, UNSUPPORTED);
}

static void call_template(Transform *t, u32 call) {
    const XmlNode *n = t->style;
    XmlSlice name = xs_attr(n, call, L"name");
    u32 count = t->count;
    for (u32 j = n[call].first; j && !t->error; j = n[j].next)
        if (INSTRUCTION(n, j, "with-param"))
            assign(t, j);
    for (u32 j = n[t->sheet].first; j; j = n[j].next) {
        if (!step(t)) {
            xsl_error(t, UNSUPPORTED);
            break;
        }
        if (INSTRUCTION(n, j, "template") && xml_equal(name, xs_attr(n, j, L"name"))) {
            execute(t, j);
            t->count = count;
            return;
        }
    }
    xsl_error(t, INVALID);
}

static void execute(Transform *t, u32 parent) {
    const XmlNode *n = t->style;
    if (t->depth >= XML_DEPTH_LIMIT) {
        xsl_error(t, UNSUPPORTED);
        return;
    }
    ++t->depth;
    u32 count = t->count, allocated = t->allocated;
    Temporary *mark = t->temp;
    for (u32 j = n[parent].first; j && !t->error; j = n[j].next) {
        if (!step(t)) {
            xsl_error(t, UNSUPPORTED);
            break;
        }
        if (n[j].type == XML_COMMENT || n[j].type == XML_PI)
            continue;
        if (n[j].type == XML_TEXT || n[j].type == XML_CDATA) {
            if (trim(n[j].value).len || INSTRUCTION(n, parent, "text"))
                characters(t, n[j].value, 0);
            continue;
        }
        XmlSlice select = xs_attr(n, j, L"select");
        if (INSTRUCTION(n, j, "variable") || INSTRUCTION(n, j, "param"))
            assign(t, j);
        else if (INSTRUCTION(n, j, "call-template"))
            call_template(t, j);
        else if (INSTRUCTION(n, j, "copy-of"))
            copy_namespaces(t, j, select);
        else if (INSTRUCTION(n, j, "value-of"))
            characters(t, evaluate(t, select, 0), 0);
        else if (INSTRUCTION(n, j, "text"))
            execute(t, j);
        else if (INSTRUCTION(n, j, "if")) {
            if (predicate(t, xs_attr(n, j, L"test"), 0))
                execute(t, j);
        } else if (INSTRUCTION(n, j, "choose")) {
            for (u32 a = n[j].first; a && !t->error; a = n[a].next)
                if (INSTRUCTION(n, a, "otherwise") ||
                    (INSTRUCTION(n, a, "when") && predicate(t, xs_attr(n, a, L"test"), 0))) {
                    execute(t, a);
                    break;
                }
        } else if (INSTRUCTION(n, j, "copy"))
            construct(t, j, 1, 0);
        else if (INSTRUCTION(n, j, "element") || INSTRUCTION(n, j, "attribute"))
            construct(t, j, 0, INSTRUCTION(n, j, "attribute"));
        else if (INSTRUCTION(n, j, "apply-templates")) {
            int attrs = IS(select, "node() | @*") || IS(select, "@* | node()") ||
                        IS(select, "node()|@*") || IS(select, "@*|node()");
            if (select.len && !attrs && !IS(select, "node()") && !IS(select, "*"))
                xsl_error(t, UNSUPPORTED);
            else
                children_of(t, t->current, attrs, IS(select, "*"));
        } else
            xsl_error(t, UNSUPPORTED);
    }
    unwind(t, mark, count, allocated);
    --t->depth;
}

static u32 run_sheet(Transform *t, const XmlTree *sheet, const XmlTree *input, Processor *p) {
    t->style = sheet->nodes;
    t->sheet = sheet->root;
    t->xml = input->nodes;
    t->root = input->root;
    // Per-transform limits. The parser caps input at 262144 nodes and
    // 8388608 UTF-16 units, so these independent counters cannot overflow.
    t->budget = 4000000 + 16 * input->count;
    t->search_budget = 4000000 + 8 * input->nodes[0].raw.len;
    for (u32 j = 0; j < p->count; ++j) {
        XmlSlice name = {p->params[j].name, SysStringLen(p->params[j].name)};
        XmlSlice value = {p->params[j].value, SysStringLen(p->params[j].value)};
        bind_variable(t, name, value);
    }
    const XmlNode *n = t->style;
    int declaration = 1;
    for (u32 j = n[t->sheet].first; j && !t->error; j = n[j].next) {
        if (n[j].type != XML_ELEMENT || INSTRUCTION(n, j, "template"))
            continue;
        if (INSTRUCTION(n, j, "variable") || INSTRUCTION(n, j, "param"))
            assign(t, j);
        else if (INSTRUCTION(n, j, "output")) {
            XmlSlice method = xs_attr(n, j, L"method");
            if (method.len && !IS(method, "xml"))
                xsl_error(t, UNSUPPORTED);
            declaration = !IS(xs_attr(n, j, L"omit-xml-declaration"), "yes");
        } else
            xsl_error(t, UNSUPPORTED);
    }
    if (declaration)
        emit(t, XS_LITERAL("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    if (!t->error)
        apply_template(t, 0);
    unwind(t, NULL, 0, 0);
    return t->error;
}

static void clear_processor(Processor *p) {
    if (p->input)
        release(p->input);
    if (p->output)
        release(p->output);
    p->input = p->output = NULL;
    SysFreeString(p->result);
    p->result = NULL;
    while (p->count) {
        --p->count;
        SysFreeString(p->params[p->count].name);
        SysFreeString(p->params[p->count].value);
    }
}

static void destroy_processor(Processor *p) {
    if (p) {
        clear_processor(p);
        release(p->owner);
        free(p);
    }
}

// Reject extensions even in templates that a specific input never reaches.
// This list also prevents unsupported attributes (modes, namespace aliases,
// disable-output-escaping) from silently changing the meaning of a result.
static u32 inspect_sheet(const XmlTree *tree) {
    const XmlNode *n = tree->nodes;
    if (!xs_fields(n, tree->root, "version"))
        return UNSUPPORTED;
    for (u32 j = tree->root + 1; j < tree->count; ++j) {
        if (n[j].type != XML_ELEMENT)
            continue;
        const char *fields;
        if (INSTRUCTION(n, j, "output")) {
            fields = "method version omit-xml-declaration encoding";
            XmlSlice encoding = xs_attr(n, j, L"encoding");
            if (encoding.len && !IS(encoding, "UTF-8") && !IS(encoding, "utf-8"))
                return UNSUPPORTED;
        } else if (INSTRUCTION(n, j, "template"))
            fields = "name match";
        else if (INSTRUCTION(n, j, "param") || INSTRUCTION(n, j, "with-param") ||
                 INSTRUCTION(n, j, "variable"))
            fields = "name select";
        else if (INSTRUCTION(n, j, "element") || INSTRUCTION(n, j, "attribute"))
            fields = "name namespace";
        else if (INSTRUCTION(n, j, "call-template"))
            fields = "name";
        else if (INSTRUCTION(n, j, "apply-templates") || INSTRUCTION(n, j, "value-of") ||
                 INSTRUCTION(n, j, "copy-of"))
            fields = "select";
        else if (INSTRUCTION(n, j, "if") || INSTRUCTION(n, j, "when"))
            fields = "test";
        else if (INSTRUCTION(n, j, "copy") || INSTRUCTION(n, j, "text") ||
                 INSTRUCTION(n, j, "choose") || INSTRUCTION(n, j, "otherwise"))
            fields = "";
        else
            return UNSUPPORTED;
        if (!xs_fields(n, j, fields))
            return UNSUPPORTED;
    }
    return 0;
}

static u32 __stdcall set_stylesheet(Object *o, Object *source) {
    DOM_ACCESS(o);
    if (!source) {
        xml_release(o->tree);
        o->tree = NULL;
        return 0;
    }
    if (source->vt != document_vt || source->thread || !source->tree)
        return INVALID;
    const XmlNode *n = source->tree->nodes;
    u32 root = source->tree->root;
    if (!root || (!INSTRUCTION(n, root, "stylesheet") && !INSTRUCTION(n, root, "transform")) ||
        !IS(xs_attr(n, root, L"version"), "1.0"))
        return INVALID;
    u32 hr = inspect_sheet(source->tree);
    if (hr)
        return hr;
    bind_node(o, source->tree, 0);
    return 0;
}

static u32 __stdcall get_stylesheet(Object *o, Object **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    DOM_ACCESS(o);
    if (!o->tree)
        return 1;
    Object *doc = make(NULL, XML_DOCUMENT, 0, 0);
    if (!doc)
        return OOM;
    doc->thread = 0;
    doc->ready = 4;
    bind_node(doc, o->tree, 0);
    *out = doc;
    return 0;
}

static u32 __stdcall create_processor(Object *o, Object **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    DOM_ACCESS(o);
    if (!o->tree)
        return INVALID;
    Object *proc = make(NULL, XSL_PROCESSOR, 0, 0);
    if (!proc)
        return OOM;
    proc->processor = malloc(sizeof(Processor));
    if (!proc->processor) {
        release(proc);
        return OOM;
    }
    *proc->processor = (Processor){.owner = o};
    add_ref(o);
    bind_node(proc, o->tree, 0);
    *out = proc;
    return 0;
}

static u32 __stdcall get_template(Object *o, Object **out) {
    if (!out)
        return POINTER;
    DOM_ACCESS(o);
    *out = o->processor->owner;
    add_ref(*out);
    return 0;
}

static u32 __stdcall processor_reset(Object *o) {
    DOM_ACCESS(o);
    clear_processor(o->processor);
    o->ready = 0;
    return 0;
}

static u32 __stdcall add_parameter(Object *o, const u16 *name, Variant v, const u16 *uri) {
    DOM_ACCESS(o);
    if (!name || !*name)
        return INVALID;
    if (uri && *uri)
        return UNSUPPORTED;
    if (v.type != VT_BSTR && v.type != VT_EMPTY)
        return BAD_TYPE;
    Processor *p = o->processor;
    XmlSlice key = {name, SysStringLen(name)};
    u32 i = 0;
    while (i < p->count &&
           !xml_equal(key, (XmlSlice){p->params[i].name, SysStringLen(p->params[i].name)}))
        ++i;
    if (v.type == VT_EMPTY) {
        if (i < p->count) {
            SysFreeString(p->params[i].name);
            SysFreeString(p->params[i].value);
            p->params[i] = p->params[--p->count];
        }
        return 0;
    }
    if (i >= XSL_PARAMS || key.len > XML_BYTE_LIMIT/2 || SysStringLen(v.string) > XML_BYTE_LIMIT/2)
        return OOM;
    u16 *value = SysAllocStringLen(v.string, SysStringLen(v.string));
    if (!value)
        return OOM;
    if (i == p->count) {
        p->params[i].name = SysAllocStringLen(key.p, key.len);
        if (!p->params[i].name) {
            SysFreeString(value);
            return OOM;
        }
        ++p->count;
    } else
        SysFreeString(p->params[i].value);
    p->params[i].value = value;
    return 0;
}

static u32 set_stream(Object *o, Variant v, int output) {
    DOM_ACCESS(o);
    Object *doc = NULL;
    if (v.type == VT_DISPATCH || v.type == VT_UNKNOWN) {
        doc = v.object;
        if (!doc || doc->vt != document_vt)
            return INVALID;
        if (doc->thread && doc->thread != o->thread)
            return WRONG_THREAD;
        add_ref(doc);
    } else if (v.type != VT_EMPTY && v.type != VT_NULL)
        return BAD_TYPE;
    Processor *p = o->processor;
    Object **dest = output ? &p->output : &p->input;
    if (*dest)
        release(*dest);
    *dest = doc;
    SysFreeString(p->result);
    p->result = NULL;
    o->ready = 0;
    return 0;
}
static u32 __stdcall set_input(Object *o, Variant v) { return set_stream(o, v, 0); }
static u32 __stdcall set_output(Object *o, Variant v) { return set_stream(o, v, 1); }

static u32 get_stream(Object *o, Variant *v, int output) {
    if (!v)
        return POINTER;
    DOM_ACCESS(o);
    Processor *p = o->processor;
    Object *doc = output ? p->output : p->input;
    VariantInit(v);
    if (doc) {
        add_ref(doc);
        *v = (Variant){.type = VT_DISPATCH, .object = doc};
    } else if (output && p->result) {
        v->string = SysAllocStringLen(p->result, SysStringLen(p->result));
        if (!v->string)
            return OOM;
        v->type = VT_BSTR;
    }
    return 0;
}
static u32 __stdcall get_input(Object *o, Variant *v) { return get_stream(o, v, 0); }
static u32 __stdcall get_output(Object *o, Variant *v) { return get_stream(o, v, 1); }

static u32 __stdcall transform(Object *o, Bool *done) {
    if (!done)
        return POINTER;
    *done = 0;
    DOM_ACCESS(o);
    Processor *p = o->processor;
    if (!p->input)
        return INVALID;
    // Serialize the entire snapshot-to-document transaction with any other
    // users of a shared input or destination.
    int shared __attribute__((cleanup(unlock_dom))) = lock_dom(p->owner);
    if (!p->input->tree || !p->input->tree->root)
        return INVALID;
    Transform *t = malloc(sizeof(*t));
    if (!t)
        return OOM;
    *t = (Transform){0};
    SysFreeString(p->result);
    p->result = NULL;
    o->ready = 1;
    u32 hr = run_sheet(t, o->tree, p->input->tree, p);
    XmlError error = {0};
    if (!hr && p->output) {
        Object *doc = p->output;
        XmlTree *tree = xml_parse(t->out.p, t->out.len, doc->preserve, &error);
        if (!tree)
            hr = error.code;
        else {
            if (doc->validate && doc->schemas)
                hr = xs_validate(doc->schemas, tree);
            if (!hr) {
                xml_release(doc->tree);
                doc->tree = tree;
                *doc->error = error;
                doc->ready = 4;
            } else
                xml_release(tree);
        }
        if (hr)
            *doc->error = error.code ? error : (XmlError){.code = hr, .reason = L"Invalid transform output"};
    } else if (!hr) {
        u16 *result = SysAllocStringLen(t->out.p, t->out.len);
        if (!result)
            hr = OOM;
        else
            p->result = result;
    }
    free(t->out.p);
    free(t);
    o->ready = hr ? 0 : 4;
    *done = hr ? 0 : -1;
    return hr;
}
