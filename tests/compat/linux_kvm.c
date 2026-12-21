// Linux x86-64 ABI check for native AVM-backed KVM handles under LXE.
// cc -O2 -static linux_kvm.c -o probekvm
#include <linux/kvm.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { perror(#test); return 1; } } while (0)

int main(void) {
    struct stat st;
    CHECK(stat("/dev/kvm", &st) == 0);
    CHECK(S_ISCHR(st.st_mode) && major(st.st_rdev) == 10 && minor(st.st_rdev) == 232);
    int sys = open("/dev/kvm", O_RDWR | O_CLOEXEC);
    CHECK(sys >= 0);
    CHECK(ioctl(sys, KVM_GET_API_VERSION, 0) == KVM_API_VERSION);
    int vm = ioctl(sys, KVM_CREATE_VM, 0);
    CHECK(vm >= 0);
    int alias = dup(vm);
    CHECK(alias >= 0);
    CHECK(close(vm) == 0);
    int cpu = ioctl(alias, KVM_CREATE_VCPU, 0);
    CHECK(cpu >= 0);
    CHECK(close(alias) == 0);
    CHECK(close(sys) == 0);
    // The vCPU must keep its VM alive. Exercise both halves of AVM's
    // register snapshot, including the different RSP and RBP ordering.
    struct kvm_regs in = {
        .rax = 1, .rbx = 2, .rcx = 3, .rdx = 4, .rsi = 5, .rdi = 6,
        .rsp = 0x890, .rbp = 0x123, .r8 = 8, .r9 = 9, .r10 = 10,
        .r11 = 11, .r12 = 12, .r13 = 13, .r14 = 14, .r15 = 15,
        .rip = 0x6ab, .rflags = 2,
    };
    struct kvm_regs out = {0};
    CHECK(ioctl(cpu, KVM_SET_REGS, &in) == 0);
    CHECK(ioctl(cpu, KVM_GET_REGS, &out) == 0);
    CHECK(memcmp(&out, &in, sizeof(in)) == 0);
    CHECK(close(cpu) == 0);
    puts("LXE_KVM_OK");
}
