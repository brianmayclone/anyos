// SPDX-License-Identifier: MIT
// Direct2D 1.1 effect registration. All application strings are transient.
// Keep one owned XML tree for the names and defaults, copy the callback
// addresses, and never invoke an application callback under a factory lock.
#pragma once
#include "win32/xml_parser.h"

enum {
    FX_NOT_REGISTERED = 0x88990028, FX_INVALID_PROPERTY = 0x88990029,
    FX_BUFFER = 0x8007007a, FX_MAX_INPUTS = 32, FX_MAX_PROPERTIES = 64,
    FX_MAX_SCHEMA = 1024 * 1024, FX_MAX_NAME = 255
};
typedef Hr (*EffectCreator)(Surface **);
typedef Hr (*PropertySetter)(Surface *, const uint8_t *, unsigned);
typedef Hr (*PropertyGetter)(const Surface *, uint8_t *, unsigned, unsigned *);
typedef struct {
    const uint16_t *name;
    PropertySetter set;
    PropertyGetter get;
} Binding;
typedef struct {
    XmlSlice name, value;
    unsigned type;
    PropertySetter set;
    PropertyGetter get;
} EffectProperty;
struct Registration {
    Registration *next;
    unsigned refs, registrations;
    Guid id;
    EffectCreator creator;
    XmlTree *tree;
    unsigned inputs, count;
    XmlSlice metadata[4];
    EffectProperty property[FX_MAX_PROPERTIES];
};

