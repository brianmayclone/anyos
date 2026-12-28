// SPDX-License-Identifier: MIT
// IFileDialogCustomize: remembers the controls that a program adds to a file
// dialog, with their items, states and values. The dialog of anyOS does not show
// them yet, so a program reads back what it has set itself. The menu of the Open
// button gives its first item, that is what the button does without the menu.
#include "dialog_controls.h"
#include <stddef.h>
typedef uint16_t u16;
typedef uint32_t u32;
extern void *malloc(size_t);
extern void free(void *);
__declspec(dllimport) void *CoTaskMemAlloc(size_t);
#define E_FAIL 0x80004005u
#define E_POINTER 0x80004003u
#define E_INVALIDARG 0x80070057u
#define E_OUTOFMEMORY 0x8007000eu
enum { ENABLED_VISIBLE = 3, TEXT_LIMIT = 32768 };
typedef enum { OPEN_MENU, MENU, BUTTON, COMBO, RADIO, CHECK, EDIT, SEPARATOR, LABEL, GROUP } Kind;
typedef struct Item {
    struct Item *next;
    u32 id, state;
} Item;
struct DialogControl {
    DialogControl *next;
    Item *items;
    u16 *text;
    Kind kind;
    u32 id, state, selected;
    int has_selection, checked;
};

static u16 *copy(const u16 *s, void *(*take)(size_t)) {
    size_t n = 0;
    while (s && s[n] && n < TEXT_LIMIT - 1) ++n;
    u16 *out = take((n + 1) * sizeof *out);
    if (!out) return NULL;
    for (size_t i = 0; i < n; ++i) out[i] = s[i];
    out[n] = 0;
    return out;
}
static DialogControl *find(DialogControls *c, u32 id) {
    DialogControl *p = c->first;
    while (p && p->id != id) p = p->next;
    return p;
}
static Item *find_item(DialogControl *p, u32 id) {
    Item *i = p ? p->items : NULL;
    while (i && i->id != id) i = i->next;
    return i;
}
static int has_items(const DialogControl *p) {
    return p && (p->kind == OPEN_MENU || p->kind == MENU || p->kind == COMBO || p->kind == RADIO);
}
static void drop_items(DialogControl *p) {
    for (Item *i = p->items, *next; i; i = next) {
        next = i->next;
        free(i);
    }
    p->items = NULL;
    p->has_selection = 0;
}
static u32 add(DialogControls *c, u32 id, Kind kind, int checked, const u16 *text) {
    if (find(c, id)) return E_INVALIDARG;
    DialogControl *p = malloc(sizeof *p), **end = &c->first;
    if (!p) return E_OUTOFMEMORY;
    *p = (DialogControl){.kind = kind, .id = id, .state = ENABLED_VISIBLE, .checked = checked};
    if (kind == EDIT && !(p->text = copy(text, malloc))) {
        free(p);
        return E_OUTOFMEMORY;
    }
    while (*end) end = &(*end)->next;
    *end = p;
    return 0;
}

static u32 query(DialogControls *c, const void *iid, void **out) {
    return (*(u32 (*const **)(void *, const void *, void **))c->owner)[0](c->owner, iid, out);
}
static u32 add_ref(DialogControls *c) { return (*(u32 (*const **)(void *))c->owner)[1](c->owner); }
static u32 release(DialogControls *c) { return (*(u32 (*const **)(void *))c->owner)[2](c->owner); }

static u32 open_menu(DialogControls *c, u32 id) { return add(c, id, OPEN_MENU, 0, NULL); }
static u32 menu(DialogControls *c, u32 id, const u16 *text) { return add(c, id, MENU, 0, text); }
static u32 button(DialogControls *c, u32 id, const u16 *text) { return add(c, id, BUTTON, 0, text); }
static u32 combo(DialogControls *c, u32 id) { return add(c, id, COMBO, 0, NULL); }
static u32 radio(DialogControls *c, u32 id) { return add(c, id, RADIO, 0, NULL); }
static u32 check(DialogControls *c, u32 id, const u16 *text, int on) { return add(c, id, CHECK, !!on, text); }
static u32 edit(DialogControls *c, u32 id, const u16 *text) { return add(c, id, EDIT, 0, text); }
static u32 separator(DialogControls *c, u32 id) { return add(c, id, SEPARATOR, 0, NULL); }
static u32 label(DialogControls *c, u32 id, const u16 *text) { return add(c, id, LABEL, 0, text); }
static u32 group(DialogControls *c, u32 id, const u16 *text) { return add(c, id, GROUP, 0, text); }
static u32 group_end(DialogControls *c) { (void)c; return 0; }
static u32 set_label(DialogControls *c, u32 id, const u16 *text) {
    return text && find(c, id) ? 0 : E_INVALIDARG;
}
static u32 prominent(DialogControls *c, u32 id) { return find(c, id) ? 0 : E_INVALIDARG; }

