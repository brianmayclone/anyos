// SPDX-License-Identifier: MIT
// Batches of window positions for PE32. EndDeferWindowPos applies them in
// the order they were added.
typedef struct {
    u32 window, after;
    int x, y, width, height;
    u32 flags;
} DeferredPosition;
typedef struct {
    u32 handle, tid, count;
    DeferredPosition items[WINDOWS];
} DeferredBatch;
enum { DEFERRED_BATCHES = 32 };
static DeferredBatch *deferred[DEFERRED_BATCHES];
static u32 deferred_generation;

// Hold the message queue lock.
static DeferredBatch *deferred_batch(u32 handle) {
    DeferredBatch *b = deferred[handle % DEFERRED_BATCHES];
    return b && b->handle == handle && b->tid == me() ? b : NULL;
}
u32 WIN(BeginDeferWindowPos, 4) BeginDeferWindowPos(int count) {
    if (count < 0) return fail(87);
    DeferredBatch *b = malloc(sizeof *b);
    if (!b) return fail(8);
    b->tid = me();
    b->count = 0;
    enter();
    for (u32 i = 0; i < DEFERRED_BATCHES; ++i) {
        if (deferred[i]) continue;
        u32 handle = b->handle = 0x6e000000u | ((++deferred_generation & 0x7ffffu) << 5) | i;
        deferred[i] = b;
        leave();
        return handle;
    }
    leave();
    free(b);
    return fail(8);
}
u32 WIN(DeferWindowPos, 32)
DeferWindowPos(u32 handle, u32 window, u32 after, int x, int y, int width, int height, u32 flags) {
    int known = wxe_own_window(window);
    enter();
    DeferredBatch *b = deferred_batch(handle);
    if (!b) {
        leave();
        return fail(6);
    }
    if (!known || b->count == WINDOWS) {
        // The whole batch is void after an error.
        deferred[handle % DEFERRED_BATCHES] = NULL;
        leave();
        free(b);
        return fail(known ? 8 : 1400);
    }
    b->items[b->count++] = (DeferredPosition){window, after, x, y, width, height, flags};
    leave();
    return handle;
}
int WIN(EndDeferWindowPos, 4) EndDeferWindowPos(u32 handle) {
    enter();
    DeferredBatch *b = deferred_batch(handle);
    if (b) deferred[handle % DEFERRED_BATCHES] = NULL;
    leave();
    if (!b) return fail(6);
    int ok = 1;
    for (u32 i = 0; ok && i < b->count; ++i) {
        DeferredPosition *p = &b->items[i];
        ok = SetWindowPos(p->window, p->after, p->x, p->y, p->width, p->height, p->flags);
    }
    free(b);
    return ok;
}
