// Faults of the host inside translated code.
#include "internal.h"
#include <FEXCore/Utils/ArchHelpers/Arm64.h>
#include <cstring>

using namespace x86run;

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

x86_fault_result x86_fault(x86_thread *thread, x86_host *host, x86_fault_kind kind, uint64_t address) {
    auto &core = *thread->process->core;
    if (!core.IsAddressInCodeBuffer(thread->core, host->pc)) return X86_FOREIGN;
    if (kind == X86_FAULT_ALIGNMENT) {
        namespace Arm = FEXCore::ArchHelpers::Arm64;
        if (auto step = Arm::HandleUnalignedAccess(thread->core, Arm::UnalignedHandlerType::HalfBarrier, host->pc, host->x)) {
            host->pc += *step;
            return X86_RESUME;
        }
    }
    rebuild(thread, host);
    thread->event = {.reason = X86_FAULT, .trap = kind == X86_FAULT_ALIGNMENT ? 17u : 14u, .error = 0, .address = address, .host_pc = host->pc};
    // Leaves only after the handler of the caller has returned.
    host->x[0] = reinterpret_cast<uint64_t>(thread);
    host->pc = reinterpret_cast<uint64_t>(leave);
    return X86_RESUME;
}
