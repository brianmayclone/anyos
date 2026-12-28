// SPDX-License-Identifier: MIT
// PE32+: IHlinkBrowseContext, the list of places that the user has visited
// through links, with the documents that are open in it.
#include "hlink.h"
static const Guid unknown_id = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, context_id = LINK_GUID(0xc7), items_id = LINK_GUID(0xc6),
    link_id = LINK_GUID(0xc3);
enum { NO_HISTORY = 0x20, BACK = 4, FORWARD = 8, TO_ITEM = 0x10, LIMIT = 500, WINDOW_INFO = 60 };
// Instead of the number of an entry: its neighbours, itself, both ends.
enum { PREVIOUS = -1, NEXT = -2, CURRENT = -3, BOTTOM = -4, TOP = -5 };
typedef struct { u32 id; void *moniker; u16 *location, *friendly; } Place;
typedef struct Open { struct Open *next; u32 id; void *object, *moniker; } Open;
typedef struct {
    const void *const *vt;
    u32 refs, count, room, last_id;
    int current; // index, -1 while the list is empty
    Place *places;
    Open *open;
    u32 window[WINDOW_INFO / 4];
} Browse;
typedef struct { u32 id; u16 *friendly; } Item; // HLITEM
typedef struct { const void *const *vt; u32 refs, at, count; Item items[]; } Items;

static void place_clear(Place *p) { link_drop(p->moniker), free(p->location), free(p->friendly); }
static u32 place_fill(Place *p, u32 id, void *moniker, const u16 *location, const u16 *friendly) {
    *p = (Place){id, link_hold(moniker), link_copy(location), link_copy(friendly)};
    if ((location && !p->location) || (friendly && !p->friendly)) return place_clear(p), LINK_OOM;
    return 0;
}
static u32 cut(Browse *b, u32 count) {
    while (b->count > count) place_clear(&b->places[--b->count]);
    return 0;
}
static u32 append(Browse *b, void *moniker, const u16 *location, const u16 *friendly, u32 *id) {
    cut(b, (u32)(b->current + 1)); // what lay ahead is gone
    if (b->count == LIMIT) {
        place_clear(b->places);
        __builtin_memmove(b->places, b->places + 1, --b->count * sizeof *b->places);
    }
    if (b->count == b->room) {
        u32 room = b->room ? b->room * 2 : 8;
        Place *more = malloc(room * sizeof *more);
        if (!more) return LINK_OOM;
        if (b->count) __builtin_memcpy(more, b->places, b->count * sizeof *more);
        free(b->places);
        b->places = more, b->room = room;
    }
    u32 hr = place_fill(&b->places[b->count], b->last_id + 1, moniker, location, friendly);
    if (hr) return b->current = (int)b->count - 1, hr;
    b->current = (int)b->count++;
    ++b->last_id;
    if (id) *id = b->last_id;
    return 0;
}
static int find(const Browse *b, u32 id) {
    int at = -1;
    switch ((int)id) {
    case PREVIOUS: at = b->current - 1; break;
    case NEXT: at = b->current + 1; break;
    case CURRENT: at = b->current; break;
    case BOTTOM: at = 0; break;
    case TOP: at = (int)b->count - 1; break;
    default:
        for (u32 i = 0; i < b->count; ++i)
            if (b->places[i].id == id) at = (int)i;
    }
    return at >= 0 && at < (int)b->count ? at : -1;
}

