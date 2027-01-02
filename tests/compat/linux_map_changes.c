// SPDX-License-Identifier: MIT
// Changes a file only through a shared mapping, for version_guest.py.
// Build with cc -static, run in the guest with lxe run FILE TARGET COUNT.
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

int main(int argc, char **argv) {
    struct stat st;
    int fd = argc == 3 ? open(argv[1], O_RDWR) : -1;
    if (fd < 0 || fstat(fd, &st) || st.st_size < 8192) { perror("open"); return 1; }
    char *p = mmap(NULL, st.st_size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (p == MAP_FAILED || close(fd)) { perror("mmap"); return 1; }
    for (int i = 1, count = atoi(argv[2]); i <= count; ++i) {
        p[4096] = (char)i;
        p[st.st_size - 1] = (char)i;
        if (msync(p, st.st_size, MS_SYNC)) { perror("msync"); return 1; }
    }
    return munmap(p, st.st_size) != 0;
}
