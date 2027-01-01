// run FILE [THREADS]: runs a small static ARM64 program with liba64.
// Knows only write, clock_gettime and exit. Exit code 1 ends one thread.
// "run self" tests the interface.
// A64_CACHE=FILE keeps translated code, A64_VERIFY=1 compares it with new
// translations, A64_COUNTS=1 reports how much was taken over.
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <elf.h>
#include <fcntl.h>
#include <functional>
#include <signal.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <thread>
#include <time.h>
#include <ucontext.h>
#include <unistd.h>
#include <vector>

#include "a64.h"

struct Thread { bool ended = false; uint64_t* fault_pc = nullptr; uint64_t go_on = 0; };
static std::function<void()> finish;

static void segv(int n, siginfo_t*, void* context);
static thread_local a64_cpu* faulty;

static void svc(void* user, a64_cpu* cpu, uint32_t) {
    const long n = a64_get(cpu, 8), a = a64_get(cpu, 0), b = a64_get(cpu, 1), c = a64_get(cpu, 2);
    if (n == 64) {
        a64_set(cpu, 0, write(a, (void*)b, c));
    } else if (n == 113) {
        a64_set(cpu, 0, clock_gettime(a, (timespec*)b));
    } else if (n == 5001) {
        // After a fault: its place to *b, go on at a. The page at c is not accessible.
        auto& thread = *(Thread*)user;
        thread.go_on = a; thread.fault_pc = (uint64_t*)b; faulty = cpu;
        struct sigaction action{};
        action.sa_sigaction = segv; action.sa_flags = SA_SIGINFO;
        sigaction(SIGSEGV, &action, nullptr);
        a64_set(cpu, 0, mprotect((void*)c, 4096, PROT_NONE));
    } else if (a) {
        ((Thread*)user)->ended = true;
        a64_stop(cpu);
    } else {
        finish();
        _exit(0);
    }
}

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "line %d: %s\n", __LINE__, #x); exit(1); } } while (0)

static uint64_t hidden;
static int fetch(void*, uint64_t address, uint32_t* word) {
    if (address == hidden) return 0;
    *word = *(uint32_t*)address;
    return 1;
}

static void segv(int n, siginfo_t*, void* context) {
    auto& ip = ((ucontext_t*)context)->uc_mcontext.gregs[REG_RIP];
    uint64_t at = ip;
    if (!a64_fault(faulty, &at)) signal(n, SIG_DFL);
    ip = at;
}

// Accesses that fail, one after the other: the program sees all registers as
// before the instruction and goes on where it wants.
static void faults(a64_cpu* cpu, uint32_t* code) {
    // mov x0,#1; cmp x0,#1; ldr x5,[x1]; mov x0,#3; cmp x0,#1; ldr wzr,[x1]; movi v3.16b,#5; str x0,[x1],#8;
    // movi v3.16b,#6; mov x0,#4; stp x0,x5,[x1,#-16]!; mov x0,#5; ldadd x0,x6,[x1]; mov x0,#6; cas x5,x0,[x1];
    // mov x0,#7; ldxr x7,[x1]; mov x0,#8; ld1 {v1.16b,v2.16b},[x1]; mov x0,#9; brk #1
    const uint32_t program[] = {0xd2800020, 0xf100041f, 0xf9400025, 0xd2800060, 0xf100041f, 0xb940003f, 0x4f00e4a3, 0xf8008420, 0x4f00e4c3, 0xd2800080,
                                0xa9bf1420, 0xd28000a0, 0xf8200026, 0xd28000c0, 0xc8a57c20, 0xd28000e0, 0xc85f7c27, 0xd2800100, 0x4c40a021, 0xd2800120,
                                0xd4200020};
    memcpy(code, program, sizeof program);
    struct sigaction action{};
    action.sa_sigaction = segv; action.sa_flags = SA_SIGINFO; faulty = cpu;
    sigaction(SIGSEGV, &action, nullptr);
    alignas(16) uint64_t room[8] = {};
    const struct { int at; uint64_t x0, flags, v3; } expected[] = {
        {2, 1, 0x60000000, 0}, {5, 3, 0x20000000, 0}, {7, 3, 0x20000000, 5}, {10, 4, 0x20000000, 6}, {12, 5, 0x20000000, 6},
        {14, 6, 0x20000000, 6}, {16, 7, 0x20000000, 6}, {18, 8, 0x20000000, 6}};
    const uint64_t none[2] = {0, 0};
    a64_set_vector(cpu, 3, none);
    a64_set(cpu, A64_PC, (uint64_t)code);
    for (const auto& e : expected) {
        const uint64_t bad = 0x40;
        a64_set(cpu, 1, bad);
        CHECK(a64_run(cpu) == A64_FAULT && a64_get(cpu, A64_PC) == (uint64_t)(code + e.at));
        uint64_t v[2];
        a64_get_vector(cpu, 3, v);
        CHECK(a64_get(cpu, 0) == e.x0 && a64_get(cpu, 1) == bad && a64_get(cpu, A64_NZCV) == e.flags && (v[0] & 255) == e.v3);
        // Once more, now with memory. Then to the next one.
        a64_set(cpu, 1, (uint64_t)(room + 4));
        const uint32_t next = code[e.at + 1];
        code[e.at + 1] = 0xd4200020;
        a64_discard(cpu, (uint64_t)(code + e.at + 1), 4);
        CHECK(a64_run(cpu) == A64_BREAKPOINT && a64_get(cpu, A64_PC) == (uint64_t)(code + e.at + 1));
        CHECK(a64_get(cpu, 1) == (uint64_t)(room + 4) + (e.at == 7 ? 8 : e.at == 10 ? -16 : 0));
        code[e.at + 1] = next;
        a64_discard(cpu, (uint64_t)(code + e.at + 1), 4);
    }
    CHECK(a64_run(cpu) == A64_BREAKPOINT && a64_get(cpu, A64_PC) == (uint64_t)(code + 20) && a64_get(cpu, 0) == 9);
    signal(SIGSEGV, SIG_DFL);
}

