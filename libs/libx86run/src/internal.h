#pragma once
#include "x86run.h"
#include <FEXCore/Core/Context.h>
#include <FEXCore/Core/CoreState.h>
#include <FEXCore/Core/SignalDelegator.h>
#include <FEXCore/Debug/InternalThreadState.h>
#include <FEXCore/HLE/SyscallHandler.h>
#include <csetjmp>
#include <mutex>
#include <unordered_set>

namespace x86run {
using Guest = FEXCore::Core::CPUState;
using Core = FEXCore::Core::InternalThreadState;

struct Signals final : FEXCore::SignalDelegator {};

struct Calls final : FEXCore::HLE::SyscallHandler {
    explicit Calls(x86_process *process) : process(process) {}
    void HandleSyscall(FEXCore::Core::CpuStateFrame *frame) override;
    FEXCore::HLE::ExecutableRangeInfo QueryGuestExecutableRange(Core *, uint64_t address) override;
    std::optional<FEXCore::ExecutableFileSectionInfo> LookupExecutableFileSection(Core *, uint64_t) override { return {}; }
    x86_process *process;
};

[[noreturn]] void leave(x86_thread *thread);
[[noreturn]] void trapped(FEXCore::Context::Context *, FEXCore::Core::CpuStateFrame *frame);
} // namespace x86run

struct x86_process {
    explicit x86_process(const x86_config &config) : config(config), calls(this) {}
    x86_config config;
    x86run::Signals signals;
    x86run::Calls calls;
    fextl::unique_ptr<FEXCore::Context::Context> core;
    std::mutex lock; // for threads
    std::unordered_set<x86_thread *> threads;
};

struct x86_thread {
    x86_process *process;
    void *user;
    x86run::Core *core = nullptr;
    char *returns = nullptr; // memory of the stack that predicts returns
    x86run::Guest::gdt_segment segments[32] {};
    x86_event event {};
    jmp_buf back;
    bool runs = false;
    // An access at an odd address that the fault handler does in pieces.
    jmp_buf piece;
    bool pieces = false;
    uint64_t missing = 0; // where it failed
};
