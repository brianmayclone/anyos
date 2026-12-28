// Threads of the guest: entering and leaving translated code.
#include "internal.h"
#include "../runtime/runtime.h"

using namespace x86run;

namespace {
// Calls of the guest are also kept on a stack of the host, between pages
// that nobody may touch.
constexpr size_t GUARD = 0x10000, RETURNS = Core::CALLRET_STACK_SIZE;
constexpr size_t ALL = RETURNS + 2 * GUARD;
} // namespace

void x86run::leave(x86_thread *thread) {
    _longjmp(thread->back, 1);
}

void x86run::trapped(FEXCore::Context::Context *, FEXCore::Core::CpuStateFrame *frame) {
    auto *thread = static_cast<x86_thread *>(frame->Thread->FrontendPtr);
    const auto &fault = frame->SynchronousFaultData;
    if (fault.TrapNo == 14) {
        // Code that may not run. Only the end of the instruction may be missing.
        const uint64_t rip = frame->State.rip;
        const auto range = thread->process->calls.QueryGuestExecutableRange(thread->core, rip);
        const uint64_t end = range.Base + range.Size;
        thread->event = {.reason = X86_FAULT, .trap = 14, .error = 0x14, .address = range.Size && end - rip < 15 ? end : rip, .host_pc = 0};
        leave(thread);
    }
    thread->event = {.reason = X86_TRAP, .trap = fault.TrapNo, .error = fault.err_code, .address = 0, .host_pc = 0};
    leave(thread);
}

x86_thread *x86_thread_create(x86_process *process, const x86_state *state, void *user) {
    void *returns = host->map(ALL);
    if (!returns) return nullptr;
    auto *thread = new x86_thread {};
    thread->process = process, thread->user = user;
    thread->returns = static_cast<char *>(returns);
    if (host->protect(returns, GUARD, X86_NONE) || host->protect(thread->returns + GUARD + RETURNS, GUARD, X86_NONE)) {
        host->unmap(returns, ALL);
        delete thread;
        return nullptr;
    }
    const bool wide = process->config.wide;
    auto &code = thread->segments[Guest::DEFAULT_USER_CS];
    Guest::SetGDTLimit(&code, 0xfffff);
    code.L = wide;
    code.D = !wide;
    Guest first {};
    first.segment_arrays[0] = first.segment_arrays[1] = thread->segments;

    std::scoped_lock lock(process->lock);
    thread->core = process->core->CreateThread(&first);
    thread->core->FrontendPtr = thread;
    thread->core->CallRetStackBase = thread->returns + GUARD;
    auto *frame = thread->core->CurrentFrame;
    // Leaves room below, since a guest may return more often than it calls.
    frame->State.callret_sp = reinterpret_cast<uint64_t>(thread->returns) + GUARD + RETURNS / 4;
    frame->Pointers.SynchronousExceptionHandler = reinterpret_cast<uint64_t>(trapped);
    x86_set_state(thread, state);
    process->threads.insert(thread);
    return thread;
}

void x86_thread_destroy(x86_thread *thread) {
    {
        std::scoped_lock lock(thread->process->lock);
        thread->process->threads.erase(thread);
        thread->process->core->DestroyThread(thread->core);
    }
    host->unmap(thread->returns, ALL);
    delete thread;
}

void *x86_thread_user(x86_thread *thread) {
    return thread->user;
}

void x86_run(x86_thread *thread, x86_event *event) {
    if (thread->runs) give_up("x86_run was called again for a thread that runs");
    thread->runs = true;
    thread->core->CurrentFrame->InSyscallInfo = 0; // stays set after leaving from a call
    if (!_setjmp(thread->back)) thread->process->core->ExecuteThread(thread->core);
    thread->runs = false;
    *event = thread->event;
}

void x86_stop(x86_thread *thread) {
    __atomic_store_n(&thread->core->CurrentFrame->SuspendDoorbell, 1, __ATOMIC_RELAXED);
}
