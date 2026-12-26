// SPDX-License-Identifier: MIT
// Proxies and stubs made from a type library: the class {00020424-...} that
// Automation interfaces name instead of a proxy DLL. The description of an
// interface is read once and stays until the process ends. A method with a
// parameter that cannot travel fails alone, the others work. PE32+ only.
#include "typelib_file.h"
#include "system_proxy.h"
#include "dispatch_rpc.h"
#define API __stdcall

enum {
    P_IN = 1, P_OUT = 2, P_RETVAL = 8, FIRST = 3, DISPATCH_END = 7, SLOTS = 512, MOST = 24, MAX_RECORD = 1024,
    VT_R4 = 4, VT_CY = 6, VT_R8 = 5, VT_DATE = 7, VT_ERROR = 10, VT_VOID = 24, VT_HRESULT = 25, VT_PTR = 26, VT_SAFEARRAY = 27,
    VT_CARRAY = 28, VT_USERDEFINED = 29, GONE = 0x80010108u, BAD_DATA = 0x800706f7u
};
u32 wxe_com_unpack(const uint8_t *data, void **object);
void wxe_com_call_failed(const void *iid, u32 method, u32 hr); // com_log.h
uint64_t wxe_ndr_invoke(void *target, const uint64_t *words, u32 count); // proxy64.asm
extern const uint8_t wxe_typelib_thunks[];                              // for slot 3, then every 16 bytes
u32 type_info_of_interface(const TypeGuid *iid, TypeInfoFile **out);    // typelib_register.c

typedef enum { NONE, PLAIN, TEXT, VALUE, OBJECT, ARRAY, RECORD } Kind; // PLAIN: bytes without pointers
typedef struct Record Record;
typedef struct {
    uint8_t kind, pointer, flags, real; // real: a floating-point number
    u16 bytes, element;                 // element: the VARIANT type inside an array
    TypeGuid iid;
    Record *record; // of a structure with texts, objects or arrays; the item owns it
} Item;
struct Record { u32 count; struct { Item item; u32 at; } fields[]; };
typedef struct { u32 error, count; Item *items; Item result; } Method;
typedef struct Shape {
    struct Shape *next;
    SystemInterface face;
    u32 slots;
    int dispatch;
    Method methods[SLOTS];
    struct { const struct Shape *shape; const void *vt[SLOTS]; } table;
} Shape;
static Shape *shapes;
static u32 guard;
static void lock(void) { while (__atomic_exchange_n(&guard, 1, __ATOMIC_ACQUIRE)) __asm__ volatile("pause"); }
static void unlock(void) { __atomic_store_n(&guard, 0, __ATOMIC_RELEASE); }