static void drop_registration(Registration *r) {
    if (!__atomic_sub_fetch(&r->refs, 1, __ATOMIC_ACQ_REL)) {
        xml_release(r->tree);
        HeapFree(GetProcessHeap(), 0, r);
    }
}
static void release_registry(Factory *f) {
    while (f->registry) {
        Registration *r = f->registry;
        f->registry = r->next;
        drop_registration(r);
    }
}
static int slice_is(XmlSlice s, const uint16_t *name) {
    if (!name) return 0;
    for (unsigned i = 0; i < s.len; ++i)
        if (!name[i] || name[i] != s.p[i]) return 0;
    return !name[s.len];
}
static XmlSlice attribute(const XmlNode *node, const uint16_t *name) {
    for (unsigned i = 1; i <= node->attributes; ++i)
        if (slice_is(node[i].name, name)) return node[i].value;
    return (XmlSlice){0};
}
static unsigned property_type(XmlSlice s) {
    static const uint16_t *const types[] = {
        NULL, L"string", L"bool", L"uint32", L"int32", L"float", L"vector2", L"vector3",
        L"vector4", L"blob", L"iunknown", L"enum", L"array", L"clsid", L"matrix3x2",
        L"matrix4x3", L"matrix4x4", L"matrix5x4", L"colorcontext"
    };
    for (unsigned i = 1; i < sizeof types / sizeof types[0]; ++i)
        if (slice_is(s, types[i])) return i;
    return 0;
}
static unsigned named_property(const Registration *r, const uint16_t *name) {
    for (unsigned i = 0; i < r->count; ++i)
        if (slice_is(r->property[i].name, name)) return i;
    return UINT32_MAX;
}
static int parse_registration(Registration *r, const Binding *bindings, unsigned count) {
    static const uint16_t *const required[] = {L"DisplayName", L"Author", L"Category", L"Description"};
    XmlNode *nodes = r->tree->nodes, *root = nodes + r->tree->root;
    if (!slice_is(root->name, L"Effect")) return 0;
    unsigned metadata = 0, inputs = 0;
    for (unsigned i = root->first; i; i = nodes[i].next) {
        XmlNode *n = nodes + i;
        if (n->type == XML_COMMENT) continue;
        if (n->type != XML_ELEMENT) return 0;
        if (slice_is(n->name, L"Inputs")) {
            if (inputs++) return 0;
            for (unsigned j = n->first; j; j = nodes[j].next) {
                if (nodes[j].type == XML_COMMENT) continue;
                if (!slice_is(nodes[j].name, L"Input") || !attribute(nodes + j, L"name").len ||
                    ++r->inputs > FX_MAX_INPUTS) return 0;
            }
            continue;
        }
        if (!slice_is(n->name, L"Property")) return 0;
        XmlSlice name = attribute(n, L"name"), value = attribute(n, L"value");
        unsigned type = property_type(attribute(n, L"type"));
        if (!name.len || name.len > FX_MAX_NAME || !type) return 0;
        unsigned k = 0;
        while (k < 4 && !slice_is(name, required[k])) ++k;
        if (k < 4) {
            if (type != 1 || !value.p || (metadata & (1u << k))) return 0;
            metadata |= 1u << k;
            r->metadata[k] = value;
            continue;
        }
        if (r->count == FX_MAX_PROPERTIES) return 0;
        for (unsigned j = 0; j < r->count; ++j)
            if (xml_equal(name, r->property[j].name)) return 0;
        for (unsigned j = n->first; j; j = nodes[j].next) {
            if (slice_is(nodes[j].name, L"Property") &&
                slice_is(attribute(nodes + j, L"name"), L"Default")) {
                if (value.p || property_type(attribute(nodes + j, L"type")) != type) return 0;
                value = attribute(nodes + j, L"value");
                if (!value.p) return 0;
            }
        }
        EffectProperty *p = &r->property[r->count++];
        p->name = name;
        p->value = value;
        p->type = type;
    }
    if (metadata != 15 || !inputs) return 0;
    for (unsigned i = 0; i < count; ++i) {
        unsigned index = named_property(r, bindings[i].name);
        if (index >= r->count || (!bindings[i].get && !bindings[i].set)) return 0;
        EffectProperty *p = &r->property[index];
        if (p->set || p->get) return 0;
        p->set = bindings[i].set;
        p->get = bindings[i].get;
    }
    return 1;
}
static Hr install_registration(Factory *f, const Guid *id, XmlTree *tree,
                               const Binding *bindings, unsigned count, EffectCreator creator) {
    Registration *r = HeapAlloc(GetProcessHeap(), 8, sizeof *r);
    if (!r) { xml_release(tree); return NO_MEMORY; }
    r->id = *id;
    r->creator = creator;
    r->refs = r->registrations = 1;
    r->tree = tree;
    if (!parse_registration(r, bindings, count)) {
        drop_registration(r);
        return BAD_ARG;
    }
    LOCK(f);
    for (Registration *old = f->registry; old; old = old->next) {
        if (!same(&old->id, id)) continue;
        drop_registration(r);
        if (old->registrations == UINT32_MAX) return NO_MEMORY;
        ++old->registrations;
        return 0;
    }
    r->next = f->registry;
    f->registry = r;
    return 0;
}
static Hr register_string(Factory *f, const Guid *id, const uint16_t *xml,
                          const Binding *bindings, unsigned count, EffectCreator creator) {
    if (!id || !xml || !creator || (count && !bindings) || count > FX_MAX_PROPERTIES) return BAD_ARG;
    unsigned units = 0;
    while (units < FX_MAX_SCHEMA / 2 && xml[units]) ++units;
    if (units == FX_MAX_SCHEMA / 2) return BAD_ARG;
    XmlError error;
    XmlTree *tree = xml_parse(xml, units, 0, &error);
    if (!tree) return error.code == NO_MEMORY ? NO_MEMORY : BAD_ARG;
    return install_registration(f, id, tree, bindings, count, creator);
}
static Hr register_stream(Factory *f, const Guid *id, Surface *stream,
                          const Binding *bindings, unsigned count, EffectCreator creator) {
    if (!id || !stream || !creator || (count && !bindings) || count > FX_MAX_PROPERTIES)
        return BAD_ARG;
    uint8_t *bytes = HeapAlloc(GetProcessHeap(), 0, FX_MAX_SCHEMA + 1);
    if (!bytes) return NO_MEMORY;
    unsigned size = 0;
    Hr result;
    for (;;) {
        unsigned got = 0, remaining = FX_MAX_SCHEMA + 1 - size;
        result = SURFACE_FN(stream, 3, void *, unsigned, unsigned *)(stream, bytes + size, remaining, &got);
        if (result & 0x80000000u) break;
        if (got >= remaining) { result = BAD_ARG; break; }
        size += got;
        if (result || !got) {
            XmlError error;
            XmlTree *tree = xml_parse_file(bytes, size, 0, &error);
            result = tree ? install_registration(f, id, tree, bindings, count, creator) :
                error.code == NO_MEMORY ? NO_MEMORY : BAD_ARG;
            break;
        }
    }
    HeapFree(GetProcessHeap(), 0, bytes);
    return result;
}
static Hr unregister_effect(Factory *f, const Guid *id) {
    if (!id) return BAD_ARG;
    LOCK(f);
    Registration **p = &f->registry;
    while (*p && !same(&(*p)->id, id)) p = &(*p)->next;
    if (!*p) return FX_NOT_REGISTERED;
    Registration *r = *p;
    if (!--r->registrations) {
        *p = r->next;
        drop_registration(r);
    }
    return 0;
}
static Hr effects(Factory *f, Guid *items, unsigned count, unsigned *n, unsigned *total) {
    if (count && !items) return BAD_ARG;
    LOCK(f);
    unsigned found = 0;
    for (Registration *r = f->registry; r; r = r->next) {
        if (found < count) items[found] = r->id;
        ++found;
    }
    if (n) *n = found > count ? count : found;
    if (total) *total = found;
    return found > count ? FX_BUFFER : 0;
}