static u32 b_query(Browse *b, const Guid *iid, void **out) {
    if (!out) return LINK_POINTER;
    *out = NULL;
    if (!iid) return LINK_BAD_ARG;
    if (!link_same(iid, &unknown_id) && !link_same(iid, &context_id)) return LINK_NO_INTERFACE;
    ++b->refs;
    *out = b;
    return 0;
}
static u32 b_add(Browse *b) { return ++b->refs; }
static u32 b_close(Browse *b, u32 reserved) {
    (void)reserved;
    // The program may run while its objects go, so each leaves the list first.
    for (Open *o; (o = b->open);) {
        b->open = o->next;
        link_drop(o->object), link_drop(o->moniker), free(o);
    }
    b->current = -1;
    return cut(b, 0);
}
static u32 b_release(Browse *b) {
    if (--b->refs) return b->refs;
    b->refs = 1;
    b_close(b, 0);
    free(b->places), free(b);
    return 0;
}
static u32 b_register(Browse *b, u32 reserved, void *object, void *moniker, u32 *id) {
    static u32 ids;
    (void)reserved;
    if (!object || !moniker || !id) return LINK_BAD_ARG;
    Open *o = malloc(sizeof *o);
    if (!o) return LINK_OOM;
    *o = (Open){b->open, __atomic_add_fetch(&ids, 1, __ATOMIC_RELAXED), link_hold(object), link_hold(moniker)};
    b->open = o;
    *id = o->id;
    return 0;
}
static u32 b_object(Browse *b, void *moniker, int root, void **out) {
    (void)root;
    if (!out) return LINK_POINTER;
    *out = NULL;
    if (!moniker) return LINK_BAD_ARG;
    for (Open *o = b->open; o; o = o->next)
        if (!METHOD(o->moniker, MONIKER_EQUAL, void *)(o->moniker, moniker)) return *out = link_hold(o->object), 0;
    return 0x800401e3u; // MK_E_UNAVAILABLE
}
static u32 b_revoke(Browse *b, u32 id) {
    for (Open **at = &b->open; *at; at = &(*at)->next)
        if ((*at)->id == id) {
            Open *o = *at;
            *at = o->next;
            link_drop(o->object), link_drop(o->moniker), free(o);
            return 0;
        }
    return LINK_BAD_ARG;
}
static u32 b_set_window(Browse *b, const u32 *info) {
    if (!info || info[0] != WINDOW_INFO) return LINK_BAD_ARG;
    __builtin_memcpy(b->window, info, WINDOW_INFO);
    return 0;
}
static u32 b_get_window(Browse *b, u32 *info) {
    if (!info) return LINK_POINTER;
    __builtin_memcpy(info, b->window, WINDOW_INFO);
    info[0] = WINDOW_INFO;
    return 0;
}
static u32 b_initial(Browse *b, void *moniker, const u16 *location, const u16 *friendly) {
    return b->count ? LINK_READY : append(b, moniker, location, friendly, NULL);
}
static u32 b_navigated(Browse *b, u32 flags, void *moniker, const u16 *location, const u16 *friendly, u32 *id) {
    if (flags & NO_HISTORY) return 0;
    if (!(flags & (BACK | FORWARD | TO_ITEM))) return append(b, moniker, location, friendly, id);
    if (flags & TO_ITEM && !id) return LINK_BAD_ARG;
    int at = find(b, flags & TO_ITEM ? *id : flags & BACK ? (u32)PREVIOUS : (u32)NEXT);
    if (at < 0) return LINK_BAD_ARG;
    Place now;
    u32 hr = place_fill(&now, b->places[at].id, moniker, location, friendly);
    if (hr) return hr;
    place_clear(&b->places[at]);
    b->places[at] = now, b->current = at;
    if (id) *id = now.id;
    return 0;
}
static u32 b_update(Browse *b, u32 id, void *moniker, const u16 *location, const u16 *friendly) {
    int at = find(b, id);
    Place now;
    if (at < 0) return LINK_BAD_ARG;
    u32 hr = place_fill(&now, b->places[at].id, moniker, location, friendly);
    if (hr) return hr;
    place_clear(&b->places[at]);
    b->places[at] = now;
    return 0;
}
static u32 b_list(Browse *b, u32 reserved, u32 names, void **out);
static u32 b_ask(Browse *b, u32 what, u32 id) {
    enum { VALID = 1, IS_CURRENT = 2 };
    if (what != VALID && what != IS_CURRENT) return LINK_BAD_ARG;
    int at = find(b, id);
    return at >= 0 && (what == VALID || at == b->current) ? 0 : LINK_FALSE;
}
static u32 b_link(Browse *b, u32 id, void **out) {
    if (!out) return LINK_POINTER;
    *out = NULL;
    int at = find(b, id);
    if (at < 0) return LINK_BAD_ARG;
    u16 *name = NULL;
    const Place *p = &b->places[at];
    u32 hr = p->moniker ? link_name(p->moniker, &name) : 0;
    if (!hr) hr = link_create(name, p->location, p->friendly, NULL, 0, NULL, &link_id, out);
    free(name);
    return hr;
}
static u32 b_current(Browse *b, u32 id) {
    int at = find(b, id);
    return at < 0 ? LINK_BAD_ARG : (b->current = at, 0);
}
static u32 b_clone(Browse *b, void *outer, const Guid *iid, void **out);
static const void *const browse_methods[] = {b_query, b_add, b_release, b_register, b_object, b_revoke, b_set_window, b_get_window,
    b_initial, b_navigated, b_update, b_list, b_ask, b_link, b_current, b_clone, b_close};
