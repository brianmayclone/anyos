// Faults of the host inside translated code.
#include "internal.h"
#include <FEXCore/Utils/ArchHelpers/Arm64.h>
#include <algorithm>
#include <cstring>
#include <optional>

using namespace x86run;

extern "C" const char __executable_start[], etext[];

constexpr uint32_t STOP = 0xd4395fc0; // BRK 0xcafe at the start of a block
constexpr uint32_t DIVIDE = 0xd4395fa0; // BRK 0xcafd in a division that cannot be done

// Whether the instruction also stores. The processor reports a failed atomic
// change as a load when the page is not there, but x86 as a store.
static bool stores(uint64_t pc) {
    const uint32_t code = *reinterpret_cast<const uint32_t *>(pc);
    const auto is = [code](uint32_t mask, uint32_t value) { return (code & mask) == value; };
    return (is(0x3b200c00, 0x38200000) && !is(0x3ffffc00, 0x38bfc000)) // LDADD, SWP and the like, but not LDAPR
        || is(0x3fa07c00, 0x08a07c00) || is(0xbfa07c00, 0x08207c00)    // CAS, CASP
        || is(0x3fc00000, 0x08400000)                                  // LDXR, LDXP, always with a store behind
        || is(0x3fe0fc00, 0x0880fc00) || is(0x3fe00c00, 0x19000000);   // STLR, STLUR
}

// Runs in the first fault handler again, after the one of the piece returned.
static void piece_failed(x86_thread *thread) {
    _longjmp(thread->piece, 1);
}

// 0 if the whole access is done.
static uint64_t in_pieces(x86_thread *thread, x86_host *host, uint64_t address) {
    namespace Arm = FEXCore::ArchHelpers::Arm64;
    std::optional<int32_t> step;
    if (!_setjmp(thread->piece)) {
        thread->pieces = true;
        step = Arm::HandleUnalignedAccess(thread->core, Arm::UnalignedHandlerType::HalfBarrier, host->pc, host->x);
    } else address = std::max(address, thread->missing);
    thread->pieces = false;
    if (!step) return address;
    host->pc += *step;
    return 0;
}

static void rebuild(x86_thread *thread, const x86_host *host) {
    auto &core = *thread->process->core;
    const auto &map = thread->process->signals.GetConfig();
    auto &state = thread->core->CurrentFrame->State;
    state.rip = core.RestoreRIPFromHostPC(thread->core, host->pc);
    for (size_t i = 0; i < map.SRAGPRCount; i++) state.gregs[i] = host->x[map.SRAGPRMapping[i]];
    for (size_t i = 0; i < map.SRAFPRCount; i++) memcpy(state.xmm.sse.data[i], &host->v[map.SRAFPRMapping[i]], 16);
    const uint32_t flags = core.ReconstructCompactedEFLAGS(thread->core, true, host->x, host->pstate);
    core.SetFlagsFromCompactedEFLAGS(thread->core, flags);
}

uint64_t x86_translator(uint64_t *size) {
    if (size) *size = etext - __executable_start;
    return reinterpret_cast<uint64_t>(__executable_start);
}

x86_fault_result x86_fault(x86_thread *thread, x86_host *host, x86_fault_kind kind, uint64_t address, uint32_t error) {
    auto &core = *thread->process->core;
    if (!core.IsAddressInCodeBuffer(thread->core, host->pc)) {
        uint64_t size, start = x86_translator(&size);
        if (host->pc - start >= size) return X86_FOREIGN;
        if (!thread->pieces || kind != X86_FAULT_ACCESS) return X86_BROKEN;
        thread->missing = address;
        host->x[0] = reinterpret_cast<uint64_t>(thread);
        host->pc = reinterpret_cast<uint64_t>(piece_failed);
        return X86_RESUME;
    }
    if (kind == X86_FAULT_ALIGNMENT) {
        // The handler changes the registers only once the access is done.
        address = in_pieces(thread, host, address);
        if (!address) return X86_RESUME;
        error = 4;
    }
    const bool stop = kind == X86_FAULT_BREAK;
    if (!stop && stores(host->pc)) error |= 2;
    const uint32_t code = *reinterpret_cast<const uint32_t *>(host->pc);
    if (stop && code != STOP && code != DIVIDE) return X86_FOREIGN;
    rebuild(thread, host);
    if (stop && code == DIVIDE) {
        thread->event = {.reason = X86_TRAP, .trap = 0, .error = 0, .address = 0, .host_pc = 0};
    } else if (stop) {
        __atomic_store_n(&thread->core->CurrentFrame->SuspendDoorbell, 0, __ATOMIC_RELAXED);
        thread->event = {.reason = X86_STOP, .trap = 0, .error = 0, .address = 0, .host_pc = 0};
    } else thread->event = {.reason = X86_FAULT, .trap = 14, .error = error, .address = address, .host_pc = host->pc};
    // Leaves only after the handler of the caller has returned.
    host->x[0] = reinterpret_cast<uint64_t>(thread);
    host->pc = reinterpret_cast<uint64_t>(leave);
    return X86_RESUME;
}
