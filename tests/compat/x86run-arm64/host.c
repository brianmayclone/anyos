/* Runs guest.c through libx86run on a Linux host and checks what it does.
 * host GUEST.BIN 32|64 [unordered] [time] */
#define _GNU_SOURCE
#include "tasks.h"
#include "x86run.h"
#include "marked.h"
#include "divisions.h"
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <time.h>
#include <ucontext.h>
#include <unistd.h>
#include "times.h"

enum { BASE = 0x10000000, SPACE = 4 << 20, TASK = BASE + (1 << 20), STACKS = BASE + (3 << 20), STACK = 1 << 16, HOLE = 0x20000000 };

static x86_process *process;
static x86_config config;
static uint8_t *const space_end = (uint8_t *)BASE + SPACE;
static struct task *task = (struct task *)(uintptr_t)TASK;
static int wide, failed, unaligned;
static _Thread_local x86_thread *current;

static int lost_marks, seen_marks;
static void note_mark(void) {
    lost_marks += !mark_kept();
}

static void check(const char *name, int good) {
    printf("%s %d bit: %s\n", good ? "PASS" : "FAIL", wide ? 64 : 32, name);
    failed |= !good;
}

static int on_call(void *user, x86_thread *thread) {
    (void)user;
    note_mark();
    x86_state s;
    x86_get_state(thread, &s);
    uint64_t a = s.reg[wide ? X86_RDI : X86_RBX];
    if (s.reg[X86_RAX] == CALL_EXIT) {
        mark();
        return 1;
    }
    if (s.reg[X86_RAX] == CALL_FORGET) x86_invalidate(process, a, 16);
    s.reg[X86_RAX] = a + 3;
    x86_set_state(thread, &s);
    mark();
    return 0;
}

static int executable(void *user, uint64_t address, uint64_t *start, uint64_t *size, int *writable) {
    (void)user;
    note_mark();
    *start = BASE, *size = SPACE, *writable = 0;
    return address >= BASE && address < BASE + SPACE;
}

/* Whether the fault comes from a write. */
static uint32_t writes(const void *records) {
    const struct _aarch64_ctx *at = records;
    while (at->magic && at->magic != ESR_MAGIC) at = (const void *)((const char *)at + at->size);
    return at->magic && ((const struct esr_context *)at)->esr >> 6 & 1;
}

static void on_fault(int number, siginfo_t *info, void *context) {
    mcontext_t *m = &((ucontext_t *)context)->uc_mcontext;
    struct fpsimd_context *v = (void *)m->__reserved;
    x86_host h = {.sp = m->sp, .pc = m->pc, .pstate = m->pstate};
    memcpy(h.x, m->regs, sizeof h.x);
    memcpy(h.v, v->vregs, sizeof h.v);
    int odd = number == SIGBUS && info->si_code == BUS_ADRALN;
    enum x86_fault_kind kind = odd ? X86_FAULT_ALIGNMENT : number == SIGTRAP ? X86_FAULT_BREAK : X86_FAULT_ACCESS;
    unaligned += odd;
    lost_marks += m->regs[18] != MARK, seen_marks++;
    if (!current || x86_fault(current, &h, kind, (uintptr_t)info->si_addr, 4 | writes(v) << 1) != X86_RESUME) {
        dprintf(2, "signal %d at %llx for address %p\n", number, m->pc, info->si_addr);
        _exit(3);
    }
    m->sp = h.sp, m->pc = h.pc, m->pstate = h.pstate;
    memcpy(m->regs, h.x, sizeof h.x);
    memcpy(v->vregs, h.v, sizeof h.v);
}

static x86_thread *start(int test, int stack) {
    x86_state s = {.rip = BASE, .eflags = 0x202, .mxcsr = 0x1f80, .x87_control = 0x37f};
    s.reg[X86_RSP] = STACKS + (stack + 1) * STACK - 8;
    s.reg[wide ? X86_RDI : X86_RAX] = TASK;
    s.reg[wide ? X86_RSI : X86_RDX] = test;
    s.fs_base = s.gs_base = TASK + 4096;
    return x86_thread_create(process, &s, NULL);
}

