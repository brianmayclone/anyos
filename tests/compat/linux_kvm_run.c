// Verify reset-vector execution through Linux KVM and LXE's native AVM bridge.
// cc -O2 -Wall -static linux_kvm_run.c -o runprobe
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/kvm.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { perror(#test); return 1; } } while (0)

static int set_cpuid(int sys, int cpu) {
    CHECK(ioctl(sys, KVM_CHECK_EXTENSION, KVM_CAP_EXT_CPUID) > 0);
    const size_t size = sizeof(struct kvm_cpuid2) + 256 * sizeof(struct kvm_cpuid_entry2);
    struct kvm_cpuid2 *table = calloc(1, size);
    CHECK(table);
    table->nent = 1;
    CHECK(ioctl(sys, KVM_GET_SUPPORTED_CPUID, table) == -1 && errno == E2BIG);
    table->nent = 256;
    CHECK(ioctl(sys, KVM_GET_SUPPORTED_CPUID, table) == 0);
    CHECK(ioctl(sys, KVM_CHECK_EXTENSION, KVM_CAP_CLOCKSOURCE) > 0);
    unsigned i, features = table->nent;
    for (i = 0; i < table->nent; i++) {
        if (table->entries[i].function == 0x40000001) features = i;
    }
    CHECK(features < table->nent && (table->entries[features].eax & 9) == 9);
    // A VMM can hide the legacy interface while retaining the modern one.
    table->entries[features].eax &= ~1U;
    for (i = 0; i < table->nent; i++) {
        if (table->entries[i].function == 0x80000002) break;
    }
    CHECK(i < table->nent);
    table->entries[i].eax = 42;
    CHECK(table->nent < 256);
    unsigned desc = table->nent++;
    table->entries[desc] = (struct kvm_cpuid_entry2){
        .function = 2,
        .flags = KVM_CPUID_FLAG_STATEFUL_FUNC | KVM_CPUID_FLAG_STATE_READ_NEXT,
        .eax = 1,
    };
    CHECK(ioctl(cpu, KVM_SET_CPUID2, table) == 0);
    memset(table, 0, size);
    table->nent = 256;
    CHECK(ioctl(cpu, KVM_GET_CPUID2, table) == 0);
    CHECK(i < table->nent && table->entries[i].function == 0x80000002);
    CHECK(table->entries[i].eax == 42);
    CHECK(features < table->nent && (table->entries[features].eax & 9) == 8);
    puts("LXE_KVM_CLOCK_FEATURES_OK");
    CHECK(desc < table->nent && table->entries[desc].flags ==
          (KVM_CPUID_FLAG_STATEFUL_FUNC | KVM_CPUID_FLAG_STATE_READ_NEXT));
    free(table);
    return 0;
}

static int set_msr(int sys, int cpu) {
    struct kvm_msr_list header = {0};
    CHECK(ioctl(sys, KVM_GET_MSR_INDEX_LIST, &header) == -1 && errno == E2BIG);
    CHECK(header.nmsrs > 0 && header.nmsrs < 4096);
    struct kvm_msr_list *list = calloc(1, sizeof(header) + 4 * header.nmsrs);
    CHECK(list);
    list->nmsrs = header.nmsrs;
    CHECK(ioctl(sys, KVM_GET_MSR_INDEX_LIST, list) == 0);
    unsigned i;
    for (i = 0; i < list->nmsrs; i++) {
        if (list->indices[i] == 0x174) break;
    }
    CHECK(i < list->nmsrs);
    free(list);
    struct kvm_msrs *batch = calloc(1, sizeof(*batch) + sizeof(struct kvm_msr_entry));
    CHECK(batch);
    batch->nmsrs = 1;
    batch->entries[0].index = 0x174; // guest SYSENTER_CS
    batch->entries[0].data = 42;
    CHECK(ioctl(cpu, KVM_SET_MSRS, batch) == 1);
    batch->entries[0].data = 0;
    CHECK(ioctl(cpu, KVM_GET_MSRS, batch) == 1);
    CHECK(batch->entries[0].data == 42);
    batch->entries[0].index = 0x277; // IA32_PAT
    batch->entries[0].data = 0x0007040600070406ULL;
    CHECK(ioctl(cpu, KVM_SET_MSRS, batch) == 1);
    // Reserved memory types must not replace the previous PAT.
    batch->entries[0].data = 0x0007040600070402ULL;
    CHECK(ioctl(cpu, KVM_SET_MSRS, batch) == 0);
    CHECK(ioctl(cpu, KVM_GET_MSRS, batch) == 1);
    CHECK(batch->entries[0].data == 0x0007040600070406ULL);
    puts("LXE_KVM_PAT_OK");
    // Disabled fixed and variable ranges must survive a VMM save/restore.
    unsigned ranges[] = {0x250, 0x258, 0x259, 0x268, 0x26f, 0x200, 0x201, 0x20e, 0x20f};
    unsigned long long types[] = {6, 5, 4, 1, 0x0605040106050401ULL, 0x100006, 0, 0x200004, 0x1000};
    for (i = 0; i < sizeof(ranges) / sizeof(*ranges); i++) {
        batch->entries[0].index = ranges[i];
        batch->entries[0].data = types[i];
        CHECK(ioctl(cpu, KVM_SET_MSRS, batch) == 1);
    }
    batch->entries[0].index = 0x250;
    batch->entries[0].data = 2;
    CHECK(ioctl(cpu, KVM_SET_MSRS, batch) == 0);
    for (i = 0; i < sizeof(ranges) / sizeof(*ranges); i++) {
        batch->entries[0].index = ranges[i];
        batch->entries[0].data = 0;
        CHECK(ioctl(cpu, KVM_GET_MSRS, batch) == 1);
        CHECK(batch->entries[0].data == types[i]);
    }
    puts("LXE_KVM_INACTIVE_RANGES_OK");
    free(batch);
    return 0;
}

enum probe { MOV, CPUID, RDMSR, PIO, STRING_IO, MMIO, TSC, MSR_GP, IRQ, LONG_MMIO };

static int run_guest(int shared, enum probe op) {
    int sys = open("/dev/kvm", O_RDWR | O_CLOEXEC);
    CHECK(sys >= 0);
    int size = ioctl(sys, KVM_GET_VCPU_MMAP_SIZE, 0);
    CHECK(size >= (int)sizeof(struct kvm_run));
    int vm = ioctl(sys, KVM_CREATE_VM, 0);
    CHECK(vm >= 0);
    if (ioctl(sys, KVM_CHECK_EXTENSION, KVM_CAP_SET_TSS_ADDR) > 0) {
        CHECK(ioctl(vm, KVM_SET_TSS_ADDR, 0x30000000UL) == 0);
        puts("LXE_KVM_TSS_OK");
    }
    CHECK(ioctl(sys, KVM_CHECK_EXTENSION, KVM_CAP_USER_MEMORY) > 0);
    // Cross a second-stage page-table boundary for anonymous guest RAM.
    size_t bytes = shared ? 4096 : (2 << 20) + 4096;
    int fd = shared ? memfd_create("guest", MFD_CLOEXEC) : -1;
    if (shared) CHECK(fd >= 0 && ftruncate(fd, bytes) == 0);
    unsigned char *ram = mmap(NULL, bytes, PROT_READ | PROT_WRITE,
                              shared ? MAP_SHARED : MAP_PRIVATE | MAP_ANONYMOUS, fd, 0);
    CHECK(ram != MAP_FAILED);
    if (shared) CHECK(close(fd) == 0);
    struct kvm_userspace_memory_region slot = {
        .slot = 0, .guest_phys_addr = 0x100000000ULL - bytes,
        .memory_size = bytes, .userspace_addr = (unsigned long)ram,
    };
    if (!shared) {
        // Keep a child alive over registration. Parent and child must own
        // distinct writable frames before AVM can write the guest's data.
        int pipefd[2];
        CHECK(pipe(pipefd) == 0);
        ram[0] = 17;
        pid_t child = fork();
        CHECK(child >= 0);
        if (!child) {
            unsigned char b;
            close(pipefd[1]);
            int ok = read(pipefd[0], &b, 1) == 1 && ram[0] == 17;
            _exit(ok ? 0 : 1);
        }
        close(pipefd[0]);
        int rc = ioctl(vm, KVM_SET_USER_MEMORY_REGION, &slot);
        ram[0] = 77;
        CHECK(write(pipefd[1], "x", 1) == 1);
        close(pipefd[1]);
        int status;
        CHECK(waitpid(child, &status, 0) == child && status == 0);
        CHECK(rc == 0);
        puts("LXE_KVM_PRE_FORK_OK");
    } else {
        CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &slot) == 0);
    }
    struct kvm_userspace_memory_region overlap = slot;
    overlap.slot = 1;
    CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &overlap) == -1);
    if (ioctl(sys, KVM_CHECK_EXTENSION, KVM_CAP_DESTROY_MEMORY_REGION_WORKS) > 0) {
        struct kvm_userspace_memory_region drop = {.slot = 0};
        CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &drop) == 0);
        // Add adjacent slots, retire both and join them back into slot 0.
        if (ioctl(sys, KVM_CHECK_EXTENSION, KVM_CAP_JOIN_MEMORY_REGIONS_WORKS) > 0 &&
            bytes > 4096) {
            struct kvm_userspace_memory_region first = slot, rest = slot;
            first.memory_size = 4096;
            rest.slot = 1;
            rest.guest_phys_addr += 4096;
            rest.userspace_addr += 4096;
            rest.memory_size -= 4096;
            CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &first) == 0);
            CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &rest) == 0);
            CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &drop) == 0);
            drop.slot = 1;
            CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &drop) == 0);
        }
        CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &slot) == 0);
        puts("LXE_KVM_SLOT_REUSE_OK");
    }
    // Write after registering the slot to rule out a snapshot of RAM.
    unsigned char code[] = {0xb8, 0x2a, 0x00, 0x0f, 0x09, 0xf4}; // mov ax,42; wbinvd; hlt
    memcpy(ram + bytes - 16, code, sizeof(code));
    if (!shared) {
        pid_t child = fork();
        CHECK(child >= 0);
        if (!child) {
            ram[bytes - 15] = 77;
            _exit(ram[bytes - 15] == 77 ? 0 : 1);
        }
        int status;
        CHECK(waitpid(child, &status, 0) == child && status == 0);
        CHECK(ram[bytes - 15] == 42);
    }
    int cpu = ioctl(vm, KVM_CREATE_VCPU, 0);
    CHECK(cpu >= 0);
    CHECK(ioctl(sys, KVM_CHECK_EXTENSION, KVM_CAP_MP_STATE) > 0);
    struct kvm_mp_state mp = {0};
    CHECK(ioctl(cpu, KVM_GET_MP_STATE, &mp) == 0);
    CHECK(mp.mp_state == KVM_MP_STATE_RUNNABLE);
    CHECK(ioctl(cpu, KVM_SET_MP_STATE, &mp) == 0);
    unsigned char *low = NULL;
    if (op == LONG_MMIO) {
        CHECK(set_cpuid(sys, cpu) == 0);
        low = mmap(NULL, 32768, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        CHECK(low != MAP_FAILED);
        struct kvm_userspace_memory_region dest = {
            .slot = 1, .memory_size = 32768, .userspace_addr = (unsigned long)low,
        };
        CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &dest) == 0);
        *(uint64_t *)(low + 0x1000) = 0x2003;
        *(uint64_t *)(low + 0x2000) = 0x3003;
        *(uint64_t *)(low + 0x3000) = 0x4003;
        uint64_t *pt = (uint64_t *)(low + 0x4000);
        pt[5] = 0x7003;
        pt[6] = 0x5003;
        pt[128] = 0x80003;
        // mov eax,[0x80000]; mov [0x80004],eax; hlt
        // First instruction straddles two nonadjacent physical pages.
        unsigned char query[] = {0xa1, 0, 0, 8, 0, 0, 0, 0, 0, 0xa3, 4, 0, 8, 0, 0, 0, 0, 0, 0xf4};
        memcpy(low + 0x7ffd, query, 3);
        memcpy(low + 0x5000, query + 3, sizeof(query) - 3);
        struct kvm_sregs sr = {0};
        CHECK(ioctl(cpu, KVM_GET_SREGS, &sr) == 0);
        sr.cr3 = 0x1000;
        sr.cr4 = 0x20;
        sr.cr0 = 0x80000011;
        sr.efer = 0x500;
        sr.cs = (struct kvm_segment){.selector=8, .present=1, .type=11, .s=1,
                                     .g=1, .l=1, .limit=0xffffffff};
        CHECK(ioctl(cpu, KVM_SET_SREGS, &sr) == 0);
        struct kvm_regs initial = {.rip = 0x5ffd, .rflags = 2};
        CHECK(ioctl(cpu, KVM_SET_REGS, &initial) == 0);
    } else if (op == MSR_GP || op == IRQ) {
        low = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        CHECK(low != MAP_FAILED);
        struct kvm_userspace_memory_region dest = {
            .slot = 1, .memory_size = 4096, .userspace_addr = (unsigned long)low,
        };
        CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &dest) == 0);
        // Route #GP and the test interrupt to 0000:0200.
        low[0x41 * 4 + 1] = low[13 * 4 + 1] = 2;
        unsigned char handler[] = {0xb8, 42, 0, 0xf4};
        memcpy(low + 0x200, handler, sizeof(handler));
        struct kvm_regs initial;
        CHECK(ioctl(cpu, KVM_GET_REGS, &initial) == 0);
        initial.rsp = 0xff0;
        initial.rcx = 0xdeadbeef;
        CHECK(ioctl(cpu, KVM_SET_REGS, &initial) == 0);
        unsigned char query[] = {0x0f, 0x32, 0xf4}; // unsupported RDMSR
        if (op == IRQ) {
            query[0] = 0xfb; // STI
            query[1] = 0x90; // NOP to retire interrupt shadow
        }
        memcpy(ram + bytes - 16, query, sizeof(query));
    } else if (op == TSC) {
        struct kvm_clock_data epoch = {.clock = 5000000000ULL};
        CHECK(ioctl(sys, KVM_CHECK_EXTENSION, KVM_CAP_ADJUST_CLOCK) > 0);
        CHECK(ioctl(vm, KVM_SET_CLOCK, &epoch) == 0);
        epoch.clock = 0;
        CHECK(ioctl(vm, KVM_GET_CLOCK, &epoch) == 0);
        CHECK(epoch.clock >= 5000000000ULL && epoch.clock < 10000000000ULL);
        puts("LXE_KVM_CLOCK_OK");
        struct kvm_msrs *batch = calloc(1, sizeof(*batch) + sizeof(struct kvm_msr_entry));
        CHECK(batch);
        batch->nmsrs = 1;
        batch->entries[0].index = 0x10;
        batch->entries[0].data = 0x4000000000000000ULL;
        CHECK(ioctl(cpu, KVM_SET_MSRS, batch) == 1);
        batch->entries[0].data = 0;
        CHECK(ioctl(cpu, KVM_GET_MSRS, batch) == 1);
        CHECK(batch->entries[0].data >> 56 == 0x40);
        batch->entries[0].index = 0x11; // virtual wall-clock record
        batch->entries[0].data = 0xfffff200;
        CHECK(ioctl(cpu, KVM_SET_MSRS, batch) == 1);
        batch->entries[0].index = 0x12; // per-vCPU time record, bit 0 enables
        batch->entries[0].data = 0xfffff241;
        CHECK(ioctl(cpu, KVM_SET_MSRS, batch) == 1);
        CHECK(ioctl(cpu, KVM_GET_MSRS, batch) == 1);
        CHECK(batch->entries[0].data == 0xfffff241);
        free(batch);
        // mov ecx,0x10; rdmsr; mov ebx,edx; rdtsc; hlt
        unsigned char query[] = {0x66, 0xb9, 0x10, 0, 0, 0, 0x0f, 0x32, 0x66, 0x89, 0xd3, 0x0f, 0x31, 0xf4};
        memcpy(ram + bytes - 16, query, sizeof(query));
    } else if (op == MMIO) {
        // mov ax,[0x3000]; mov [0x3002],ax; hlt
        unsigned char query[] = {0xa1, 0, 0x30, 0xa3, 2, 0x30, 0xf4};
        memcpy(ram + bytes - 16, query, sizeof(query));
    } else if (op == STRING_IO) {
        low = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        CHECK(low != MAP_FAILED);
        struct kvm_userspace_memory_region dest = {
            .slot = 1, .memory_size = 4096, .userspace_addr = (unsigned long)low,
        };
        CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &dest) == 0);
        struct kvm_regs initial;
        CHECK(ioctl(cpu, KVM_GET_REGS, &initial) == 0);
        initial.rdi = initial.rsi = 64;
        initial.rdx = 0x511;
        initial.rcx = 300;
        CHECK(ioctl(cpu, KVM_SET_REGS, &initial) == 0);
        // rep insb; mov cx,300; rep outsb; mov ax,42; hlt
        unsigned char query[] = {0xf3, 0x6c, 0xb9, 0x2c, 1, 0xf3, 0x6e, 0xb8, 42, 0, 0xf4};
        memcpy(ram + bytes - 16, query, sizeof(query));
    } else if (op == PIO) {
        struct kvm_sregs sr = {0};
        CHECK(ioctl(cpu, KVM_GET_SREGS, &sr) == 0);
        CHECK(sr.cs.base == 0xffff0000 && sr.cs.selector == 0xf000);
        sr.cr2 = 0x1234;
        sr.ds.selector = 0x10;
        sr.ds.base = 0x100;
        sr.gdt.limit = 0x123;
        CHECK(ioctl(cpu, KVM_SET_SREGS, &sr) == 0);
        memset(&sr, 0, sizeof(sr));
        CHECK(ioctl(cpu, KVM_GET_SREGS, &sr) == 0);
        CHECK(sr.ds.selector == 0x10 && sr.ds.base == 0x100 &&
              sr.cr2 == 0x1234 && sr.gdt.limit == 0x123);
        puts("LXE_KVM_SREGS_OK");
        struct kvm_fpu fpu = {0};
        CHECK(ioctl(cpu, KVM_GET_FPU, &fpu) == 0);
        // Some Linux hosts leave the legacy MXCSR field zero with XSAVE.
        int has_mxcsr = fpu.mxcsr != 0;
        fpu.xmm[12][5] = 77;
        fpu.mxcsr = 0x1f80;
        CHECK(ioctl(cpu, KVM_SET_FPU, &fpu) == 0);
        memset(&fpu, 0, sizeof(fpu));
        CHECK(ioctl(cpu, KVM_GET_FPU, &fpu) == 0);
        CHECK(fpu.xmm[12][5] == 77);
        if (has_mxcsr) CHECK(fpu.mxcsr == 0x1f80);
        // mov ax,0x8f; out 0x70,al; in al,0x71; hlt
        unsigned char query[] = {0xb8, 0x8f, 0, 0xe6, 0x70, 0xe4, 0x71, 0xf4};
        memcpy(ram + bytes - 16, query, sizeof(query));
    } else if (op == RDMSR) {
        CHECK(set_msr(sys, cpu) == 0);
        // mov ecx,0x174; rdmsr; hlt
        unsigned char query[] = {0x66, 0xb9, 0x74, 1, 0, 0, 0x0f, 0x32, 0xf4};
        memcpy(ram + bytes - 16, query, sizeof(query));
    } else if (op == CPUID) {
        CHECK(set_cpuid(sys, cpu) == 0);
        // mov eax,0x80000002; cpuid; hlt
        unsigned char query[] = {0x66, 0xb8, 2, 0, 0, 0x80, 0x0f, 0xa2, 0xf4};
        memcpy(ram + bytes - 16, query, sizeof(query));
    }
    struct kvm_run *run = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED, cpu, 0);
    CHECK(run != MAP_FAILED);
    run->immediate_exit = 1;
    CHECK(ioctl(cpu, KVM_RUN, 0) == -1 && errno == EINTR);
    run->immediate_exit = 0;
    if (op == IRQ) run->request_interrupt_window = 1;
    int rc, ports = 0;
    unsigned in = 0, out = 0;
    // Linux can exit once per byte of REP OUTSB. Allow all 600 transfers and EINTR.
    for (int i = 0; i < 1024; i++) {
        rc = ioctl(cpu, KVM_RUN, 0);
        if (rc == 0 && run->exit_reason == KVM_EXIT_IRQ_WINDOW_OPEN) {
            CHECK(op == IRQ && run->request_interrupt_window);
            CHECK(run->ready_for_interrupt_injection && run->if_flag);
            run->request_interrupt_window = 0;
            struct kvm_interrupt irq = {.irq = 0x41};
            CHECK(ioctl(cpu, KVM_INTERRUPT, &irq) == 0);
            continue;
        }
        if (rc == 0 && run->exit_reason == KVM_EXIT_MMIO) {
            unsigned width = op == LONG_MMIO ? 4 : 2;
            unsigned base = op == LONG_MMIO ? 0x80000 : 0x3000;
            CHECK((op == MMIO || op == LONG_MMIO) && run->mmio.len == width);
            if (!ports) {
                CHECK(!run->mmio.is_write && run->mmio.phys_addr == base);
                run->mmio.data[0] = 42;
                memset(run->mmio.data + 1, 0, width - 1);
            } else {
                CHECK(ports == 1 && run->mmio.is_write && run->mmio.phys_addr == base + width);
                CHECK(run->mmio.data[0] == 42 && run->mmio.data[1] == 0);
            }
            ports++;
            continue;
        }
        if (rc == 0 && run->exit_reason == KVM_EXIT_IO) {
            CHECK(run->io.data_offset < (size_t)size);
            unsigned char *data = (unsigned char *)run + run->io.data_offset;
            if (op == STRING_IO) {
                unsigned n = run->io.count;
                CHECK(run->io.size == 1 && run->io.port == 0x511 && n && n <= 300);
                CHECK(run->io.data_offset + n <= (size_t)size);
                if (run->io.direction == KVM_EXIT_IO_IN) {
                    CHECK(in + n <= 300);
                    for (unsigned j = 0; j < n; j++) data[j] = (unsigned char)++in;
                } else {
                    CHECK(in == 300 && out + n <= 300);
                    for (unsigned j = 0; j < n; j++) CHECK(data[j] == (unsigned char)++out);
                }
                continue;
            }
            CHECK(op == PIO && run->io.size == 1 && run->io.count == 1);
            if (ports == 0) {
                CHECK(run->io.direction == KVM_EXIT_IO_OUT && run->io.port == 0x70);
                CHECK(*data == 0x8f);
            } else {
                CHECK(ports == 1);
                CHECK(run->io.direction == KVM_EXIT_IO_IN && run->io.port == 0x71);
                *data = 42;
            }
            ports++;
            continue;
        }
        if (rc != -1 || errno != EINTR) break;
    }
    CHECK(rc == 0);
    CHECK(run->exit_reason == KVM_EXIT_HLT);
    CHECK(ioctl(cpu, KVM_GET_MP_STATE, &mp) == 0);
    // Without an in-kernel irqchip Linux may resume a halted vCPU immediately.
    CHECK(mp.mp_state == KVM_MP_STATE_HALTED || mp.mp_state == KVM_MP_STATE_RUNNABLE);
    if (mp.mp_state == KVM_MP_STATE_HALTED) {
        mp.mp_state = KVM_MP_STATE_RUNNABLE;
        CHECK(ioctl(cpu, KVM_SET_MP_STATE, &mp) == 0);
        CHECK(ioctl(cpu, KVM_GET_MP_STATE, &mp) == 0);
        CHECK(mp.mp_state == KVM_MP_STATE_RUNNABLE);
        puts("LXE_KVM_MP_RESUME_OK");
    }
    struct kvm_regs regs = {0};
    CHECK(ioctl(cpu, KVM_GET_REGS, &regs) == 0);
    CHECK(ports == (op == PIO || op == MMIO || op == LONG_MMIO ? 2 : 0));
    if (op == STRING_IO) {
        CHECK(in == 300 && out == 300 && regs.rdi == 364 && regs.rsi == 364);
        CHECK(!regs.rcx && regs.rip == 0xfffb && regs.rax == 42);
        CHECK(low[63] == 0 && low[64] == 1 && low[363] == 44 && low[364] == 0);
        CHECK(munmap(low, 4096) == 0);
        puts("LXE_KVM_STRING_IO_OK");
    } else if (op == LONG_MMIO) {
        CHECK(regs.rax == 42 && regs.rip == 0x6010);
        CHECK(munmap(low, 32768) == 0);
        puts("LXE_KVM_LONG_MMIO_OK");
    } else if (op == MSR_GP || op == IRQ) {
        CHECK(regs.rax == 42 && regs.rip == 0x204);
        CHECK(munmap(low, 4096) == 0);
        puts(op == IRQ ? "LXE_KVM_IRQ_OK" : "LXE_KVM_MSR_GP_OK");
    } else if (op == TSC) {
        CHECK(regs.rbx >> 24 == 0x40 && regs.rdx >> 24 == 0x40 && regs.rip == 0xfffe);
        puts("LXE_KVM_TSC_OK");
        unsigned wall[3], info[8];
        memcpy(wall, ram + 0x200, sizeof(wall));
        memcpy(info, ram + 0x240, sizeof(info));
        CHECK(wall[0] && !(wall[0] & 1) && wall[1] && wall[2] < 1000000000U);
        CHECK(info[0] && !(info[0] & 1) && (info[3] >> 24) == 0x40 && info[6]);
        CHECK(ioctl(sys, KVM_CHECK_EXTENSION, KVM_CAP_GET_TSC_KHZ) > 0);
        int khz = ioctl(cpu, KVM_GET_TSC_KHZ, 0);
        if (khz == -1) {
            // Nested hosts can hide the invariant TSC feature.
            CHECK(errno == EIO);
            puts("LXE_KVM_TSC_KHZ_UNSTABLE");
        } else {
            CHECK(khz > 0);
            // A millisecond worth of TSC ticks should convert to one million
            // nanoseconds through the guest's published pvclock multiplier.
            int shift = (int8_t)info[7];
            CHECK(shift >= -31 && shift <= 31);
            uint64_t ticks = khz;
            ticks = shift < 0 ? ticks >> -shift : ticks << shift;
            uint64_t ns = ((__uint128_t)ticks * info[6]) >> 32;
            CHECK(ns >= 999980 && ns <= 1000020);
            printf("LXE_KVM_TSC_KHZ_OK %d\n", khz);
        }
        uint64_t published;
        memcpy(&published, &info[4], sizeof(published));
        struct kvm_clock_data after = {0};
        CHECK(ioctl(vm, KVM_GET_CLOCK, &after) == 0);
        CHECK(published >= 5000000000ULL && published <= after.clock);
        puts("LXE_KVM_PVCLOCK_OK");
    } else if (op == MMIO) {
        CHECK(regs.rax == 42 && regs.rip == 0xfff7);
        puts("LXE_KVM_MMIO_OK");
    } else {
        CHECK(regs.rax == 42 && regs.rip == (op == MOV ? 0xfff6 : op == PIO ? 0xfff8 : 0xfff9));
    }
    CHECK(munmap(run, size) == 0 && munmap(ram, bytes) == 0);
    CHECK(close(cpu) == 0 && close(vm) == 0 && close(sys) == 0);
    return 0;
}

int main(void) {
    CHECK(run_guest(1, MOV) == 0);
    CHECK(run_guest(0, MOV) == 0);
    CHECK(run_guest(1, CPUID) == 0);
    CHECK(run_guest(1, RDMSR) == 0);
    CHECK(run_guest(1, PIO) == 0);
    CHECK(run_guest(1, STRING_IO) == 0);
    CHECK(run_guest(1, MMIO) == 0);
    CHECK(run_guest(1, TSC) == 0);
    CHECK(run_guest(1, MSR_GP) == 0);
    CHECK(run_guest(1, IRQ) == 0);
    CHECK(run_guest(1, LONG_MMIO) == 0);
    puts("LXE_KVM_RUN_OK");
}
