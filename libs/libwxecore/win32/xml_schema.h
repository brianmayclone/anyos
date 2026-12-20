// SPDX-License-Identifier: MIT
// Native MSXML schema cache. Store snapshots rather than document pointers:
// a caller can reload or mutate the source without changing the registered
// schema, and attaching a cache to a document cannot create a reference cycle.
#pragma once

#define XS_LITERAL(s) ((XmlSlice){L##s, sizeof(L##s) / sizeof(u16) - 1})
#define XS_URI XS_LITERAL("http://www.w3.org/2001/XMLSchema")
#define XS_TAG(nodes, i, name) expanded_equal(nodes, i, XS_LITERAL(name), XS_URI)

static XmlSlice xs_attr(const XmlNode *nodes, u32 i, const u16 *name) {
    u32 a = named_attribute(nodes, i, name);
    return a ? nodes[a].value : (XmlSlice){0};
}

static u32 xs_next(const XmlNode *nodes, u32 i) {
    while (i && (nodes[i].type != XML_ELEMENT || XS_TAG(nodes, i, "annotation")))
        i = nodes[i].next;
    return i;
}

static SchemaEntry **schema_slot(Object *o, XmlSlice uri) {
    SchemaEntry **slot = &o->entries;
    while (*slot && !xml_equal((*slot)->uri, uri))
        slot = &(*slot)->next;
    return slot;
}

static int xs_xmlns(XmlSlice name) {
    return xml_equal(name, XS_LITERAL("xmlns")) ||
           (name.len > 6 && xml_equal((XmlSlice){name.p, 6}, XS_LITERAL("xmlns:")));
}

static int xs_number(XmlSlice s, u32 *out);

// Avoid silently discarding constraints such as fixed, form or nillable.
// Namespace declarations are used by the QName resolver, not XSD fields.
static int xs_fields(const XmlNode *n, u32 i, const char *allowed) {
    for (u32 a = 1; a <= n[i].attributes; ++a) {
        XmlSlice key = n[i+a].name;
        if (xs_xmlns(key))
            continue;
        const char *p = allowed;
        for (;;) {
            u32 k = 0;
            while (p[k] && p[k] != ' ')
                ++k;
            if (k == key.len) {
                u32 j = 0;
                while (j < k && key.p[j] == (u8)p[j])
                    ++j;
                if (j == k)
                    break;
            }
            if (!p[k])
                return 0;
            p += k + 1;
        }
    }
    return 1;
}

static u32 xs_occurs(const XmlNode *n, u32 d, u32 *min, u32 *max) {
    *min = *max = 1;
    XmlSlice low = xs_attr(n, d, L"minOccurs"), high = xs_attr(n, d, L"maxOccurs");
    if (low.p && !xs_number(low, min))
        return INVALID;
    if (xml_equal(high, XS_LITERAL("unbounded")))
        *max = UINT32_MAX;
    else if (high.p && !xs_number(high, max))
        return INVALID;
    return *min > *max ? INVALID : 0;
}