static x86_event run(int test, u32 rounds) {
    memset(task, 0, sizeof *task);
    task->rounds = rounds, task->hole = HOLE;
    if (test == SEGMENT) task->cells[2] = 4711;
    x86_event e;
    current = start(test, 0);
    mark();
    x86_run(current, &e);
    note_mark();
    return e;
}

static void end(void) {
    x86_thread_destroy(current);
    current = NULL;
}

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static void *worker(void *data) {
    x86_event e;
    current = start(((int *)data)[0], ((int *)data)[1]);
    mark();
    x86_run(current, &e);
    note_mark();
    if (e.reason != X86_CALL) task->result += 1000000;
    end();
    return NULL;
}

static void together(int first, int second, u32 rounds) {
    pthread_t threads[2];
    int plan[2][2] = {{first, 0}, {second, 1}};
    memset(task, 0, sizeof *task);
    task->rounds = rounds;
    for (int i = 0; i < 2; i++) pthread_create(&threads[i], NULL, worker, plan[i]);
    for (int i = 0; i < 2; i++) pthread_join(threads[i], NULL);
}

/* The best of some runs of each part, since the first one also translates. */
static void times(void) {
    static struct task native;
    for (int i = 0; i < PARTS; i++) {
        double own[REPEATS], guest[REPEATS];
        for (int again = 0; again < REPEATS; again++) {
            memset(&native, 0, sizeof native);
            native.rounds = ROUNDS;
            double begin = now();
            part(&native, i);
            double middle = now();
            own[again] = middle - begin;
            begin = now();
            run(PART + i, ROUNDS);
            guest[again] = now() - begin;
            end();
            if (task->result != native.result || task->real != native.real) {
                printf("FAIL %s: %llx %a, native %llx %a\n", part_names[i], task->result, task->real, native.result, native.real);
                failed = 1;
            }
        }
        tell("native", i, own), tell("translated", i, guest);
    }
}

static void calculation(void) {
    static struct task native;
    double begin = now();
    run(CALCULATE, 2000000);
    double middle = now();
    end();
    native.rounds = 2000000;
    double again = now();
    calculate(&native);
    double last = now();
    check("calculation", task->result == native.result && task->memory == native.memory && task->real == native.real);
    printf("     %.0f ms, native %.0f ms\n", middle - begin, last - again);
}

/* Stops the guest, or takes its code away, again and again. */
static struct { x86_thread *thread; int stop, end; } other;
static void *disturb(void *unused) {
    while (!__atomic_load_n(&other.end, __ATOMIC_ACQUIRE)) {
        if (other.stop) x86_stop(other.thread);
        else x86_invalidate(process, BASE, TASK - BASE);
        usleep(20);
    }
    return unused;
}

static void disturbed(const char *name, int stop) {
    static struct task native;
    memset(task, 0, sizeof *task);
    memset(&native, 0, sizeof native);
    task->rounds = native.rounds = 5000000;
    calculate(&native);
    x86_state s;
    x86_event e;
    pthread_t thread;
    int stops = 0;
    current = other.thread = start(CALCULATE, 0);
    other.stop = stop, other.end = 0;
    pthread_create(&thread, NULL, disturb, NULL);
    for (mark(), x86_run(current, &e); e.reason == X86_STOP; mark(), x86_run(current, &e), stops++) {
        x86_get_state(current, &s);
        x86_set_state(current, &s);
    }
    __atomic_store_n(&other.end, 1, __ATOMIC_RELEASE);
    pthread_join(thread, NULL);
    end();
    check(name, e.reason == X86_CALL && task->result == native.result && task->memory == native.memory && task->real == native.real &&
                    (!stop || stops > 10));
    if (stop) printf("     %d stops, results %d %d %d\n", stops, task->result == native.result, task->memory == native.memory, task->real == native.real);
}

