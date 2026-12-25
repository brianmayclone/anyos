/* A virtual machine takes the memory that it uses, not the memory it has.
 * The Android emulator gives its phone 4 GiB and expects to get by with less.
 *   lxe run /opt/linux_kvm_memory
 */
#include <errno.h>
#include <fcntl.h>
#include <linux/kvm.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_kvm_memory: FAILED line %d: %s (errno %d)\n", \
    __LINE__, #x, errno); exit(1); } } while (0)
#define MIB (1ul << 20)
#define SLOT (1024 * MIB)
#define LOW 3                   /* slots below the devices, from address 0 */
#define STEP (16 * MIB)
#define CPUS 2
#define CLOCK (700 * MIB)

static int sys, vm;

static long free_mib(void) {
    char line[128];
    long kib = -1;
    FILE *f = fopen("/proc/meminfo", "r");
    CHECK(f);
    while (fgets(line, sizeof(line), f))
        if (sscanf(line, "MemFree: %ld", &kib) == 1) break;
    fclose(f);
    CHECK(kib > 0);
    return kib / 1024;
}

static int slot(int number, uint64_t guest, void *user, uint64_t size) {
    struct kvm_userspace_memory_region r = {.slot = number, .guest_phys_addr = guest,
        .memory_size = size, .userspace_addr = (uintptr_t)user};
    return ioctl(vm, KVM_SET_USER_MEMORY_REGION, &r);
}

/* Each processor adds one to a word in every step of the first slots. */
static void *processor(void *arg) {
    long number = (long)arg;
    int cpu = ioctl(vm, KVM_CREATE_VCPU, number);
    CHECK(cpu >= 0);
    struct kvm_run *run = mmap(NULL, ioctl(sys, KVM_GET_VCPU_MMAP_SIZE, 0), PROT_READ | PROT_WRITE, MAP_SHARED, cpu, 0);
    CHECK(run != MAP_FAILED);
    struct kvm_sregs s;
    CHECK(ioctl(cpu, KVM_GET_SREGS, &s) == 0);
    struct kvm_segment flat = {.selector = 8, .present = 1, .type = 11, .s = 1, .g = 1, .db = 1, .limit = 0xffffffff};
    s.cs = flat;
    flat.type = 3;
    flat.selector = 16;
    s.ds = s.es = s.ss = s.fs = s.gs = flat;
    s.cr0 = 0x11;
    CHECK(ioctl(cpu, KVM_SET_SREGS, &s) == 0);
    struct kvm_regs r = {.rip = 0x1000, .rflags = 2, .rdi = 0x2000 + number * 4, .rcx = LOW * SLOT / STEP, .rbx = STEP};
    CHECK(ioctl(cpu, KVM_SET_REGS, &r) == 0);
    int rc;
    do rc = ioctl(cpu, KVM_RUN, 0); while (rc < 0 && errno == EINTR);
    if (rc < 0 || run->exit_reason != KVM_EXIT_HLT) {
        printf("linux_kvm_memory: FAILED processor %ld rc %d errno %d exit %u\n", number, rc, errno, run->exit_reason);
        exit(1);
    }
    CHECK(ioctl(cpu, KVM_GET_REGS, &r) == 0);
    CHECK(r.rcx == 0);
    munmap(run, ioctl(sys, KVM_GET_VCPU_MMAP_SIZE, 0));
    close(cpu);
    return NULL;
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    sys = open("/dev/kvm", O_RDWR | O_CLOEXEC);
    if (sys < 0) { puts("linux_kvm_memory: SKIP, no /dev/kvm"); return 0; }
    long before = free_mib();
    vm = ioctl(sys, KVM_CREATE_VM, 0);
    CHECK(vm >= 0);
    int slots = before / 1024 + 4;
    if (slots > 24) slots = 24;
    char *ram = mmap(NULL, slots * SLOT, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    CHECK(ram != MAP_FAILED);
    for (int i = 0; i < slots; i++)
        CHECK(slot(i, (i < LOW ? i : i + 1) * SLOT, ram + i * SLOT, SLOT) == 0);
    long taken = before - free_mib();
    printf("linux_kvm_memory: %d GiB for the machine, %ld MiB taken\n", slots, taken);
    CHECK(taken < 512);

    /* again: inc dword [edi]; add edi, ebx; dec ecx; jnz again; then switch on
     * the clock, whose page nobody has used yet: mov ecx, 0x4b564d01;
     * xor edx, edx; mov eax, CLOCK + 1; wrmsr; hlt */
    unsigned char code[] = {0xff, 0x07, 0x01, 0xdf, 0x49, 0x75, 0xf9,
        0x89, 0xce, 0xb9, 0x01, 0x4d, 0x56, 0x4b, 0x31, 0xd2, 0xb8, 1, 0, 0, 0, 0x0f, 0x30, 0x89, 0xf1, 0xf4};
    uint32_t clock = CLOCK + 1;
    memcpy(code + 17, &clock, 4);
    memcpy(ram + 0x1000, code, sizeof(code));
    /* Values from before the first use, one also from before a fork. */
    *(uint32_t *)(ram + 0x2000) = 1000;
    *(uint32_t *)(ram + SLOT + 0x2000) = 2000;
    pid_t child = fork();
    CHECK(child >= 0);
    if (!child) {
        *(uint32_t *)(ram + SLOT + 0x2000) = 5;
        _exit(0);
    }
    int status;
    CHECK(waitpid(child, &status, 0) == child && status == 0);

    pthread_t t[CPUS];
    for (long i = 0; i < CPUS; i++) CHECK(pthread_create(&t[i], NULL, processor, (void *)i) == 0);
    for (int i = 0; i < CPUS; i++) CHECK(pthread_join(t[i], NULL) == 0);
    for (uint64_t at = 0; at < LOW * SLOT; at += STEP)
        for (int i = 0; i < CPUS; i++) {
            uint32_t want = 1 + (i ? 0 : at == 0 ? 1000 : at == SLOT ? 2000 : 0);
            uint32_t got = *(uint32_t *)(ram + at + 0x2000 + i * 4);
            if (got != want) {
                printf("linux_kvm_memory: FAILED %#lx processor %d has %u instead of %u\n", (long)at, i, got, want);
                return 1;
            }
        }
    CHECK(*(uint64_t *)(ram + CLOCK + 16) != 0);
    taken = before - free_mib();
    printf("linux_kvm_memory: %ld MiB taken after %lu places\n", taken, LOW * SLOT / STEP);
    CHECK(taken < 1536);

    /* Slots can go and come back, used or not. */
    for (int i = 0; i < slots; i++) CHECK(slot(i, 0, NULL, 0) == 0);
    CHECK(slot(0, 0, ram, SLOT) == 0);
    CHECK(slot(1, SLOT / 2, ram + SLOT, SLOT) == -1);
    close(vm);
    munmap(ram, slots * SLOT);
    puts("linux_kvm_memory: PASS");
    return 0;
}
