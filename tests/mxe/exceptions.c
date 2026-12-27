/* Faults that reach another thread as messages, as SpiderMonkey does it for
 * WebAssembly: it reads the registers of the thread, changes them and answers. */
#include <mach/mach.h>
#include <mach/thread_act.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

/* Places in the state of a thread, in words of 8 bytes. */
#if defined(__x86_64__)
enum { PC = 16, RESULT = 0, KEPT = 1, LOAD = 3, ILLEGAL = 2, STATE = x86_THREAD_STATE64, STATE_COUNT = 42, FLOATS = x86_FLOAT_STATE64, FLOATS_COUNT = 131, FIRST = 42 };
#define READ(from, result, kept, real) do { register double fp __asm__("xmm0") = real; \
    __asm__ volatile("movq (%%rcx), %%rax" : "=a"(result), "+x"(fp) : "c"(from), "b"(kept) : "memory"); real = fp; } while (0)
#define BAD() __asm__ volatile("ud2")
#else
enum { PC = 32, RESULT = 5, KEPT = 9, LOAD = 4, ILLEGAL = 4, STATE = ARM_THREAD_STATE64, STATE_COUNT = 68, FLOATS = ARM_NEON_STATE64, FLOATS_COUNT = 132, FIRST = 0 };
#define READ(from, result, kept, real) do { register uint64_t out __asm__("x5"); register const void *f __asm__("x1") = (from); \
    register uint64_t k __asm__("x9") = (kept); register double fp __asm__("d0") = real; \
    __asm__ volatile("ldr %0, [%2]" : "=r"(out), "+w"(fp) : "r"(f), "r"(k) : "memory"); result = out; real = fp; } while (0)
#define BAD() __asm__ volatile("udf #0")
#endif

#pragma pack(push, 4)
typedef struct {
    mach_msg_header_t head; mach_msg_body_t body; mach_msg_port_descriptor_t thread, task;
    unsigned char order[8]; int exception; uint32_t count; int64_t code[2]; char trailer[128];
} Request;
typedef struct { mach_msg_header_t head; unsigned char order[8]; int result; } Reply;
#pragma pack(pop)

static mach_port_t port;
static volatile int seen, accept_it = 1, right_shape, others;
static volatile int64_t code[2];
static volatile uint64_t kept;
static volatile mach_port_t who;
static volatile double number;