// ---- Reading the description
static const TypeGuid id_unknown = {0, 0, 0, {0xc0, [7] = 0x46}}, id_dispatch = {0x20400, 0, 0, {0xc0, [7] = 0x46}};
static int same(const void *a, const void *b) { return !__builtin_memcmp(a, b, 16); }
static u32 plain_width(u16 vt) {
    switch (vt) {
    case VT_I1: case VT_UI1: return 1;
    case VT_I2: case VT_UI2: case VT_BOOL: return 2;
    case VT_I4: case VT_UI4: case VT_INT: case VT_UINT: case VT_R4: case VT_ERROR: case VT_HRESULT: return 4;
    case VT_R8: case VT_CY: case VT_DATE: case 20: case 21: case 37: case 38: return 8; // 37, 38: as wide as a pointer
    }
    return 0;
}
static u32 item_of(TypeInfoFile *i, const TypeDesc *t, Item *out, int depth);
static void item_free(Item *t) {
    for (u32 n = 0; t->record && n < t->record->count; ++n) item_free(&t->record->fields[n].item);
    free(t->record);
    t->record = NULL;
}
// A structure is copied as it is when nothing in it points anywhere.
// Otherwise its fields travel one by one.
static u32 record_of(TypeInfoFile *type, u32 size, u32 vars, Item *out, int depth) {
    if (!size || size > MAX_RECORD || vars > MAX_RECORD) return TL_NOT_IMPLEMENTED;
    Record *all = malloc(sizeof *all + vars * sizeof *all->fields);
    if (!all) return TL_NO_MEMORY;
    __builtin_memset(all, 0, sizeof *all + vars * sizeof *all->fields);
    *out = (Item){.kind = PLAIN, .bytes = (u16)size, .record = all};
    u32 hr = 0;
    int plain = 1;
    for (u32 n = 0; n < vars && !hr; ++n) {
        VarDesc *v;
        hr = ((u32 (*)(void *, u32, VarDesc **))type->vt[6])(type, n, &v);
        if (hr) break;
        Item *part = &all->fields[n].item;
        const TypeDesc *t = &v->type.type;
        u32 many = 1;
        for (int k = 0; t->vt == VT_CARRAY && k < 4; ++k) {
            for (u32 d = 0; d < t->array->dims && many <= MAX_RECORD; ++d) many *= t->array->bounds[d].count;
            t = &t->array->element;
        }
        hr = item_of(type, t, part, depth + 1);
        ++all->count;
        all->fields[n].at = v->offset;
        if (!hr && (part->pointer || (part->kind != PLAIN && t != &v->type.type))) hr = TL_NOT_IMPLEMENTED;
        if (part->kind != PLAIN) plain = 0;
        else part->bytes = many * part->bytes <= size ? (u16)(many * part->bytes) : 0;
        if (!hr && (!part->bytes || v->offset > size - part->bytes)) hr = TL_BAD_DATA;
        ((void (*)(void *, VarDesc *))type->vt[21])(type, v);
    }
    if (hr || plain) item_free(out);
    else out->kind = RECORD;
    return hr;
}
static u32 item_of(TypeInfoFile *i, const TypeDesc *t, Item *out, int depth) {
    *out = (Item){0};
    if (depth > 16) return TL_BAD_DATA;
    if (t->vt == VT_PTR) {
        u32 hr = item_of(i, t->type, out, depth + 1);
        if (hr) return hr;
        if (out->kind == OBJECT && out->pointer == 2) out->pointer = 0; // the object itself is this pointer
        else if (out->pointer) return TL_NOT_IMPLEMENTED;
        else out->pointer = 1;
        return 0;
    }
    if (t->vt == VT_SAFEARRAY) {
        Item element;
        u32 hr = item_of(i, t->type, &element, depth + 1);
        if (hr) return hr;
        u16 vt = t->type->vt;
        if (element.kind == OBJECT) vt = same(&element.iid, &id_dispatch) ? VT_DISPATCH : VT_UNKNOWN;
        else if (vt == VT_USERDEFINED) vt = element.kind == PLAIN && element.bytes == 4 ? VT_I4 : 0;
        const int refused = !vt || element.pointer == 1;
        item_free(&element);
        if (refused) return TL_NOT_IMPLEMENTED;
        *out = (Item){.kind = ARRAY, .bytes = 8, .element = vt};
        return 0;
    }
    if (t->vt != VT_USERDEFINED) {
        const u32 width = plain_width(t->vt);
        if (width) *out = (Item){.kind = PLAIN, .bytes = (u16)width, .real = t->vt == VT_R4 || t->vt == VT_R8 || t->vt == VT_DATE};
        else if (t->vt == VT_BSTR) *out = (Item){.kind = TEXT, .bytes = 8};
        else if (t->vt == VT_VARIANT) *out = (Item){.kind = VALUE, .bytes = sizeof(Variant)};
        else if (t->vt == VT_UNKNOWN || t->vt == VT_DISPATCH)
            *out = (Item){.kind = OBJECT, .bytes = 8, .iid = t->vt == VT_UNKNOWN ? id_unknown : id_dispatch};
        else return TL_NOT_IMPLEMENTED;
        return 0;
    }
    TypeInfoFile *type;
    u32 hr = type_info_reference(i, t->reference, &type);
    if (hr) return hr;
    TypeAttr *a = NULL;
    hr = ((u32 (*)(void *, TypeAttr **))type->vt[3])(type, &a);
    if (!hr) switch (a->kind) {
    case KIND_ENUM: *out = (Item){.kind = PLAIN, .bytes = 4}; break;
    case KIND_ALIAS: hr = item_of(type, &a->alias, out, depth + 1); break;
    case KIND_RECORD: hr = record_of(type, a->size, a->vars, out, depth); break;
    case KIND_INTERFACE: case KIND_DISPATCH: *out = (Item){.kind = OBJECT, .pointer = 2, .bytes = 8, .iid = a->guid}; break;
    case KIND_CLASS: *out = (Item){.kind = OBJECT, .pointer = 2, .bytes = 8, .iid = id_dispatch}; break;
    default: hr = TL_NOT_IMPLEMENTED;
    }
    if (a) ((void (*)(void *, TypeAttr *))type->vt[19])(type, a);
    type_info_release(type);
    return hr;
}
static u32 read_method(TypeInfoFile *i, const FuncDesc *d, Method *m) {
    if (d->count < 0 || d->count > MOST) return TL_NOT_IMPLEMENTED;
    m->items = malloc(((u32)d->count + 1) * sizeof *m->items);
    if (!m->items) return TL_NO_MEMORY;
    __builtin_memset(m->items, 0, ((u32)d->count + 1) * sizeof *m->items);
    m->count = (u32)d->count;
    for (int n = 0; n < d->count; ++n) {
        u32 hr = item_of(i, &d->params[n].type, &m->items[n], 0);
        if (hr) return hr;
        if (m->items[n].pointer == 2) return TL_BAD_DATA; // an interface by value
        u32 flags = d->params[n].flags & (P_IN | P_OUT);
        if (d->params[n].flags & P_RETVAL) flags |= P_OUT;
        m->items[n].flags = (uint8_t)(flags ? flags : P_IN);
        if (flags & P_OUT && !m->items[n].pointer) return TL_BAD_DATA;
    }
    if (d->result.type.vt == VT_VOID) return 0;
    u32 hr = item_of(i, &d->result.type, &m->result, 0);
    return hr ? hr : m->result.kind != PLAIN || m->result.pointer || m->result.real || m->result.bytes > 8 ? TL_NOT_IMPLEMENTED : 0;
}
static u32 read_methods(TypeInfoFile *table, Shape *s) {
    for (u32 n = 0; n < table->t.funcs; ++n) {
        FuncDesc *d;
        u32 hr = type_info_function(table, n, &d);
        if (hr) return hr;
        const u32 slot = (u16)d->offset / 8;
        if (slot >= FIRST && slot < SLOTS) {
            s->methods[slot].error = read_method(table, d, &s->methods[slot]);
            if (slot >= s->slots) s->slots = slot + 1;
        }
        type_info_free_function(table, d);
    }
    return 0;
}
static u32 read_interface(TypeInfoFile *i, Shape *s) { // with those that it extends
    u32 hr = 0;
    int depth = 0;
    for (;; ++depth) {
        const uint8_t *id = i->t.guid == TLB_NONE ? NULL : tlb_guid(&i->library->f, i->t.guid);
        s->dispatch = id && same(id, &id_dispatch);
        if (s->dispatch || (id && same(id, &id_unknown))) break;
        TypeInfoFile table = *i, *base = NULL;
        table.dispatch = 0; // the methods of the virtual table
        const int known = i->t.kind == KIND_INTERFACE || (i->t.kind == KIND_DISPATCH && i->t.flags & FLAG_DUAL);
        hr = depth > 16 || !known ? TL_BAD_KIND : read_methods(&table, s);
        if (!hr) hr = type_info_base(&table, &base);
        if (hr) break;
        if (depth) type_info_release(i);
        i = base;
    }
    if (depth) type_info_release(i);
    return hr;
}

