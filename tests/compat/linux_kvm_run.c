// Verify reset-vector execution through Linux KVM and LXE's native AVM bridge.
// cc -O2 -Wall -static linux_kvm_run.c -o runprobe
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/kvm.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { perror(#test); return 1; } } while (0)

int main(void) {
    int sys = open("/dev/kvm", O_RDWR | O_CLOEXEC);
    CHECK(sys >= 0);
    int size = ioctl(sys, KVM_GET_VCPU_MMAP_SIZE, 0);
    CHECK(size >= (int)sizeof(struct kvm_run));
    int vm = ioctl(sys, KVM_CREATE_VM, 0);
    CHECK(vm >= 0);
    int fd = memfd_create("guest", MFD_CLOEXEC);
    CHECK(fd >= 0 && ftruncate(fd, 4096) == 0);
    unsigned char *ram = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    CHECK(ram != MAP_FAILED);
    CHECK(close(fd) == 0);
    struct kvm_userspace_memory_region slot = {
        .slot = 0, .guest_phys_addr = 0xfffff000ULL,
        .memory_size = 4096, .userspace_addr = (unsigned long)ram,
    };
    CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &slot) == 0);
    struct kvm_userspace_memory_region overlap = slot;
    overlap.slot = 1;
    CHECK(ioctl(vm, KVM_SET_USER_MEMORY_REGION, &overlap) == -1);
    // Write after registering the slot to rule out a snapshot of RAM.
    unsigned char code[] = {0xb8, 0x2a, 0x00, 0xf4}; // mov ax,42; hlt
    memcpy(ram + 0xff0, code, sizeof(code));
    int cpu = ioctl(vm, KVM_CREATE_VCPU, 0);
    CHECK(cpu >= 0);
    struct kvm_run *run = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED, cpu, 0);
    CHECK(run != MAP_FAILED);
    run->immediate_exit = 1;
    CHECK(ioctl(cpu, KVM_RUN, 0) == -1 && errno == EINTR);
    run->immediate_exit = 0;
    int rc;
    for (int i = 0; i < 128; i++) {
        rc = ioctl(cpu, KVM_RUN, 0);
        if (rc != -1 || errno != EINTR) break;
    }
    CHECK(rc == 0);
    CHECK(run->exit_reason == KVM_EXIT_HLT);
    struct kvm_regs regs = {0};
    CHECK(ioctl(cpu, KVM_GET_REGS, &regs) == 0);
    CHECK(regs.rax == 42 && regs.rip == 0xfff4);
    CHECK(munmap(run, size) == 0 && munmap(ram, 4096) == 0);
    CHECK(close(cpu) == 0 && close(vm) == 0 && close(sys) == 0);
    puts("LXE_KVM_RUN_OK");
}