// Native functions called without leaving a64_run.
struct Native { int calls = 0; uint32_t* code; };
static int native(void* user, a64_cpu* cpu, uint64_t pc) {
    auto& n = *(Native*)user;
    CHECK(pc == hidden && a64_get(cpu, A64_PC) == hidden);
    const uint64_t back = a64_get(cpu, 30), x0 = a64_get(cpu, 0);
    n.calls++;
    if (x0 == 100) return 0;
    if (x0 == 50) a64_stop(cpu);
    if (x0 % 10 == 3) {
        // The function calls the guest, which calls a function. Afterwards no translation is left.
        a64_set(cpu, 0, 7);
        a64_set(cpu, A64_PC, (uint64_t)(n.code + 16));
        CHECK(a64_run(cpu) == A64_BREAKPOINT && a64_get(cpu, A64_PC) == (uint64_t)(n.code + 20) && a64_get(cpu, 0) == 9);
        a64_discard(cpu, 0, SIZE_MAX);
    }
    a64_set(cpu, 0, x0 + 1);
    a64_set(cpu, 30, back);
    a64_set(cpu, A64_PC, back);
    return 1;
}

static void calls(uint32_t* code) {
    Native n;
    n.code = code;
    a64_config c{};
    c.size = sizeof c; c.user = &n; c.svc = svc; c.fetch = fetch; c.call = native; c.exact_faults = 1;
    a64_cpu* cpu = a64_create(&c);
    CHECK(cpu);
    // 0: blr x2; add x3,x3,x0; cmp x0,x4; b.ne 0; brk #1
    const uint32_t loop[] = {0xd63f0040, 0x8b000063, 0xeb04001f, 0x54ffffa1, 0xd4200020};
    // 16: mov x5,x30; blr x2; add x0,x0,#1; mov x30,x5; brk #1
    const uint32_t inner[] = {0xaa1e03e5, 0xd63f0040, 0x91000400, 0xaa0503fe, 0xd4200020};
    memcpy(code, loop, sizeof loop);
    memcpy(code + 16, inner, sizeof inner);
    a64_set(cpu, 2, hidden); a64_set(cpu, 4, 40); a64_set(cpu, A64_PC, (uint64_t)code);
    CHECK(a64_run(cpu) == A64_BREAKPOINT && a64_get(cpu, A64_PC) == (uint64_t)(code + 4));
    CHECK(a64_get(cpu, 0) == 40 && a64_get(cpu, 3) == 820 && n.calls == 44);
    // Stopping inside the function: a64_run returns behind the call.
    a64_set(cpu, 4, 200); a64_set(cpu, A64_PC, (uint64_t)code);
    CHECK(a64_run(cpu) == A64_STOPPED && a64_get(cpu, 0) == 51 && a64_get(cpu, A64_PC) == (uint64_t)(code + 1));
    CHECK(a64_run(cpu) == A64_NO_CODE && a64_get(cpu, 0) == 100 && a64_get(cpu, A64_PC) == hidden);
    a64_destroy(cpu);
}

