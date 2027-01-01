#include "a64.h"

#include "cache.h"

#include <cstdlib>
#include <new>

#include <dynarmic/interface/A64/a64.h>
#include <dynarmic/interface/A64/config.h>
#include <dynarmic/interface/exclusive_monitor.h>

using namespace Dynarmic;

namespace {

// Memory is always accessed directly. These are never reached.
struct Direct : A64::UserCallbacks {
    std::uint8_t MemoryRead8(A64::VAddr) override { std::abort(); }
    std::uint16_t MemoryRead16(A64::VAddr) override { std::abort(); }
    std::uint32_t MemoryRead32(A64::VAddr) override { std::abort(); }
    std::uint64_t MemoryRead64(A64::VAddr) override { std::abort(); }
    A64::Vector MemoryRead128(A64::VAddr) override { std::abort(); }
    void MemoryWrite8(A64::VAddr, std::uint8_t) override { std::abort(); }
    void MemoryWrite16(A64::VAddr, std::uint16_t) override { std::abort(); }
    void MemoryWrite32(A64::VAddr, std::uint32_t) override { std::abort(); }
    void MemoryWrite64(A64::VAddr, std::uint64_t) override { std::abort(); }
    void MemoryWrite128(A64::VAddr, A64::Vector) override { std::abort(); }
    void AddTicks(std::uint64_t) override {}
    std::uint64_t GetTicksRemaining() override { return 1; }
};

// The A64 backend wants one, but exclusive accesses do not use it.
ExclusiveMonitor monitor{1};

constexpr std::uint32_t counter_frequency = 1'000'000'000;

}  // namespace

struct a64_cpu final : Direct, A64::BlockStore {
    a64_config config{};
    std::uint64_t tpidr = 0, tpidrro = 0, fault = 0;
    int reason = A64_STOPPED;
    std::optional<A64::Jit> jit;
    // The code a block is being made from, in case the memory changes meanwhile.
    struct Piece {
        std::uint64_t at;
        std::vector<std::uint32_t> words;
        std::uint64_t end() const { return at + words.size() * 4; }
    };
    std::vector<Piece> pieces;
    const std::uint32_t* read(std::uint64_t address) const {
        for (const Piece& p : pieces) {
            if (p.at <= address && address < p.end()) return &p.words[(address - p.at) / 4];
        }
        return nullptr;
    }
    std::vector<unsigned char> found, guest;

    void halt(int why, std::uint64_t pc) {
        reason = why;
        fault = pc;
        jit->HaltExecution(HaltReason::UserDefined2);
    }

