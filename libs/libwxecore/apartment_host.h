// SPDX-License-Identifier: MIT
// Objects that live in another apartment of this process. A class whose
// threading model does not fit the caller is created where it belongs, and the
// caller gets a proxy. Objects that any thread may call come back themselves.
#pragma once
uint32_t wxe_main_apartment(void);
uint32_t API CoInitializeEx(void *, uint32_t);
uint32_t API CoIncrementMTAUsage(void **);
int API GetMessageW(void *, uintptr_t, u32, u32);
intptr_t API DispatchMessageW(const void *);

// ---- A result on its way between two apartments
typedef struct {
    const Guid *class, *iid;
    Object *object; // NULL to create a class object
    int create;     // the object is a factory and makes the result
    uint8_t packed[WXE_COM_REFERENCE];
} Passage;
static u32 API passage_run(void *data) {
    Passage *p = data;
    u32 apartment, owner, hr = caller(&apartment, &owner);
    if (hr) return hr;
    void *made = NULL;
    if (!p->object) hr = inproc_class(p->class, p->iid, &made, apartment);
    else if (p->create) hr = p->object->vt->create(p->object, NULL, p->iid, &made);
    else hr = p->object->vt->query(p->object, p->iid, &made);
    if (!(hr >> 31) && !made) hr = NO_IID;
    if (hr >> 31) return hr;
    u32 passed = pack(made, p->iid, 0, p->packed);
    ((Object *)made)->vt->release(made);
    return passed ? passed : hr;
}
// `gone` tells that the apartment has ended, see context_run().
static u32 passage(Passage *p, u32 apartment, const u32 *gone, void **out) {
    u32 hr = context_run(apartment, gone, passage_run, p);
    if (hr >> 31) return hr;
    u32 taken = wxe_com_unpack(p->packed, out);
    return taken ? taken : hr;
}

// ---- Apartments that COM keeps for classes nobody else can hold
static u32 host_state, host_apartment; // 0 none, 1 being started, 2 ready
static u32 API host_thread(void *unused) {
    (void)unused;
    uintptr_t message[8];
    const int ready = !CoInitializeEx(NULL, 2);
    host_apartment = ready ? GetCurrentThreadId() : 0;
    __atomic_store_n(&host_state, ready ? 2 : 0, __ATOMIC_RELEASE);
    while (ready && GetMessageW(message, 0, 0, 0) > 0) DispatchMessageW(message);
    return 0;
}
static u32 host_open(u32 *apartment) {
    enter();
    const int start = !host_state;
    if (start) host_state = 1;
    leave();
    if (start) {
        uintptr_t thread = CreateThread(NULL, 0, host_thread, NULL, 0, NULL);
        if (thread) CloseHandle(thread);
        else __atomic_store_n(&host_state, 0, __ATOMIC_RELEASE);
    }
    while (__atomic_load_n(&host_state, __ATOMIC_ACQUIRE) == 1) Sleep(1);
    *apartment = host_apartment;
    return __atomic_load_n(&host_state, __ATOMIC_ACQUIRE) == 2 ? 0 : NO_MEMORY;
}
static u32 multithreaded_open(void) {
    static u32 open;
    if (__atomic_load_n(&open, __ATOMIC_ACQUIRE)) return 0;
    void *cookie; // held until the process ends
    u32 hr = CoIncrementMTAUsage(&cookie);
    if (!hr) __atomic_store_n(&open, 1, __ATOMIC_RELEASE);
    return hr;
}

static u32 inproc_elsewhere(const Guid *class, const Guid *iid, void **out, ClassModel model) {
    u32 apartment = 0, hr;
    if (model == MODEL_FREE) hr = multithreaded_open();
    else if (model == MODEL_MAIN && (apartment = wxe_main_apartment())) hr = 0;
    else hr = host_open(&apartment); // without a main apartment, this one is it
    Passage p = {.class = class, .iid = iid};
    return hr ? hr : passage(&p, apartment, NULL, out);
}
// A factory of this process that lives in another apartment
static u32 create_elsewhere(u32 object, const Guid *iid, void **out) {
    enter();
    Export *e = export_pin(object);
    leave();
    if (!e) return GONE;
    Passage p = {.object = e->iface, .create = 1, .iid = iid};
    u32 hr = passage(&p, e->apartment, &e->dead, out);
    export_unpin(e);
    return hr;
}
