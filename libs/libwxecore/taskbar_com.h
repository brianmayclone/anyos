// SPDX-License-Identifier: MIT
// Per-process shell taskbar activation. Only the icon pixels cross into the
// native Dock. Thumbnail bars and document tabs need additional shell APIs.
#pragma once
static const Guid taskbar_class = {{0x44,0xf3,0xfd,0x56,0x6d,0xfd,0xd0,0x11,0x95,0x8a,0,0x60,0x97,0xc9,0xa0,0x90}};
static const Guid taskbar_list = {{0x42,0xf3,0xfd,0x56,0x6d,0xfd,0xd0,0x11,0x95,0x8a,0,0x60,0x97,0xc9,0xa0,0x90}};
static const Guid taskbar_list2 = {{0x95,0x49,0x2d,0x60,0x3a,0xb1,0x9b,0x42,0xa6,0x6e,0x19,0x35,0xe4,0x4f,0x43,0x17}};
static const Guid taskbar_list3 = {{0x91,0xfb,0x1a,0xea,0x28,0x9e,0x86,0x4b,0x90,0xe9,0x9e,0x9f,0x8a,0x5e,0xef,0xaf}};
static const Guid taskbar_list4 = {{0x98,0xc7,0x3d,0xc4,0xd1,0x95,0xea,0x4b,0x90,0x30,0xbb,0x99,0xe2,0x98,0x3a,0x1a}};
static const void *const task_factory[5], *const task_methods[22];
typedef struct {
    const void *const *vt;
    uint32_t refs;
} Taskbar;

static uint32_t API task_add(Taskbar *self) {
    return __atomic_add_fetch(&self->refs, 1, __ATOMIC_RELAXED);
}
static uint32_t API task_release(Taskbar *self) {
    uint32_t refs = __atomic_sub_fetch(&self->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) free(self);
    return refs;
}
static uint32_t API task_query(Taskbar *self, const Guid *iid, void **out) {
    static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}};
    static const Guid factory = {{1, [8] = 0xc0, [15] = 0x46}};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    int match = self->vt == task_factory ? equal_id(iid, &factory)
        : equal_id(iid, &taskbar_list) || equal_id(iid, &taskbar_list2) || equal_id(iid, &taskbar_list3) ||
          equal_id(iid, &taskbar_list4);
    if (!match && !equal_id(iid, &unknown)) return 0x80004002u;
    task_add(self);
    *out = self;
    return 0;
}
static uint32_t task_make(const void *const *vt, const Guid *iid, void **out) {
    Taskbar *self = malloc(sizeof *self);
    if (!self) return 0x8007000eu;
    *self = (Taskbar){vt, 1};
    uint32_t hr = task_query(self, iid, out);
    task_release(self);
    return hr;
}
static uint32_t API task_create(Taskbar *self, void *outer, const Guid *iid, void **out) {
    (void)self;
    if (!out) return BAD_PTR;
    *out = NULL;
    if (outer) return 0x80040110u;
    return task_make(task_methods, iid, out);
}
static uint32_t API task_lock(Taskbar *self, int lock) {
    (void)self; (void)lock;
    return 0; // resident in-process shell
}
static uint32_t API task_init(Taskbar *self) {
    return self->vt == task_methods ? 0 : INVALID_ARG;
}
extern uint32_t wxe_task_progress(uintptr_t, int, unsigned);
static uint32_t API task_value(Taskbar *self, uintptr_t hwnd, uint64_t value, uint64_t total) {
    (void)self;
    if (!total) return INVALID_ARG;
    if (value > total) value = total;
    // Keep the 32-bit freestanding ABI independent of compiler division helpers.
    while (total > UINT32_MAX / 1000) { total >>= 1; value >>= 1; }
    return wxe_task_progress(hwnd, -1, (uint32_t)value * 1000 / (uint32_t)total);
}
static uint32_t API task_state(Taskbar *self, uintptr_t hwnd, uint32_t state) {
    (void)self;
    if (state && state != 1 && state != 2 && state != 4 && state != 8)
        return INVALID_ARG;
    return wxe_task_progress(hwnd, state, 0);
}
static uint32_t API task_one(Taskbar *self, uintptr_t h) {
    (void)self; (void)h;
    return NOT_IMPL;
}
static uint32_t API task_two(Taskbar *self, uintptr_t h, uintptr_t arg) {
    (void)arg;
    return task_one(self, h);
}
static uint32_t API task_three(Taskbar *self, uintptr_t h, uintptr_t arg, uintptr_t other) {
    (void)other;
    return task_two(self, h, arg);
}
static const void *const task_factory[5] = {
    task_query, task_add, task_release, task_create, task_lock,
};
static const void *const task_methods[22] = {
    task_query, task_add, task_release, task_init,
    task_one, task_one, task_one, task_one, task_two,
    task_value, task_state, task_two, task_one, task_two,
    task_three, task_three, task_three, task_two, task_three, task_two, task_two,
    task_two, // SetTabProperties
};
