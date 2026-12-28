// The process: settings, its threads and what the translator asks for.
#include "internal.h"
#include "Common/HostFeatures.h"
#include <FEXCore/Config/Config.h>

using namespace x86run;

void Calls::HandleSyscall(FEXCore::Core::CpuStateFrame *frame) {
    auto *thread = static_cast<x86_thread *>(frame->Thread->FrontendPtr);
    frame->State.rip += 2; // all of these instructions have two bytes
    if (process->config.on_call(process->config.user, thread)) {
        thread->event = {.reason = X86_CALL, .trap = 0, .error = 0, .address = 0, .host_pc = 0};
        leave(thread);
    }
}

FEXCore::HLE::ExecutableRangeInfo Calls::QueryGuestExecutableRange(Core *, uint64_t address) {
    uint64_t start = 0, size = 0;
    int writable = 0;
    if (!process->config.executable(process->config.user, address, &start, &size, &writable)) return {0, 0, false};
    return {start, size, writable != 0};
}

x86_process *x86_process_create(const x86_config *config) {
    namespace Config = FEXCore::Config;
    if (!config || !config->on_call || !config->executable) return nullptr;
    Config::Initialize();
    Config::Load();
    Config::Set(Config::CONFIG_IS64BIT_MODE, config->wide ? "1" : "0");
    Config::Set(Config::CONFIG_TSOENABLED, config->unordered ? "0" : "1");
    Config::Set(Config::CONFIG_X87REDUCEDPRECISION, config->short_x87 ? "1" : "0");
    auto *process = new x86_process(*config);
    auto features = FEX::FetchHostFeatures(config->wide);
    // LDAPUR waits like LDAR on several Cortex cores, ARM erratum 3877900, and
    // loads next to stores took 45.7 instead of 3.7 ns per round then. The list of these cores
    // does not help, since a virtual machine may give all cores one identity.
    // LDAPR is as fast everywhere and only needs the address in one register.
    features.SupportsTSOImm9 = false;
    process->core = FEXCore::Context::Context::CreateNewContext(features);
    process->core->SetSignalDelegator(&process->signals);
    process->core->SetSyscallHandler(&process->calls);
    if (!process->core->InitCore()) {
        delete process;
        return nullptr;
    }
    return process;
}

void x86_process_destroy(x86_process *process) {
    delete process;
}

void x86_invalidate(x86_process *process, uint64_t start, uint64_t size) {
    std::scoped_lock threads(process->lock);
    std::scoped_lock code(process->core->GetCodeInvalidationMutex());
    process->core->InvalidateCodeBuffersCodeRange(start, size);
    for (auto *thread : process->threads) process->core->InvalidateThreadCachedCodeRange(thread->core, start, size);
}
