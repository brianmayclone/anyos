// SPDX-License-Identifier: MIT
// IComThreadingInfo of the current context. Programs ask it for the kind of
// thread they run on, mostly through the token of CoGetContextToken.
// Included by com.c.
#pragma once
uint32_t API CoCreateGuid(void *);
static uint32_t API threading_query(void *f, const Guid *iid, void **out) { return context_query(context_of(f), iid, out); }
static uint32_t API threading_add(void *f) { return context_add(context_of(f)); }
static uint32_t API threading_release(void *f) { return context_release(context_of(f)); }
static uint32_t API threading_apartment(void *f, int *type) { // APTTYPE
    int qualifier;
    (void)f;
    return type ? CoGetApartmentType(type, &qualifier) : INVALID_ARG;
}
static uint32_t API threading_thread(void *f, int *type) {
    int apartment, qualifier;
    (void)f;
    if (!type) return INVALID_ARG;
    uint32_t hr = CoGetApartmentType(&apartment, &qualifier);
    // THDTYPE_PROCESSMESSAGES for a thread with an apartment of its own
    if (!hr) *type = apartment != 1 && apartment != 2;
    return hr;
}
// A thread is its own logical thread. Nobody can give it another identity.
static uint32_t API threading_logical(void *f, Guid *out) {
    static Guid process;
    static uint32_t ready;
    (void)f;
    if (!out) return INVALID_ARG;
    if (!__atomic_load_n(&ready, __ATOMIC_ACQUIRE)) {
        Guid fresh;
        uint32_t hr = CoCreateGuid(&fresh);
        if (hr) return hr;
        enter();
        if (!ready) process = fresh;
        __atomic_store_n(&ready, 1, __ATOMIC_RELEASE);
        leave();
    }
    *out = process;
    for (uint32_t i = 0, id = GetCurrentThreadId(); i < 4; ++i, id >>= 8) out->bytes[i] ^= (uint8_t)id;
    return 0;
}
static uint32_t API threading_set_logical(void *f, const Guid *id) { return (void)f, id ? NOT_IMPL : INVALID_ARG; }
static const void *const threading_methods[] = {
    threading_query, threading_add, threading_release, threading_apartment, threading_thread, threading_logical,
    threading_set_logical
};