static u32 check_schema(XmlTree *tree) {
    const XmlNode *n = tree->nodes;
    if (!xs_fields(n, tree->root, "targetNamespace elementFormDefault attributeFormDefault version"))
        return UNSUPPORTED;
    for (u32 i = xs_next(n, n[tree->root].first); i; i = xs_next(n, n[i].next)) {
        if (!XS_TAG(n, i, "element") && !XS_TAG(n, i, "attribute") &&
            !XS_TAG(n, i, "simpleType") && !XS_TAG(n, i, "complexType") &&
            !XS_TAG(n, i, "group") && !XS_TAG(n, i, "import"))
            return UNSUPPORTED;
    }
    // Never open schemaLocation or consult a system catalog. Only explicitly
    // registered namespaces participate in type resolution.
    for (u32 i = tree->root + 1; i < tree->count; ++i) {
        if (n[i].type != XML_ELEMENT)
            continue;
        if (XS_TAG(n, i, "annotation")) {
            i = n[i].end - 1;
            continue;
        }
        if (XS_TAG(n, i, "element") || XS_TAG(n, i, "attribute")) {
            XmlSlice name = xs_attr(n, i, L"name"), ref = xs_attr(n, i, L"ref");
            if (!!name.len == !!ref.len || (ref.len && n[i].parent == tree->root))
                return INVALID;
            if (XS_TAG(n, i, "element")) {
                if (!xs_fields(n, i, "name ref type minOccurs maxOccurs"))
                    return UNSUPPORTED;
                u32 min, max;
                if (xs_occurs(n, i, &min, &max))
                    return INVALID;
            } else {
                if (!xs_fields(n, i, "name ref type default use"))
                    return UNSUPPORTED;
                XmlSlice use = xs_attr(n, i, L"use");
                if (use.p && !xml_equal(use, XS_LITERAL("optional")) &&
                    !xml_equal(use, XS_LITERAL("required")) && !xml_equal(use, XS_LITERAL("prohibited")))
                    return INVALID;
            }
        } else if (XS_TAG(n, i, "complexType") || XS_TAG(n, i, "simpleType")) {
            if (!xs_fields(n, i, "name"))
                return UNSUPPORTED;
            if ((n[i].parent == tree->root) != !!xs_attr(n, i, L"name").len)
                return INVALID;
        } else if (XS_TAG(n, i, "group") && n[i].parent == tree->root) {
            u32 content = xs_next(n, n[i].first);
            if (!xs_fields(n, i, "name") || !xs_attr(n, i, L"name").len || !content ||
                xs_next(n, n[content].next) ||
                (!XS_TAG(n, content, "sequence") && !XS_TAG(n, content, "choice")))
                return UNSUPPORTED;
        } else if (XS_TAG(n, i, "sequence") || XS_TAG(n, i, "choice") || XS_TAG(n, i, "group")) {
            int group = XS_TAG(n, i, "group");
            if (!xs_fields(n, i, group ? "ref minOccurs maxOccurs" : "minOccurs maxOccurs"))
                return UNSUPPORTED;
            u32 min, max;
            if (xs_occurs(n, i, &min, &max) ||
                (group && (!xs_attr(n, i, L"ref").len || xs_next(n, n[i].first))))
                return INVALID;
        } else if (XS_TAG(n, i, "all")) {
            if (!xs_fields(n, i, "maxOccurs"))
                return UNSUPPORTED;
        } else if (XS_TAG(n, i, "minInclusive") || XS_TAG(n, i, "maxInclusive")) {
            u32 number;
            if (!XS_TAG(n, n[i].parent, "restriction") || !xs_fields(n, i, "value") ||
                !xs_number(xs_attr(n, i, L"value"), &number))
                return UNSUPPORTED;
        } else if (!XS_TAG(n, i, "restriction") && !XS_TAG(n, i, "enumeration") &&
                   !XS_TAG(n, i, "minLength") && !XS_TAG(n, i, "maxLength") &&
                   !XS_TAG(n, i, "pattern") && !XS_TAG(n, i, "extension") &&
                   !XS_TAG(n, i, "simpleContent") && !XS_TAG(n, i, "complexContent") &&
                   !XS_TAG(n, i, "unique") && !XS_TAG(n, i, "selector") &&
                   !XS_TAG(n, i, "field") && !XS_TAG(n, i, "import"))
            return UNSUPPORTED;
    }
    return 0;
}

static u32 __stdcall schema_remove(Object *o, const u16 *uri) {
    DOM_ACCESS(o);
    SchemaEntry **slot = schema_slot(o, (XmlSlice){uri, SysStringLen(uri)});
    SchemaEntry *entry = *slot;
    if (!entry)
        return 1;
    *slot = entry->next;
    --o->count;
    xml_release(entry->tree);
    free(entry);
    return 0;
}

static u32 schema_store(Object *o, XmlSlice key, XmlTree *tree) {
    if (!tree || !tree->root || !XS_TAG(tree->nodes, tree->root, "schema"))
        return INVALID;
    XmlSlice uri = xs_attr(tree->nodes, tree->root, L"targetNamespace");
    // An empty collection key does not erase the schema's declared
    // target namespace. Reject conflicting explicit namespaces.
    if (key.len && !xml_equal(key, uri))
        return INVALID;
    if (o->validate) {
        u32 hr = check_schema(tree);
        if (hr)
            return hr;
    }
    if (!key.len)
        uri = (XmlSlice){0};
    SchemaEntry **slot = schema_slot(o, uri);
    if (!*slot) {
        if (o->count >= 256)
            return OOM;
        *slot = malloc(sizeof(SchemaEntry));
        if (!*slot)
            return OOM;
        **slot = (SchemaEntry){0};
        ++o->count;
    }
    __atomic_add_fetch(&tree->refs, 1, __ATOMIC_RELAXED);
    xml_release((*slot)->tree);
    (*slot)->uri = uri;
    (*slot)->tree = tree;
    return 0;
}