/* Faults of the program stay its own, also where the translator reads or
 * writes for it. */
static void wrong_access(int what, int access, uint64_t address, uint64_t expected, uint32_t error) {
    static const char *const names[] = {"jump", "load", "store", "80 bit load", "80 bit store", "copy from", "copy to", "fill", "fxsave", "16 byte load", "cmpxchg8b", "locked across pages",
        "test", "compare", "forgotten load", "forgotten 16 byte load", "forgotten 80 bit load", "probe"};
    memset(task, 0, sizeof *task);
    task->rounds = what, task->hole = address;
    uint32_t *before = mmap((void *)(uintptr_t)(HOLE - 4096), 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0);
    if (access >= 0) mmap((void *)(uintptr_t)HOLE, 4096, access, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0);
    x86_event e;
    x86_state s;
    current = start(WRONG, 0);
    mark();
    x86_run(current, &e);
    note_mark();
    x86_get_state(current, &s);
    int same = !before[1023];
    munmap(before, 8192);
    /* A copy may fail at any place of the page, but tells how far it came. */
    int copies = what >= COPY_FROM && what <= FILL;
    int place = copies ? e.address >= expected && e.address < expected + 4096 && s.reg[X86_RCX] == 4096 - (s.reg[what == COPY_FROM ? X86_RSI : X86_RDI] - HOLE)
                       : e.address >= expected && e.address < expected + (what == SAVE ? 512 : 16);
    int good = same && e.reason == X86_FAULT && e.trap == 14 && place && (e.error & ~1u) == error && (what != JUMP || s.rip == address);
    char name[80];
    snprintf(name, sizeof name, "%s, %s page", names[what], access < 0 ? "no" : access == PROT_NONE ? "closed" : "read-only");
    check(name, good);
    if (!good) printf("     reason %d trap %d error %x address %llx rip %llx count %llx\n", e.reason, e.trap, e.error,
        (unsigned long long)e.address, (unsigned long long)s.rip, (unsigned long long)s.reg[X86_RCX]);
    end();
}

static void wrong_accesses(void) {
    for (int what = JUMP; what < WRONGS; what++) {
        int writes = what == STORE || what == STORE80 || what == COPY_TO || what == FILL || what == SAVE || what == LOCKED || what == ACROSS;
        uint32_t error = what == JUMP ? 0x14 : writes ? 6 : 4;
        wrong_access(what, -1, HOLE, HOLE, error);
        wrong_access(what, PROT_NONE, HOLE, HOLE, error);
        if (writes) wrong_access(what, PROT_READ, HOLE, HOLE, error);
    }
    /* mov $x, %eax begins on the last page that may be executed. */
    uint8_t *last = space_end - 2;
    last[0] = 0xb8, last[1] = 1;
    wrong_access(JUMP, -1, (uintptr_t)last, (uintptr_t)space_end, 0x14);
}

/* A thread that somebody wants to end is stopped first, and ends outside of
 * the translator. Then it holds no lock, and the others go on. */
static void *endless(void *result) {
    x86_event e;
    current = other.thread;
    mark();
    x86_run(current, &e);
    note_mark();
    *(int *)result = e.reason == X86_STOP;
    return NULL;
}

static void ended(void) {
    int good = 1;
    for (int i = 0; i < 50; i++) {
        int stopped = 0;
        pthread_t thread;
        memset(task, 0, sizeof *task);
        task->rounds = 0xffffffff;
        other.thread = start(CALCULATE, 1);
        pthread_create(&thread, NULL, endless, &stopped);
        usleep(i * 20);
        x86_stop(other.thread);
        pthread_join(thread, NULL);
        x86_thread_destroy(other.thread);
        good &= stopped;
    }
    run(CALLS, 1000), end();
    check("threads end after a stop", good && task->result == 999 * 500 + 3000);
}

