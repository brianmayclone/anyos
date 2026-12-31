// SPDX-License-Identifier: MIT
// Interface pointers in streams. For another apartment a stream contains an
// opaque key, never a guest address. For another process it contains the header
// of an OBJREF and the reference of remote.h. The table owns one reference until consumption or
// explicit release. Do not call a COM method under the table lock.
uint32_t API CoCreateGuid(void *);
uint32_t API CreateStreamOnHGlobal(void *, int, ClassStream **);
struct MarshalEntry {
    Guid key;
    Object *value;
    unsigned apartment, owner, strong, readers;
    int revoked, agile, stale;
    Guid iid;
};
// The .NET runtime keeps an entry for each object that threads share.
enum { MARSHAL_ENTRIES = 4096 };
static struct MarshalEntry marshal_entries[MARSHAL_ENTRIES];
static unsigned marshal_stale; // released from another apartment

static void marshal_drop(struct MarshalEntry *entry);
uint32_t wxe_com_pack(Object *, const Guid *, uint8_t *);
uint32_t wxe_com_pack_table(Object *, const Guid *, uint8_t *);
uint32_t wxe_com_unpack(const uint8_t *, void **);
uint32_t wxe_com_forget(const uint8_t *);
typedef struct {
    uint32_t signature, flags; // "MEOW", OBJREF_STANDARD
    Guid iid;
    uint8_t reference[140];
} ObjectReference;
_Static_assert(sizeof(ObjectReference) == 164, "see CoGetMarshalSizeMax");
#define REFERENCE_SIGNATURE 0x574f454du
#ifdef _M_IX86
#include "sta_proxy.h"
#else
// The object is exported in its own apartment. The caller gets a proxy.
typedef struct { const Guid *key, *iid; uint32_t hr; uint8_t packed[140]; } MarshalExport;
static Object *marshal_take(const Guid *key, int revoke, struct MarshalEntry **lease);
static uint32_t API marshal_export(void *argument) {
    MarshalExport *e = argument;
    struct MarshalEntry *lease;
    Object *obj = marshal_take(e->key, 0, &lease);
    if (!obj) return e->hr = 0x800401fdu; // CO_E_OBJNOTCONNECTED
    e->hr = wxe_com_pack(obj, e->iid, e->packed);
    marshal_drop(lease);
    return e->hr;
}
static uint32_t sta_unmarshal(const Guid *key, const Guid *iid, void **out) {
    *out = NULL;
    unsigned apartment = 0, found = 0;
    enter();
    for (unsigned i = 0; i < MARSHAL_ENTRIES && !found; ++i)
        if (marshal_entries[i].value && !marshal_entries[i].revoked && equal_id(&marshal_entries[i].key, key)) {
            apartment = marshal_entries[i].apartment;
            found = 1;
        }
    leave();
    if (!found) return 0x800401fdu;
    MarshalExport e = {.key = key, .iid = iid};
    // An apartment that ends revokes its entries and refuses the call.
    uint32_t hr = context_run(apartment, NULL, marshal_export, &e);
    if (!hr) hr = wxe_com_unpack(e.packed, out);
    if (hr) com_log("interface", iid, "did not reach another apartment:", hr);
    return hr;
}
static void sta_disconnect(unsigned apartment) { (void)apartment; }
#endif

// Releases the revoked entries of an apartment on its own thread.
static int marshal_collect(unsigned apartment) {
    for (int handled = 0;; handled = 1) {
        Object *pending[32];
        unsigned count = 0;
        enter();
        for (unsigned i = 0; i < MARSHAL_ENTRIES && count < 32; ++i) {
            struct MarshalEntry *entry = &marshal_entries[i];
            if (!entry->value || !entry->revoked || entry->readers || entry->apartment != apartment) continue;
            pending[count++] = entry->value;
            entry->value = NULL;
        }
        leave();
        for (unsigned i = 0; i < count; ++i)
            pending[i]->vt->release(pending[i]);
        if (!count) return handled;
    }
}
static int marshal_pump(void) {
    if (!__atomic_load_n(&marshal_stale, __ATOMIC_ACQUIRE)) return 0;
    unsigned apartment = GetCurrentThreadId(), mine = 0;
    enter();
    for (unsigned i = 0; i < MARSHAL_ENTRIES; ++i)
        mine += marshal_entries[i].value && marshal_entries[i].stale && marshal_entries[i].apartment == apartment;
    marshal_stale -= mine;
    for (unsigned i = 0; mine && i < MARSHAL_ENTRIES; ++i)
        if (marshal_entries[i].apartment == apartment) marshal_entries[i].stale = 0;
    leave();
    return mine && marshal_collect(apartment);
}
static void marshal_leave(unsigned apartment) {
    enter();
    for (unsigned i = 0; i < MARSHAL_ENTRIES; ++i) {
        struct MarshalEntry *entry = &marshal_entries[i];
        if (!entry->value || entry->apartment != apartment) continue;
        marshal_stale -= entry->stale;
        entry->stale = 0;
        entry->revoked = 1;
    }
    leave();
    // No new proxy can claim a stream after the revocation above.
    sta_disconnect(apartment);
    marshal_collect(apartment);
}

