// SPDX-License-Identifier: MIT
// Runs a function of this process in another of its apartments. A
// single-threaded apartment runs it when its thread dispatches messages, the
// multithreaded one on a thread of its own.
#pragma once
int wxe_pump_activation(void);
#ifdef _M_IX86
uintptr_t API CreateThread(void *, uintptr_t, uint32_t (API *)(void *), void *, uint32_t, uint32_t *);
int API CloseHandle(uintptr_t);
void API Sleep(uint32_t);
#else
__declspec(dllimport) uintptr_t CreateThread(void *, uintptr_t, uint32_t (*)(void *), void *, uint32_t, uint32_t *);
int CloseHandle(uintptr_t);
__declspec(dllimport) void Sleep(uint32_t);
#endif
typedef uint32_t (API *ContextFunction)(void *);
typedef struct ContextCall {
    struct ContextCall *next;
    ContextFunction run;
    void *data;
    uint32_t apartment, hr, state; // 0 waits, 1 runs, 2 done
    uint32_t caller;
} ContextCall;
static ContextCall *context_calls;

static uint32_t API context_thread(void *argument) {
    ContextCall *call = argument;
    const uint32_t caller = call->caller; // the call is gone once it is done
    call->hr = call->run(call->data);
    __atomic_store_n(&call->state, 2, __ATOMIC_RELEASE);
    news_tell(caller);
    return 0;
}
// Called by the thread of a single-threaded apartment.
static int context_pump(void) {
    if (!__atomic_load_n(&context_calls, __ATOMIC_ACQUIRE)) return 0;
    const uint32_t thread = GetCurrentThreadId();
    for (int handled = 0;; handled = 1) {
        enter();
        ContextCall *call = context_calls;
        while (call && (call->apartment != thread || call->state)) call = call->next;
        if (call) call->state = 1;
        leave();
        if (!call) return handled;
        context_thread(call);
    }
}
// With the lock held: no thread will run what still waits.
static void context_refuse(uint32_t apartment) {
    for (ContextCall *call = context_calls; call; call = call->next)
        if (call->apartment == apartment && !call->state) {
            const uint32_t caller = call->caller;
            call->hr = 0x80010108u; // RPC_E_DISCONNECTED
            __atomic_store_n(&call->state, 2, __ATOMIC_RELEASE);
            news_tell(caller);
        }
}
// `gone` belongs to the context of the apartment and is set under the lock
// before the calls that wait are refused.
static uint32_t context_run(uint32_t apartment, const uint32_t *gone, ContextFunction run, void *data) {
    uint32_t own, owner, hr = caller(&own, &owner);
    if (hr) return hr;
    if (own == apartment) return run(data);
    ContextCall call = {.run = run, .data = data, .apartment = apartment, .state = apartment ? 0 : 1,
                        .caller = GetCurrentThreadId()};
    if (!apartment) {
        uintptr_t thread = CreateThread(NULL, 0, context_thread, &call, 0, NULL);
        if (!thread) return 0x8007000eu;
        CloseHandle(thread);
    } else {
        enter();
        if (gone && *gone) hr = 0x80010108u;
        else {
            call.next = context_calls;
            context_calls = &call;
        }
        leave();
        if (hr) return hr;
        news_tell(apartment);
    }
    for (;;) {
        const uint32_t seen = news_number();
        if (__atomic_load_n(&call.state, __ATOMIC_ACQUIRE) == 2) break;
        if (own && wxe_pump_activation()) continue; // the function may call back
        news_wait(seen, 0, NULL, NEWS_ANSWER);
    }
    if (apartment) {
        enter();
        ContextCall **at = &context_calls;
        while (*at != &call) at = &(*at)->next;
        *at = call.next;
        leave();
    }
    return call.hr;
}