static u32 state(DialogControls *c, u32 id, u32 *out) {
    if (!out) return E_POINTER;
    DialogControl *p = find(c, id);
    *out = p ? p->state : 0;
    return p ? 0 : E_INVALIDARG;
}
static u32 set_state(DialogControls *c, u32 id, u32 value) {
    DialogControl *p = find(c, id);
    if (!p || value & ~3u) return E_INVALIDARG;
    p->state = value;
    return 0;
}
static u32 text(DialogControls *c, u32 id, u16 **out) {
    if (!out) return E_POINTER;
    *out = NULL;
    DialogControl *p = find(c, id);
    if (!p || p->kind != EDIT) return E_INVALIDARG;
    return (*out = copy(p->text, CoTaskMemAlloc)) ? 0 : E_OUTOFMEMORY;
}
static u32 set_text(DialogControls *c, u32 id, const u16 *value) {
    DialogControl *p = find(c, id);
    if (!p || p->kind != EDIT || !value) return E_INVALIDARG;
    u16 *kept = copy(value, malloc);
    if (!kept) return E_OUTOFMEMORY;
    free(p->text);
    p->text = kept;
    return 0;
}
static u32 checked(DialogControls *c, u32 id, int *out) {
    if (!out) return E_POINTER;
    *out = 0;
    DialogControl *p = find(c, id);
    if (!p || p->kind != CHECK) return E_INVALIDARG;
    *out = p->checked;
    return 0;
}
static u32 set_checked(DialogControls *c, u32 id, int on) {
    DialogControl *p = find(c, id);
    if (!p || p->kind != CHECK) return E_INVALIDARG;
    p->checked = !!on;
    return 0;
}

static u32 add_item(DialogControls *c, u32 id, u32 item, const u16 *name) {
    DialogControl *p = find(c, id);
    if (!has_items(p) || !name || find_item(p, item)) return E_INVALIDARG;
    Item *i = malloc(sizeof *i), **end = &p->items;
    if (!i) return E_OUTOFMEMORY;
    *i = (Item){.id = item, .state = ENABLED_VISIBLE};
    while (*end) end = &(*end)->next;
    *end = i;
    return 0;
}
static u32 remove_item(DialogControls *c, u32 id, u32 item) {
    DialogControl *p = find(c, id);
    Item *i = find_item(p, item);
    if (!i) return E_INVALIDARG;
    Item **at = &p->items;
    while (*at != i) at = &(*at)->next;
    *at = i->next;
    if (p->has_selection && p->selected == item) p->has_selection = 0;
    free(i);
    return 0;
}
static u32 remove_items(DialogControls *c, u32 id) {
    DialogControl *p = find(c, id);
    if (!has_items(p)) return E_INVALIDARG;
    drop_items(p);
    return 0;
}
static u32 item_state(DialogControls *c, u32 id, u32 item, u32 *out) {
    if (!out) return E_POINTER;
    Item *i = find_item(find(c, id), item);
    *out = i ? i->state : 0;
    return i ? 0 : E_INVALIDARG;
}
static u32 set_item_state(DialogControls *c, u32 id, u32 item, u32 value) {
    Item *i = find_item(find(c, id), item);
    if (!i || value & ~3u) return E_INVALIDARG;
    i->state = value;
    return 0;
}
static u32 selected(DialogControls *c, u32 id, u32 *out) {
    if (!out) return E_POINTER;
    *out = 0;
    DialogControl *p = find(c, id);
    if (!has_items(p)) return E_INVALIDARG;
    if (p->has_selection) *out = p->selected;
    else if (p->kind == OPEN_MENU && p->items) *out = p->items->id;
    else return E_FAIL;
    return 0;
}
static u32 set_selected(DialogControls *c, u32 id, u32 item) {
    DialogControl *p = find(c, id);
    if (!p || (p->kind != COMBO && p->kind != RADIO) || !find_item(p, item)) return E_INVALIDARG;
    p->selected = item;
    p->has_selection = 1;
    return 0;
}
static u32 set_item_text(DialogControls *c, u32 id, u32 item, const u16 *name) {
    return name && find_item(find(c, id), item) ? 0 : E_INVALIDARG;
}

static const void *const methods[30] = {
    query, add_ref, release,
    open_menu, menu, button, combo, radio, check, edit, separator, label,
    set_label, state, set_state, text, set_text, checked, set_checked,
    add_item, remove_item, remove_items, item_state, set_item_state,
    selected, set_selected, group, group_end, prominent, set_item_text
};
void wxe_dialog_controls_init(DialogControls *c, void *owner) {
    *c = (DialogControls){.vt = methods, .owner = owner};
}
void wxe_dialog_controls_free(DialogControls *c) {
    for (DialogControl *p = c->first, *next; p; p = next) {
        next = p->next;
        drop_items(p);
        free(p->text);
        free(p);
    }
    c->first = NULL;
}