static u32 __stdcall schema_add(Object *o, const u16 *uri, Variant input) {
    if (input.type == VT_NULL)
        return schema_remove(o, uri);
    if (SysStringByteLen(uri) & 1)
        return INVALID;
    XmlSlice key = {uri, SysStringLen(uri)};
    if (input.type == VT_BSTR) {
        Object *doc = make(NULL, XML_DOCUMENT, 0, 0);
        if (!doc)
            return OOM;
        Bool ok;
        u32 hr = load(doc, input, &ok);
        if (!hr) {
            DOM_LOCK(o);
            hr = schema_store(o, key, doc->tree);
        } else if (hr == 1)
            hr = doc->error->code ? doc->error->code : (u32)INVALID;
        release(doc);
        return hr;
    }
    if (input.type != VT_DISPATCH && input.type != VT_UNKNOWN)
        return BAD_TYPE;
    Object *doc = input.object;
    if (!doc || doc->vt != document_vt)
        return INVALID;
    DOM_ACCESS(o);
    if (doc->thread && doc->thread != GetCurrentThreadId())
        return WRONG_THREAD;
    return schema_store(o, key, doc->tree);
}

static u32 __stdcall schema_get(Object *o, const u16 *uri, Object **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    DOM_ACCESS(o);
    SchemaEntry *entry = *schema_slot(o, (XmlSlice){uri, SysStringLen(uri)});
    if (!entry)
        return 1;
    Object *doc = make(NULL, XML_DOCUMENT, 0, 0);
    if (!doc)
        return OOM;
    doc->thread = 0;
    doc->ready = 4;
    bind_node(doc, entry->tree, 0);
    *out = doc;
    return 0;
}

static u32 __stdcall schema_namespace(Object *o, u32 index, u16 **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    DOM_ACCESS(o);
    SchemaEntry *entry = o->entries;
    while (entry && index--)
        entry = entry->next;
    return entry ? return_slice(out, entry->uri) : (u32)INVALID;
}

static u32 __stdcall schema_merge(Object *o, Object *other) {
    if (!other || other->vt != schema_vt)
        return INVALID;
    DOM_ACCESS(o);
    for (SchemaEntry *e = other->entries; e; e = e->next) {
        u32 hr = schema_store(o, e->uri, e->tree);
        if (hr)
            return hr;
    }
    return 0;
}

static u32 __stdcall schema_check(Object *o) {
    DOM_ACCESS(o);
    for (SchemaEntry *e = o->entries; e; e = e->next) {
        u32 hr = check_schema(e->tree);
        if (hr)
            return hr;
    }
    return 0;
}

static u32 __stdcall get_schemas(Object *doc, Variant *out) {
    if (!out)
        return POINTER;
    DOM_ACCESS(doc);
    *out = (Variant){.type = VT_NULL};
    if (!doc->schemas)
        return 1;
    add_ref(doc->schemas);
    *out = (Variant){.type = VT_DISPATCH, .object = doc->schemas};
    return 0;
}

static u32 __stdcall put_schemas(Object *doc, Variant input) {
    DOM_ACCESS(doc);
    Object *cache = NULL;
    if (input.type == VT_DISPATCH || input.type == VT_UNKNOWN) {
        cache = input.object;
        if (cache && cache->vt != schema_vt)
            return INVALID;
    } else if (input.type != VT_NULL && input.type != VT_EMPTY)
        return BAD_TYPE;
    if (cache)
        add_ref(cache);
    if (doc->schemas)
        release(doc->schemas);
    doc->schemas = cache;
    return 0;
}

static u32 __stdcall put_validate(Object *o, Bool value) {
    DOM_ACCESS(o);
    if (value && o->kind == SCHEMAS && !o->validate) {
        u32 hr = schema_check(o);
        if (hr)
            return hr;
    }
    o->validate = value ? -1 : 0;
    return 0;
}

// Validation is deliberately bounded. Only resolve local declarations from
// registered trees. A feature outside this subset returns E_NOTIMPL, distinct
// from S_FALSE for a document that violates a supported constraint.
typedef struct {
    const XmlNode *xml, *xsd;
    u32 root, budget;
    XmlSlice uri;
} Validation;

static int xs_number(XmlSlice s, u32 *out) {
    u32 value = 0;
    for (u32 i = 0; i < s.len; ++i) {
        u32 digit = s.p[i] - '0';
        if (digit > 9 || value > (UINT32_MAX - digit) / 10)
            return 0;
        value = value * 10 + digit;
    }
    *out = value;
    return s.len != 0;
}

