// run FILE [THREADS]: runs a small static ARM64 program with liba64.
// Knows only write, clock_gettime and exit. Exit code 1 ends one thread.
// "run self" tests the interface.
// A64_CACHE=FILE keeps translated code, A64_VERIFY=1 compares it with new
// translations, A64_COUNTS=1 reports how much was taken over.
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <elf.h>
#include <fcntl.h>
#include <functional>
#include <sys/mman.h>
#include <sys/stat.h>
#include <thread>
#include <time.h>
#include <unistd.h>
#include <vector>

#include "a64.h"

struct Thread { bool ended = false; };
static std::function<void()> finish;

static void svc(void* user, a64_cpu* cpu, uint32_t) {
    const long n = a64_get(cpu, 8), a = a64_get(cpu, 0), b = a64_get(cpu, 1), c = a64_get(cpu, 2);
    if (n == 64) {
        a64_set(cpu, 0, write(a, (void*)b, c));
    } else if (n == 113) {
        a64_set(cpu, 0, clock_gettime(a, (timespec*)b));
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

static void self() {
    auto* code = (uint32_t*)mmap(0, 1 << 16, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    Thread thread;
    a64_config c{};
    CHECK(!a64_create(&c));
    c.size = sizeof c; c.user = &thread; c.svc = svc; c.fetch = fetch;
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
    a64_destroy(cpu);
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
        a64_cache_open(cache, kept, 7);
    }
    finish = [=] {
        if (!cache) return;
        CHECK(getenv("A64_VERIFY") || a64_cache_save(cache, kept) > 0);
        uint64_t reused, added;
        a64_cache_counts(cache, &reused, &added);
        if (getenv("A64_COUNTS")) fprintf(stderr, "%lu reused, %lu added\n", (long)reused, (long)added);
    };
    std::vector<std::thread> all;
    for (int id = 0; id < (argc > 2 ? atoi(argv[2]) : 1); id++) all.emplace_back([=] {
        Thread thread;
        a64_config c{};
        c.size = sizeof c; c.user = &thread; c.svc = svc;
        c.cache = cache; c.stable = [](void*, uint64_t) { return 1; }; c.verify = !!getenv("A64_VERIFY");
        a64_cpu* cpu = a64_create(&c);
        auto* stack = (char*)mmap(0, 8 << 20, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        a64_set(cpu, A64_SP, (uint64_t)stack + (8 << 20) - 64);
        a64_set(cpu, A64_PC, e->e_entry);
        a64_set(cpu, 0, id);
        while (!thread.ended) {
            const int why = a64_run(cpu);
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