// A short function becomes part of the block that calls it, and changes with it.
static void follows(uint32_t* code) {
    Thread thread;
    a64_config c{};
    c.size = sizeof c; c.user = &thread; c.svc = svc; c.fetch = fetch;
    c.stable = [](void*, uint64_t) { return 1; };
    c.cache = a64_cache_create();
    CHECK(c.cache);
    a64_cpu* cpu = a64_create(&c);
    // 0: mov x0,#1; bl 512; add x0,x0,#1; bl 512; brk #1    512: add x0,x0,#2; cbz x1,+8; add x0,x0,#4; ret
    const uint32_t caller[] = {0xd2800020, 0x940001ff, 0x91000400, 0x940001fd, 0xd4200020};
    const uint32_t leaf[] = {0x91000800, 0xb4000041, 0x91001000, 0xd65f03c0};
    memcpy(code, caller, sizeof caller);
    memcpy(code + 512, leaf, sizeof leaf);
    const auto go = [&](a64_cpu* on, uint64_t x1) {
        a64_set(on, 1, x1); a64_set(on, A64_PC, (uint64_t)code);
        CHECK(a64_run(on) == A64_BREAKPOINT && a64_get(on, A64_PC) == (uint64_t)(code + 4) && a64_get(on, 30) == (uint64_t)(code + 4));
        return a64_get(on, 0);
    };
    CHECK(go(cpu, 0) == 6 && go(cpu, 1) == 14 && go(cpu, 0) == 6);
    code[512] = 0x91004000;  // add x0,x0,#16
    // Another thread has the same blocks. None stays whose function has changed.
    a64_cpu* other = a64_create(&c);
    CHECK(go(other, 0) == 6);
    a64_discard(cpu, (uint64_t)(code + 512), 4);
    CHECK(go(other, 0) == 34 && go(cpu, 0) == 34 && go(cpu, 1) == 42);
    // The same for a thread with exact faults, whose blocks are others.
    c.exact_faults = 1;
    a64_cpu* exact = a64_create(&c);
    CHECK(go(exact, 0) == 34);
    a64_destroy(exact);
    code[512] = 0x91008000;  // add x0,x0,#32
    a64_discard(cpu, (uint64_t)(code + 512), 4);
    exact = a64_create(&c);
    CHECK(go(exact, 0) == 66 && go(other, 0) == 66);
    a64_destroy(exact);
    code[512] = 0x91004000;
    a64_discard(cpu, (uint64_t)(code + 512), 4);
    c.exact_faults = 0;
    CHECK(go(cpu, 1) == 42);
    uint64_t reused, before, added;
    a64_cache_counts(c.cache, &reused, &before);
    a64_cpu* third = a64_create(&c);
    CHECK(go(third, 1) == 42);
    a64_cache_counts(c.cache, &reused, &added);
    CHECK(before && added == before);
    a64_destroy(cpu); a64_destroy(other); a64_destroy(third);
    a64_cache_destroy(c.cache);
}