static int xs_blank(u16 c) {
    return c == 32 || c == 9 || c == 10 || c == 13;
}

// Evaluate a branch in two passes: determine its fixed width first, then
// assign the remaining characters to at most one wildcard. No backtracking.
static u32 xs_branch(Validation *vctx, XmlSlice p, XmlSlice value) {
    if (p.len > vctx->budget) return UNSUPPORTED;
    vctx->budget -= p.len;
    u32 width = 0;
    for (u32 pass = 0; pass < 2; ++pass) {
        u32 at = 0;
        int star = 0;
        for (u32 k = 0; k < p.len;) {
            u16 c = p.p[k++];
            int range = c == '[', dot = c == '.', inverse = 0;
            u32 start = k;
            if (range) {
                if (k < p.len && p.p[k] == '^') {
                    ++k;
                    ++start;
                    inverse = 1;
                }
                while (k < p.len && p.p[k] != ']') {
                    if (p.p[k] == '[')
                        return UNSUPPORTED;
                    if (p.p[k] == '\\' && (++k == p.len || (p.p[k] != 's' && xml_name_start(p.p[k]))))
                        return UNSUPPORTED;
                    ++k;
                }
                if (k == start || k == p.len)
                    return INVALID;
                ++k;
            } else if (c == '\\') {
                if (k == p.len || xml_name_start(p.p[k]))
                    return UNSUPPORTED;
                c = p.p[k++];
            } else if (c == '(' || c == ')' || c == '*' || c == '+' || c == '?' ||
                       c == '{' || c == '}')
                return UNSUPPORTED;
            u32 end = k - 1, count = 1;
            u32 upper = 1;
            if (k < p.len && (p.p[k] == '*' || p.p[k] == '+')) {
                count = p.p[k++] == '+';
                upper = UINT32_MAX;
            } else if (k < p.len && p.p[k] == '{') {
                u32 first = ++k;
                while (k < p.len && p.p[k] != '}' && p.p[k] != ',') ++k;
                if (k == p.len || !xs_number((XmlSlice){p.p + first, k - first}, &count) || count > 4096)
                    return UNSUPPORTED;
                upper = count;
                if (p.p[k] == ',') {
                    first = ++k;
                    while (k < p.len && p.p[k] != '}') ++k;
                    if (k == p.len || !xs_number((XmlSlice){p.p + first, k - first}, &upper) ||
                        upper < count || upper > 4096)
                        return UNSUPPORTED;
                }
                ++k;
            }
            if (upper != count) {
                if (star++) return UNSUPPORTED;
                if (pass) {
                    count += value.len - width;
                    if (count > upper) return 1;
                }
            }
            if (!pass) {
                width += count;
                continue;
            }
            while (count--) {
                if (!vctx->budget--) return UNSUPPORTED;
                u16 v = value.p[at++];
                if (!range) {
                    if (dot ? (v == 10 || v == 13) : v != c)
                        return 1;
                    continue;
                }
                int match = 0;
                for (u32 i = start; i < end;) {
                    if (!vctx->budget--) return UNSUPPORTED;
                    u16 lo = p.p[i++], hi = lo;
                    if (lo == '\\') {
                        u16 escaped = p.p[i++];
                        match |= escaped == 's' ? xs_blank(v) : v == escaped;
                        continue;
                    }
                    if (i + 1 < end && p.p[i] == '-') {
                        hi = p.p[i + 1];
                        if (hi < lo || hi == '\\') return UNSUPPORTED;
                        i += 2;
                    }
                    match |= lo <= v && v <= hi;
                }
                if (match == inverse)
                    return 1;
            }
        }
        if (width > value.len || (!star && width != value.len))
            return 1;
    }
    return 0;
}

