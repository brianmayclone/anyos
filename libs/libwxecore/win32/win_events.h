// SPDX-License-Identifier: MIT
// Process-scoped WINEVENT_OUTOFCONTEXT subscriptions. Delivery uses the
// installing thread's message queue. No callback pointer crosses processes.
typedef void (__stdcall *EventCallback)(uintptr_t, u32, uintptr_t, int, int, u32, u32);
typedef struct {
    u32 token, owner, thread, first, last, flags;
    EventCallback callback;
} EventHook;
static EventHook hooks[64];
static u32 hook_generation;

static EventHook *event_hook(uintptr_t token) {
    EventHook *hook = &hooks[token & 63];
    return token && hook->token == token ? hook : NULL;
}

uintptr_t WIN(SetWinEventHook, 28) SetWinEventHook(u32 first, u32 last, uintptr_t module,
                                                  EventCallback callback, u32 pid, u32 thread, u32 flags) {
    if (!callback || !first || first > last || last > 0x7fffffff || (flags & ~7u))
        return fail(87);
#ifdef _M_IX86
    u32 process = DWORD(teb() + 0x20);
#else
    u32 process = GetCurrentProcessId();
#endif
    // Do not silently downgrade global, remote, or injected hooks.
    if (module || (flags & 4) || (pid != process && (pid || thread != me())))
        return fail(50);
    if (!ensure_queue())
        return 0;
    enter();
    for (unsigned i = 0; i < 64; ++i) {
        if (hooks[i].token)
            continue;
        u32 token = 0x5c000000 | ((++hook_generation & 0x3ffff) << 6) | i;
        hooks[i] = (EventHook){token, me(), thread, first, last, flags, callback};
        leave();
        return token;
    }
    leave();
    return fail(8);
}

int WIN(UnhookWinEvent, 4) UnhookWinEvent(uintptr_t token) {
    enter();
    EventHook *hook = event_hook(token);
    int ok = hook && hook->owner == me();
    if (ok)
        *hook = (EventHook){0};
    leave();
    return ok || fail(1404);
}

static int interested(const EventHook *hook, u32 event, u32 sender) {
    return hook->token && hook->first <= event && event <= hook->last &&
           (!hook->thread || hook->thread == sender) &&
           !(hook->flags & 2) && (!(hook->flags & 1) || hook->owner != sender);
}

int WIN(IsWinEventHookInstalled, 4) IsWinEventHookInstalled(u32 event) {
    enter();
    int found = 0;
    for (unsigned i = 0; i < 64 && !found; ++i)
        found = interested(&hooks[i], event, me());
    leave();
    return found;
}

void WIN(NotifyWinEvent, 16) NotifyWinEvent(u32 event, uintptr_t hwnd, int object, int child) {
    u32 sender = me(), ticks = GetTickCount();
    enter();
    for (unsigned i = 0; i < 64 && count + reserved < LIMIT; ++i) {
        EventHook *hook = &hooks[i];
        if (interested(hook, event, sender))
            queue[count++] = (Message){.tid = hook->owner, .category = 8, .hook = hook->token,
              .sender = sender, .data = {.h = hwnd, .msg = event, .x = object, .y = child, .ticks = ticks}};
    }
    leave();
}

// Unhooking cancels outstanding deliveries. Resolve the generation again
// just before a callback, after which it is safe to unlock and re-enter.
static void deliver_event(Message m) {
    EventHook *hook = event_hook(m.hook);
    EventCallback callback = hook ? hook->callback : NULL;
    leave();
    if (callback)
        callback(m.hook, m.data.msg, m.data.h, m.data.x, m.data.y, m.sender, m.data.ticks);
}