    std::optional<std::uint32_t> MemoryReadCode(A64::VAddr address) override {
        std::uint32_t word;
        if (!config.fetch) {
            word = *reinterpret_cast<const std::uint32_t*>(address);
        } else if (!config.fetch(config.user, address, &word)) {
            return std::nullopt;
        }
        if (config.cache) {
            // A block may contain several rounds of a loop, and functions that it calls.
            if (const auto* before = read(address)) {
                return *before;
            }
            for (Piece& p : pieces) {
                if (p.end() == address) {
                    p.words.push_back(word);
                    return word;
                }
            }
            pieces.push_back({address, {word}});
        }
        return word;
    }
    bool CanFollow(A64::VAddr address) override { return config.stable && config.stable(config.user, address); }
    void CallSVC(std::uint32_t immediate) override { config.svc(config.user, this, immediate); }
    void NativeCall(A64::VAddr pc) override {
        if (!config.call(config.user, this, pc)) halt(A64_NO_CODE, pc);
    }
    void InterpreterFallback(A64::VAddr pc, size_t) override { halt(A64_UNDEFINED, pc); }
    void ExceptionRaised(A64::VAddr pc, A64::Exception exception) override {
        halt(exception == A64::Exception::NoExecuteFault ? A64_NO_CODE : exception == A64::Exception::Breakpoint ? A64_BREAKPOINT : A64_UNDEFINED, pc);
    }
    void InstructionCacheOperationRaised(A64::InstructionCacheOperation op, A64::VAddr address) override {
        const bool line = op == A64::InstructionCacheOperation::InvalidateByVAToPoU;
        const std::uint64_t start = line ? address & ~std::uint64_t{63} : 0;
        const size_t length = line ? 64 : SIZE_MAX;
        if (config.code_changed) {
            config.code_changed(config.user, this, start, length);
        } else {
            a64_discard(this, start, length);
        }
    }
    // Blocks with and without exact faults differ. A location has no use for
    // this bit, it would be a part of FPCR that is always 0.
    std::uint64_t key(std::uint64_t location) const { return location | std::uint64_t{config.exact_faults != 0} << 58; }
    static std::uint64_t pc_of(std::uint64_t location) {
        // The upper bits hold parts of FPCR.
        return static_cast<std::uint64_t>(static_cast<std::int64_t>(location << 8) >> 8);
    }
    bool Find(std::uint64_t location, StoredBlock& block) override {
        const std::uint64_t pc = pc_of(location);
        a64_cache::Entry e;
        std::uint32_t word;
        pieces.clear();
        if (!config.stable(config.user, pc) || !config.cache->get(key(location), e, found)) return false;
        std::uint32_t first = 0;
        const bool same = e.each_piece(pc, [&](std::uint64_t at, std::uint32_t size, const unsigned char* bytes) {
            if (!first) first = size;
            return config.stable(config.user, at) && config.stable(config.user, at + size - 1) && (!config.fetch || config.fetch(config.user, at, &word)) &&
                   !std::memcmp(bytes, reinterpret_cast<const void*>(at), size);
        });
        if (!same) return false;
        block = {location, first, e.code_size, e.fix_count, e.bytes() + e.code_at(), reinterpret_cast<const StoredFix*>(e.bytes() + e.fixes_at())};
        config.cache->reused.fetch_add(1, std::memory_order_relaxed);
        return true;
    }
    void Add(const StoredBlock& block) override {
        const std::uint64_t pc = pc_of(block.location);
        const auto add = [&](std::uint64_t at, std::uint32_t size) {
            if (!config.stable(config.user, at) || !config.stable(config.user, at + size - 1)) return false;
            for (std::uint32_t i = 0; i < size; i += 4) {
                const auto* word = read(at + i);
                if (!word) return false;
                const auto* bytes = reinterpret_cast<const unsigned char*>(word);
                guest.insert(guest.end(), bytes, bytes + 4);
            }
            return true;
        };
        guest.clear();
        bool all = !config.verify && add(pc, block.guest_size);
        for (std::uint32_t i = 0; all && i < block.fix_count; i++) {
            const StoredFix& fix = block.fixes[i];
            if (fix.kind == StoredFix::Guest) all = add(fix.target, fix.offset);
        }
        if (all) config.cache->add(key(block.location), block, guest);
        pieces.clear();
    }
    std::uint64_t GetCNTPCT() override {
        timespec now;
        clock_gettime(CLOCK_MONOTONIC, &now);
        return std::uint64_t(now.tv_sec) * counter_frequency + now.tv_nsec;
    }
};

a64_cpu* a64_create(const a64_config* config) try {
    if (!config || config->size != sizeof(a64_config) || !config->svc || (config->cache && !config->stable)) {
        return nullptr;
    }
    auto* cpu = new a64_cpu;
    cpu->config = *config;
    A64::UserConfig c{};
    c.callbacks = cpu;
    c.global_monitor = &monitor;
    c.tpidr_el0 = &cpu->tpidr;
    c.tpidrro_el0 = &cpu->tpidrro;
    c.cntfrq_el0 = counter_frequency;
    c.fastmem_pointer = 0;
    c.fastmem_address_space_bits = 64;
    c.fastmem_exclusive_access = true;
    // A bad address is a fault of the guest, not a reason for a slower access.
    c.recompile_on_fastmem_failure = false;
    c.recompile_on_exclusive_fastmem_failure = false;
    c.define_unpredictable_behaviour = true;
    c.enable_cycle_counting = false;
    c.wall_clock_cntpct = true;
    c.precise_faults = config->exact_faults;
    c.native_calls = config->call != nullptr;
    if (config->cache) {
        c.block_store = cpu;
        c.verify_block_store = config->verify;
    }
    c.code_cache_size = config->cache_size ? config->cache_size : 64 << 20;
    if (config->cache) c.shared_code = config->cache->code[config->exact_faults != 0];
    try {
        cpu->jit.emplace(c);
    } catch (...) {
        delete cpu;
        return nullptr;
    }
    return cpu;
} catch (...) {
    return nullptr;
}

void a64_destroy(a64_cpu* cpu) { delete cpu; }

int a64_run(a64_cpu* cpu) {
    for (;;) {
        const HaltReason why = cpu->jit->Run();
        if (Has(why, HaltReason::UserDefined2)) {
            cpu->jit->SetPC(cpu->fault);
            return cpu->reason;
        }
        if (Has(why, HaltReason::UserDefined1)) {
            return A64_STOPPED;
        }
    }
}