// Split only outside character classes and escaped literals. Expand a
// single level of grouped alternatives without input-dependent backtracking.
static u32 xs_pattern(Validation *v, XmlSlice p, XmlSlice value) {
    if (p.len > 4096) return UNSUPPORTED;
    u32 start = 0, open = 0, close = 0;
    int match = 0, range = 0;
    for (u32 i = 0; i <= p.len; ++i) {
        if (i < p.len) {
            u16 c = p.p[i];
            if (c == '\\') {
                if (++i == p.len) return INVALID;
                continue;
            }
            if (range) {
                if (c == ']') range = 0;
                continue;
            }
            if (c == '[') { range = 1; continue; }
            if (c == '(') {
                if (open) return UNSUPPORTED;
                open = i + 1;
                continue;
            }
            if (c == ')') {
                if (!open || close) return INVALID;
                close = i;
                if (i + 1 < p.len) {
                    c = p.p[i + 1];
                    if (c == '+' || c == '*' || c == '?' || c == '{') return UNSUPPORTED;
                }
                continue;
            }
            if (c != '|' || (open && !close)) continue;
        }
        if (range || (open && !close)) return INVALID;
        if (!open) {
            u32 hr = xs_branch(v, (XmlSlice){p.p + start, i - start}, value);
            if (hr > 1) return hr;
            match |= !hr;
        } else {
            u16 *buf = malloc((i - start) * sizeof(u16));
            if (!buf) return OOM;
            u32 alt = open;
            for (u32 j = open; j <= close; ++j) {
                u16 ch = p.p[j];
                if (ch == '\\') { ++j; continue; }
                if (range) { if (ch == ']') range = 0; continue; }
                if (ch == '[') { range = 1; continue; }
                if (j != close && ch != '|') continue;
                u32 len = 0;
                for (u32 k = start; k < open - 1; ++k) buf[len++] = p.p[k];
                for (u32 k = alt; k < j; ++k) buf[len++] = p.p[k];
                for (u32 k = close + 1; k < i; ++k) buf[len++] = p.p[k];
                u32 hr = xs_branch(v, (XmlSlice){buf, len}, value);
                if (hr > 1) { free(buf); return hr; }
                match |= !hr;
                alt = j + 1;
            }
            free(buf);
        }
        start = i + 1;
        open = close = 0;
    }
    return !match;
}

static u32 xs_builtin(XmlSlice type, XmlSlice value) {
    if (xml_equal(type, XS_LITERAL("string")))
        return 0;
    while (value.len && xs_blank(value.p[0])) {
        ++value.p;
        --value.len;
    }
    while (value.len && xs_blank(value.p[value.len - 1]))
        --value.len;
    if (xml_equal(type, XS_LITERAL("integer"))) {
        u32 i = value.len && (value.p[0] == '+' || value.p[0] == '-');
        if (i == value.len) return 1;
        for (; i < value.len; ++i)
            if (value.p[i] < '0' || value.p[i] > '9') return 1;
        return 0;
    }
    if (xml_equal(type, XS_LITERAL("boolean")))
        return !(xml_equal(value, XS_LITERAL("true")) || xml_equal(value, XS_LITERAL("false")) ||
                 xml_equal(value, XS_LITERAL("1")) || xml_equal(value, XS_LITERAL("0")));
    return UNSUPPORTED;
}

static u32 xs_element(Validation *v, u32 decl, u32 i, u32 depth);

static u32 xs_simple(Validation *v, u32 type, XmlSlice value, u32 depth);

static u32 xs_base(Validation *v, u32 decl, XmlSlice value, u32 depth) {
    const XmlNode *n = v->xsd;
    XmlSlice name = xs_attr(n, decl, L"base"), prefix;
    if (!split_name(&name, &prefix)) return INVALID;
    if (namespace_matches(n, decl, prefix, XS_URI))
        return xs_builtin(name, value);
    if (!namespace_matches(n, decl, prefix, v->uri)) return UNSUPPORTED;
    for (u32 d = xs_next(n, n[v->root].first); d; d = xs_next(n, n[d].next)) {
        if (!v->budget--) return UNSUPPORTED;
        if (XS_TAG(n, d, "simpleType") && xml_equal(xs_attr(n, d, L"name"), name))
            return xs_simple(v, d, value, depth + 1);
    }
    return INVALID;
}