// ---- Values in messages
typedef union { uint64_t bits; void *pointer; u16 *text; Variant value; } Cell;
static void put_bytes(ProxyStream *s, const void *from, u32 n) {
    uint8_t *p = wxe_stream_take(s, n);
    if (p) __builtin_memcpy(p, from, n);
}
static void get_bytes(ProxyStream *s, void *to, u32 n) {
    const uint8_t *p = wxe_stream_take(s, n);
    if (p) __builtin_memcpy(to, p, n);
}
static void put_object(ProxyStream *s, void *object, const TypeGuid *iid) {
    wxe_stream_put(s, object != NULL);
    if (!object) return;
    u32 hr = wxe_stream_put_object(s, object, iid);
    if (hr) s->error = hr;
}
static void *get_object(ProxyStream *s) {
    void *object = NULL;
    if (!wxe_stream_get(s)) return NULL;
    const uint8_t *p = wxe_stream_take(s, WXE_COM_REFERENCE);
    if (p) s->error = wxe_com_unpack(p, &object);
    return object;
}
static u32 element_width(u16 vt) {
    return vt == VT_VARIANT ? sizeof(Variant) : vt == VT_BSTR || vt == VT_DISPATCH || vt == VT_UNKNOWN ? 8 : plain_width(vt);
}
static uint64_t elements_of(u32 dims, const SafeBound *bounds) {
    uint64_t n = dims != 0;
    for (u32 i = 0; i < dims; ++i) {
        n *= bounds[i].count;
        if (n > WXE_RPC_MAX_BYTES) return UINT64_MAX;
    }
    return n;
}
static void put_array(ProxyStream *s, const SafeArray *a, u16 vt) {
    const u32 width = element_width(vt);
    wxe_stream_put(s, a ? a->dims : 0);
    if (!a) return;
    const uint64_t n = elements_of(a->dims, a->bounds);
    if (!width || a->width != width || n == UINT64_MAX) {
        s->error = TL_NO_MEMORY;
        return;
    }
    put_bytes(s, a->bounds, a->dims * sizeof *a->bounds);
    if (vt != VT_VARIANT && vt != VT_BSTR && vt != VT_DISPATCH && vt != VT_UNKNOWN) {
        if (n * width > s->size) s->error = TL_NO_MEMORY;
        else put_bytes(s, a->data, (u32)n * width);
        return;
    }
    for (uint64_t k = 0; k < n && !s->error; ++k) {
        void *at = (uint8_t *)a->data + k * width;
        if (vt == VT_VARIANT) wxe_dispatch_put_value(s, at);
        else if (vt == VT_BSTR) wxe_dispatch_put_text(s, *(u16 **)at);
        else put_object(s, *(void **)at, vt == VT_DISPATCH ? &id_dispatch : &id_unknown);
    }
}
static SafeArray *get_array(ProxyStream *s, u16 vt) {
    const u32 dims = wxe_stream_get(s), width = element_width(vt);
    if (!dims || s->error) return NULL;
    SafeBound bounds[16], reversed[16];
    if (dims > 16 || !width) {
        s->error = BAD_DATA;
        return NULL;
    }
    get_bytes(s, bounds, dims * sizeof *bounds);
    const uint64_t n = s->error ? 0 : elements_of(dims, bounds);
    // Every element takes at least a byte of the message.
    if (s->error || n > s->size - s->pos) {
        s->error = BAD_DATA;
        return NULL;
    }
    for (u32 i = 0; i < dims; ++i) reversed[i] = bounds[dims - 1 - i]; // they are kept from the last to the first
    SafeArray *a = SafeArrayCreate(vt, dims, reversed);
    if (!a) {
        s->error = TL_NO_MEMORY;
        return NULL;
    }
    if (vt != VT_VARIANT && vt != VT_BSTR && vt != VT_DISPATCH && vt != VT_UNKNOWN) {
        get_bytes(s, a->data, (u32)n * width);
        return a;
    }
    for (uint64_t k = 0; k < n && !s->error; ++k) {
        void *at = (uint8_t *)a->data + k * width;
        if (vt == VT_VARIANT) wxe_dispatch_get_value(s, at);
        else if (vt == VT_BSTR) *(u16 **)at = wxe_dispatch_get_text(s);
        else *(void **)at = get_object(s);
    }
    return a;
}
static void put_item(ProxyStream *s, const Item *t, const void *at) {
    switch (t->kind) {
    case PLAIN: put_bytes(s, at, t->bytes); break;
    case TEXT: wxe_dispatch_put_text(s, *(u16 *const *)at); break;
    case VALUE: wxe_dispatch_put_value(s, (Variant *)(uintptr_t)at); break;
    case OBJECT: put_object(s, *(void *const *)at, &t->iid); break;
    case ARRAY: put_array(s, *(SafeArray *const *)at, t->element); break;
    case RECORD:
        for (u32 n = 0; n < t->record->count; ++n)
            put_item(s, &t->record->fields[n].item, (const uint8_t *)at + t->record->fields[n].at);
        break;
    }
}
static void get_item(ProxyStream *s, const Item *t, void *at) { // into empty memory
    switch (t->kind) {
    case PLAIN: get_bytes(s, at, t->bytes); break;
    case TEXT: *(u16 **)at = wxe_dispatch_get_text(s); break;
    case VALUE: wxe_dispatch_get_value(s, at); break;
    case OBJECT: *(void **)at = get_object(s); break;
    case ARRAY: *(SafeArray **)at = get_array(s, t->element); break;
    case RECORD:
        for (u32 n = 0; n < t->record->count; ++n)
            get_item(s, &t->record->fields[n].item, (uint8_t *)at + t->record->fields[n].at);
        break;
    }
}
static void drop_item(const Item *t, void *at) {
    if (t->kind == RECORD) {
        for (u32 n = 0; n < t->record->count; ++n)
            drop_item(&t->record->fields[n].item, (uint8_t *)at + t->record->fields[n].at);
        return;
    }
    void *p = t->kind == PLAIN || t->kind == VALUE ? NULL : *(void **)at;
    if (t->kind == VALUE) VariantClear(at);
    else if (t->kind == TEXT) SysFreeString(p);
    else if (t->kind == ARRAY && p) SafeArrayDestroy(p);
    else if (t->kind == OBJECT && p) ((u32 (*)(void *))(*(void ***)p)[2])(p);
    if (t->kind != PLAIN) __builtin_memset(at, 0, t->bytes);
}
// What the caller passes in one word: the value, or the address of a wide one.
static int in_word(const Item *t) {
    return t->kind != VALUE && (t->bytes == 1 || t->bytes == 2 || t->bytes == 4 || t->bytes == 8);
}