static int change(Request *r) {
    uint64_t state[STATE_COUNT / 2];
    uint32_t floats[FLOATS_COUNT], n = STATE_COUNT, m = FLOATS_COUNT, few = 4;
    if (thread_get_state(r->thread.name, STATE, (thread_state_t)state, &n) || n != STATE_COUNT) return 0;
    if (thread_get_state(r->thread.name, FLOATS, floats, &m) || m != FLOATS_COUNT) return 0;
    others = thread_get_state(r->thread.name, STATE, (thread_state_t)state, &few) != 0;
    kept = state[KEPT];
    double d;
    memcpy(&d, floats + FIRST, 8);
    number = d;
    d = 2.5;
    memcpy(floats + FIRST, &d, 8);
    if (r->exception == EXC_BAD_ACCESS) { state[RESULT] = 4711; state[PC] += LOAD; } else state[PC] += ILLEGAL;
    return !thread_set_state(r->thread.name, FLOATS, floats, m) && !thread_set_state(r->thread.name, STATE, (thread_state_t)state, n);
}
static void *serve(void *unused) {
    for (;;) {
        Request r;
        if (mach_msg(&r.head, MACH_RCV_MSG, 0, sizeof r, port, 0, MACH_PORT_NULL)) return unused;
        right_shape = r.head.msgh_id == 2405 && r.head.msgh_size == 84 && r.body.msgh_descriptor_count == 2 && r.count == 2 && r.task.name == mach_task_self();
        seen = r.exception; who = r.thread.name; code[0] = r.code[0]; code[1] = r.code[1];
        Reply a;
        memset(&a, 0, sizeof a);
        a.head.msgh_bits = r.head.msgh_bits & 0x1f;
        a.head.msgh_size = sizeof a;
        a.head.msgh_remote_port = r.head.msgh_remote_port;
        a.head.msgh_id = r.head.msgh_id + 100;
        a.result = accept_it && change(&r) ? 0 : 5;
        mach_msg(&a.head, MACH_SEND_MSG, sizeof a, 0, MACH_PORT_NULL, 0, MACH_PORT_NULL);
    }
}
static int want(mach_port_t to) {
    return thread_set_exception_ports(mach_thread_self(), EXC_MASK_BAD_ACCESS | EXC_MASK_BAD_INSTRUCTION, to, (int)(EXCEPTION_DEFAULT | MACH_EXCEPTION_CODES), THREAD_STATE_NONE);
}
static volatile sig_atomic_t caught;
static void handler(int s, siginfo_t *i, void *context) {
    (void)i;
    caught = s;
    ((uint64_t **)context)[6][2 + PC] += LOAD;
}
static void *several(void *number) {
    uint64_t wrong = 0;
    if (want(port)) return (void *)1;
    for (int i = 0; i < 200; i++) {
        uint64_t result = 0; double d = 1;
        READ((void *)(16 + (uintptr_t)number), result, i, d);
        wrong += result != 4711 || d != 2.5;
    }
    return (void *)(uintptr_t)wrong;
}
/* How a child ends that faults. */
static int ends(int with_port, int plain) {
    pid_t p = fork();
    if (!p) {
        uint64_t result; double d = 0;
        /* A port of its own that refuses: the thread that serves did not come along. */
        if (with_port) { pthread_t t; accept_it = 0; mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &port); mach_port_insert_right(mach_task_self(), port, port, MACH_MSG_TYPE_MAKE_SEND); pthread_create(&t, NULL, serve, NULL); if (want(port)) _exit(9); }
        else want(MACH_PORT_NULL);
        if (plain) raise(SIGSEGV); else READ((void *)8, result, 1, d);
        _exit(7);
    }
    int status = 0;
    waitpid(p, &status, 0);
    return WIFSIGNALED(status) ? WTERMSIG(status) : -WEXITSTATUS(status);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    pthread_t t;
    CHECK(!mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &port));
    CHECK(!mach_port_insert_right(mach_task_self(), port, port, MACH_MSG_TYPE_MAKE_SEND));
    pthread_create(&t, NULL, serve, NULL);
    CHECK(!want(port));
    exception_mask_t masks[14]; mach_port_t ports[14]; exception_behavior_t behaviors[14]; thread_state_flavor_t flavors[14]; uint32_t n = 14;
    CHECK(!thread_get_exception_ports(mach_thread_self(), EXC_MASK_BAD_ACCESS | EXC_MASK_BREAKPOINT, masks, &n, ports, behaviors, flavors));
    CHECK(n == 1 && masks[0] == EXC_MASK_BAD_ACCESS && ports[0] == port && flavors[0] == THREAD_STATE_NONE);

    uint64_t result = 0;
    double d = 1.25;
    READ((void *)24, result, 0x123456789abcdefull, d);
    CHECK(result == 4711 && d == 2.5);
    CHECK(right_shape && seen == EXC_BAD_ACCESS && code[0] == KERN_INVALID_ADDRESS && code[1] == 24);
    CHECK(who == mach_thread_self() && kept == 0x123456789abcdefull && number == 1.25 && others);
    BAD();
    CHECK(seen == EXC_BAD_INSTRUCTION);

    pthread_t many[4];
    void *wrong = NULL;
    for (uintptr_t i = 0; i < 4; i++) pthread_create(&many[i], NULL, several, (void *)i);
    for (int i = 0; i < 4; i++) { pthread_join(many[i], &wrong); CHECK(!wrong); }

    /* What the port refuses goes to the handler for the signal. */
    CHECK(ends(1, 0) == SIGSEGV);
    CHECK(ends(0, 0) == SIGSEGV);
    CHECK(ends(0, 1) == SIGSEGV);
    struct sigaction a, old;
    memset(&a, 0, sizeof a);
    a.sa_sigaction = handler;
    a.sa_flags = SA_SIGINFO;
    sigaction(SIGSEGV, &a, &old);
    CHECK(old.sa_handler == SIG_DFL);
    seen = 0;
    READ((void *)24, result, 0, d);
    CHECK(seen == EXC_BAD_ACCESS && !caught);
    accept_it = 0;
    READ((void *)24, result, 0, d);
    CHECK(caught == SIGSEGV);
    caught = seen = 0;
    CHECK(!want(MACH_PORT_NULL));
    READ((void *)24, result, 0, d);
    CHECK(caught == SIGSEGV && !seen);
    sigaction(SIGSEGV, &old, NULL);
    CHECK(ends(0, 0) == SIGSEGV);
    { /* Programs that report crashes set the ports of the process, some stop if they cannot. */
        extern kern_return_t task_swap_exception_ports(mach_port_t, uint32_t, mach_port_t, int, int, uint32_t *, uint32_t *, mach_port_t *, int *, int *), task_set_exception_ports(mach_port_t, uint32_t, mach_port_t, int, int);
        extern kern_return_t task_get_exception_ports(mach_port_t, uint32_t, uint32_t *, uint32_t *, mach_port_t *, int *, int *);
        uint32_t m[14] = {0}, k = 14; mach_port_t p[14] = {0}, own; int b[14] = {0}, f[14] = {0}; const uint32_t mask = EXC_MASK_BAD_ACCESS | EXC_MASK_BREAKPOINT, how = EXCEPTION_DEFAULT | MACH_EXCEPTION_CODES;
        CHECK(!mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &own) && !mach_port_insert_right(mach_task_self(), own, own, MACH_MSG_TYPE_MAKE_SEND));
        CHECK(!task_swap_exception_ports(mach_task_self(), mask, own, (int)how, THREAD_STATE_NONE, m, &k, p, b, f) && k == 0);
        k = 14; CHECK(!task_get_exception_ports(mach_task_self(), EXC_MASK_BAD_ACCESS, m, &k, p, b, f) && k == 1 && m[0] == EXC_MASK_BAD_ACCESS && p[0] == own && b[0] == (int)how);
        k = 14; CHECK(!task_swap_exception_ports(mach_task_self(), mask, MACH_PORT_NULL, 0, 0, m, &k, p, b, f) && k == 2); k = 14; CHECK(!task_get_exception_ports(mach_task_self(), mask, m, &k, p, b, f) && k == 0);
        CHECK(ends(0, 0) == SIGSEGV);
    }
    printf("exceptions: %d checks, %d failures\n", checks, failures);
    return failures != 0;
}
