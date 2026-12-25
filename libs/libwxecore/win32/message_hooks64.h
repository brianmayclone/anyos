// SPDX-License-Identifier: MIT
// USER hooks of the threads of this process. No global, cross-process or
// low-level input hooks. A registration number also orders callbacks newest
// first. CBT hooks hear of creation, destruction and the focus.
enum {
    FILTER_HOOK = -1, KEY_HOOK = 2, GET_HOOK = 3, CALL_HOOK = 4, CBT_HOOK = 5, SYSTEM_FILTER_HOOK = 6,
    MOUSE_HOOK = 7, RETURN_HOOK = 12, MESSAGE_HOOKS = 128
};
enum { CBT_CREATE = 3, CBT_DESTROY = 4, CBT_FOCUS = 9 };
#ifdef _M_IX86
typedef uintptr_t(__stdcall *MessageHookProc)(int, uintptr_t, uintptr_t);
#else
typedef uintptr_t (*MessageHookProc)(int, uintptr_t, uintptr_t);
#endif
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
    if (!tid || type < FILTER_HOOK || type > MOUSE_HOOK + 5 || !(1u << (type + 1) & 0x21f9))
        return fail(50);
    if (!ensure_queue())
        return 0;
    enter();
    unsigned at = 0;
    while (at < THREADS && threads[at] != tid)
        ++at;
    if (at == THREADS) {
        leave();
        return fail(87);
    }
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
    enter();
    for (unsigned i = 0; i < MESSAGE_HOOKS; ++i)
        if (message_hooks[i].tid && message_hooks[i].id == id) {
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

// Modal loops offer each message before they handle it themselves.
int WIN(CallMsgFilterW, 8) CallMsgFilterW(WinMessage *msg, int code) {
    return run_hook(SYSTEM_FILTER_HOOK, code, 0, (uintptr_t)msg) || run_hook(FILTER_HOOK, code, 0, (uintptr_t)msg);
}
int WIN(CallMsgFilterA, 8) CallMsgFilterA(WinMessage *msg, int code) { return CallMsgFilterW(msg, code); }

// A new window is announced before its first message. The hook may replace
// its procedure; a nonzero answer refuses the window.
#ifdef _M_IX86
int wxe_creation_refused(u32 h, const void *create) {
    const struct { const void *create; uintptr_t after; } info = {create, 0};
    return run_hook(CBT_HOOK, CBT_CREATE, h, (uintptr_t)&info) != 0;
}
int wxe_destruction_refused(u32 h) { return run_hook(CBT_HOOK, CBT_DESTROY, h, 0) != 0; }
int wxe_focus_refused(u32 h, u32 old) { return h != old && run_hook(CBT_HOOK, CBT_FOCUS, h, old) != 0; }
#else
static int creation_refused(uintptr_t h, const void *create) {
    const struct { const void *create; uintptr_t after; } info = {create, 0};
    return run_hook(CBT_HOOK, CBT_CREATE, h, (uintptr_t)&info) != 0;
}
#endif

// True if a hook keeps this message from the program.
static int input_refused(const WinMessage *m, int removed) {
    if (!__atomic_load_n(&hook_count, __ATOMIC_ACQUIRE)) return 0;
    int code = removed ? 0 : 3; // HC_ACTION, HC_NOREMOVE
    if (m->msg == 0x100 || m->msg == 0x101 || m->msg == 0x104 || m->msg == 0x105)
        return run_hook(KEY_HOOK, code, m->w, m->l) != 0;
    int client = m->msg >= 0x200 && m->msg <= 0x20e, frame = m->msg >= 0xa0 && m->msg <= 0xad;
    if (!client && !frame) return 0;
    const struct {
        int x, y;
        uintptr_t h;
        u32 hit;
        uintptr_t extra;
        u32 data;
    } info = {(int)m->x, (int)m->y, m->h, frame ? (u32)m->w : 1, 0, client && m->msg >= 0x20a ? (u32)m->w : 0};
    return run_hook(MOUSE_HOOK, code, m->msg, (uintptr_t)&info) != 0;
}