static Object *marshal_take(const Guid *key, int revoke, struct MarshalEntry **lease) {
    Object *obj = NULL;
    unsigned apartment, owner;
    if (caller(&apartment, &owner))
        return NULL;
    enter();
    for (unsigned i = 0; i < MARSHAL_ENTRIES; ++i) {
        struct MarshalEntry *entry = &marshal_entries[i];
        if (!entry->value || entry->revoked || !equal_id(&entry->key, key))
            continue;
        // Direct interface calls are only valid inside the originating
        // apartment. All MTA threads share apartment zero. Agile objects
        // may be called from everywhere.
        if (entry->owner != owner || (entry->apartment != apartment && !entry->agile))
            break;
        obj = entry->value;
        ++entry->readers;
        entry->revoked = revoke || !entry->strong;
        *lease = entry;
        break;
    }
    leave();
    return obj;
}

static void marshal_drop(struct MarshalEntry *entry) {
    Object *obj = NULL;
    enter();
    if (!--entry->readers && entry->revoked) {
        obj = entry->value;
        entry->value = NULL;
    }
    leave();
    if (obj)
        obj->vt->release(obj);
}

static uint32_t marshal_revoke(const Guid *key) {
    struct MarshalEntry *lease;
    if (!marshal_take(key, 1, &lease)) {
        // The last reference has to go in the apartment of the object.
        unsigned found = 0, shared = 0, stale = 0;
        enter();
        for (unsigned i = 0; i < MARSHAL_ENTRIES && !found; ++i) {
            struct MarshalEntry *entry = &marshal_entries[i];
            if (!entry->value || entry->revoked || !equal_id(&entry->key, key)) continue;
            entry->revoked = found = 1;
            shared = !entry->apartment;
            if (!shared) entry->stale = 1, ++marshal_stale, stale = entry->apartment;
        }
        leave();
        if (stale) news_tell(stale);
        // Objects of the multithreaded apartment go on any thread.
        if (shared) marshal_collect(0);
        return found ? 0 : 0x800401fdu;
    }
    marshal_drop(lease);
    return 0;
}

// MSHCTX_LOCAL, _NOSHAREDMEM and _DIFFERENTMACHINE: the receiver can be another
// process of this computer. MSHLFLAGS_TABLEWEAK is not supported.
static uint32_t reference_write(ClassStream *stream, const Guid *iid, Object *obj, unsigned flags) {
    if (flags > 1) return NOT_IMPL;
    ObjectReference r = {REFERENCE_SIGNATURE, 1, *iid, {0}};
    uint32_t written = 0;
    uint32_t hr = flags ? wxe_com_pack_table(obj, iid, r.reference) : wxe_com_pack(obj, iid, r.reference);
    if (hr) return hr;
    hr = stream->vt->write(stream, &r, sizeof r, &written);
    if (!hr && written != sizeof r) hr = 0x80030070u; // STG_E_MEDIUMFULL
    if (hr >> 31) wxe_com_forget(r.reference);
    return hr >> 31 ? hr : 0;
}
// The key of this process, or the rest of a reference that starts like one.
static uint32_t reference_read(ClassStream *stream, Guid *key, ObjectReference *r, int *remote) {
    *remote = 0;
    uint32_t hr = ReadClassStm(stream, key), got = 0;
    if (hr) return hr;
    __builtin_memcpy(r, key, sizeof *key);
    if (r->signature != REFERENCE_SIGNATURE || r->flags != 1) return 0;
    const uint32_t rest = sizeof *r - sizeof *key;
    hr = stream->vt->read(stream, (uint8_t *)r + sizeof *key, rest, &got);
    if (hr >> 31) return hr;
    *remote = 1;
    return got == rest ? 0 : 0x8003001eu; // STG_E_READFAULT
}