/* Faults of one thread while another one takes the code away. */
static void faults_disturbed(void) {
    memset(task, 0, sizeof *task);
    task->rounds = 3000;
    pthread_t thread;
    x86_event e;
    current = start(ODD, 0);
    other.stop = other.end = 0;
    pthread_create(&thread, NULL, disturb, NULL);
    mark();
    x86_run(current, &e);
    note_mark();
    __atomic_store_n(&other.end, 1, __ATOMIC_RELEASE);
    pthread_join(thread, NULL);
    end();
    check("faults while code is forgotten", e.reason == X86_CALL && task->result == 3000);
}

/* Without memory the translator says so and ends the program, wherever it
 * needed some. */
static void no_memory(void) {
    int ended = 0, told = 0, tries = 0;
    for (int times = 0; times < 4000; times = times * 2 + 1, tries++) {
        int text[2], status = 0;
        char line[200] = "";
        if (pipe(text)) break;
        pid_t child = fork();
        if (!child) {
            dup2(text[1], 2);
            mark_memory(times);
            x86_process *own = x86_process_create(&config);
            process = own;
            run(CALLS, 10);
            _exit(own ? 9 : 8);
        }
        close(text[1]);
        for (size_t size = 0, got; (got = read(text[0], line + size, sizeof line - 1 - size)) > 0 && got < sizeof line;) size += got;
        close(text[0]);
        waitpid(child, &status, 0);
        int enough = WIFEXITED(status) && WEXITSTATUS(status) == 9;
        ended += enough || !WIFEXITED(status) || WEXITSTATUS(status) != 8;
        told += enough || strstr(line, "x86run: no memory") != NULL;
        if (!enough && !strstr(line, "x86run: no memory")) printf("     %d times: status %x, %s\n", times, status, line);
    }
    check("no memory left", ended == tries && told == tries);
}

/* A fault in the translator itself is not one of the guest. */
static void broken(void) {
    current = start(CALLS, 0);
    x86_host h = {.pc = x86_translator(NULL)};
    int own = x86_fault(current, &h, X86_FAULT_ACCESS, 0, 4) == X86_BROKEN;
    h.pc = (uintptr_t)broken;
    check("faults of the translator and of the host", own && x86_fault(current, &h, X86_FAULT_ACCESS, 0, 4) == X86_FOREIGN);
    end();
}

/* No memory may be writable and executable. */
static int separate(void) {
    char line[256];
    int good = 0, bad = 0;
    FILE *maps = fopen("/proc/self/maps", "r");
    while (fgets(line, sizeof line, maps)) {
        bad |= strstr(line, " rwx") != NULL;
        good |= strstr(line, " r-x") != NULL;
    }
    fclose(maps);
    return good && !bad;
}

static void faults(void) {
    x86_state s;
    x86_event e = run(TRAP, 0);
    x86_get_state(current, &s);
    check("INT3", e.reason == X86_TRAP && e.trap == 3 && s.reg[X86_RCX] == 0x1234567);
    check("address after INT3", s.rip == s.reg[X86_RDX]);
    if (s.rip != s.reg[X86_RDX]) printf("     %ld bytes away\n", (long)(s.rip - s.reg[X86_RDX]));
    end();

    e = run(REPAIR, 0);
    x86_get_state(current, &s);
    int right = e.reason == X86_FAULT && e.address == HOLE && e.error == 4 && s.reg[X86_RCX] == 77;
    u32 *hole = mmap((void *)HOLE, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0);
    *hole = 1000;
    mark();
    x86_run(current, &e);
    note_mark();
    check("access again after a fault", right && e.reason == X86_CALL && task->result == 1077);
    munmap(hole, 4096);
    end();
}