// ---- The proxy
uint64_t wxe_typelib_call(uint64_t *args, u32 slot, const uint64_t *reals) { // proxy64.asm
    SystemProxy *p = *(SystemProxy **)args;
    const Shape *s = ((const Shape *const *)p->vt)[-1];
    const Method *m = &s->methods[slot];
    u32 hr = slot < s->slots ? m->error : TL_BAD_DATA;
    void *channel = hr ? NULL : wxe_proxy_channel(p);
    if (!hr && !channel) hr = GONE;
    if (hr) {
        wxe_com_call_failed(p->iid, slot, hr);
        return hr;
    }
    uint64_t result = 0;
    RPC_MESSAGE message;
    ProxyStream out = wxe_proxy_begin(), in;
    for (u32 n = 0; n < m->count; ++n) {
        const Item *t = &m->items[n];
        uint64_t word = args[n + 1];
        if (n < 3 && t->real && !t->pointer) word = reals[n + 1];
        const void *at = t->pointer || !in_word(t) ? (const void *)(uintptr_t)word : &word;
        if (t->pointer) wxe_stream_put(&out, at != NULL);
        if (at && t->flags & P_IN) put_item(&out, t, at);
        else if (!at && !t->pointer) out.error = TL_BAD_POINTER;
    }
    hr = wxe_proxy_transact(channel, p->iid, slot, &out, &message, &in);
    if (!hr) {
        get_bytes(&in, &result, 8);
        for (u32 n = 0; n < m->count && !in.error; ++n) {
            const Item *t = &m->items[n];
            void *at = (void *)(uintptr_t)args[n + 1];
            if (!(t->flags & P_OUT) || !at) continue;
            uint64_t fresh[MAX_RECORD / 8];
            __builtin_memset(fresh, 0, t->bytes);
            get_item(&in, t, fresh);
            if (in.error) {
                drop_item(t, fresh);
                break;
            }
            if (t->flags & P_IN) drop_item(t, at);
            __builtin_memcpy(at, fresh, t->bytes);
        }
        hr = in.error;
        wxe_proxy_end(channel, &message);
    } else {
        for (u32 n = 0; n < m->count; ++n) // nothing that the caller would have to free
            if (m->items[n].flags == P_OUT && args[n + 1])
                __builtin_memset((void *)(uintptr_t)args[n + 1], 0, m->items[n].bytes);
    }
    wxe_proxy_channel_done(channel);
    if (hr || (m->result.kind && (u32)result >> 31)) wxe_com_call_failed(p->iid, slot, hr ? hr : (u32)result);
    return hr ? hr : result;
}

