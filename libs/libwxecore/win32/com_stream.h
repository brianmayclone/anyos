// SPDX-License-Identifier: MIT
// Process-local stream transfers. A stream contains an opaque key,
// never a guest address. The table owns one reference until consumption or
// explicit release. Do not call a COM method under the table lock.
uint32_t API CoCreateGuid(void *);
uint32_t API CreateStreamOnHGlobal(void *, int, ClassStream **);
struct MarshalEntry {
    Guid key;
    Object *value;
    unsigned apartment, owner, strong, readers;
    int revoked, agile;
    Guid iid;
};
static struct MarshalEntry marshal_entries[256];

static void marshal_drop(struct MarshalEntry *entry);
#ifdef _M_IX86
#include "sta_proxy.h"
#else
// PE32+ has no proxies between the apartments of one process yet.
static uint32_t sta_unmarshal(const Guid *key, const Guid *iid, void **out) {
    (void)iid;
    *out = NULL;
    unsigned found = 0;
    enter();
    for (unsigned i = 0; i < 256; ++i)
        if (marshal_entries[i].value && !marshal_entries[i].revoked && equal_id(&marshal_entries[i].key, key)) found = 1;
    leave();
    return found ? WRONG_THREAD : 0x800401fdu; // CO_E_OBJNOTCONNECTED
}
static void sta_disconnect(unsigned apartment) { (void)apartment; }
#endif

static void marshal_leave(unsigned apartment) {
    Object *pending[256];
    unsigned count = 0;
    enter();
    for (unsigned i = 0; i < 256; ++i) {
        struct MarshalEntry *entry = &marshal_entries[i];
        if (!entry->value || entry->apartment != apartment)
            continue;
        entry->revoked = 1;
        if (!entry->readers) {
            pending[count++] = entry->value;
            entry->value = NULL;
        }
    }
    leave();
    // No new proxy can claim a stream after the revocation above.
    sta_disconnect(apartment);
    for (unsigned i = 0; i < count; ++i)
        pending[i]->vt->release(pending[i]);
}

static Object *marshal_take(const Guid *key, int revoke, struct MarshalEntry **lease) {
    Object *obj = NULL;
    unsigned apartment, owner;
    if (caller(&apartment, &owner))
        return NULL;
    enter();
    for (unsigned i = 0; i < 256; ++i) {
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
    if (!marshal_take(key, 1, &lease))
        return 0x800401fdu;
    marshal_drop(lease);
    return 0;
}

static uint32_t marshal_write(ClassStream *stream, const Guid *iid, Object *obj,
                              unsigned context, void *reserved, unsigned flags, Guid *key) {
    if (!stream || !iid || !obj || reserved)
        return INVALID_ARG;
    if (context != 3 || flags > 1)
        return NOT_IMPL;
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
    static const Guid agile_iid = {{0x94, 0x2b, 0xea, 0x94, 0xcc, 0xe9, 0xe0, 0x49, 0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}};
    void *marker = NULL;
    int agile = !obj->vt->query(obj, &agile_iid, &marker) && marker;
    if (agile) ((Object *)marker)->vt->release(marker);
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
    while (i < 256 && marshal_entries[i].value)
        ++i;
    if (i < 256)
        marshal_entries[i] = (struct MarshalEntry){*key, value, apartment, owner, flags, 0, 0, agile, *iid};
    leave();
    if (i == 256) {
        Object *held = value;
        held->vt->release(held);
        return 0x8007000eu;
    }
    hr = WriteClassStm(stream, key);
    if (hr)
        marshal_revoke(key);
    return hr;
}

uint32_t WIN(CoMarshalInterface, 24)
CoMarshalInterface(ClassStream *stream, const Guid *iid, Object *obj,
                   unsigned context, void *reserved, unsigned flags) {
    Guid key;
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
    uint32_t hr = ReadClassStm(stream, &key);
    if (hr)
        return hr;
    struct MarshalEntry *lease;
    Object *obj = marshal_take(&key, 0, &lease);
    if (!obj)
        return sta_unmarshal(&key, iid, out);
    hr = obj->vt->query(obj, iid, out);
    marshal_drop(lease);
    return hr;
}

uint32_t WIN(CoReleaseMarshalData, 4) CoReleaseMarshalData(ClassStream *stream) {
    Guid key;
    uint32_t hr = ReadClassStm(stream, &key);
    return hr ? hr : marshal_revoke(&key);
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
