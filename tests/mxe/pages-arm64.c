// Native ARM64 Mach-O test for page reporting and generated code.
// Based on the page checks in zones.c and the return-value function in faults.c.
#include <mach/mach.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/mman.h>
#include <sys/sysctl.h>
#include <unistd.h>

int main(void) {
    // The system behind MXE says that programs may read these registers.
    // It has to answer for this kind of program too, or the read ends here.
    uint64_t features;
    __asm__ volatile("mrs %0, S3_0_C0_C4_0" : "=r"(features)); // ID_AA64PFR0_EL1
    if (!(features & 0xff)) return 30; // programs and kernel run in AArch64

    int page = getpagesize();
    if (page != 4096 && page != 16384) return 31;
    size_t hardware = 0, bytes = sizeof hardware;
    if (vm_page_size != (size_t)page || sysconf(_SC_PAGESIZE) != page ||
        sysctlbyname("hw.pagesize", &hardware, &bytes, NULL, 0) || hardware != (size_t)page)
        return 32;

    // Change the code on one page, leaving both neighbors writable.
    unsigned char *all = mmap(NULL, 3 * page, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (all == MAP_FAILED || (uintptr_t)all % page) return 33;
    uint32_t *words = (uint32_t *)(all + page);
    for (int i = 1; i <= 100; ++i) {
        words[0] = 0x52800000 | i << 5; // mov w0, #i
        words[1] = 0xd65f03c0;          // ret
        __builtin___clear_cache((char *)words, (char *)(words + 2));
        if (mprotect(words, page, PROT_READ | PROT_EXEC)) return 34;
        all[page - 1] = i;
        all[2 * page] = 2 * i;
        if (((int (*)(void))words)() != i || all[page - 1] != i || all[2 * page] != 2 * i)
            return 35;
        if (mprotect(words, page, PROT_READ | PROT_WRITE)) return 36;
    }
    if (munmap(all, 3 * page)) return 37;
    printf("MXE ARM64 pages=%d code updates=100 OK\n", page);
    return 0;
}