// A function changes the code behind its call. The return must not lead to the
// old version, no matter which thread drops that.
struct Returns { uint32_t* code; a64_cpu* by; bool change; };
static void returns(uint32_t* code) {
    Returns now{code, nullptr, false};
    a64_config c{};
    c.size = sizeof c; c.user = &now;
    c.svc = [](void* user, a64_cpu*, uint32_t) {
        auto& r = *(Returns*)user;
        if (!r.change) return;
        r.code[1] += 1 << 5;
        std::thread([&] { a64_discard(r.by, (uint64_t)(r.code + 1), 4); }).join();
    };
    for (const bool cached : {true, false}) {
        c.cache = cached ? a64_cache_create() : nullptr;
        c.stable = [](void*, uint64_t) { return 0; };
        a64_cpu* cpu = a64_create(&c);
        a64_cpu* other = a64_create(&c);
        // 0: bl 16; mov x1,#1; brk #1    16: svc; ret
        code[0] = 0x94000010; code[1] = 0xd2800021; code[2] = 0xd4200020; code[16] = 0xd4000001; code[17] = 0xd65f03c0;
        uint64_t expected = 1;
        for (int round = 0; round < 12; round++) {
            now.change = round % 3 == 2;
            expected += now.change;
            now.by = cached && round % 2 ? other : cpu;
            a64_set(cpu, A64_PC, (uint64_t)code);
            CHECK(a64_run(cpu) == A64_BREAKPOINT && a64_get(cpu, 1) == expected);
        }
        a64_destroy(cpu); a64_destroy(other);
        if (cached) a64_cache_destroy(c.cache);
    }
}