// ---- The other side
static u32 serve(void *server, void *channel, void *message, const void *iid) {
    RPC_MESSAGE *m = message;
    const SystemInterface *face = wxe_typelib_interface(iid);
    if (!face) return TL_NO_INTERFACE;
    const Shape *s = (const Shape *)((const uint8_t *)face - offsetof(Shape, face));
    const u32 slot = m->ProcNum & 0x7fff;
    if (s->dispatch && slot < DISPATCH_END) return wxe_dispatch_serve(server, channel, message, iid);
    if (m->DataRepresentation != 0x10 || slot < FIRST || slot >= s->slots || !s->methods[slot].items) return BAD_DATA;
    const Method *f = &s->methods[slot];
    if (f->error) return f->error;
    ProxyStream in = {m->Buffer, 0, m->BufferLength, 0}, out = wxe_proxy_begin();
    uint64_t words[MOST + 1] = {(uintptr_t)server};
    u32 bytes = 0, at[MOST + 1];
    for (u32 n = 0; n < f->count; ++n) {
        at[n] = bytes;
        bytes += (f->items[n].bytes + 15u) & ~15u;
    }
    uint8_t *cells = wxe_rpc_alloc(bytes + 16);
    if (!cells) out.error = TL_NO_MEMORY;
    else __builtin_memset(cells, 0, bytes + 16);
    u32 ready = 0;
    for (; ready < f->count && cells && !in.error; ++ready) {
        const Item *t = &f->items[ready];
        void *cell = cells + at[ready];
        const u32 given = t->pointer ? wxe_stream_get(&in) : 1;
        if (given && t->flags & P_IN) get_item(&in, t, cell);
        words[ready + 1] = !given ? 0 : t->pointer || !in_word(t) ? (uintptr_t)cell : *(uint64_t *)cell;
    }
    if (!in.error && !out.error) {
        void **vt = *(void ***)server;
        ((u32 (*)(void *))vt[1])(server);
        uint64_t result = wxe_ndr_invoke(vt[slot], words, f->count + 1);
        ((u32 (*)(void *))vt[2])(server);
        if (!f->result.kind) result = 0;
        else if (f->result.bytes < 8) result &= (1ull << f->result.bytes * 8) - 1;
        put_bytes(&out, &result, 8);
        for (u32 n = 0; n < f->count; ++n)
            if (f->items[n].flags & P_OUT && words[n + 1]) put_item(&out, &f->items[n], cells + at[n]);
    }
    for (u32 n = 0; n < ready; ++n) drop_item(&f->items[n], cells + at[n]);
    wxe_rpc_free(cells);
    return wxe_proxy_answer(channel, m, iid, &in, &out);
}

