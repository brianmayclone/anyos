// SPDX-License-Identifier: MIT
// Same-thread USER hooks only. No global, cross-process or low-level input
// hooks. A registration number also orders callbacks newest first.
enum { KEY_HOOK = 2, GET_HOOK = 3, CALL_HOOK = 4, MESSAGE_HOOKS = 128 };
typedef uintptr_t (*MessageHookProc)(int, uintptr_t, uintptr_t);
typedef struct {
    uintptr_t id;
    u32 tid;
    int type;
    MessageHookProc proc;
} MessageHook;
static MessageHook message_hooks[MESSAGE_HOOKS];
static unsigned hook_count;
static uintptr_t hook_sequence = 0x58000000;
// The current frame belongs to the calling thread. Save/restore it across
// reentry, even when the callback removes or replaces its own registration.
static MessageHook *active_hook[THREADS];

static void release_message_hooks(u32 tid) {
    for (unsigned i = 0; i < MESSAGE_HOOKS; ++i)
        if (message_hooks[i].tid == tid) {
            message_hooks[i] = (MessageHook){0};
            __atomic_sub_fetch(&hook_count, 1, __ATOMIC_RELEASE);
        }
    for (unsigned i = 0; i < THREADS; ++i)
        if (threads[i] == tid)
            active_hook[i] = NULL;
}

uintptr_t WIN(SetWindowsHookExW, 16)
    SetWindowsHookExW(int type, MessageHookProc proc, uintptr_t module, u32 tid) {
    (void)module;
    if (!proc)
        return fail(1427);
    if (!tid || tid != me() || type < KEY_HOOK || type > CALL_HOOK)
        return fail(50);
    if (!ensure_queue())
        return 0;
    enter();
    for (unsigned i = 0; i < MESSAGE_HOOKS; ++i) {
        if (message_hooks[i].tid)
            continue;
        uintptr_t id = ++hook_sequence;
        message_hooks[i] = (MessageHook){id, tid, type, proc};
        __atomic_add_fetch(&hook_count, 1, __ATOMIC_RELEASE);
        leave();
        return id;
    }
    leave();
    return fail(8);
}
uintptr_t WIN(SetWindowsHookExA, 16)
    SetWindowsHookExA(int type, MessageHookProc proc, uintptr_t module, u32 tid) {
    return SetWindowsHookExW(type, proc, module, tid);
}
int WIN(UnhookWindowsHookEx, 4) UnhookWindowsHookEx(uintptr_t id) {
    u32 tid = me();
    enter();
    for (unsigned i = 0; i < MESSAGE_HOOKS; ++i)
        if (message_hooks[i].tid == tid && message_hooks[i].id == id) {
            message_hooks[i] = (MessageHook){0};
            __atomic_sub_fetch(&hook_count, 1, __ATOMIC_RELEASE);
            leave();
            return 1;
        }
    leave();
    return fail(1404);
}

static uintptr_t run_hook(int type, int code, uintptr_t w, uintptr_t l) {
    if (!__atomic_load_n(&hook_count, __ATOMIC_ACQUIRE))
        return 0;
    u32 tid = me();
    enter();
    unsigned idx = 0;
    while (idx < THREADS && threads[idx] != tid)
        ++idx;
    MessageHook *outer = idx < THREADS ? active_hook[idx] : NULL;
    if (idx == THREADS || (!type && !outer)) {
        leave();
        return 0;
    }
    uintptr_t before = type ? UINTPTR_MAX : outer->id;
    if (!type)
        type = outer->type;
    MessageHook frame = {0};
    for (unsigned i = 0; i < MESSAGE_HOOKS; ++i) {
        MessageHook h = message_hooks[i];
        if (h.tid == tid && h.type == type && h.id < before && h.id > frame.id)
            frame = h;
    }
    if (!frame.proc) {
        leave();
        return 0;
    }
    active_hook[idx] = &frame;
    leave();
    uintptr_t result = frame.proc(code, w, l);
    enter();
    active_hook[idx] = outer;
    leave();
    return result;
}
uintptr_t WIN(CallNextHookEx, 16) CallNextHookEx(uintptr_t ignored, int code, uintptr_t w, uintptr_t l) {
    (void)ignored;
    return run_hook(0, code, w, l);
}