// Threads run code while others change it, until the memory for translations
// has been full several times. Nobody may see a version that was dropped before.
static void changes() {
    constexpr int functions = 2048, size = 16, runners = 4;
    auto* code = (uint32_t*)mmap(0, functions * size * 4, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    // mov x10,#version; cmp x0,x10; csel x0,x0,x10,hi; cmp x1,x10; csel x1,x1,x10,lo; cbz x2,(end); b (next one)
    const auto version = [](uint32_t v) { return 0xd280000a | v << 5; };
    for (int i = 0; i < functions; i++) {
        const uint32_t f[] = {version(1), 0xeb0a001f, 0x9a8a8000, 0xeb0a003f, 0x9a8a3021, 0xb4000042, 0x1400000a, 0xd4200020};
        memcpy(code + i * size, f, sizeof f);
    }
    code[(functions - 1) * size + 6] = 0xd4200020;
    Thread thread;
    a64_config c{};
    c.size = sizeof c; c.user = &thread; c.svc = svc; c.cache_size = 8 << 20;
    c.stable = [](void*, uint64_t) { return 0; };
    c.cache = a64_cache_create();
    a64_cpu* keeper = a64_create(&c);
    std::atomic<uint32_t> done{1};
    std::atomic<bool> end{false};
    std::vector<std::thread> all;
    for (int t = 0; t < runners; t++) all.emplace_back([&, t] {
        a64_config mine = c;
        mine.exact_faults = t & 1;
        a64_cpu* cpu = a64_create(&mine);
        CHECK(cpu);
        for (unsigned n = t; !end; n++) {
            const uint32_t before = done;
            a64_set(cpu, 0, 0); a64_set(cpu, 1, ~0ull); a64_set(cpu, 2, 1);
            a64_set(cpu, A64_PC, (uint64_t)(code + n * 37 % functions * size));
            CHECK(a64_run(cpu) == A64_BREAKPOINT);
            const uint32_t after = done;
            CHECK(a64_get(cpu, 0) <= after + 1 && a64_get(cpu, 1) >= before);
        }
        a64_destroy(cpu);
    });
    for (uint32_t v = 2; v < 400; v++) {
        for (int i = 0; i < functions; i++) __atomic_store_n(code + i * size, version(v), __ATOMIC_RELEASE);
        // One range, or many small ones.
        if (v % 8) a64_discard(keeper, (uint64_t)code, functions * size * 4);
        else for (int i = 0; i < functions; i++) a64_discard(keeper, (uint64_t)(code + i * size), 4);
        done = v;
    }
    end = true;
    for (auto& t : all) t.join();
    a64_destroy(keeper);
    a64_cache_destroy(c.cache);
    munmap(code, functions * size * 4);
}

static void self() {
    auto* code = (uint32_t*)mmap(0, 1 << 16, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    Thread thread;
    a64_config c{};
    CHECK(!a64_create(&c));
    c.size = sizeof c; c.user = &thread; c.svc = svc; c.fetch = fetch; c.exact_faults = 1;
    a64_cpu* cpu = a64_create(&c);
    CHECK(cpu);
    for (int i = 0; i < 40; i++) {
        a64_set(cpu, i, i == A64_NZCV ? 0xa0000000 : i == A64_FPCR ? 1 << 24 : i == A64_FPSR ? 1 << 27 : 0x1000 + i);
        if (i == A64_TPIDRRO) break;
    }
    CHECK(a64_get(cpu, 18) == 0x1012 && a64_get(cpu, A64_SP) == 0x101f && a64_get(cpu, A64_NZCV) == 0xa0000000);
    CHECK(a64_get(cpu, A64_FPCR) == 1 << 24 && a64_get(cpu, A64_FPSR) == 1 << 27);
    // mrs x0,tpidrro_el0; mrs x1,tpidr_el0; mov x18,#7; blr x2; brk #1
    const uint32_t a[] = {0xd53bd060, 0xd53bd041, 0xd28000f2, 0xd63f0040, 0xd4200020};
    memcpy(code, a, sizeof a);
    hidden = (uint64_t)getpid;
    a64_set(cpu, A64_PC, (uint64_t)code);
    a64_set(cpu, 2, hidden);
    CHECK(a64_run(cpu) == A64_NO_CODE && a64_get(cpu, A64_PC) == hidden && a64_get(cpu, 30) == (uint64_t)(code + 4));
    CHECK(a64_get(cpu, 0) == 0x1000 + A64_TPIDRRO && a64_get(cpu, 1) == 0x1000 + A64_TPIDR && a64_get(cpu, 18) == 7);
    a64_set(cpu, A64_PC, a64_get(cpu, 30));
    CHECK(a64_run(cpu) == A64_BREAKPOINT && a64_get(cpu, A64_PC) == (uint64_t)(code + 4));
    // Code that changes itself: mov w0,#1; str w3,[x4]; ic ivau,x4; dsb ish; isb; add w1,w1,w0; b.
    const uint32_t b[] = {0x52800020, 0x0b000021, 0xb9000083, 0xd50b7524, 0xd5033b9f, 0xd5033fdf, 0xf10004a5, 0x54ffff21, 0xd4200000};
    memcpy(code + 64, b, sizeof b);
    a64_set(cpu, 1, 0);
    a64_set(cpu, 3, 0x528000a0);  // mov w0,#5
    a64_set(cpu, 4, (uint64_t)(code + 64));
    a64_set(cpu, 5, 3);
    a64_set(cpu, A64_PC, (uint64_t)(code + 64));
    CHECK(a64_run(cpu) == A64_BREAKPOINT && a64_get(cpu, 1) == 11);
    // The same without the instruction, as after mapping another library.
    code[64] = 0x528000e0;  // mov w0,#7
    code[67] = code[68] = code[69] = 0xd503201f;
    a64_discard(cpu, (uint64_t)(code + 64), 64);
    a64_set(cpu, 1, 0); a64_set(cpu, 3, 0x528000e0); a64_set(cpu, 5, 1); a64_set(cpu, A64_PC, (uint64_t)(code + 64));
    CHECK(a64_run(cpu) == A64_BREAKPOINT && a64_get(cpu, 1) == 7);
    code[128] = 0;  // udf
    a64_set(cpu, A64_PC, (uint64_t)(code + 128));
    CHECK(a64_run(cpu) == A64_UNDEFINED && a64_get(cpu, A64_PC) == (uint64_t)(code + 128));
    code[192] = 0x14000000;  // b .
    a64_set(cpu, A64_PC, (uint64_t)(code + 192));
    std::thread other([&] { usleep(50000); a64_stop(cpu); });
    CHECK(a64_run(cpu) == A64_STOPPED && a64_get(cpu, A64_PC) == (uint64_t)(code + 192));
    other.join();
    // An operation with -1 changes no bits, but its flags are not those of the addition before it.
    // mov x1,#-1; adds x2,x3,x4; ands x0,x2,x1; mrs x5,nzcv; adds x2,x3,x4; ands x0,x1,x2; mrs x6,nzcv;
    // adds w2,w3,w4; ands w0,w2,w1; mrs x7,nzcv; brk #1
    const uint32_t d[] = {0x92800001, 0xab040062, 0xea010040, 0xd53b4205, 0xab040062, 0xea020020, 0xd53b4206,
                          0x2b040062, 0x6a010040, 0xd53b4207, 0xd4200020};
    memcpy(code + 256, d, sizeof d);
    a64_set(cpu, 3, 0xc0000000c0000000); a64_set(cpu, 4, 0xc0000000c0000000); a64_set(cpu, A64_PC, (uint64_t)(code + 256));
    CHECK(a64_run(cpu) == A64_BREAKPOINT && a64_get(cpu, 0) == 0x80000000);
    CHECK(a64_get(cpu, 5) == 0x80000000 && a64_get(cpu, 6) == 0x80000000 && a64_get(cpu, 7) == 0x80000000);
    uint64_t v[2] = {1, 2}, w[2];
    a64_set_vector(cpu, 31, v); a64_get_vector(cpu, 31, w);
    CHECK(w[0] == 1 && w[1] == 2);
    faults(cpu, code + 512);
    a64_destroy(cpu);
    calls(code + 1024);
    follows(code + 4096);
    returns(code + 6144);
    changes();
    puts("interface ok");
}

int main(int argc, char** argv) {
    if (argc < 2) return 2;
    if (!strcmp(argv[1], "self")) return self(), 0;
    const int fd = open(argv[1], O_RDONLY);
    struct stat s;
    if (fd < 0 || fstat(fd, &s)) return perror(argv[1]), 1;
    auto* f = (char*)mmap(0, s.st_size, PROT_READ, MAP_PRIVATE, fd, 0);
    auto* e = (Elf64_Ehdr*)f;
    auto* p = (Elf64_Phdr*)(f + e->e_phoff);
    for (int i = 0; i < e->e_phnum; i++) {
        if (p[i].p_type != PT_LOAD) continue;
        const unsigned long lo = p[i].p_vaddr & ~4095ul, hi = (p[i].p_vaddr + p[i].p_memsz + 4095) & ~4095ul;
        if (mmap((void*)lo, hi - lo, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0) == MAP_FAILED) return perror("map"), 1;
        memcpy((void*)p[i].p_vaddr, f + p[i].p_offset, p[i].p_filesz);
    }
    a64_cache* cache = nullptr;
    int kept = -1;
    if (const char* name = getenv("A64_CACHE")) {
        CHECK((kept = open(name, O_RDWR | O_CREAT, 0600)) >= 0);
        CHECK(cache = a64_cache_create());
        if (const char* text = getenv("A64_KEY")) {
            uint8_t key[32] = {};
            memcpy(key, text, strnlen(text, sizeof key));
            a64_cache_open_sealed(cache, kept, 7, key);
            // Without the key it can use the file, but not add to it.
            if (getenv("A64_FORGET")) a64_cache_only_read(cache);
        } else a64_cache_open(cache, kept, 7);
    }
    finish = [=] {
        if (!cache) return;
        const int64_t saved = a64_cache_save(cache, kept);
        CHECK(getenv("A64_FORGET") ? saved < 0 : getenv("A64_VERIFY") || saved > 0);
        uint64_t reused, added;
        a64_cache_counts(cache, &reused, &added);
        if (getenv("A64_COUNTS")) fprintf(stderr, "%lu reused, %lu added\n", (long)reused, (long)added);
    };
    std::vector<std::thread> all;
    for (int id = 0; id < (argc > 2 ? atoi(argv[2]) : 1); id++) all.emplace_back([=] {
        Thread thread;
        a64_config c{};
        c.size = sizeof c; c.user = &thread; c.svc = svc;
        c.cache = cache; c.stable = [](void*, uint64_t) { return 1; }; c.verify = !!getenv("A64_VERIFY"); c.exact_faults = !!getenv("A64_EXACT");
        a64_cpu* cpu = a64_create(&c);
        auto* stack = (char*)mmap(0, 8 << 20, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        a64_set(cpu, A64_SP, (uint64_t)stack + (8 << 20) - 64);
        a64_set(cpu, A64_PC, e->e_entry);
        a64_set(cpu, 0, id);
        while (!thread.ended) {
            const int why = a64_run(cpu);
            if (why == A64_FAULT && thread.fault_pc) {
                *thread.fault_pc = a64_get(cpu, A64_PC);
                a64_set(cpu, A64_PC, thread.go_on);
                continue;
            }
            if (why != A64_STOPPED) {
                const unsigned long pc = a64_get(cpu, A64_PC);
                fprintf(stderr, "stopped (%d) at %lx: %08x\n", why, pc, *(uint32_t*)pc);
                _exit(4);
            }
        }
        a64_destroy(cpu);
    });
    for (auto& t : all) t.join();
    finish();
}