static u32 xs_simple(Validation *v, u32 type, XmlSlice value, u32 depth) {
    if (depth > 64) return UNSUPPORTED;
    const XmlNode *n = v->xsd;
    u32 restriction = xs_next(n, n[type].first);
    if (!restriction || !XS_TAG(n, restriction, "restriction") || xs_next(n, n[restriction].next))
        return UNSUPPORTED;
    XmlSlice base = xs_attr(n, restriction, L"base"), prefix;
    if (!split_name(&base, &prefix)) return INVALID;
    if (namespace_matches(n, restriction, prefix, XS_URI) &&
        xml_equal(base, XS_LITERAL("unsignedInt"))) {
        u32 low = 0, high = UINT32_MAX, number;
        for (u32 r = xs_next(n, n[restriction].first); r; r = xs_next(n, n[r].next)) {
            if (!v->budget--) return UNSUPPORTED;
            if (!xs_number(xs_attr(n, r, L"value"), &number)) return INVALID;
            if (XS_TAG(n, r, "minInclusive")) {
                if (number > low) low = number;
            } else if (XS_TAG(n, r, "maxInclusive")) {
                if (number < high) high = number;
            } else return UNSUPPORTED;
        }
        if (low > high) return INVALID;
        while (value.len && xs_blank(value.p[0])) { ++value.p; --value.len; }
        while (value.len && xs_blank(value.p[value.len - 1])) --value.len;
        int negative = value.len && value.p[0] == '-';
        if (negative || (value.len && value.p[0] == '+')) { ++value.p; --value.len; }
        return !xs_number(value, &number) || (negative && number) || number < low || number > high;
    }
    u32 inherited = xs_base(v, restriction, value, depth);
    if (inherited) return inherited;
    int enumerated = 0, match = 0, pattern = 0;
    u32 len = 0;
    for (u32 i = 0; i < value.len; ++i)
        len += (value.p[i] & 0xfc00) != 0xdc00;
    for (u32 r = xs_next(n, n[restriction].first); r; r = xs_next(n, n[r].next)) {
        XmlSlice constraint = xs_attr(n, r, L"value");
        if (!constraint.p)
            return INVALID;
        if (XS_TAG(n, r, "enumeration")) {
            enumerated = 1;
            match |= xml_equal(constraint, value);
        } else if (XS_TAG(n, r, "pattern")) {
            if (pattern++)
                return UNSUPPORTED;
            u32 hr = xs_pattern(v, constraint, value);
            if (hr)
                return hr;
        } else {
            u32 limit;
            if (!xs_number(constraint, &limit))
                return INVALID;
            if (XS_TAG(n, r, "minLength")) {
                if (len < limit)
                    return 1;
            } else if (XS_TAG(n, r, "maxLength")) {
                if (len > limit)
                    return 1;
            } else
                return UNSUPPORTED;
        }
    }
    return enumerated && !match;
}

// Match in document order. Only publish the cursor after a complete match.
// Both group recursion and trial alternatives consume the validation budget.
static u32 xs_child(const XmlNode *x, u32 child) {
    while (child && x[child].type != XML_ELEMENT) child = x[child].next;
    return child;
}

static u32 xs_particle(Validation *v, u32 d, u32 *cursor, u32 depth);

static u32 xs_once(Validation *v, u32 d, u32 *cursor, u32 depth) {
    const XmlNode *x = v->xml, *n = v->xsd;
    if (depth > 64 || !v->budget--) return UNSUPPORTED;
    if (XS_TAG(n, d, "group")) {
        XmlSlice name = xs_attr(n, d, L"ref"), prefix;
        if (!split_name(&name, &prefix)) return INVALID;
        if (!namespace_matches(n, d, prefix, v->uri)) return UNSUPPORTED;
        for (u32 g = xs_next(n, n[v->root].first); g; g = xs_next(n, n[g].next)) {
            if (!v->budget--) return UNSUPPORTED;
            if (XS_TAG(n, g, "group") && xml_equal(xs_attr(n, g, L"name"), name))
                return xs_particle(v, xs_next(n, n[g].first), cursor, depth + 1);
        }
        return INVALID;
    }
    if (XS_TAG(n, d, "element")) {
        XmlSlice name = xs_attr(n, d, L"name"), uri = {0};
        if (!name.len) {
            XmlSlice prefix;
            name = xs_attr(n, d, L"ref");
            if (!split_name(&name, &prefix)) return INVALID;
            if (!namespace_matches(n, d, prefix, v->uri) ||
                xs_attr(n, d, L"type").len || xs_next(n, n[d].first))
                return UNSUPPORTED;
            for (d = xs_next(n, n[v->root].first); d; d = xs_next(n, n[d].next)) {
                if (!v->budget--) return UNSUPPORTED;
                if (XS_TAG(n, d, "element") && xml_equal(xs_attr(n, d, L"name"), name))
                    break;
            }
            if (!d) return INVALID;
            uri = v->uri;
        } else if (xml_equal(xs_attr(n, v->root, L"elementFormDefault"), XS_LITERAL("qualified")))
            uri = v->uri;
        u32 child = *cursor;
        if (!child || !expanded_equal(x, child, name, uri)) return 1;
        u32 hr = xs_element(v, d, child, depth + 1);
        if (!hr) *cursor = xs_child(x, x[child].next);
        return hr;
    }
    int choice = XS_TAG(n, d, "choice");
    if (!choice && !XS_TAG(n, d, "sequence")) return UNSUPPORTED;
    int empty = 0;
    for (u32 p = xs_next(n, n[d].first); p; p = xs_next(n, n[p].next)) {
        u32 next = *cursor;
        u32 hr = xs_particle(v, p, &next, depth + 1);
        if (hr > 1 || (!choice && hr)) return hr;
        if (!hr) {
            if (choice && next == *cursor) {
                empty = 1;
                continue;
            }
            *cursor = next;
            if (choice) return 0;
        }
    }
    return choice && !empty;
}

