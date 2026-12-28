// SPDX-License-Identifier: MIT
// PE32+: IHlink, a hyperlink with a target, a place in it and a name. It is
// saved in the format of [MS-OSHARED] 2.3.7.1, which documents contain.
#include "hlink.h"
u32 GetRunningObjectTable(u32, void **);
u32 OleLoadFromStream(void *, const void *, void **);
u32 UrlCombineW(const u16 *, const u16 *, u16 *, u32 *, u32);
static const Guid unknown_id = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, persist_id = {0x10c, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
    stream_id = {0x109, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, moniker_id = {0xf, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
    link_id = LINK_GUID(0xc3), target_id = LINK_GUID(0xc4), class_id = LINK_GUID(0xd0);
enum { SET_TARGET = 1, SET_LOCATION = 2, DEFAULT = 0, ABSOLUTE = 1, RELATIVE = 2 };

typedef struct {
    const void *const *vt, *const *persist;
    u32 refs, site_data;
    int dirty;
    void *site;
    u16 *target, *location, *friendly, *frame, *params;
} Link;

static u32 link_add(Link *l) { return __atomic_add_fetch(&l->refs, 1, __ATOMIC_RELAXED); }
static void clear(Link *l) {
    free(l->target), free(l->location), free(l->friendly), free(l->frame), free(l->params);
    l->target = l->location = l->friendly = l->frame = l->params = NULL;
}
static u32 link_release(Link *l) {
    u32 left = __atomic_sub_fetch(&l->refs, 1, __ATOMIC_ACQ_REL);
    if (left) return left;
    link_drop(l->site);
    clear(l);
    free(l);
    return 0;
}
static u32 link_query(Link *l, const Guid *iid, void **out) {
    if (!out) return LINK_POINTER;
    *out = NULL;
    if (!iid) return LINK_BAD_ARG;
    if (link_same(iid, &unknown_id) || link_same(iid, &link_id)) *out = l;
    else if (link_same(iid, &persist_id) || link_same(iid, &stream_id)) *out = &l->persist;
    else return LINK_NO_INTERFACE;
    link_add(l);
    return 0;
}
static u32 replace(Link *l, u16 **place, const u16 *text) {
    u16 *copy = NULL;
    if (text && *text && !(copy = link_copy(text))) return LINK_OOM;
    free(*place);
    *place = copy;
    l->dirty = 1;
    return 0;
}

static u32 set_site(Link *l, void *site, u32 data) {
    link_hold(site);
    link_drop(l->site);
    l->site = site, l->site_data = data;
    return 0;
}
static u32 get_site(Link *l, void **site, u32 *data) {
    if (!site) return LINK_POINTER;
    *site = link_hold(l->site);
    if (data) *data = l->site ? l->site_data : 0;
    return 0;
}
static int relative(const u16 *target) {
    return !link_scheme(target) && target[0] != '\\' && target[0] != '/' && !(target[0] && target[1] == ':');
}
// The target as seen from the document that contains the link.
static u32 absolute(Link *l, u16 **out) {
    void *base = NULL;
    u16 *name = NULL;
    if (!l->target || !relative(l->target) || !l->site ||
        METHOD(l->site, 4, u32, u32, u32, void **)(l->site, l->site_data, 1, 1, &base) || !base) // OLEGETMONIKER_ONLYIFTHERE, CONTAINER
        return link_give(l->target, out);
    u32 hr = link_name(base, &name);
    link_drop(base);
    if (hr || !name) return link_give(l->target, out);
    if (link_scheme(name)) {
        u32 room = (u32)(link_length(name) + link_length(l->target)) * 3 + 2; // spaces become %20
        if ((*out = malloc(room * sizeof **out))) hr = UrlCombineW(name, l->target, *out, &room, 0);
        else hr = LINK_OOM;
        if (hr) free(*out), *out = NULL;
    } else {
        size_t end = link_length(name);
        while (end && name[end - 1] != '\\' && name[end - 1] != '/') --end;
        name[end] = 0;
        hr = (*out = link_join(name, 0, l->target)) ? 0 : LINK_OOM;
    }
    free(name);
    return hr;
}
static u32 reference(Link *l, u32 which, u16 **target) {
    *target = NULL;
    if (which == UINT32_MAX) which = DEFAULT;
    if (which > RELATIVE) return LINK_BAD_ARG;
    return which == ABSOLUTE ? absolute(l, target) : link_give(l->target, target);
}
static u32 set_moniker(Link *l, u32 what, void *target, const u16 *location) {
    if (what & ~(u32)(SET_TARGET | SET_LOCATION)) return LINK_BAD_ARG;
    u32 hr = 0;
    if (what & SET_TARGET) {
        u16 *name = NULL;
        if (target) hr = link_name(target, &name);
        if (!hr) hr = replace(l, &l->target, name);
        free(name);
    }
    return hr ? hr : what & SET_LOCATION ? replace(l, &l->location, location) : 0;
}
static u32 set_string(Link *l, u32 what, const u16 *target, const u16 *location) {
    if (what & ~(u32)(SET_TARGET | SET_LOCATION)) return LINK_BAD_ARG;
    u32 hr = what & SET_TARGET ? replace(l, &l->target, target) : 0;
    return hr ? hr : what & SET_LOCATION ? replace(l, &l->location, location) : 0;
}
static u32 get_string(Link *l, u32 which, u16 **target, u16 **location) {
    u16 *text;
    if (target) *target = NULL;
    if (location) *location = NULL;
    u32 hr = reference(l, which, &text);
    if (!hr && location) hr = link_give(l->location, location);
    if (!hr && target) *target = text;
    else free(text);
    return hr;
}
static u32 get_moniker(Link *l, u32 which, void **target, u16 **location) {
    u16 *text;
    if (target) *target = NULL;
    if (location) *location = NULL;
    u32 hr = reference(l, which, &text);
    if (!hr && target && text) hr = link_moniker(text, target);
    free(text);
    if (!hr && location && (hr = link_give(l->location, location)) && target) link_drop(*target), *target = NULL;
    return hr;
}
static u32 set_friendly(Link *l, const u16 *name) { return replace(l, &l->friendly, name); }
static u32 get_friendly(Link *l, u32 flags, u16 **out) {
    (void)flags;
    if (!out) return LINK_POINTER;
    return link_give(l->friendly ? l->friendly : l->target ? l->target : l->location, out);
}
static u32 set_frame(Link *l, const u16 *name) { return replace(l, &l->frame, name); }
static u32 get_frame(Link *l, u16 **out) { return out ? link_give(l->frame, out) || !*out : LINK_POINTER; }
static u32 get_misc(Link *l, u32 *out) {
    if (!out) return LINK_POINTER;
    *out = l->target && relative(l->target); // HLINKMISC_RELATIVE
    return 0;
}
static u32 set_params(Link *l, const u16 *text) { return replace(l, &l->params, text); }
static u32 get_params(Link *l, u16 **out) { return out ? link_give(l->params, out) : LINK_POINTER; }

// An object that shows the target already, in this program or another one.
static void *open_target(const u16 *address, void *browse) {
    void *moniker = NULL, *object = NULL, *table = NULL, *target = NULL;
    if (link_moniker(address, &moniker)) return NULL;
    if (browse) METHOD(browse, 4, void *, int, void **)(browse, moniker, 0, &object);
    if (!object && !GetRunningObjectTable(0, &table)) METHOD(table, 6, void *, void **)(table, moniker, &object);
    if (object) METHOD(object, 0, const Guid *, void **)(object, &target_id, &target);
    link_drop(object), link_drop(table), link_drop(moniker);
    return target;
}
static u32 navigate(Link *l, u32 flags, void *context, void *callback, void *browse) {
    (void)context, (void)callback;
    u16 *address = NULL;
    void *target = NULL;
    link_add(l); // the program may drop the link when it hears that this is done
    u32 hr = absolute(l, &address);
    if (!hr && !address) { // a place in the same document
        if (l->site) METHOD(l->site, 3, u32, const Guid *, const Guid *, void **)(l->site, l->site_data, &target_id, &target_id, &target);
        if (!target) hr = LINK_FAILED;
    } else if (!hr) {
        target = open_target(address, browse);
    }
    if (target) {
        if (browse) METHOD(target, 3, void *)(target, browse);
        hr = METHOD(target, 5, u32, const u16 *)(target, flags, l->location);
        link_drop(target);
    } else if (!hr) {
        int web = link_scheme(address) && l->location;
        u16 *whole = web ? link_join(address, '#', l->location) : address;
        hr = whole ? link_open(whole) : LINK_OOM;
        if (web) free(whole);
    }
    free(address);
    void *site = link_hold(l->site);
    if (site) METHOD(site, 6, u32, u32, u32, const u16 *)(site, l->site_data, 0, hr, NULL);
    link_drop(site);
    link_release(l);
    return hr;
}

// ---- IPersistStream ----
enum { VERSION = 2, HAS_TARGET = 1, IS_ABSOLUTE = 2, HAS_NAME = 0x14, HAS_LOCATION = 8, HAS_GUID = 0x20, HAS_TIME = 0x40,
       HAS_FRAME = 0x80, AS_TEXT = 0x100, TEXT_LIMIT = 0x8000 };
static Link *of(void *persist) { return (Link *)((char *)persist - offsetof(Link, persist)); }
static u32 persist_query(void *p, const Guid *iid, void **out) { return link_query(of(p), iid, out); }
static u32 persist_add(void *p) { return link_add(of(p)); }
static u32 persist_release(void *p) { return link_release(of(p)); }
static u32 persist_class(void *p, Guid *out) { return (void)p, out ? *out = class_id, 0 : LINK_POINTER; }
static u32 persist_dirty(void *p) { return !of(p)->dirty; }
static u32 read(void *stream, void *to, u32 bytes) {
    u32 got = 0, hr = METHOD(stream, 3, void *, u32, u32 *)(stream, to, bytes, &got);
    return link_bad(hr) ? hr : got == bytes ? 0 : LINK_BAD_DATA;
}
static u32 write(void *stream, const void *from, u32 bytes) {
    u32 done = 0, hr = METHOD(stream, 4, const void *, u32, u32 *)(stream, from, bytes, &done);
    return link_bad(hr) ? hr : done == bytes ? 0 : 0x80030070u; // STG_E_MEDIUMFULL
}
static u32 read_text(void *stream, u16 **out) {
    u32 count, hr = read(stream, &count, 4);
    if (hr) return hr;
    if (!count || count > TEXT_LIMIT) return LINK_BAD_DATA;
    if (!(*out = malloc(count * sizeof **out))) return LINK_OOM;
    if (!(hr = read(stream, *out, count * 2)) && (*out)[count - 1]) hr = LINK_BAD_DATA;
    if (hr) free(*out), *out = NULL;
    return hr;
}
static u32 write_text(void *stream, const u16 *text) {
    if (!text) return 0;
    u32 count = (u32)link_length(text) + 1, hr = write(stream, &count, 4);
    return hr ? hr : write(stream, text, count * 2);
}
static u32 persist_load(void *p, void *stream) {
    Link *l = of(p), fresh = {0};
    u32 head[2], hr;
    u8 rest[16];
    if (!stream) return LINK_BAD_ARG;
    if ((hr = read(stream, head, sizeof head))) return hr;
    const u32 has = head[1];
    if (head[0] != VERSION) return LINK_BAD_DATA;
    if (has & HAS_NAME) hr = read_text(stream, &fresh.friendly);
    if (!hr && has & HAS_FRAME) hr = read_text(stream, &fresh.frame);
    if (!hr && has & HAS_TARGET && has & AS_TEXT) hr = read_text(stream, &fresh.target);
    else if (!hr && has & HAS_TARGET) {
        void *moniker = NULL;
        hr = OleLoadFromStream(stream, &moniker_id, &moniker);
        if (!hr) hr = link_name(moniker, &fresh.target);
        link_drop(moniker);
    }
    if (!hr && has & HAS_LOCATION) hr = read_text(stream, &fresh.location);
    if (!hr && has & HAS_GUID) hr = read(stream, rest, 16);
    if (!hr && has & HAS_TIME) hr = read(stream, rest, 8);
    if (hr) return clear(&fresh), hr;
    clear(l); // a damaged stream leaves the link as it was
    l->target = fresh.target, l->location = fresh.location, l->friendly = fresh.friendly, l->frame = fresh.frame;
    l->dirty = 0;
    return 0;
}
static u32 persist_save(void *p, void *stream, int clear_dirty) {
    Link *l = of(p);
    if (!stream) return LINK_BAD_ARG;
    const u32 head[2] = {VERSION, (l->target ? HAS_TARGET | AS_TEXT | (relative(l->target) ? 0 : IS_ABSOLUTE) : 0) |
                                      (l->friendly ? HAS_NAME : 0) | (l->location ? HAS_LOCATION : 0) | (l->frame ? HAS_FRAME : 0)};
    u32 hr = write(stream, head, sizeof head);
    if (!hr) hr = write_text(stream, l->friendly);
    if (!hr) hr = write_text(stream, l->frame);
    if (!hr) hr = write_text(stream, l->target);
    if (!hr) hr = write_text(stream, l->location);
    if (!hr && clear_dirty) l->dirty = 0;
    return hr;
}
static u32 persist_size(void *p, uint64_t *out) {
    const Link *l = of(p);
    const u16 *const text[] = {l->friendly, l->frame, l->target, l->location};
    if (!out) return LINK_POINTER;
    *out = 8;
    for (unsigned i = 0; i < 4; ++i)
        if (text[i]) *out += 4 + 2 * (link_length(text[i]) + 1);
    return 0;
}
static const void *const link_methods[] = {link_query, link_add, link_release, set_site, get_site, set_moniker, get_moniker,
    set_string, get_string, set_friendly, get_friendly, set_frame, get_frame, get_misc, navigate, set_params, get_params};
static const void *const persist_methods[] = {persist_query, persist_add, persist_release, persist_class, persist_dirty,
    persist_load, persist_save, persist_size};

u32 link_create(const u16 *target, const u16 *location, const u16 *friendly, void *site, u32 data, void *outer, const Guid *iid,
                void **out) {
    if (!out) return LINK_POINTER;
    *out = NULL;
    if (outer) return LINK_NO_OUTER;
    Link *l = malloc(sizeof *l);
    if (!l) return LINK_OOM;
    *l = (Link){.vt = link_methods, .persist = persist_methods, .refs = 1};
    u32 hr = replace(l, &l->target, target);
    if (!hr) hr = replace(l, &l->location, location);
    if (!hr) hr = replace(l, &l->friendly, friendly);
    if (!hr) hr = link_query(l, iid, out);
    if (!hr) set_site(l, site, data);
    link_release(l);
    return hr;
}