void a64_stop(a64_cpu* cpu) { cpu->jit->HaltExecution(HaltReason::UserDefined1); }

int a64_fault(a64_cpu* cpu, uint64_t* ip) {
    std::uint64_t pc;
    const void* next = cpu->jit->Fault(reinterpret_cast<const void*>(*ip), pc);
    if (!next) {
        return 0;
    }
    cpu->halt(A64_FAULT, pc);
    *ip = reinterpret_cast<std::uint64_t>(next);
    return 1;
}

uint64_t a64_get(const a64_cpu* cpu, int reg) {
    switch (reg) {
    case A64_SP: return cpu->jit->GetSP();
    case A64_PC: return cpu->jit->GetPC();
    case A64_NZCV: return cpu->jit->GetPstate() & 0xf0000000;
    case A64_FPCR: return cpu->jit->GetFpcr();
    case A64_FPSR: return cpu->jit->GetFpsr();
    case A64_TPIDR: return cpu->tpidr;
    case A64_TPIDRRO: return cpu->tpidrro;
    default: return reg >= 0 && reg < 31 ? cpu->jit->GetRegister(reg) : 0;
    }
}

void a64_set(a64_cpu* cpu, int reg, uint64_t value) {
    switch (reg) {
    case A64_SP: cpu->jit->SetSP(value); break;
    case A64_PC: cpu->jit->SetPC(value); break;
    case A64_NZCV: cpu->jit->SetPstate(value & 0xf0000000); break;
    case A64_FPCR: cpu->jit->SetFpcr(value); break;
    case A64_FPSR: cpu->jit->SetFpsr(value); break;
    case A64_TPIDR: cpu->tpidr = value; break;
    case A64_TPIDRRO: cpu->tpidrro = value; break;
    default:
        if (reg >= 0 && reg < 31) {
            cpu->jit->SetRegister(reg, value);
        }
    }
}

void a64_get_vector(const a64_cpu* cpu, int reg, uint64_t value[2]) {
    const auto v = cpu->jit->GetVector(reg & 31);
    value[0] = v[0];
    value[1] = v[1];
}

void a64_set_vector(a64_cpu* cpu, int reg, const uint64_t value[2]) { cpu->jit->SetVector(reg & 31, {value[0], value[1]}); }

uint64_t* a64_registers(a64_cpu* cpu) { return cpu->jit->RegisterFile(); }

uint64_t (*a64_vectors(a64_cpu* cpu))[2] { return reinterpret_cast<uint64_t(*)[2]>(cpu->jit->VectorFile()); }

void a64_discard(a64_cpu* cpu, uint64_t address, size_t length) {
    if (length) {
        cpu->jit->InvalidateCacheRange(address, length);
        // There may be code of the other kind too, and no thread that has it now.
        if (cpu->config.cache) A64::InvalidateSharedCode(cpu->config.cache->code[!cpu->config.exact_faults].get(), address, length);
    }
}

// A thread may be adding a block while another one forks. The child has only the
// thread that forked, nobody would ever release the lock there.
static std::atomic<a64_cache*> process_cache;

a64_cache* a64_cache_create(void) {
    auto* cache = new (std::nothrow) a64_cache;
    a64_cache* none = nullptr;
    if (cache && process_cache.compare_exchange_strong(none, cache)) {
        static const int guard = pthread_atfork(
            [] { if (auto* c = process_cache.load()) c->hold(); },
            [] { if (auto* c = process_cache.load()) c->release(); },
            [] { if (auto* c = process_cache.load()) c->release(); });
        (void)guard;
    }
    return cache;
}

void a64_cache_destroy(a64_cache* cache) {
    a64_cache* mine = cache;
    process_cache.compare_exchange_strong(mine, nullptr);
    delete cache;
}

int a64_cache_open(a64_cache* cache, int fd, uint64_t owner) try { return cache->open(fd, owner); } catch (...) { return 0; }

int a64_cache_open_sealed(a64_cache* cache, int fd, uint64_t owner, const uint8_t key[32]) try {
    return cache->open_sealed(fd, owner, key);
} catch (...) { return 0; }

void a64_cache_only_read(a64_cache* cache) { cache->only_read(); }

int64_t a64_cache_save(a64_cache* cache, int fd) try { return cache->save(fd); } catch (...) { return -1; }

void a64_cache_counts(a64_cache* cache, uint64_t* reused, uint64_t* added) {
    *reused = cache->reused.load(std::memory_order_relaxed);
    *added = cache->added.load(std::memory_order_relaxed);
}
