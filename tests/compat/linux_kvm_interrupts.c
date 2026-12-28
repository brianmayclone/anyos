/* A busy KVM guest receives every interrupt, and a signal ends KVM_RUN.
 * Virtual machine monitors kick a processor with a signal to give it one.
 * Meanwhile another thread maps and unmaps memory, as graphics cards do.
 *   lxe run /opt/linux_kvm_interrupts
 */
#include <errno.h>
#include <fcntl.h>
#include <linux/kvm.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_kvm_interrupts: FAILED line %d: %s (errno %d)\n", \
    __LINE__, #x, errno); exit(1); } } while (0)
#define SIZE 0x10000

static struct kvm_run *run;

static void kick(int sig) { (void)sig; run->immediate_exit = 1; }

static int vm, stop, maps;

static void *mapper(void *memory) {
    while (!__atomic_load_n(&stop, __ATOMIC_SEQ_CST)) {
        struct kvm_userspace_memory_region slot = {.slot = 40 + maps % 8, .guest_phys_addr = 0x7ffffe000,
            .memory_size = 0x2000, .userspace_addr = (unsigned long)memory};
        CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &slot) == 0);
        slot.memory_size = 0;
        CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &slot) == 0);
        maps++;
        usleep(2000);
    }
    return NULL;
}

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    int sys = open("/dev/kvm", O_RDWR | O_CLOEXEC);
    if (sys < 0) { puts("linux_kvm_interrupts: SKIP, no /dev/kvm"); return 0; }
    vm = ioctl(sys, KVM_CREATE_VM, 0);
    CHECK(vm >= 0);
    unsigned char *ram = mmap(NULL, SIZE, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    CHECK(ram != MAP_FAILED);
    struct kvm_userspace_memory_region slot = {.memory_size = SIZE, .userspace_addr = (unsigned long)ram};
    CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &slot) == 0);
    int cpu = ioctl(vm, KVM_CREATE_VCPU, 0);
    CHECK(cpu >= 0);
    run = mmap(NULL, ioctl(sys, KVM_GET_VCPU_MMAP_SIZE, 0), PROT_READ | PROT_WRITE, MAP_SHARED, cpu, 0);
    CHECK(run != MAP_FAILED);

    /* sti; again: inc dword [0x504]; jmp again */
    static const unsigned char loop[] = {0xfb, 0x66, 0xff, 0x06, 0x04, 0x05, 0xeb, 0xf9};
    /* handler of vector 0x41: inc dword [0x500]; iret */
    static const unsigned char handler[] = {0x66, 0xff, 0x06, 0x00, 0x05, 0xcf};
    memcpy(ram + 0x1000, loop, sizeof(loop));
    memcpy(ram + 0x2000, handler, sizeof(handler));
    ram[0x41 * 4 + 1] = 0x20;
    volatile unsigned *taken = (unsigned *)(ram + 0x500), *spins = (unsigned *)(ram + 0x504);

    struct kvm_sregs sregs;
    CHECK(ioctl(cpu, KVM_GET_SREGS, &sregs) == 0);
    sregs.cs.base = 0;
    sregs.cs.selector = 0;
    sregs.apic_base = 0xfee00900;
    CHECK(ioctl(cpu, KVM_SET_SREGS, &sregs) == 0);
    /* A return without entering the guest reports its state as well. */
    run->immediate_exit = 1;
    CHECK(ioctl(cpu, KVM_RUN, 0) == -1 && errno == EINTR);
    CHECK(run->apic_base == 0xfee00900 && run->cr8 == 0 && !run->if_flag);
    run->immediate_exit = 0;
    struct kvm_regs regs = {.rip = 0x1000, .rsp = 0xff0, .rflags = 2};
    CHECK(ioctl(cpu, KVM_SET_REGS, &regs) == 0);

    /* A halted processor goes on when the monitor says so, without an
     * interrupt. QEMU starts the second processor this way. */
    ram[0x3000] = 0xf4;
    struct kvm_regs halt = {.rip = 0x3000, .rsp = 0xff0, .rflags = 2};
    struct kvm_mp_state state;
    for (int i = 0; i < 2; i++) {
        CHECK(ioctl(cpu, KVM_SET_REGS, &halt) == 0);
        CHECK(ioctl(cpu, KVM_RUN, 0) == 0 && run->exit_reason == KVM_EXIT_HLT);
        CHECK(ioctl(cpu, KVM_GET_MP_STATE, &state) == 0 && state.mp_state == KVM_MP_STATE_RUNNABLE);
    }
    CHECK(ioctl(cpu, KVM_SET_REGS, &regs) == 0);

    /* Memory from malloc, which usually is the heap. */
    char *extra = sbrk(0x3000);
    CHECK(extra != (void *)-1);
    extra += -(unsigned long)extra & 4095;
    sigset_t alarm;
    sigemptyset(&alarm);
    sigaddset(&alarm, SIGALRM);
    pthread_t thread;
    pthread_sigmask(SIG_BLOCK, &alarm, NULL);
    CHECK(pthread_create(&thread, NULL, mapper, extra) == 0);
    pthread_sigmask(SIG_UNBLOCK, &alarm, NULL);

    struct sigaction action = {.sa_handler = kick};
    CHECK(sigaction(SIGALRM, &action, NULL) == 0);
    /* Longer than a signal takes with its lines in the serial log. On a busy
     * host that is 11 ms, and the program would only handle signals. */
    struct itimerval every = {{0, 20000}, {0, 20000}};
    CHECK(setitimer(ITIMER_REAL, &every, NULL) == 0);

    unsigned sent = 0, late = 0, kicks = 0;
    double start = now(), longest = 0;
    while (now() - start < 5) {
        double before = now();
        int rc = ioctl(cpu, KVM_RUN, 0);
        double took = now() - before;
        if (took > longest) longest = took;
        CHECK(rc == 0 ? run->exit_reason == KVM_EXIT_IRQ_WINDOW_OPEN : errno == EINTR);
        kicks += rc != 0;
        run->immediate_exit = 0;
        if (*taken != sent) {
            CHECK(*taken + 1 == sent);
            if (++late > 200) {
                printf("linux_kvm_interrupts: FAILED interrupt %u got lost\n", sent);
                return 1;
            }
            continue;
        }
        late = 0;
        run->request_interrupt_window = !run->ready_for_interrupt_injection;
        if (run->ready_for_interrupt_injection) {
            struct kvm_interrupt irq = {.irq = 0x41};
            CHECK(ioctl(cpu, KVM_INTERRUPT, &irq) == 0);
            sent++;
        }
    }
    __atomic_store_n(&stop, 1, __ATOMIC_SEQ_CST);
    pthread_join(thread, NULL);
    printf("interrupts %u, kicks %u, maps %d, spins %u, longest run %.1f ms\n", sent, kicks, maps, *spins, longest * 1000);
    CHECK(maps > 50 && sent > 100 && *spins && longest < 1);
    puts("linux_kvm_interrupts: PASS");
    return 0;
}