static u32 xs_particle(Validation *v, u32 d, u32 *cursor, u32 depth) {
    u32 min, max;
    if (!d || xs_occurs(v->xsd, d, &min, &max)) return INVALID;
    u32 count = 0, pos = *cursor;
    while (count < max) {
        u32 next = pos;
        u32 hr = xs_once(v, d, &next, depth);
        if (hr > 1) return hr;
        if (hr) break;
        // A nullable group can satisfy remaining occurrences without
        // consuming another element. Never spin on an unbounded repeat.
        if (pos == next) {
            count = min;
            break;
        }
        pos = next;
        ++count;
    }
    if (count < min) return 1;
    *cursor = pos;
    return 0;
}

static u32 xs_complex(Validation *v, u32 type, u32 i, u32 depth) {
    const XmlNode *x = v->xml, *n = v->xsd;
    if (x[i].type != XML_ELEMENT)
        return 1;
    u32 content = xs_next(n, n[type].first);
    int simple = content && XS_TAG(n, content, "simpleContent");
    XmlSlice text = {0};
    u32 attributes = 0, children = 0;
    for (u32 a = 1; a <= x[i].attributes; ++a)
        attributes += !xs_xmlns(x[i+a].name);
    for (u32 c = x[i].first; c; c = x[c].next) {
        if (x[c].type == XML_ELEMENT)
            ++children;
        if (simple && (x[c].type == XML_TEXT || x[c].type == XML_CDATA)) {
            if (text.p) return UNSUPPORTED;
            text = x[c].value;
        } else if (x[c].type == XML_TEXT || x[c].type == XML_CDATA)
            for (u32 j = 0; j < x[c].value.len; ++j)
                if (!xs_blank(x[c].value.p[j]))
                    return 1;
    }
    if (simple) {
        if (children) return 1;
        u32 ext = xs_next(n, n[content].first);
        if (!ext || !XS_TAG(n, ext, "extension") || xs_next(n, n[ext].next) ||
            xs_next(n, n[content].next) || !xs_fields(n, ext, "base"))
            return UNSUPPORTED;
        u32 hr = xs_base(v, ext, text, depth);
        if (hr) return hr;
        type = ext;
    }
    XmlSlice element_uri = {0}, attribute_uri = {0};
    if (xml_equal(xs_attr(n, v->root, L"elementFormDefault"), XS_LITERAL("qualified")))
        element_uri = v->uri;
    if (xml_equal(xs_attr(n, v->root, L"attributeFormDefault"), XS_LITERAL("qualified")))
        attribute_uri = v->uri;
    u32 matched = 0, used = 0, model = 0;
    for (u32 part = xs_next(n, n[type].first); part; part = xs_next(n, n[part].next)) {
        if (XS_TAG(n, part, "attribute")) {
            XmlSlice name = xs_attr(n, part, L"name"), use = xs_attr(n, part, L"use");
            if (!name.len)
                return UNSUPPORTED;
            int found = 0;
            for (u32 a = 1; a <= x[i].attributes; ++a) {
                if (!v->budget--)
                    return UNSUPPORTED;
                if (!expanded_equal(x, i+a, name, attribute_uri))
                    continue;
                if (found || xml_equal(use, XS_LITERAL("prohibited")))
                    return 1;
                found = 1;
                ++used;
                u32 hr = xs_element(v, part, i+a, depth+1);
                if (hr)
                    return hr;
            }
            if (!found && xml_equal(use, XS_LITERAL("required")))
                return 1;
            continue;
        }
        if (model++) return INVALID;
        if (!XS_TAG(n, part, "all")) {
            u32 cursor = xs_child(x, x[i].first);
            u32 hr = xs_particle(v, part, &cursor, depth + 1);
            if (hr || cursor) return hr ? hr : 1;
            matched = children;
            continue;
        }
        if (named_attribute(n, part, L"maxOccurs"))
            return UNSUPPORTED;
        for (u32 d = xs_next(n, n[part].first); d; d = xs_next(n, n[d].next)) {
            if (!XS_TAG(n, d, "element"))
                return UNSUPPORTED;
            XmlSlice name = xs_attr(n, d, L"name"), uri = element_uri;
            if (!name.len) {
                XmlSlice prefix;
                name = xs_attr(n, d, L"ref");
                if (!split_name(&name, &prefix))
                    return INVALID;
                uri = v->uri;
            }
            u32 min, max, count = 0;
            if (xs_occurs(n, d, &min, &max))
                return INVALID;
            for (u32 c = x[i].first; c; c = x[c].next) {
                if (!v->budget--)
                    return UNSUPPORTED;
                if (x[c].type != XML_ELEMENT || !expanded_equal(x, c, name, uri))
                    continue;
                if (++count > max)
                    return 1;
                ++matched;
                u32 hr = xs_element(v, d, c, depth+1);
                if (hr)
                    return hr;
            }
            if (count < min)
                return 1;
        }
    }
    return matched != children || used != attributes;
}

