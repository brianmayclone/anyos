// SPDX-License-Identifier: MIT
// propsys.dll: IPropertyDescription of the known properties. The objects are
// constant, so their reference count has no effect.
#include "property_keys.h"

#define API __stdcall
enum { FAIL = 0x80004005u, NO_INTERFACE = 0x80004002u, UNSUPPORTED = 0x80004001u, NOT_FOUND = 0x8002802bu,
       POINTER = 0x80004003u, BAD_TYPE = 0x80070057u };
enum { MULTIPLE = 1, INNATE = 2, VIEWABLE = 0x40 }; // PROPDESC_TYPE_FLAGS
typedef struct { const void *const *vt; } Description;
static const Description descriptions[PROPERTY_COUNT];

static const Property *property(const Description *d) { return &wxe_properties[d - descriptions]; }
static int text_type(const Property *p) { return (p->type & ~VT_VECTOR) == VT_LPWSTR; }
static int same(const u32 *a, const u32 *b) {
    return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3];
}

static u32 API query(const Description *d, const u32 *iid, const void **out) {
    static const u32 unknown[4] = {0, 0, 0xc0, 0x46000000};
    static const u32 own[4] = {0x6f79d558, 0x45493e96, 0x757dd1a1, 0x148828d2};
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!same(iid, unknown) && !same(iid, own)) return NO_INTERFACE;
    *out = d;
    return 0;
}
static u32 API add(const Description *d) { return (void)d, 2; }
static u32 API release(const Description *d) { return (void)d, 1; }
static u32 API get_key(const Description *d, PropertyKey *key) {
    if (!key) return POINTER;
    *key = property(d)->key;
    return 0;
}
static u32 API get_name(const Description *d, u16 **name) {
    return name ? wxe_property_text(property(d)->name, name) : POINTER;
}
static u32 API get_type(const Description *d, u16 *type) {
    if (!type) return POINTER;
    *type = property(d)->type;
    return 0;
}
static u32 API get_display(const Description *d, u16 **name) {
    if (!name) return POINTER;
    *name = NULL;
    return property(d)->display ? wxe_property_text(property(d)->display, name) : FAIL;
}
static u32 API get_invitation(const Description *d, u16 **text) {
    if (!text) return POINTER;
    *text = NULL;
    return (void)d, FAIL;
}
static u32 API get_type_flags(const Description *d, u32 mask, u32 *flags) {
    if (!flags) return POINTER;
    const Property *p = property(d);
    const u32 storage = p->key.format[0] == 0xb725f130;
    *flags = mask & ((p->type & VT_VECTOR ? MULTIPLE : 0) | (storage ? INNATE : 0) | (p->display ? VIEWABLE : 0));
    return 0;
}
static u32 API get_view_flags(const Description *d, u32 *flags) {
    if (!flags) return POINTER;
    return (void)d, *flags = 0; // PDVF_DEFAULT
}
static u32 API get_width(const Description *d, u32 *characters) {
    if (!characters) return POINTER;
    *characters = 20;
    return (void)d, 0;
}
static u32 API get_display_type(const Description *d, u32 *type) {
    if (!type) return POINTER;
    const Property *p = property(d);
    *type = p->type == VT_BOOL ? 2 : p->type == VT_FILETIME ? 3 : p->type == VT_UI4 || p->type == VT_UI8 ? 1 : 0;
    return 0;
}
static u32 API get_column_state(const Description *d, u32 *state) {
    if (!state) return POINTER;
    u32 type;
    get_display_type(d, &type);
    *state = type == 3 ? 3 : type == 1 ? 2 : 1; // SHCOLSTATE_TYPE_DATE, _INT, _STR
    return 0;
}
// PDGR_DISCRETE, PDRDT_GENERAL, PDSD_GENERAL and PDAT_DEFAULT
static u32 API get_zero(const Description *d, u32 *value) {
    if (!value) return POINTER;
    return (void)d, *value = 0;
}
static u32 API get_relative(const Description *d, PropVariant a, PropVariant b, u16 **first, u16 **second) {
    (void)d, (void)a, (void)b;
    if (!first || !second) return POINTER;
    *first = *second = NULL;
    return UNSUPPORTED;
}
static u32 API get_sort_label(const Description *d, int descending, u16 **label) {
    if (!label) return POINTER;
    return (void)d, wxe_property_text(descending ? L"Descending" : L"Ascending", label);
}
static u32 API get_condition(const Description *d, u32 *type, u32 *operation) {
    if (!type || !operation) return POINTER;
    static const uint8_t conditions[] = {1, 5, 4, 3}; // PDCOT_STRING, _NUMBER, _BOOLEAN, _DATETIME
    u32 display;
    get_display_type(d, &display);
    *type = conditions[display];
    *operation = 1; // COP_EQUAL
    return 0;
}
static u32 API get_values(const Description *d, const u32 *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    return (void)d, (void)iid, NO_INTERFACE; // none of them is an enumeration
}
static u32 API canonical(const Description *d, PropVariant value) {
    return value.type == property(d)->type ? 0 : 1;
}
// A conversion between types would be needed for every other value.
static u32 API coerce(const Description *d, PropVariant *value) {
    if (!value) return POINTER;
    return value->type == property(d)->type || !value->type ? 0 : BAD_TYPE;
}
static u32 API format(const Description *d, PropVariant value, u32 flags, u16 **text) {
    (void)flags;
    if (!text) return POINTER;
    *text = NULL;
    if (text_type(property(d)) && (value.type == VT_LPWSTR || value.type == 8))
        return value.data ? wxe_property_text(value.data, text) : wxe_property_text(L"", text);
    if (value.type == VT_BOOL) return wxe_property_text((u16)value.bits ? L"Yes" : L"No", text);
    return UNSUPPORTED;
}

static const void *const vtable[24] = {
    query, add, release, get_key, get_name, get_type, get_display, get_invitation, get_type_flags, get_view_flags,
    get_width, get_display_type, get_column_state, get_zero, get_zero, get_relative, get_zero, get_sort_label,
    get_zero, get_condition, get_values, coerce, format, canonical,
};
static const Description descriptions[PROPERTY_COUNT] = {[0 ... PROPERTY_COUNT - 1] = {vtable}};

static u32 describe(u32 index, const u32 *iid, const void **out) {
    if (index == PROPERTY_COUNT) return NOT_FOUND;
    return query(&descriptions[index], iid, out);
}
u32 WIN(PSGetPropertyDescription, 12)
PSGetPropertyDescription(const PropertyKey *key, const u32 *iid, const void **out) {
    if (!out) return POINTER;
    *out = NULL;
    return key && iid ? describe(wxe_property_by_key(key), iid, out) : POINTER;
}
u32 WIN(PSGetPropertyDescriptionByName, 12)
PSGetPropertyDescriptionByName(const u16 *name, const u32 *iid, const void **out) {
    if (!out) return POINTER;
    *out = NULL;
    return name && iid ? describe(wxe_property_by_name(name), iid, out) : POINTER;
}
