// SPDX-License-Identifier: MIT
// PE32 read-only DxDiag snapshot for WXE's single software adapter.
static const Guid dx_class = {{0x71,0x80,0x5b,0xa6,0xfe,0x3b,0x13,0x42,0x9a,0x5b,0x49,0x1d,0xa4,0x46,0x1c,0xa7}};
static const Guid dx_provider = {{0xb0,0x4c,0x6b,0x9c,0xf8,0x23,0xcc,0x49,0xa3,0xed,0x45,0xa5,0x50,0x00,0xa6,0xd2}};
static const Guid dx_container = {{0x2f,0x46,0x0f,0x7d,0x64,0x40,0x62,0x48,0xbc,0x7f,0x93,0x3e,0x50,0x58,0xc1,0x0f}};
enum DxNode { DX_FACTORY, DX_PROVIDER, DX_ROOT, DX_SYSTEM, DX_DISPLAYS, DX_SOUND, DX_DISPLAY, DX_OUTPUTS };
typedef struct {
    const void *const *vt;
    uint32_t refs;
    enum DxNode node;
    int initialized;
} DxObject;
static const void *const dx_factory_methods[5], *const dx_provider_methods[5], *const dx_child_methods[9];
static uint32_t API dx_add(DxObject *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }
static uint32_t API dx_drop(DxObject *o) {
    uint32_t n = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (!n) free(o);
    return n;
}
static uint32_t API dx_query(DxObject *o, const Guid *iid, void **out) {
    static const Guid unknown = {{[8]=0xc0,[15]=0x46}}, factory = {{1,[8]=0xc0,[15]=0x46}};
    if (!out) return BAD_PTR;
    *out = NULL;
    const Guid *kind = o->node == DX_FACTORY ? &factory : o->node == DX_PROVIDER ? &dx_provider : &dx_container;
    if (!iid || (!equal_id(iid, &unknown) && !equal_id(iid, kind))) return 0x80004002;
    dx_add(o);
    *out = o;
    return 0;
}
static uint32_t dx_make(enum DxNode node, const Guid *iid, void **out) {
    DxObject *o = malloc(sizeof *o);
    if (!o) return 0x8007000e;
    *o = (DxObject){node == DX_FACTORY ? dx_factory_methods :
                   node == DX_PROVIDER ? dx_provider_methods : dx_child_methods, 1, node, 0};
    uint32_t hr = dx_query(o, iid, out);
    dx_drop(o);
    return hr;
}
static uint32_t API dx_create(DxObject *o, void *outer, const Guid *iid, void **out) {
    (void)o;
    if (!out) return BAD_PTR;
    *out = NULL;
    return outer ? 0x80040110 : dx_make(DX_PROVIDER, iid, out);
}
static uint32_t API dx_init(DxObject *o, const uint32_t *p) {
    if (!p || p[0] != 16 || p[1] != 111 || p[3]) return INVALID_ARG;
    o->initialized = 1;
    return 0;
}
static uint32_t API dx_root(DxObject *o, void **out) {
    if (!out) return INVALID_ARG;
    *out = NULL;
    return o->initialized ? dx_make(DX_ROOT, &dx_container, out) : 0x8007000a;
}
typedef struct {
    enum DxNode parent;
    const char *name;
    uint32_t value;
    const char *text;
} DxItem;
static const DxItem dx_children[] = {
    {DX_ROOT, "DxDiag_SystemInfo", DX_SYSTEM, NULL},
    {DX_ROOT, "DxDiag_DisplayDevices", DX_DISPLAYS, NULL},
    {DX_ROOT, "DxDiag_DirectSound", DX_SOUND, NULL},
    {DX_SOUND, "DxDiag_SoundDevices", DX_OUTPUTS, NULL},
    {DX_DISPLAYS, "0", DX_DISPLAY, NULL}, {0}
};
// Windows has reported 9.0c here since 2004, also with later versions. The
// Direct3D 9 API with shader model 3 matches it. No WHQL certification or
// dedicated graphics hardware is inferred from that.
static const DxItem dx_props[] = {
    {DX_SYSTEM, "dwDirectXVersionMajor", 9, NULL},
    {DX_SYSTEM, "dwDirectXVersionMinor", 0, NULL},
    {DX_SYSTEM, "szDirectXVersionLetter", 0, "c"},
    {DX_DISPLAY, "szDeviceName", 0, "\\\\.\\DISPLAY1"},
    {DX_DISPLAY, "szDescription", 0, "WXE software rasterizer"},
    {DX_DISPLAY, "szDriverName", 0, "d3d9.dll"},
    {DX_DISPLAY, "szVendorId", 0, "0x0000"},
    {DX_DISPLAY, "szDeviceId", 0, "0x0000"},
    {DX_DISPLAY, "szSubSysId", 0, "0x00000000"},
    {DX_DISPLAY, "szRevisionId", 0, "0x00"},
    {DX_DISPLAY, "dwWHQLLevel", 0, NULL}, {0}
};
static uint32_t dx_count(DxObject *o, const DxItem *item, uint32_t *n) {
    if (!n) return INVALID_ARG;
    *n = 0;
    for (; item->name; ++item) if (item->parent == o->node) ++*n;
    return 0;
}
static uint32_t dx_enum(DxObject *o, const DxItem *item, uint32_t i, uint16_t *out, uint32_t cap) {
    if (!out || !cap) return INVALID_ARG;
    for (; item->name; ++item) {
        if (item->parent != o->node || i--) continue;
        const char *s = item->name;
        while (*s && cap > 1) { *out++ = *s++; --cap; }
        *out = 0;
        return *s ? 0x8007007a : 0;
    }
    return INVALID_ARG;
}
static uint32_t API dx_nchild(DxObject *o, uint32_t *n) { return dx_count(o, dx_children, n); }
static uint32_t API dx_nprop(DxObject *o, uint32_t *n) { return dx_count(o, dx_props, n); }
static uint32_t API dx_child_name(DxObject *o, uint32_t i, uint16_t *s, uint32_t n) {
    return dx_enum(o, dx_children, i, s, n);
}
static uint32_t API dx_prop_name(DxObject *o, uint32_t i, uint16_t *s, uint32_t n) {
    return dx_enum(o, dx_props, i, s, n);
}
static const DxItem *dx_find(enum DxNode parent, const DxItem *p, const uint16_t *s, uint32_t len) {
    for (; p->name; ++p) {
        if (p->parent != parent) continue;
        uint32_t i = 0;
        while (i < len && p->name[i] && p->name[i] == s[i]) ++i;
        if (i == len && !p->name[i]) return p;
    }
    return NULL;
}
static uint32_t API dx_child(DxObject *o, const uint16_t *name, void **out) {
    if (!out) return INVALID_ARG;
    *out = NULL;
    if (!name) return INVALID_ARG;
    enum DxNode node = o->node;
    for (;;) {
        uint32_t n = 0;
        while (name[n] && name[n] != '.') ++n;
        const DxItem *p = dx_find(node, dx_children, name, n);
        if (!p) return INVALID_ARG;
        node = p->value;
        if (!name[n]) break;
        name += n + 1;
    }
    return dx_make(node, &dx_container, out);
}
uint16_t *API SysAllocStringLen(const uint16_t *, uint32_t);
static uint32_t API dx_prop(DxObject *o, const uint16_t *name, uint32_t *variant) {
    if (!name || !variant) return INVALID_ARG;
    uint32_t n = 0;
    while (name[n]) ++n;
    const DxItem *p = dx_find(o->node, dx_props, name, n);
    if (!p) return INVALID_ARG;
    __builtin_memset(variant, 0, 16);
    if (!p->text) {
        variant[0] = 19; // VT_UI4
        variant[2] = p->value;
    } else {
        n = 0;
        while (p->text[n]) ++n;
        uint16_t *b = SysAllocStringLen(NULL, n);
        if (!b) return 0x8007000e;
        for (uint32_t i = 0; i < n; ++i) b[i] = p->text[i];
        variant[0] = 8; // VT_BSTR
        variant[2] = U(b);
    }
    return 0;
}
static const void *const dx_factory_methods[] = {dx_query, dx_add, dx_drop, dx_create, options_lock};
static const void *const dx_provider_methods[] = {dx_query, dx_add, dx_drop, dx_init, dx_root};
static const void *const dx_child_methods[] = {
    dx_query, dx_add, dx_drop, dx_nchild, dx_child_name, dx_child, dx_nprop, dx_prop_name, dx_prop
};