static Browse *browse_new(void) {
    Browse *b = malloc(sizeof *b);
    if (b) *b = (Browse){.vt = browse_methods, .refs = 1, .current = -1};
    return b;
}
static u32 b_clone(Browse *b, void *outer, const Guid *iid, void **out) {
    if (!out) return LINK_POINTER;
    *out = NULL;
    if (outer) return LINK_NO_OUTER;
    Browse *copy = browse_new();
    if (!copy) return LINK_OOM;
    u32 hr = 0;
    for (u32 i = 0; i < b->count && !hr; ++i) {
        hr = append(copy, b->places[i].moniker, b->places[i].location, b->places[i].friendly, NULL);
        if (!hr) copy->places[i].id = b->places[i].id;
    }
    copy->current = b->current, copy->last_id = b->last_id;
    __builtin_memcpy(copy->window, b->window, WINDOW_INFO);
    if (!hr) hr = b_query(copy, iid, out);
    b_release(copy);
    return hr;
}
EXPORT u32 HlinkCreateBrowseContext(void *outer, const Guid *iid, void **out) {
    if (!out) return LINK_POINTER;
    *out = NULL;
    if (outer) return LINK_NO_OUTER;
    Browse *b = browse_new();
    if (!b) return LINK_OOM;
    u32 hr = b_query(b, iid, out);
    b_release(b);
    return hr;
}

// ---- IEnumHLITEM, a copy of the list ----
static u32 i_query(Items *e, const Guid *iid, void **out) {
    if (!out) return LINK_POINTER;
    *out = NULL;
    if (!iid) return LINK_BAD_ARG;
    if (!link_same(iid, &unknown_id) && !link_same(iid, &items_id)) return LINK_NO_INTERFACE;
    ++e->refs;
    *out = e;
    return 0;
}
static u32 i_add(Items *e) { return ++e->refs; }
static u32 i_release(Items *e) {
    if (--e->refs) return e->refs;
    for (u32 i = 0; i < e->count; ++i) free(e->items[i].friendly);
    free(e);
    return 0;
}
static u32 i_next(Items *e, u32 wanted, Item *out, u32 *got) {
    u32 n = 0;
    if (got) *got = 0;
    if (!out || (wanted != 1 && !got)) return LINK_POINTER;
    for (; n < wanted && e->at < e->count; ++n, ++e->at) {
        out[n].id = e->items[e->at].id;
        if (!link_give(e->items[e->at].friendly, &out[n].friendly)) continue;
        while (n) free(out[--n].friendly), --e->at;
        return LINK_OOM;
    }
    if (got) *got = n;
    return n == wanted ? 0 : LINK_FALSE;
}
static u32 i_skip(Items *e, u32 n) {
    u32 left = e->count - e->at;
    e->at += n < left ? n : left;
    return n <= left ? 0 : LINK_FALSE;
}
static u32 i_reset(Items *e) { return e->at = 0; }
static u32 i_clone(Items *e, void **out);
static const void *const items_methods[] = {i_query, i_add, i_release, i_next, i_skip, i_reset, i_clone};
static Items *items_new(u32 count) {
    Items *e = malloc(sizeof *e + count * sizeof *e->items);
    if (e) e->vt = items_methods, e->refs = 1, e->at = 0, e->count = 0;
    return e;
}
static u32 i_clone(Items *e, void **out) {
    if (!out) return LINK_POINTER;
    *out = NULL;
    Items *copy = items_new(e->count);
    if (!copy) return LINK_OOM;
    for (; copy->count < e->count; ++copy->count) {
        copy->items[copy->count].id = e->items[copy->count].id;
        if (link_give(e->items[copy->count].friendly, &copy->items[copy->count].friendly)) return i_release(copy), LINK_OOM;
    }
    copy->at = e->at;
    *out = copy;
    return 0;
}
static u32 b_list(Browse *b, u32 reserved, u32 names, void **out) {
    (void)reserved, (void)names;
    if (!out) return LINK_POINTER;
    *out = NULL;
    Items *e = items_new(b->count);
    if (!e) return LINK_OOM;
    for (; e->count < b->count; ++e->count) {
        const Place *p = &b->places[e->count];
        Item *item = &e->items[e->count];
        item->id = p->id;
        u32 hr = p->friendly || !p->moniker ? link_give(p->friendly ? p->friendly : p->location, &item->friendly)
                                            : link_name(p->moniker, &item->friendly);
        if (hr) return i_release(e), hr;
    }
    *out = e;
    return 0;
}