static u32 xs_element(Validation *v, u32 decl, u32 i, u32 depth) {
    const XmlNode *x = v->xml, *n = v->xsd;
    if (depth > 64 || !v->budget--)
        return UNSUPPORTED;
    XmlSlice name = xs_attr(n, decl, L"type");
    u32 type = xs_next(n, n[decl].first);
    if (name.len) {
        if (type)
            return UNSUPPORTED;
        XmlSlice prefix;
        if (!split_name(&name, &prefix))
            return INVALID;
        int builtin = namespace_matches(n, decl, prefix, XS_URI);
        if (!builtin && !namespace_matches(n, decl, prefix, v->uri))
            return UNSUPPORTED;
        for (u32 d = xs_next(n, n[v->root].first); !builtin && d; d = xs_next(n, n[d].next)) {
            if (!v->budget--)
                return UNSUPPORTED;
            if ((XS_TAG(n, d, "simpleType") || XS_TAG(n, d, "complexType")) &&
                xml_equal(name, xs_attr(n, d, L"name"))) {
                type = d;
                break;
            }
        }
        if (!type && !builtin)
            return INVALID;
    } else if (!type || xs_next(n, n[type].next))
        return UNSUPPORTED;
    if (type && XS_TAG(n, type, "complexType"))
        return xs_complex(v, type, i, depth);
    XmlSlice value = x[i].value;
    if (x[i].type == XML_ELEMENT) {
        for (u32 a = 1; a <= x[i].attributes; ++a)
            if (!xs_xmlns(x[i+a].name))
                return 1;
        value = (XmlSlice){0};
        for (u32 c = x[i].first; c; c = x[c].next) {
            if (x[c].type == XML_ELEMENT)
                return 1;
            if (x[c].type == XML_TEXT || x[c].type == XML_CDATA) {
                if (value.p)
                    return UNSUPPORTED;
                value = x[c].value;
            }
        }
    }
    if (!type)
        return xs_builtin(name, value);
    return XS_TAG(n, type, "simpleType") ? xs_simple(v, type, value, depth) : (u32)UNSUPPORTED;
}

static u32 xs_validate(Object *cache, XmlTree *tree) {
    DOM_LOCK(cache);
    for (SchemaEntry *e = cache->entries; e; e = e->next) {
        if (!cache->validate) {
            u32 hr = check_schema(e->tree);
            if (hr)
                return hr;
        }
        const XmlNode *n = e->tree->nodes;
        u32 root = e->tree->root;
        XmlSlice target = xs_attr(n, root, L"targetNamespace");
        for (u32 d = xs_next(n, n[root].first); d; d = xs_next(n, n[d].next)) {
            if (!XS_TAG(n, d, "element") ||
                !expanded_equal(tree->nodes, tree->root, xs_attr(n, d, L"name"), target))
                continue;
            Validation v = {tree->nodes, n, root, 1000000, target};
            return xs_element(&v, d, tree->root, 0);
        }
    }
    return 1;
}

static u32 __stdcall validate_document(Object *doc, Object **error) {
    if (!error)
        return POINTER;
    *error = NULL;
    DOM_ACCESS(doc);
    if (!doc->tree || !doc->tree->root || !doc->schemas)
        return UNSUPPORTED;
    u32 hr = xs_validate(doc->schemas, doc->tree);
    if (hr > 1)
        return hr;
    Object *result = make(NULL, ERROR_INFO, 0, 0);
    if (!result)
        return OOM;
    result->thread = doc->thread;
    if (hr)
        *result->error = (XmlError){.code = 0xc00ce014, .reason = L"Document violates its XML schema"};
    *error = result;
    return hr;
}