/* A processor for ARM64 never fails to divide. */
static void divisions(void) {
    x86_event e;
    memset(task, 0, sizeof *task);
    divisions_choose(task, wide);
    current = start(DIVIDE, 0);
    do {
        mark();
        x86_run(current, &e);
        note_mark();
    } while (e.reason != X86_CALL && divisions_failed(task, current, &e));
    check("divisions", e.reason == X86_CALL && divisions_right(task, wide));
    end();
}

/* The translator chooses its instructions by the identification registers.
 * They must agree with what the system tells about the processor. */
static void processor(void) {
    uint64_t atomics, order;
    __asm__("mrs %0, id_aa64isar0_el1" : "=r"(atomics));
    __asm__("mrs %0, id_aa64isar1_el1" : "=r"(order));
    unsigned long caps = getauxval(AT_HWCAP);
    unsigned lse = atomics >> 20 & 15, rcpc = order >> 20 & 15;
    printf("     atomics %u, load-acquire RCpc %u\n", lse, rcpc);
    /* HWCAP_ATOMICS, HWCAP_LRCPC, HWCAP_ILRCPC and HWCAP_CPUID */
    check("features of the processor", (lse >= 2) == (caps >> 8 & 1) && (rcpc >= 1) == (caps >> 15 & 1)
        && (rcpc >= 2) == (caps >> 26 & 1) && caps >> 11 & 1);
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    wide = atoi(argv[2]) == 64;
    FILE *file = fopen(argv[1], "rb");
    void *space = mmap((void *)BASE, SPACE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0);
    if (space != (void *)BASE) return 5;
    if (!file || !fread(space, 1, TASK - BASE, file)) return 2;
    struct sigaction action = {.sa_sigaction = on_fault, .sa_flags = SA_SIGINFO};
    sigaction(SIGSEGV, &action, NULL);
    sigaction(SIGBUS, &action, NULL);
    sigaction(SIGTRAP, &action, NULL);
    int unordered = argc > 3 && !strcmp(argv[3], "unordered");
    config = (x86_config) {.wide = wide, .unordered = unordered, .on_call = on_call, .executable = executable};
    if (x86_load(marked(x86_linux()))) return 70;
    process = x86_process_create(&config);
    if (!process) return 4;
    if (argc > 3 && !strcmp(argv[argc - 1], "time")) {
        times();
        return failed;
    }

    processor();
    calculation();
    run(CALLS, 1000), end();
    check("calls of the host", task->result == 999 * 500 + 3000);
    faults();
    divisions();
    run(ODD, 2000), end();
    check("atomic access across a cache line", task->result == 2000);
    printf("     %d alignment faults\n", unaligned);
    static struct task native;
    native.rounds = 5000;
    part(&native, UNALIGNED);
    run(PART + UNALIGNED, 5000), end();
    check("words at odd addresses", task->result == native.result && !memcmp(task->cells, native.cells, sizeof native.cells));
    run(CHANGE, 1000), end();
    check("changed code", task->result == 999 * 500);
    run(SEGMENT, 0), end();
    check("thread segment", task->result == 4711);
    disturbed("stopped again and again", 1);
    disturbed("code forgotten again and again", 0);
    together(COUNT, COUNT, 1000000);
    check("two threads count", task->cells[0] == 2000000 && !task->result);
    if (!unordered) {
        together(WRITE, READ, 300000);
        check("two threads keep the order", !task->result);
    }
    /* Without the order this processor shows that the test notices it. */
    together(STREAM, WATCH, 20000000);
    if (!unordered) check("a stream of stores keeps the order", !task->result);
    printf("     %llu loads in the wrong order\n", task->result);
    check("no memory is writable and executable", separate());
    wrong_accesses();
    faults_disturbed();
    ended();
    broken();
    no_memory();
    check("X18 stays as it was", !lost_marks);
    printf("     looked at in %d faults\n", seen_marks);
    x86_process_destroy(process);
    return failed;
}