// ---- Descriptions
static void shape_free(Shape *s) {
    for (u32 i = 0; i < SLOTS; ++i) {
        for (u32 n = 0; s->methods[i].items && n < s->methods[i].count; ++n) item_free(&s->methods[i].items[n]);
        free(s->methods[i].items);
    }
    free(s);
}
static const Shape *shape_find(const void *iid) { // with the lock held
    const Shape *s = shapes;
    while (s && !same(s->face.iid, iid)) s = s->next;
    return s;
}
const SystemInterface *wxe_typelib_interface(const void *iid) {
    lock();
    const Shape *known = shape_find(iid);
    unlock();
    if (known) return &known->face;
    TypeInfoFile *info;
    TypeGuid id;
    __builtin_memcpy(&id, iid, 16);
    u32 hr = type_info_of_interface(&id, &info);
    if (hr) return NULL;
    Shape *s = malloc(sizeof *s);
    if (s) {
        __builtin_memset(s, 0, sizeof *s);
        hr = read_interface(info, s);
    }
    type_info_release(info);
    if (!s || hr) {
        if (s) shape_free(s);
        return NULL;
    }
    if (s->dispatch && s->slots < DISPATCH_END) s->slots = DISPATCH_END;
    __builtin_memcpy((void *)s->face.iid, iid, 16);
    s->face.methods = s->table.vt;
    s->face.serve = serve;
    s->table.shape = s;
    s->table.vt[0] = wxe_proxy_query;
    s->table.vt[1] = wxe_proxy_add;
    s->table.vt[2] = wxe_proxy_release;
    for (u32 i = FIRST; i < SLOTS; ++i) {
        s->table.vt[i] = wxe_typelib_thunks + 16 * (i - FIRST);
        if (s->dispatch && i < DISPATCH_END) s->table.vt[i] = wxe_dispatch_interface.methods[i];
    }
    lock();
    known = shape_find(iid);
    if (!known) {
        s->next = shapes;
        shapes = s;
    }
    unlock();
    if (known) shape_free(s);
    return known ? &known->face : &s->face;
}