// Enters an interface into the table under a new key.
static uint32_t marshal_put(const Guid *iid, Object *obj, unsigned flags, Guid *key) {
    unsigned apartment, owner;
    uint32_t hr = caller(&apartment, &owner);
    if (hr)
        return hr;
    hr = CoCreateGuid(key);
    if (hr)
        return hr;
    void *value = NULL;
    hr = obj->vt->query(obj, iid, &value);
    if (hr || !value)
        return hr ? hr : 0x80004002u;
    const int agile = is_agile(obj);
    // QueryInterface can re-enter COM and tear down the calling apartment.
    unsigned current, principal_id;
    hr = caller(&current, &principal_id);
    if (hr || current != apartment || principal_id != owner) {
        Object *held = value;
        held->vt->release(held);
        return hr ? hr : WRONG_THREAD;
    }
    enter();
    unsigned i = 0;
    while (i < MARSHAL_ENTRIES && marshal_entries[i].value)
        ++i;
    if (i < MARSHAL_ENTRIES)
        marshal_entries[i] = (struct MarshalEntry){*key, value, apartment, owner, flags, 0, 0, agile, 0, *iid};
    leave();
    if (i == MARSHAL_ENTRIES) {
        Object *held = value;
        held->vt->release(held);
        return 0x8007000eu;
    }
    return 0;
}
static uint32_t marshal_get(const Guid *key, const Guid *iid, void **out) {
    struct MarshalEntry *lease;
    Object *obj = marshal_take(key, 0, &lease);
    if (!obj)
        return sta_unmarshal(key, iid, out);
    uint32_t hr = obj->vt->query(obj, iid, out);
    marshal_drop(lease);
    return hr;
}
static uint32_t marshal_write(ClassStream *stream, const Guid *iid, Object *obj,
                              unsigned context, void *reserved, unsigned flags, Guid *key) {
    if (!stream || !iid || !obj || reserved)
        return INVALID_ARG;
    if (context != 3 || flags > 1)
        return NOT_IMPL;
    uint32_t hr = marshal_put(iid, obj, flags, key);
    if (hr)
        return hr;
    hr = WriteClassStm(stream, key);
    if (hr)
        marshal_revoke(key);
    return hr;
}

uint32_t WIN(CoMarshalInterface, 24)
CoMarshalInterface(ClassStream *stream, const Guid *iid, Object *obj,
                   unsigned context, void *reserved, unsigned flags) {
    Guid key;
    if (!stream || !iid || !obj || (reserved && context != 2)) return INVALID_ARG;
    flags &= ~4u; // MSHLFLAGS_NOPING: a client's end is noticed without pings
    if (context < 3) return reference_write(stream, iid, obj, flags);
    if (context == 4) context = 3; // another context of this apartment
    return marshal_write(stream, iid, obj, context, reserved, flags, &key);
}

uint32_t WIN(CoUnmarshalInterface, 12)
CoUnmarshalInterface(ClassStream *stream, const Guid *iid, void **out) {
    if (!out)
        return BAD_PTR;
    *out = NULL;
    if (!stream || !iid)
        return INVALID_ARG;
    Guid key;
    ObjectReference reference;
    int remote;
    uint32_t hr = reference_read(stream, &key, &reference, &remote);
    if (hr)
        return hr;
    if (remote) {
        Object *made;
        hr = wxe_com_unpack(reference.reference, (void **)&made);
        if (hr || equal_id(iid, &reference.iid)) {
            *out = made;
            return hr;
        }
        hr = made->vt->query(made, iid, out);
        made->vt->release(made);
        return hr;
    }
    return marshal_get(&key, iid, out);
}

uint32_t WIN(CoReleaseMarshalData, 4) CoReleaseMarshalData(ClassStream *stream) {
    Guid key;
    ObjectReference reference;
    int remote;
    if (!stream) return INVALID_ARG;
    uint32_t hr = reference_read(stream, &key, &reference, &remote);
    if (hr) return hr;
    return remote ? wxe_com_forget(reference.reference) : marshal_revoke(&key);
}

uint32_t WIN(CoMarshalInterThreadInterfaceInStream, 12)
CoMarshalInterThreadInterfaceInStream(const Guid *iid, Object *obj, ClassStream **out) {
    if (!out)
        return BAD_PTR;
    *out = NULL;
    ClassStream *stream;
    uint32_t hr = CreateStreamOnHGlobal(NULL, 1, &stream);
    if (hr)
        return hr;
    Guid key;
    hr = marshal_write(stream, iid, obj, 3, NULL, 0, &key);
    if (!hr) {
        hr = stream->vt->seek(stream, 0, 0, NULL);
        if (hr)
            marshal_revoke(&key);
    }
    if (hr)
        ((Object *)stream)->vt->release((Object *)stream);
    else
        *out = stream;
    return hr;
}

uint32_t WIN(CoGetInterfaceAndReleaseStream, 12)
CoGetInterfaceAndReleaseStream(ClassStream *stream, const Guid *iid, void **out) {
    uint32_t hr = CoUnmarshalInterface(stream, iid, out);
    if (stream)
        ((Object *)stream)->vt->release((Object *)stream);
    return hr;
}
